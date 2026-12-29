//! 문서 하나를 보여 주는 화면. 탭마다 하나씩 있다.

mod band;
mod arrange;
mod book;
mod clip;
mod edit;
mod extra;
mod memo;
mod figure;
mod hunt;
mod pad;
mod ink;
mod motion;
mod notes;
mod pivot;
mod player;
mod read;
mod slide;
pub mod show;
mod tabs;
mod tools;
mod track;
mod word;

use crate::cmd::{act, ctrl, keys, Cmd, Note, MAC};
use crate::field::Field;
use gpui::{canvas, div, prelude::*, px, rgba, size, AnimationExt, Bounds, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent, SharedString, Stateful, Task, Window};
use crate::grid::{self, theme, Frame, Theme, HEAD};
use crate::page::{pdf, photo, plain::{Look, Plain, Rows}, Doc, Maker};
use crate::paper::{self, Shot, Sight};
use crate::prefs::{Prefs, Tone};
use crate::print::{self, What};
use crate::recent::Place;
use crate::draft::{Draft, Drafts, Slot};
use crate::sheet::{self, col_name, Meta, Sheet};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 끌고 있는 것
#[derive(Clone, Copy, PartialEq)]
enum Drag { None, Cells, Cols, Rows, Text, Bar(usize, f64), /** 머리글의 선: 가로 0 세로 1, 번호, 지금 자리 */ Size(usize, u32, f64), /** 그림을 잡은 자리와 그때 밀려 있던 만큼 */ Pan([f64; 2], [f64; 2]), /** 옆 목록의 폭. 목록의 왼쪽 끝 */ Side(f32), /** 노트의 높이. 노트의 아래 끝 */ Notes(f32), /** 수식에 넣을 자리 */ Aim, /** 슬라이드의 도형 */ Shape }

/// 통째로 그리는 PDF 쪽의 긴 변(점)
const BIG: f32 = 3000.0;

/// 연 문서
pub enum Opened { Book(Meta, Sheet), Pages(Doc) }

/// 파일에서 알게 된 것: 고친 때와 크기, 문서에 적힌 정보
#[derive(Clone, Default, serde::Deserialize)]
pub struct About { #[serde(default)] pub stamp: Option<(u64, u64)>, #[serde(default)] pub info: Vec<(String, String)> }

/// 텍스트를 읽는 방법
#[derive(Clone, Default, PartialEq, serde::Serialize)]
pub struct Ask { encoding: Option<&'static str>, /** 큰 파일의 끝부분 */ part: Option<&'static str>, /** JSON을 정리해서 */ pretty: bool, /** Markdown을 원문 그대로 */ raw: bool }

/// 글자가 깨져 보일 때 고르는 것
const ENCODINGS: [(&str, &str); 9] = [("UTF-8", "유니코드 (UTF-8)"), ("EUC-KR", "한국어 (CP949, EUC-KR)"), ("UTF-16LE", "유니코드 (UTF-16 LE)"), ("UTF-16BE", "유니코드 (UTF-16 BE)"), ("Shift_JIS", "일본어 (Shift_JIS)"), ("EUC-JP", "일본어 (EUC-JP)"), ("gb18030", "중국어 간체 (GB18030)"), ("Big5", "중국어 번체 (Big5)"), ("windows-1252", "서유럽 (Windows-1252)")];

pub fn load(path: &str, maker: Maker) -> Result<Opened, String> { read(path, None, None, "", &Ask::default(), &Default::default(), maker).map(|r| r.0) }

/// `tab`: 처음 보일 시트의 이름
fn read(path: &str, from: Option<&Path>, pass: Option<String>, tab: &str, ask: &Ask, csv: &[String; 2], maker: Maker) -> Result<(Opened, About), String> {
    #[derive(serde::Deserialize)]
    struct Head { id: u64, kind: Option<String>, r#type: String, #[serde(default)] torn: bool }
    let mut v = serde_json::to_value(ask).map_err(|e| e.to_string())?;
    (v["path"], v["from"], v["password"], v["seats"], v["blank"]) = (path.into(), serde_json::json!(from), pass.clone().into(), true.into(), (from.is_none() && new_path(path)).into());
    let body = sheet::ask("/api/open", v)?;
    let h: Head = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let about = serde_json::from_slice(&body).unwrap_or_default();
    // 도중에 그만두어도 엔진이 문서를 놓게 한다. 통합 문서는 `Meta`가 쥔다.
    let open = matches!(h.r#type.as_str(), "pages" | "text" | "slides" | "pdf").then(|| Arc::new(sheet::Open(h.id)));
    let mut doc = match (h.r#type.as_str(), h.kind.as_deref()) {
        ("book", _) => { let mut m = sheet::meta(&body)?; m.active = m.names.iter().position(|n| n == tab).unwrap_or(m.active); let mut first = Sheet::load(&m, m.active, csv)?; first.draw(maker); Ok(Opened::Book(m, first)) }
        ("pages", _) => maker.open(body).map(Opened::Pages),
        ("text", _) => maker.text(body, path, ask.raw).map(Opened::Pages),
        ("slides", _) => maker.slides(body).map(Opened::Pages),
        ("pdf", _) => pdf::open(betterms::pdf(h.id).ok_or("이미 닫힌 문서입니다.")?.0, pass.as_deref()).map(|d| Opened::Pages(Doc { id: h.id, ..d })),
        (kind, _) => { let _ = sheet::ask("/api/close", serde_json::json!({ "id": h.id })); match kind { "image" => photo::open(path, h.torn), _ => Err("이 형식은 아직 열 수 없습니다.".into()) }.map(Opened::Pages) }
    }?;
    if let Opened::Pages(d) = &mut doc { d.open = open }
    Ok((doc, about))
}

/// 엔진이 쥔 문서의 지금 모습. 저장하지 않은 것까지 담는다.
fn now(open: Arc<sheet::Open>, maker: Maker) -> Result<Doc, String> {
    #[derive(serde::Deserialize)]
    struct Head { kind: String }
    let body = sheet::ask("/api/pages", serde_json::json!({ "id": open.0 }))?;
    let h: Head = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let mut d = if h.kind == "pptx" { maker.slides(body) } else { maker.open(body) }?;
    d.open = Some(open);
    Ok(d)
}

/// 창에게 하는 말
pub enum Say {
    /// 문서를 다 읽어 화면에 보인다.
    Ready,
    /// 이 자리에 메뉴를 띄워 달라
    Menu(Point<Pixels>, Vec<Cmd>),
    /// 이것만 담은 메뉴
    List(Point<Pixels>, Vec<Cmd>),
    /// 이 탭에 같은 폴더의 앞뒤 그림을 보여 달라
    Near(i64),
    Note(Note),
    /// 어느 칸으로 갈지 물어 달라
    Where,
    /// 한 줄로 물어 달라: 제목, 알려 줄 말, 미리 적어 둘 글, 답을 받을 곳
    Ask(&'static str, &'static str, String, crate::over::Told),
    /// 이름과 값을 적은 창을 띄워 달라
    Facts(String, Vec<(&'static str, Vec<(String, String)>)>),
    /// 제목과 까닭을 보이고 어떻게 할지 물어 달라
    Sure(String, String, Vec<Cmd>),
    /// 이 슬라이드부터 발표해 달라. 두 번째는 발표자 보기인지.
    Show(usize, bool),
    /// 못 연 문서의 탭을 닫아 달라
    Close,
}
impl EventEmitter<Say> for View {}

/// 못 연 까닭
struct Fail { text: String, /** 암호를 넣는 칸 */ lock: Option<Entity<Field>> }

pub struct View {
    pub dark: bool,
    tone: Tone,
    pub focus: FocusHandle,
    pub path: String,
    /// 저장하지 못하고 꺼져 되살린 내용. 저장하면 없어진다.
    from: Option<Draft>,
    /// 저장하지 않은 것을 따로 적어 두는 자리와, 적으려고 기다리는 일, 지난번에 적는 데 걸린 시간
    slot: Option<Slot>,
    guard: Option<Task<()>>,
    slow: Duration,
    pub name: String,
    pub kind: &'static str,
    /// 폴더를 넘겨 보는 미리 보기 탭
    pub peek: bool,
    /// 파일이 없어졌다.
    pub lost: bool,
    /// 바뀐 파일을 저절로 다시 읽는 중. 다 읽으면 알린다.
    pub told: bool,
    meta: Option<Arc<Meta>>,
    sheet: Option<Arc<Sheet>>,
    pages: Option<Arc<Doc>>,
    player: Option<Entity<player::Player>>,
    /// 고르기 시작한 글자와 끝낸 글자
    text: [u32; 2],
    shots: Rc<RefCell<HashMap<u32, Shot>>>,
    tab: usize,
    /// 처음 여는 중
    wait: bool,
    fail: Option<Fail>,
    pub about: About,
    /// 창에서 차지하는 몫. 처음 열 때의 배율을 정한다.
    pub share: f64,
    /// 같이 스크롤할 때 마지막으로 본 자리
    went: Option<[f64; 2]>,
    pass: Option<String>,
    ask: Ask,
    /// 그림을 창에 맞춰 보는 중. 창의 크기를 따라간다.
    fit: bool,
    /// 다 읽으면 맨 끝으로 간다.
    leap: bool,
    /// 움직이는 그림의 다음 장면
    reel: Option<Task<()>>,
    /// 긴 글의 줄을 뒤에서 다시 나누는 중인 모양
    laying: (Look, Task<()>),
    /// 다시 열 때 돌아갈 자리
    back: Option<Place>,
    /// 찾은 곳으로 옮기지 않는다.
    still: bool,
    zoom: f64,
    /// 지금 밀린 만큼과 가려는 자리
    scroll: [f64; 2],
    goal: [f64; 2],
    /// 고르기 시작한 칸과 끝낸 칸: [행, 열, 행, 열]
    sel: [u32; 4],
    ring: [f64; 4],
    /// 시트를 바꿀 때 옆에서 미끄러져 들어오는 정도 (-1~1)
    slide: f64,
    last: Instant,
    drag: Drag,
    area: Bounds<Pixels>,
    tally: Vec<(&'static str, String)>,
    book: book::Book,
    edit: edit::Edit,
    /// 서식 도구 줄을 보인다.
    tools: bool,
    read: read::Read,
    find: Option<Entity<Field>>,
    hunt: hunt::Hunt,
    hits: Arc<Vec<(u32, u32)>>,
    hit: usize,
    /// 인쇄하는 중이거나 실패했을 때 아래에 띄우는 말
    print: Option<(String, bool)>,
    /// 새 일을 넣으면 앞의 일은 취소된다.
    job: Task<()>,
    search: Task<()>,
}

/// 글을 보여 줄 모양. `wide`는 배율 1에서의 폭이다. 읽을 글은 너무 넓게 펼치지 않는다.
fn form(code: bool, tail: bool, wide: f64, cx: &gpui::App) -> Look {
    let p = cx.try_global::<Prefs>().cloned().unwrap_or_default();
    let [wrap, nums, mono] = if code { p.code } else { p.prose };
    // 끝부분만 읽은 글은 몇 번째 줄인지 알 수 없다.
    Look { wrap, nums: nums && !tail, mono, code, wide: if code { wide as f32 } else { (wide as f32).min(860.0) } }
}

/// 그림 하나를 `n` 크기로 그린다.
fn shoot(d: &Doc, k: u32, area: [f32; 4], n: [gpui::DevicePixels; 2], scale: f32, tone: Tone, svg: &gpui::SvgRenderer) -> Option<(Arc<gpui::RenderImage>, Vec<paper::Part>)> {
    let image = if let Some(p) = &d.pdf { pdf::paint(p, &d.marks, (k & !paper::SHARP) as usize, area, n.map(|n| n.0 as u16), tone).map(Arc::new)? } else if let Some(p) = d.photo.as_ref().filter(|p| !p.svg) {
        let n = n.map(|n| n.0 as u32);
        Arc::new(if p.film { p.reel(n)? } else { p.draw(area, n, scale >= 4.0)? })
    } else {
        let text = d.svg(k);
        let tree = svg.parse_svg(text.as_bytes()).ok()?;
        let i = svg.render_parsed(&tree, gpui::SvgSize::ExactSize(size(n[0], n[1]))).ok()?;
        // 사진은 두고 도형만 어두운 종이에 맞춘다.
        if tone != Tone::Dark || text.contains("<image") { i } else {
            let (mut b, n) = (i.as_bytes(0)?.to_vec(), i.size(0));
            tone.wash(&mut b);
            Arc::new(gpui::RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(n.width.0 as u32, n.height.0 as u32, b)?)]))
        }
    };
    let n = image.size(0);
    let parts = if image.frame_count() > 1 { vec![] } else { paper::parts(image.as_bytes(0)?, n.width.0 as usize, n.height.0 as usize) };
    Some((image, parts))
}

/// 남길 그림만 두고 나머지는 그래픽 메모리에서도 치운다.
fn sweep(shots: &RefCell<HashMap<u32, Shot>>, keep: impl Fn(u32) -> bool, window: &mut Window) {
    shots.borrow_mut().retain(|k, s| {
        let keep = keep(*k);
        if let Some(i) = s.image.take_if(|_| !keep) { let _ = window.drop_image(i); }
        keep
    });
}

/// 끝에서 부드럽게 멈춘다. 두 번째 값은 아직 움직이는지.
fn ease(now: f64, to: f64, dt: f64, speed: f64) -> (f64, bool) {
    let d = to - now;
    if d.abs() < 0.4 { (to, false) } else { (to - d * (-speed * dt).exp(), true) }
}

pub fn number(n: f64) -> String {
    let t = format!("{:.4}", n.abs());
    let (int, frac) = t.split_once('.').unwrap_or((&t, ""));
    let frac = frac.trim_end_matches('0');
    let mut o = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 { o.push(',') }
        o.push(c);
    }
    format!("{}{o}{}{frac}", if n < 0.0 { "-" } else { "" }, if frac.is_empty() { "" } else { "." })
}

/// 파일 이름과 종류
/// 아직 파일이 없는 새 문서의 이름인지. 연 파일은 늘 온전한 경로로 적는다.
fn new_path(path: &str) -> bool { !Path::new(path).is_absolute() }
pub fn name_of(path: &str) -> (String, &'static str) {
    let p = std::path::Path::new(path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    (p.file_name().map_or(path.into(), |n| n.to_string_lossy().into_owned()), betterms::kind(&ext))
}

pub fn button(t: Theme, id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div().id(id).flex().flex_none().items_center().justify_center().h(px(28.0)).px(px(9.0)).rounded(px(8.0)).text_color(rgba(t.ink2)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x17)).text_color(rgba(t.ink))).aria_label(label.clone()).role(gpui::Role::Button).child(label)
}

impl View {
    /// `back`: 보던 자리
    #[cfg(test)]
    pub fn new(path: String, back: Option<Place>, dark: bool, window: &mut Window, cx: &mut Context<Self>) -> View { View::with(path, None, back, dark, window, cx) }
    /// `from`: 저장하지 못하고 꺼져 되살리는 내용
    pub fn with(path: String, from: Option<Draft>, back: Option<Place>, dark: bool, window: &mut Window, cx: &mut Context<Self>) -> View {
        let (name, kind) = name_of(&path);
        let book = back.as_ref().map_or_else(Default::default, |b| book::Book::with(b));
        let focus = cx.focus_handle();
        let edit = edit::Edit::new(&focus, cx);
        let mut v = View { dark, tools: cx.try_global::<Prefs>().is_none_or(|p| p.tools), tone: cx.try_global::<Prefs>().map_or(Tone::White, |p| p.tone), focus, edit, path, name, kind, slot: from.as_ref().map(|d| Slot::of(d.file.clone())), from, guard: None, slow: Duration::ZERO, peek: false, lost: false, told: false, share: 1.0, went: None, meta: None, sheet: None, pages: None, player: None, text: [0; 2], shots: Default::default(), tab: 0, wait: false, fail: None, about: About::default(), pass: None, ask: Ask::default(), fit: false, leap: false, reel: None, laying: (Look::default(), Task::ready(())), back, still: false, print: None, zoom: 1.0, scroll: [0.0; 2], goal: [0.0; 2], sel: [0; 4], ring: [0.0; 4], slide: 0.0, last: Instant::now(), drag: Drag::None, area: Bounds::default(), tally: vec![], book, read: Default::default(), find: None, hunt: Default::default(), hits: Default::default(), hit: 0, job: Task::ready(()), search: Task::ready(()) };
        // 새 글은 쓰려고 만든 것이라 원문부터 보인다.
        v.ask.raw = v.fresh() && v.kind == "text";
        v.open(window, cx);
        v
    }

    /// 슬라이드는 배경까지 만든 이가 고른 것이라 종이 색을 바꾸지 않는다.
    pub fn theme(&self) -> Theme { Theme { tone: if self.pages.as_ref().is_some_and(|d| d.deck || d.photo.is_some()) { Tone::White } else { self.tone }, ..theme(self.kind, self.dark) } }
    pub fn look(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tone = cx.global::<Prefs>().tone;
        // 종이 색에 맞춰 그려 둔 그림은 다시 그려야 한다.
        if tone != self.tone { self.rest(window) }
        (self.dark, self.tone, self.tools) = (dark, tone, cx.global::<Prefs>().tools);
        cx.notify();
    }
    /// 다른 탭에 가려지는 동안에는 그림을 놓는다. 돌아오면 다시 그린다.
    pub fn rest(&self, window: &mut Window) {
        self.clear_shots(|_| false, window);
        sweep(&self.read.thumbs, |_| false, window);
        if let Some(p) = self.photo() { p.forget() }
    }
    /// 내용 앞에 놓인 머리글의 크기
    fn head(&self) -> [f64; 2] { if self.pages.is_some() { [0.0; 2] } else { HEAD } }
    fn sight(&self) -> Sight { Sight { zoom: self.zoom, scroll: self.scroll, room: self.room() } }

    /// 지난번에 물은 뒤로 움직인 만큼
    pub fn went(&mut self) -> [f64; 2] {
        let now = self.ready().then_some(self.goal);
        match (std::mem::replace(&mut self.went, now), now) { (Some(a), Some(b)) => [b[0] - a[0], b[1] - a[1]], _ => [0.0; 2] }
    }
    /// 옆 문서가 움직인 만큼 따라간다.
    pub fn nudge(&mut self, by: [f64; 2], cx: &mut Context<Self>) {
        if !self.ready() { return }
        self.scroll_to([self.goal[0] + by[0], self.goal[1] + by[1]]);
        self.went();
        cx.notify();
    }
    /// 한 번도 저장하지 않은 새 문서인지
    pub fn fresh(&self) -> bool { new_path(&self.path) }
    /// 옛 형식(.doc .xls .ppt)이면 (그 확장자, 저장할 새 확장자)
    pub fn dated(&self) -> Option<(String, &'static str)> { let ext = Path::new(&self.path).extension()?.to_string_lossy().to_lowercase(); let new = betterms::modern(&ext)?; Some((ext, new)) }
    pub fn ready(&self) -> bool { self.sheet.is_some() || self.pages.is_some() }

    /// 다음에 열 때 돌아올 자리. 정리한 모양이나 끝부분에서 보던 자리는 파일을 처음 연 모습에서는 맞지 않는다.
    pub fn place(&self) -> Option<Place> {
        let p = self.here()?;
        Some(if self.ask.part.is_some() || self.ask.pretty || self.ask.raw { Place { zoom: p.zoom, ..Place::default() } } else { p })
    }
    /// 지금 보는 자리
    fn here(&self) -> Option<Place> {
        if !self.ready() { return self.back.clone() }
        Some(Place { tab: self.meta.as_ref().and_then(|m| m.names.get(self.tab).cloned()).unwrap_or_default(), zoom: self.zoom, scroll: self.goal, sel: self.sel, text: self.text, top: self.plain().map_or(0, |p| { let r = p.rows(); r.at(r.over(self.goal[1] / self.zoom)) }), notes: self.read.notes, sheets: self.book.mine.clone(), read: self.book.read.clone() })
    }
    /// 보던 자리로 돌아간다. 문서가 짧아졌으면 갈 수 있는 데까지 간다.
    fn restore(&mut self, p: &Place, cx: &mut Context<Self>) {
        self.zoom = p.zoom.clamp(self.range()[0], self.range()[1]);
        self.read.notes = p.notes;
        if let Some(s) = &self.sheet { self.sel = [0, 1, 2, 3].map(|i| p.sel[i].min(s.count[i % 2] - 1)); self.ring = self.target(); self.picked(false, cx) }
        if let Some(d) = &self.pages { self.text = p.text.map(|t| t.min(d.text.len() as u32)) }
        self.scroll_to([p.scroll[0], self.plain().map_or(p.scroll[1], |t| { let r = t.rows(); if p.top == 0 { 0.0 } else { r.y(r.row(p.top)) * self.zoom } })]);
        self.scroll = self.goal;
    }
    fn plain(&self) -> Option<&Plain> { self.pages.as_ref()?.plain.as_ref() }
    fn photo(&self) -> Option<&photo::Photo> { self.pages.as_ref()?.photo.as_ref() }
    /// 배율의 가장 작은 것과 큰 것
    fn range(&self) -> [f64; 2] { if self.photo().is_some() { [0.02, 32.0] } else if self.plain().is_some() { [0.5, 4.0] } else { [0.1, 4.0] } }
    /// 맨 아래까지 내려와 있다.
    fn ended(&self) -> bool { let m = self.limit()[1]; m > 0.0 && self.goal[1] > m - 4.0 }

    // ── 텍스트 ──

    /// `width`: 글을 놓을 자리의 폭
    fn form(&self, p: &Plain, width: f64, cx: &gpui::App) -> Look { form(p.code, p.tail(), width / self.zoom, cx) }
    /// 줄을 지금 폭과 모양에 맞춰 다시 나눈다. 보던 줄은 그 자리에 둔다.
    fn lay(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let Some(p) = d.plain.as_ref().filter(|_| self.area.size.width > px(0.0)) else { return };
        let look = self.form(p, self.room()[0], cx);
        if p.rows().look == look { self.laying.0 = look; return }
        if d.text.len() < 1 << 20 { return self.laid_out(&d, Rows::new(&d.text, look, p.ts())) }
        if self.laying.0 == look { return }
        let work = cx.background_spawn(async move { let r = Rows::new(&d.text, look, d.plain.as_ref()?.ts()); Some((d, r)) });
        self.laying = (look, cx.spawn(async move |me, cx| {
            let Some((d, r)) = work.await else { return };
            let _ = me.update(cx, |s, cx| if s.pages.as_ref().is_some_and(|p| Arc::ptr_eq(p, &d)) { s.laid_out(&d, r); cx.notify() });
        }));
    }
    fn laid_out(&mut self, d: &Doc, new: Rows) {
        let Some(p) = &d.plain else { return };
        let (old, end, z) = (p.rows(), self.ended(), self.zoom);
        let row = old.over(self.goal[1] / z);
        let y = if end { f64::MAX } else { new.y(new.row(old.at(row))) * z + self.goal[1] - old.y(row) * z };
        p.set(new);
        self.scroll_to([self.goal[0], y]);
        self.scroll = self.goal;
    }

    /// 텍스트를 다른 방법으로 다시 읽는다.
    fn reask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let (edited, near) = (self.edit.real || self.edit.steps != [0; 2], (ask.encoding, ask.part) == (self.ask.encoding, self.ask.part));
        if near && self.is_text() && self.plain().is_none_or(|p| p.facts.cut.is_none()) && (edited || ask.raw != self.ask.raw) { return self.flip(ask, Some(window), cx) }
        if self.edit.real { return cx.emit(Say::Note(Note::new("edit", "고친 것을 먼저 저장하세요. 파일을 다시 읽으면 사라집니다"))) }
        self.leap = ask.part.is_some() && ask.part != self.ask.part;
        let same = (ask.part, ask.pretty, ask.raw) == (self.ask.part, self.ask.pretty, self.ask.raw);
        self.ask = ask;
        self.open(window, cx);
        // 줄이 모두 달라지므로 보던 자리를 찾지 않는다.
        if !same { self.back = Some(Place { zoom: self.zoom, ..Place::default() }) }
    }
    fn encodings(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        let pick = |name: &'static str, k: Option<&'static str>| Cmd::new(name, "", act(&me, move |s, w, cx| { let a = Ask { encoding: k, ..s.ask.clone() }; s.reask(a, w, cx) })).on(self.ask.encoding == k);
        let l = [Cmd::head("글자가 깨져 보일 때 고르세요"), pick("자동으로 알아내기", None)].into_iter().chain(ENCODINGS.iter().map(|(k, name)| pick(name, Some(k)))).collect();
        cx.emit(Say::List(self.area.origin + gpui::point(self.area.size.width / 2.0 - px(120.0), px(40.0)), l));
    }
    fn tidy(&mut self, window: &mut Window, cx: &mut Context<Self>) { let a = Ask { pretty: !self.ask.pretty, ..self.ask.clone() }; self.reask(a, window, cx) }

    /// 뒤에 덧붙은 글만 더 읽는다. 이어지지 않으면 처음부터 다시 읽는다. 거짓이면 그럴 수 없는 문서다.
    pub fn grow(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.pages.as_ref().filter(|d| !d.text.is_empty() && !self.ask.pretty && d.plain.as_ref().is_some_and(|p| p.facts.cut.is_none() || p.tail())) else { return false };
        let id = d.id;
        let work = cx.background_spawn(async move { sheet::ask("/api/more", serde_json::json!({ "id": id })).ok().and_then(|b| serde_json::from_slice::<Option<String>>(&b).ok()?) });
        self.job = cx.spawn_in(window, async move |me, cx| {
            let more = work.await;
            let _ = me.update_in(cx, |s, window, cx| {
                let end = s.ended();
                let done = more.is_some_and(|more| s.pages.as_mut().filter(|d| d.id == id).and_then(Arc::get_mut).is_some_and(|d| {
                    // 못 읽는 글자가 처음 나왔으면 인코딩을 다시 알아낸다.
                    if d.text.len() + more.len() > u32::MAX as usize || more.contains('\u{fffd}') && !d.text.contains('\u{fffd}') { return false }
                    let was = d.text.len();
                    d.text += &more;
                    if let Some(p) = &d.plain { p.grown(&d.text, was) }
                    true
                }));
                if !done { return s.open(window, cx) }
                if end { s.scroll_to([s.goal[0], f64::MAX]) }
                if !s.hunt.asked.q.is_empty() { s.hunt.asked = Default::default(); s.still = true; s.look_up(cx) }
                cx.notify();
            });
        });
        true
    }

    // ── 그림 ──

    /// 그림이 창에 다 들어오는 배율. 작은 그림은 부풀리지 않는다.
    fn whole(&self) -> Option<f64> {
        let (n, r) = (self.photo()?.size(), self.room());
        (r[0] > 0.0 && r[1] > 0.0).then(|| (r[0] / n[0] as f64).min(r[1] / n[1] as f64).min(1.0).max(0.02))
    }
    fn middle(&self) -> [f64; 2] { self.room().map(|n| n / 2.0) }
    /// 창에 맞춘 모습과 실제 크기를 오간다. 작은 그림은 창에 채운다.
    fn swap(&mut self, about: [f64; 2], cx: &mut Context<Self>) {
        let Some(n) = self.photo().map(|p| p.size()) else { return };
        if self.fit && self.zoom < 1.0 { return self.set_zoom(1.0, about, cx) }
        let r = self.room();
        let full = (r[0] / n[0] as f64).min(r[1] / n[1] as f64);
        if self.fit { self.set_zoom(full, about, cx) } else { self.fit = true; self.zoom = self.whole().unwrap_or(1.0); self.scroll_to([0.0; 2]); self.scroll = self.goal; cx.notify() }
    }
    fn rotate(&mut self, by: u8, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut p) = self.photo().cloned() else { return };
        p.turn = (p.turn + by) % 4;
        p.forget();
        let Ok(d) = p.doc() else { return };
        self.rest(window);
        self.pages = Some(Arc::new(d));
        if self.fit { self.zoom = self.whole().unwrap_or(self.zoom) }
        self.scroll_to(self.goal);
        self.scroll = self.goal;
        cx.notify();
    }
    fn copy_photo(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.photo().cloned() else { return };
        let work = cx.background_spawn(async move { p.png() });
        cx.spawn(async move |me, cx| {
            let b = work.await;
            let _ = me.update(cx, |_, cx| {
                let said = if let Some(b) = b { cx.write_to_clipboard(ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png, b))); "그림을 복사했습니다" } else { "그림을 클립보드에 복사하지 못했습니다" };
                cx.emit(Say::Note(Note::new("copy", said)));
            });
        }).detach();
    }

    /// 문서 위에 알려 줄 것: (할 말, 단추)
    fn tells(&self, cx: &mut Context<Self>) -> Vec<(String, Option<(&'static str, crate::cmd::Act)>)> {
        let me = cx.entity();
        if self.photo().is_some_and(|p| p.torn) { return vec![("파일이 잘려 있어 일부만 보입니다. 원본을 다시 받아 보세요.".into(), None)] }
        if let Some(l) = self.reviewed(cx) { return vec![l] }
        let (Some(d), Some(p)) = (&self.pages, self.plain()) else { return vec![] };
        let mut l = vec![];
        if self.ask.pretty { l.push(("읽기 좋게 줄을 나눈 모습입니다. 고치려면 원래 모양으로 돌아가세요.".into(), Some(("원래 모양으로", act(&me, Self::tidy))))) }
        else if p.json && p.rows().lines < 4 && d.text.len() > 400 { l.push(("한 줄로 이어 쓴 JSON입니다.".into(), Some(("정리해서 보기", act(&me, Self::tidy))))) }
        if p.facts.bad { l.push(("읽을 수 없는 글자가 있습니다. 글자가 깨져 보이면 인코딩을 바꿔 보세요.".into(), Some(("인코딩 바꾸기", act(&me, Self::encodings))))) }
        if let Some(c) = p.facts.cut {
            let (tail, size) = (p.tail(), crate::desk::size);
            let side = if tail { "끝" } else { "앞" };
            let part = if tail { None } else { Some("tail") };
            l.push((if self.ask.pretty { format!("정리한 글이 길어 {side}부분만 보입니다.") } else { format!("파일이 커서 {side}부분만 보입니다 (전체 {} 가운데 {}). 고칠 수 없습니다.", size(p.facts.size), size(c[1] - c[0])) },
                Some((if tail { "앞부분 보기" } else { "끝부분 보기" }, act(&me, move |s, w, cx| { let a = Ask { part, ..s.ask.clone() }; s.reask(a, w, cx) })))));
        }
        if d.text.is_empty() && !self.is_pad() { l.push(("빈 파일입니다.".into(), None)) }
        l
    }

    /// 처음 열거나, 보던 것을 둔 채 새로 읽어 바꾼다.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let again = self.ready();
        self.edit.moving = true;
        if again { self.back = self.here(); self.leave() } else { (self.wait, self.fail) = (true, None) }
        let end = again && self.plain().is_some() && self.ended();
        let from = self.from.as_ref().map(|d| d.file.clone());
        let (path, pass, ask, tab) = (self.path.clone(), self.pass.clone(), self.ask.clone(), self.back.as_ref().map(|b| b.tab.clone()).unwrap_or_default());
        let (ts, csv, way) = (cx.text_system().clone(), self.book.read.clone(), self.read.way);
        // 줄도 뒤에서 미리 나눠 온다. 폭이 짐작과 다르면 다시 나눈다.
        let wide = if self.area.size.width > px(0.0) { self.area.size.width } else { window.viewport_size().width };
        let zoom = self.back.as_ref().map_or(1.0, |b| b.zoom).clamp(0.5, 4.0);
        let looks = [[true, false], [true, true], [false, false], [false, true]].map(|[code, tail]| form(code, tail, f32::from(wide) as f64 / zoom, cx));
        let work = cx.background_spawn(async move {
            let mut maker = Maker::new(ts);
            maker.way = way;
            let mut r = read(&path, from.as_deref(), pass, &tab, &ask, &csv, maker)?;
            if let Opened::Pages(d) = &mut r.0 { if way.two && d.pdf.is_some() { d.stack(true) } if let Some(p) = &d.plain { p.set(Rows::new(&d.text, looks[!p.code as usize * 2 + p.tail() as usize], p.ts())) } }
            Ok::<_, String>(r)
        });
        cx.notify();
        self.job = cx.spawn_in(window, async move |me, cx| {
            let done = work.await;
            let _ = me.update_in(cx, |s, window, cx| {
                match done {
                    Ok((doc, about)) => {
                        let on = s.writing() && s.plain().is_some();
                        if s.from.is_none() { s.forsake(cx) }
                        (s.wait, s.fail, s.about, s.still) = (false, None, about, again);
                        // 되살린 것은 아직 저장하지 않은 것이다. 그사이에 바뀐 파일을 덮어쓰지 않게 그때의 도장을 쓴다.
                        if let Some(d) = &s.from { (s.about.stamp, s.edit.real, s.edit.moving) = (d.stamp, true, false) }
                        s.rest(window);
                        let mut back = s.back.take();
                        match doc {
                            Opened::Book(meta, first) => {
                                s.hunt.others.clear();
                                (s.tab, s.meta, s.pages) = (meta.active, Some(Arc::new(meta)), None);
                                s.show(first, cx);
                            }
                            Opened::Pages(d) => {
                                // 창에 맞추되 너무 키우지 않는다. 슬라이드는 한 장이 다 보이게 한다. 지금 앱과 같다.
                                let [w, h] = [window.viewport_size().width, window.viewport_size().height].map(|n| f32::from(n) as f64);
                                let w = w * s.share;
                                let open = *s.read.open.get_or_insert(d.deck && w > 900.0);
                                let w = if open && d.deck { w - cx.global::<Prefs>().side as f64 } else { w };
                                // 84는 제목 줄과 아래 줄의 높이
                                s.zoom = if d.deck { (w / d.size()[0]).min((h - 84.0) / (d.pages[0].h + paper::TOP * 2.0) as f64).clamp(0.1, 4.0) } else { (w / d.size()[0]).clamp(0.25, if d.html.is_some() || d.plain.is_some() { 1.0 } else { 1.15 }) };
                                let kept = again && s.photo().is_some() && !s.fit;
                                (s.fit, s.laying.0) = (d.photo.is_some() && !kept, Look::default());
                                if d.photo.is_some() && !kept { back = None }
                                (s.meta, s.sheet, s.pages, s.text, s.player) = (None, None, Some(Arc::new(d)), [0; 2], None);
                                if s.fit { s.zoom = s.whole().unwrap_or(s.zoom.min(1.0)) }
                                (s.scroll, s.goal) = ([0.0; 2], [0.0; 2]);
                                if !again { s.slide = 0.3 }
                                s.forget_hits();
                                s.look_up(cx);
                                cx.notify();
                            }
                        }
                        let fit = s.snug().filter(|_| again).unwrap_or(s.zoom);
                        if let Some(b) = back {
                            s.restore(&b, cx);
                            if !again && s.goal.iter().any(|g| *g > 40.0) { cx.emit(Say::Note(Note::new("place", "지난번에 보던 곳입니다").act("처음으로", act(&cx.entity(), |s, _, cx| s.top(cx))))) }
                        }
                        if on { s.aimed(false, cx) }
                        s.read.auto = (s.zoom - fit).abs() < 0.01;
                        s.landed_again(fit, cx);
                        if std::mem::take(&mut s.leap) || end { s.scroll_to([0.0, f64::MAX]); s.scroll = s.goal }
                        if std::mem::take(&mut s.told) { cx.emit(Say::Note(Note::new("reload", format!("{}: 바뀐 내용을 불러왔습니다", s.name)))) }
                        // 새 문서는 바로 쓸 수 있게 한다.
                        if s.fresh() && !again && s.pages.as_ref().is_some_and(|d| !d.deck) { s.set_caret([[0, 0]; 2], false, cx) }
                        cx.emit(Say::Ready);
                    }
                    Err(e) if again => { s.edit.moving = false; cx.emit(Say::Note(Note::new("reload", format!("{}: {}", s.name, if e.starts_with("암호") { "암호가 걸린 문서입니다. 탭을 닫고 다시 열어 주세요." } else { &e })))) }
                    Err(e) => {
                        // 엔진이 암호를 물을 때 하는 두 가지 말
                        let lock = ["암호가 걸린 문서입니다.", "암호가 맞지 않습니다."].contains(&e.as_str()).then(|| cx.new(|cx| { let mut f = Field::new(cx); f.secret = true; f }));
                        if let Some(f) = lock.as_ref().filter(|_| s.focus.contains_focused(window, cx)) { f.read(cx).focus.clone().focus(window, cx) }
                        (s.wait, s.fail) = (false, Some(Fail { text: e, lock }));
                        cx.notify();
                    }
                }
            });
            // PDF는 쪽부터 보여 주고 글은 뒤에서 읽는다. 다른 문서를 열면 쪽 사이에서 멈춘다.
            let Ok(Some((d, pdf))) = me.update(cx, |s, _| s.pages.clone().and_then(|d| { let p = d.pdf.clone()?; Some((d, p)) })) else { return };
            let mut words = pdf::Words::default();
            for (i, p) in d.pages.iter().enumerate() {
                let (pdf, size) = (pdf.clone(), [p.w, p.h]);
                words = cx.background_spawn(async move { words.read(&pdf, i, size); words }).await;
            }
            let _ = me.update(cx, |s, cx| {
                // 그사이에 메모를 넣었을 수 있다.
                s.pages = s.pages.as_ref().map(|d| Arc::new(words.onto(d)));
                // 글을 읽기 전에 찾던 말이 있으면 다시 찾는다.
                s.hunt.asked = Default::default();
                s.look_up(cx);
                cx.notify();
            });
        });
    }

    fn top(&mut self, cx: &mut Context<Self>) {
        self.scroll_to([0.0; 2]);
        if self.sheet.is_some() { self.select(0, 0, false, cx) }
        cx.notify();
    }

    fn show(&mut self, mut sheet: Sheet, cx: &mut Context<Self>) {
        let (at, sel) = self.dress(&mut sheet).unwrap_or_default();
        self.sheet = Some(Arc::new(sheet));
        self.fail = None;
        self.scroll_to(at);
        self.scroll = self.goal;
        // 목록에 보이던 결과는 새로 셀 때까지 그대로 둔다. 사용자가 고른 시트에 머물도록 옮겨 가지 않는다.
        self.hits = Default::default();
        self.hunt.asked = Default::default();
        self.still = true;
        self.sel = sel;
        self.ring = self.target();
        self.picked(false, cx);
        self.look_up(cx);
        self.landed(cx);
    }

    fn go_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(meta) = self.meta.clone().filter(|m| i < m.names.len() && i != self.tab) else { return };
        let from = if i > self.tab { 1.0 } else { -1.0 };
        // 수식을 적는 동안에는 다른 시트의 칸을 누르러 갈 수 있다.
        if !self.edit.pen.read(cx).text.starts_with('=') { self.commit(window, cx) }
        self.leave();
        self.tab = i;
        self.edit.moving = true;
        let turn = self.edit.turn;
        let (csv, maker) = (self.book.read.clone(), Maker::new(cx.text_system().clone()));
        let work = cx.background_spawn(async move { let mut s = Sheet::load(&meta, i, &csv)?; s.draw(maker); Ok::<_, String>(s) });
        self.job = cx.spawn_in(window, async move |me, cx| {
            let done = work.await;
            let _ = me.update_in(cx, |s, window, cx| { s.edit.moving = false; s.edit.early.retain(|e| !e.1); match done {
                Ok(sheet) => { s.clear_shots(|_| false, window); s.slide = from; s.show(sheet, cx); s.edit.stale = turn != s.edit.turn; if s.edit.stale { s.work(window, cx) } }
                Err(e) => { s.sheet = None; s.fail = Some(Fail { text: e, lock: None }); cx.notify() }
            } });
        });
        cx.notify();
    }

    fn next_tab(&mut self, d: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = &self.meta else { return };
        let mut i = self.tab as i64 + d;
        while m.hide.get(i as usize) == Some(&true) { i += d }
        if i >= 0 { self.go_tab(i as usize, window, cx) }
    }

    // ── 고르기와 밀기 ──

    fn norm(&self) -> [u32; 4] {
        let [a, b, c, d] = self.sel;
        let mut n = [a.min(c), b.min(d), a.max(c), b.max(d)];
        // 머리글로 고른 열과 행은 합친 제목 때문에 옆으로 번지지 않는다.
        if self.sheet.as_ref().is_some_and(|s| [0, 1].iter().any(|i| n[*i] == 0 && n[i + 2] + 1 == s.count[*i])) { return n }
        // 합친 칸은 통째로 고른다. 넓힌 범위가 다른 합친 칸에 닿으면 다시 넓힌다.
        while let Some(m) = self.sheet.iter().flat_map(|s| &s.merges).find(|m| m[0] <= n[2] && m[2] >= n[0] && m[1] <= n[3] && m[3] >= n[1] && (m[0] < n[0] || m[1] < n[1] || m[2] > n[2] || m[3] > n[3])) {
            n = [n[0].min(m[0]), n[1].min(m[1]), n[2].max(m[2]), n[3].max(m[3])];
        }
        n
    }

    fn target(&self) -> [f64; 4] {
        let (Some(s), [r0, c0, r1, c1]) = (&self.sheet, self.norm()) else { return [0.0; 4] };
        [s.cols.pos(c0), s.lines.pos(r0), s.cols.pos(c1 + 1), s.lines.pos(r1 + 1)]
    }

    /// 격자가 놓인 크기에서 머리글을 뺀 것
    fn room(&self) -> [f64; 2] {
        let h = self.head();
        [f32::from(self.area.size.width) as f64 - h[0], f32::from(self.area.size.height) as f64 - h[1]]
    }

    fn limit(&self) -> [f64; 2] {
        if let Some(d) = &self.pages { let (n, room) = (d.size(), self.room()); return [0, 1].map(|i| n[i] * self.zoom - room[i]).map(|n| if n < 0.5 { 0.0 } else { n }) }
        let (Some(s), room) = (&self.sheet, self.room()) else { return [0.0; 2] };
        [(s.cols.pos(s.count[1]) * self.zoom - room[0]).max(0.0), (s.lines.pos(s.count[0]) * self.zoom - room[1]).max(0.0)]
    }

    fn scroll_to(&mut self, goal: [f64; 2]) {
        let m = self.limit();
        self.goal = [goal[0].clamp(0.0, m[0]), goal[1].clamp(0.0, m[1])];
    }

    /// 고른 칸이 바뀐 뒤: 합계를 내고, `reveal`이면 보이는 곳으로 민다.
    fn picked(&mut self, reveal: bool, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone() else { return };
        self.tally = self.count_up();
        self.list_row();
        self.pivot_near(false, cx);
        if reveal {
            let (z, room, mut goal) = (self.zoom, self.room(), self.goal);
            for (axis, a, i) in [(0, &s.cols, self.sel[3]), (1, &s.lines, self.sel[2])] {
                if i < s.freeze[1 - axis] { continue }
                let (from, to) = (a.pos(i) * z, a.pos(i + 1) * z);
                goal[axis] = goal[axis].max(to - room[axis] + 14.0).min(from - s.edge(axis) * z);
            }
            self.scroll_to(goal);
        }
        cx.notify();
    }

    fn select(&mut self, r: u32, c: u32, extend: bool, cx: &mut Context<Self>) {
        self.sel = if extend { [self.sel[0], self.sel[1], r, c] } else { [r, c, r, c] };
        self.picked(true, cx);
    }

    fn set_zoom(&mut self, z: f64, about: [f64; 2], cx: &mut Context<Self>) {
        let z = z.clamp(self.range()[0], self.range()[1]);
        (self.fit, self.read.auto) = (false, false);
        let k = z / self.zoom;
        let g = [0, 1].map(|i| (self.scroll[i] + about[i]) * k - about[i]);
        self.zoom = z;
        self.pin();
        self.scroll_to(g);
        self.scroll = self.goal;
        cx.notify();
    }

    /// 단추와 키로 한 단계씩. 0이면 원래 크기로 간다.
    fn step_zoom(&mut self, k: f64, cx: &mut Context<Self>) { let about = if self.photo().is_some() { self.middle() } else { [0.0; 2] }; self.set_zoom(if k == 0.0 { 1.0 } else { self.zoom * k }, about, cx) }

    fn frame(&self) -> Frame { Frame { zoom: self.zoom, scroll: self.scroll, sel: self.norm(), ring: self.ring, cross: self.book.cross.then_some([self.sel[2], self.sel[3]]), theme: self.theme() } }

    fn local(&self, p: Point<Pixels>) -> [f64; 2] {
        let h = self.head();
        [f32::from(p.x - self.area.origin.x) as f64 - h[0], f32::from(p.y - self.area.origin.y) as f64 - h[1]]
    }

    /// 스크롤 막대의 (시작, 길이). 넘치지 않으면 없다.
    fn thumb(&self, axis: usize) -> Option<(f64, f64)> {
        let (room, max) = (self.room()[axis], self.limit()[axis]);
        let len = (room * room / (room + max)).max(36.0);
        (max > 0.0 && room > 60.0).then(|| (self.scroll[axis] / max * (room - len), len))
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        // 여기서 연 상자로 옮긴 입력을 GPUI가 다시 시트로 되돌리지 않게 한다.
        window.prevent_default();
        let (p, room) = (self.local(e.position), self.room());
        for axis in [0, 1] {
            if let Some((at, len)) = self.thumb(axis).filter(|_| p[1 - axis] > room[1 - axis] - 14.0 && p[axis] > 0.0) {
                let grab = if (at..at + len).contains(&p[axis]) { p[axis] - at } else { len / 2.0 };
                self.drag = Drag::Bar(axis, grab);
                return self.moved(p, cx);
            }
        }
        if self.photo().is_some() {
            if e.click_count == 2 { self.drag = Drag::None; return self.swap(p, cx) }
            self.drag = Drag::Pan(p, self.goal);
            return;
        }
        if let Some(d) = self.pages.clone() {
            // 쪽을 다시 놓는 중이면 누른 자리를 알 수 없다.
            if (self.writing() || self.is_deck()) && self.edit.stale { return self.edit.held.push_back(word::Held::Down(e.clone())) }
            if self.is_deck() { self.deck_down(&d, e, p, cx); return cx.notify() }
            // 글을 고치는 동안에는 링크도 글이다.
            self.book.press = (e.click_count == 1 && !e.modifiers.shift && (!self.writing() || ctrl(e.modifiers))).then_some(p);
            if !e.modifiers.shift && !ctrl(e.modifiers) && self.still_down(&d, p, cx) { return cx.notify() }
            if self.is_word() && self.band_down(&d, e, p, cx) { return cx.notify() }
            let Some((at, tail)) = d.aim_in(self.sight(), p, &self.home_text()) else { return };
            self.text = match e.click_count { 2 => d.word(at), 3 => d.para(at), _ if e.modifiers.shift => [self.text[0], at], _ => [at, at] };
            self.drag = if e.click_count > 1 { Drag::None } else { Drag::Text };
            self.aimed(tail, cx);
            return cx.notify();
        }
        let (Some(s), f) = (self.sheet.clone(), self.frame()) else { return };
        let on = p[0] >= 0.0 && p[1] >= 0.0;
        if self.editing() {
            let (r, c) = s.base(f.hit(&s, 1, p[1]), f.hit(&s, 0, p[0]));
            if on && self.aim(r, c, e.modifiers.shift, cx) { self.drag = Drag::Aim; return }
            self.commit(window, cx);
        }
        if on && self.fig_down(&s, p, cx) { return }
        if let Some((axis, i)) = self.border(p) {
            if e.click_count == 2 { self.drag = Drag::None; return self.fit_edge(axis, i, window, cx) }
            self.drag = Drag::Size(axis, i, p[axis]);
            return cx.notify();
        }
        if let Some((t, c)) = f.button(&s, p).filter(|_| on) { self.drag = Drag::None; return self.open_filter(t, c, window, cx) }
        self.book.press = (on && !e.modifiers.shift && e.click_count == 1).then_some(p);
        let (c, r) = (f.hit(&s, 0, p[0]), f.hit(&s, 1, p[1]));
        let end = [s.count[0] - 1, s.count[1] - 1];
        let old = if e.modifiers.shift { [self.sel[0], self.sel[1]] } else { [r, c] };
        (self.sel, self.drag) = match (p[0] < 0.0, p[1] < 0.0) {
            (true, true) => ([0, 0, end[0], end[1]], Drag::None),
            (_, true) => ([0, old[1], end[0], c], Drag::Cols),
            (true, _) => ([old[0], 0, r, end[1]], Drag::Rows),
            _ => ([old[0], old[1], r, c], Drag::Cells),
        };
        self.picked(false, cx);
        if on && e.click_count == 2 { self.drag = Drag::None; self.cell_click(cx) }
    }

    fn moved(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        let room = self.room();
        if let Drag::Bar(axis, grab) = self.drag {
            let Some((_, len)) = self.thumb(axis) else { return };
            let mut g = self.goal;
            g[axis] = (p[axis] - grab) / (room[axis] - len) * self.limit()[axis];
            self.scroll_to(g);
            self.scroll = self.goal;
            return cx.notify();
        }
        if let Drag::Size(axis, i, _) = self.drag { self.drag = Drag::Size(axis, i, p[axis]); return cx.notify() }
        if let Drag::Side(left) = self.drag { self.drag_side(left, p[0]); return cx.notify() }
        if let Drag::Notes(bottom) = self.drag { self.drag_notes(bottom, p[1]); return cx.notify() }
        if self.drag == Drag::Shape { return if self.sheet.is_some() { self.pull_fig(p, cx) } else if self.is_deck() { self.pull_shapes(p, cx) } else { self.pull_still(p, cx) } }
        if let Drag::Pan(from, at) = self.drag {
            self.scroll_to([0, 1].map(|i| at[i] - p[i] + from[i]));
            self.scroll = self.goal;
            return cx.notify();
        }
        let q = [p[0].clamp(0.0, room[0]), p[1].clamp(0.0, room[1])];
        if let Some(d) = self.pages.clone() {
            if self.writing() && self.edit.stale { return }
            if let Some((at, tail)) = d.aim_in(self.sight(), q, &self.home_text()) { self.text[1] = at; self.aimed(tail, cx) }
            self.scroll_to([self.goal[0], self.goal[1] + p[1] - q[1]]);
            return cx.notify();
        }
        let (Some(s), f) = (self.sheet.clone(), self.frame()) else { return };
        let (c, r) = (f.hit(&s, 0, q[0]), f.hit(&s, 1, q[1]));
        let to = match self.drag { Drag::Cols => [self.sel[2], c], Drag::Rows => [r, self.sel[3]], _ => [r, c] };
        // 끝까지 끌면 따라 민다.
        let push = [0, 1].map(|i| self.goal[i] + if self.drag == Drag::Cols && i == 1 || self.drag == Drag::Rows && i == 0 { 0.0 } else { p[i] - q[i] });
        self.scroll_to(push);
        if self.drag == Drag::Aim { let r = s.file(r); if self.edit_aimed() != Some([r, c]) { self.aim(r, c, true, cx); } return cx.notify() }
        if to != [self.sel[2], self.sel[3]] {
            (self.sel[2], self.sel[3]) = (to[0], to[1]);
            self.picked(false, cx);
        } else {
            cx.notify();
        }
    }

    fn wheel(&mut self, e: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let d = match e.delta {
            ScrollDelta::Pixels(p) => [f32::from(p.x) as f64, f32::from(p.y) as f64],
            ScrollDelta::Lines(p) => [p.x as f64 * 36.0, p.y as f64 * 36.0],
        };
        if ctrl(e.modifiers) { return self.set_zoom(self.zoom * (d[1] / 360.0).exp(), self.local(e.position), cx) }
        // 그림에서는 휠이 확대이고, 터치패드의 잘게 들어오는 움직임은 이동이다.
        if self.photo().is_some() && matches!(e.delta, ScrollDelta::Lines(_)) && !e.modifiers.shift && d[0] == 0.0 { return self.set_zoom(self.zoom * (d[1] / 600.0).exp(), self.local(e.position), cx) }
        let d = if e.modifiers.shift && d[0] == 0.0 { [d[1], 0.0] } else { d };
        self.scroll_to([self.goal[0] - d[0], self.goal[1] - d[1]]);
        // 터치패드는 스스로 부드럽게 보내므로 바로 따라간다.
        if matches!(e.delta, ScrollDelta::Pixels(_)) { self.scroll = self.goal }
        cx.notify();
    }

    /// 터치패드에서 두 손가락을 벌리거나 오므린다.
    fn pinch(&mut self, e: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) { self.set_zoom(self.zoom * (e.delta as f64).exp(), self.local(e.position), cx) }

    /// 격자에 있을 때의 키
    fn grid_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.word_key(e, window, cx) { return }
        if self.ink_key(e, window, cx) { return }
        if let Some(d) = self.pages.clone() { return self.page_key(&d, e, cx) }
        if self.fig_key(e, window, cx) || self.pen_key(e, window, cx) || self.edit_key(e, window, cx) || e.keystroke.modifiers.alt { return }
        if self.book_key(e, cx) { return cx.stop_propagation() }
        let (Some(s), k) = (self.sheet.clone(), &e.keystroke) else { return };
        let (m, [_, _, r, c]) = (k.modifiers, self.sel);
        let [rows, cols] = s.count;
        let last = s.used;
        let page = (self.room()[1] / self.zoom - s.edge(1)).max(40.0);
        // Ctrl+화살표: 글이 있는 덩어리의 끝이나 다음 덩어리의 처음으로 간다.
        let jump = |dr: i64, dc: i64| {
            let full = |r: u32, c: u32| s.cell(r, c).is_some_and(|v| !v.text.is_empty());
            let next = |r: u32, c: u32| (s.lines.step(r, dr, if dr != 0 { rows } else { 0 }), s.cols.step(c, dc, if dc != 0 { cols } else { 0 }));
            let (mut at, first) = ((r, c), next(r, c));
            let inside = full(r, c) && full(first.0, first.1);
            loop {
                let n = next(at.0, at.1);
                if n == at { break at }
                if inside && !full(n.0, n.1) { break at }
                at = n;
                if !inside && full(at.0, at.1) { break at }
            }
        };
        let (r, c) = match k.key.as_str() {
            "up" if ctrl(m) => jump(-1, 0),
            "down" if ctrl(m) => jump(1, 0),
            "left" if ctrl(m) => jump(0, -1),
            "right" if ctrl(m) => jump(0, 1),
            "up" => (s.lines.step(r, -1, rows), c),
            "enter" if m.shift => (s.lines.step(r, -1, rows), c),
            "tab" if m.shift => (r, s.cols.step(c, -1, cols)),
            "down" | "enter" => (s.lines.step(r, 1, rows), c),
            "left" => (r, s.cols.step(c, -1, cols)),
            "right" | "tab" => (r, s.cols.step(c, 1, cols)),
            "pageup" if !ctrl(m) => (s.lines.at(s.lines.pos(r) - page, rows), c),
            "pagedown" if !ctrl(m) => (s.lines.at(s.lines.pos(r) + page, rows), c),
            "home" => (if ctrl(m) { 0 } else { r }, 0),
            "end" => (if ctrl(m) { last[0] } else { r }, last[1]),
            "a" if ctrl(m) => { self.sel = [0, 0, last[0], last[1]]; self.picked(false, cx); return cx.stop_propagation() }
            "c" if ctrl(m) && !m.shift => { self.copy_cells(false, cx); return cx.stop_propagation() }
            _ => return,
        };
        self.select(r, c, m.shift && k.key != "tab" && k.key != "enter", cx);
        cx.stop_propagation();
    }

    fn page_key(&mut self, d: &Doc, e: &KeyDownEvent, cx: &mut Context<Self>) {
        if e.keystroke.modifiers.alt { return }
        let (k, m, [x, y], page) = (e.keystroke.key.as_str(), e.keystroke.modifiers, self.goal, self.room()[1] - 60.0);
        if d.deck && !ctrl(m) {
            // 슬라이드가 통째로 보이는 크기에서는 화살표와 스페이스도 한 장씩 넘긴다. 지금 앱과 같다.
            let (at, whole) = (d.at(Sight { scroll: self.goal, ..self.sight() }), d.pages[0].h as f64 * self.zoom <= self.room()[1]);
            let to = match k {
                "pagedown" | "right" => Some(at + 1),
                "pageup" | "left" => Some(at.saturating_sub(1)),
                "down" if whole => Some(at + 1),
                "up" if whole => Some(at.saturating_sub(1)),
                "space" if whole => Some(if m.shift { at.saturating_sub(1) } else { at + 1 }),
                _ => None,
            };
            if let Some(i) = to { self.jump(i, cx); return cx.stop_propagation() }
        }
        if d.photo.is_some() && !m.alt {
            match k {
                "left" | "right" if !ctrl(m) && !m.shift && self.limit()[0] == 0.0 => { cx.emit(Say::Near(if k == "right" { 1 } else { -1 })); return cx.stop_propagation() }
                "c" if ctrl(m) => { self.copy_photo(cx); return cx.stop_propagation() }
                _ => {}
            }
        }
        match k {
            "c" if ctrl(m) => { let [a, b] = self.picked_text(); if a < b { cx.write_to_clipboard(ClipboardItem::new_string(d.copy(a, b))) } }
            "a" if ctrl(m) => self.text = [0, d.text.len() as u32],
            "up" => self.scroll_to([x, y - 60.0]),
            "down" => self.scroll_to([x, y + 60.0]),
            "left" => self.scroll_to([x - 60.0, y]),
            "right" => self.scroll_to([x + 60.0, y]),
            "pageup" if !ctrl(m) => self.scroll_to([x, y - page]),
            "pagedown" if !ctrl(m) => self.scroll_to([x, y + page]),
            "space" => self.scroll_to([x, y + if m.shift { -page } else { page }]),
            "home" => self.scroll_to([x, 0.0]),
            "end" => self.scroll_to([x, f64::MAX]),
            _ => return,
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn picked_text(&self) -> [u32; 2] { let [a, b] = self.text; [a.min(b), a.max(b)] }

    /// 찾기 칸에서 올라오는 키. 나머지는 명령 목록이 받는다.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "enter" if self.edit.tag.is_some() => self.name_tab(true, window, cx),
            "escape" if self.edit.tag.is_some() => self.untag(window, cx),
            "enter" if self.enter(window, cx) => {}
            "enter" if self.swap_field(window, cx) => self.exchange(false, window, cx),
            "tab" if self.other_field(window, cx) => {}
            "enter" if self.find.is_some() => self.go_hit(if e.keystroke.modifiers.shift { -1 } else { 1 }, cx),
            "enter" => match self.fail.as_ref().map(|f| f.lock.is_some()) { Some(true) => self.unlock(window, cx), Some(false) => self.open(window, cx), None => return },
            k @ ("up" | "down") if self.recall(k == "up", window, cx) => {}
            "escape" if self.popped_up() && self.escape(window, cx) => {}
            "escape" if self.find.is_some() => self.close_find(window, cx),
            "escape" if self.escape(window, cx) => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.fail.as_ref().and_then(|f| f.lock.as_ref()).map(|f| f.read(cx).text.clone()).filter(|p| !p.is_empty()) else { return };
        self.pass = Some(p);
        self.open(window, cx);
        self.focus.focus(window, cx);
    }

    /// 이 문서에서 지금 쓸 수 있는 기능
    /// `me`는 자기 자신이다. 고치는 도중에도 부르므로 여기서 읽지 않는다.
    pub fn commands(&self, me: &Entity<View>, cx: &gpui::App) -> Vec<Cmd> {
        let (s, on) = (self, self.ready());
        let zoom = |k: f64| act(me, move |s, _, cx| s.step_zoom(k, cx));
        let mut l = vec![
            Cmd::new("인쇄 또는 PDF로 저장", "Ctrl+P", act(me, |s, _, cx| s.print(false, 0, cx))).of("파일").off(!on),
            Cmd::new("찾기", "Ctrl+F", act(me, |s, w, cx| s.open_find(w, cx))).of("이동").off(!on || s.photo().is_some()),
            // 맥에서 ⌘H는 앱을 숨기는 키다.
            Cmd::new("찾아 바꾸기", if MAC { "Ctrl+Shift+H" } else { "Ctrl+H" }, act(me, |s, w, cx| s.open_swap(w, cx))).of("고치기").off(!s.can_swap()),
            Cmd::new("다음 결과", "F3", act(me, |s, w, cx| if s.find.is_some() { s.go_hit(1, cx) } else { s.open_find(w, cx) })).of("이동").off(!on),
            Cmd::new("이전 결과", "Shift+F3", act(me, |s, w, cx| if s.find.is_some() { s.go_hit(-1, cx) } else { s.open_find(w, cx) })).of("이동").off(!on),
            Cmd::new("확대", "Ctrl+= Ctrl++ Ctrl+Shift+= Ctrl+Shift++", zoom(1.1)).of("보기").off(!on),
            Cmd::new("축소", "Ctrl+-", zoom(1.0 / 1.1)).of("보기").off(!on),
            Cmd::new("원래 크기", "Ctrl+0", zoom(0.0)).of("보기").off(!on),
        ];
        if s.meta.as_ref().is_some_and(|m| m.names.len() > 1) {
            l.push(Cmd::new("다음 시트", "Ctrl+PageDown", act(me, |s, w, cx| s.next_tab(1, w, cx))).of("이 문서"));
            l.push(Cmd::new("이전 시트", "Ctrl+PageUp", act(me, |s, w, cx| s.next_tab(-1, w, cx))).of("이 문서"));
        }
        l.extend(s.book_commands(me));
        l.extend(s.word_commands(me));
        l.extend(s.pad_commands(me));
        l.extend(s.read_commands(me));
        l.extend(s.ink_commands(me));
        l.extend(s.deck_commands(me));
        if let Some(p) = s.plain() {
            let now = if p.code { cx.global::<Prefs>().code } else { cx.global::<Prefs>().prose };
            let code = p.code;
            for (i, name, key) in [(0, "줄 바꿈", "Alt+Z"), (1, "줄 번호", ""), (2, "고정폭 글꼴", "")] {
                l.push(Cmd::new(name, key, act(me, move |_, _, cx| crate::prefs::change(cx, |p| { let l = if code { &mut p.code } else { &mut p.prose }; l[i] = !l[i] }))).of("이 문서").on(now[i] && !(i == 1 && p.tail())).off(i == 1 && p.tail()));
            }
            if p.json { l.push(Cmd::new(if s.ask.pretty { "JSON 원래 모양으로 보기" } else { "JSON 정리해서 보기" }, "Ctrl+U", act(me, Self::tidy)).of("이 문서")) }
            if p.md { l.push(Cmd::new("읽기 모양으로 보기", "Ctrl+U", act(me, |s, w, cx| s.set_raw(false, w, cx))).of("이 문서")) }
            l.push(Cmd::new(format!("인코딩 바꾸기 (지금 {})", p.facts.encoding), "", act(me, Self::encodings)).of("이 문서"));
        }
        if s.pages.as_ref().is_some_and(|d| d.html.is_some()) { l.push(Cmd::new("원문 고치기", "Ctrl+U", act(me, |s, w, cx| s.set_raw(true, w, cx))).of("이 문서")) }
        if s.photo().is_some() {
            l.push(Cmd::new("창에 맞춤 / 실제 크기", "", act(me, |s, _, cx| s.swap(s.middle(), cx))).of("이 문서"));
            l.push(Cmd::new("왼쪽으로 돌리기", "Ctrl+[", act(me, |s, w, cx| s.rotate(3, w, cx))).of("이 문서"));
            l.push(Cmd::new("오른쪽으로 돌리기", "Ctrl+]", act(me, |s, w, cx| s.rotate(1, w, cx))).of("이 문서"));
            l.push(Cmd::new("그림 복사", "", act(me, |s, _, cx| s.copy_photo(cx))).of("이 문서"));
            for (by, name) in [(1, "다음 그림"), (-1, "이전 그림")] { l.push(Cmd::new(name, "", act(me, move |_, _, cx| cx.emit(Say::Near(by)))).of("이 문서")) }
        }
        l
    }

    /// 문서 정보 창에 적을 것
    pub fn facts(&self) -> Vec<(String, String)> {
        let mut l = vec![];
        if let Some(m) = &self.meta { l.push(("시트".into(), format!("{}개", m.names.len()))) }
        if let Some(s) = &self.sheet { l.push(("이 시트".into(), format!("{}행 {}열", number(s.used[0] as f64 + 1.0), number(s.used[1] as f64 + 1.0)))) }
        if let Some(p) = self.photo() { l.push(("그림 크기".into(), format!("{} × {} 픽셀", number(p.w as f64), number(p.h as f64)))); return l }
        if let Some(p) = self.plain() { l.push(("줄 수".into(), format!("{}줄", number(p.rows().lines as f64)))); l.push(("인코딩".into(), p.facts.encoding.clone())) }
        if let Some(d) = &self.pages { if d.plain.is_none() && !d.roll { l.push(if d.deck { ("슬라이드".into(), format!("{}장", d.pages.len())) } else { ("쪽수".into(), format!("{}쪽", d.pages.len())) }) } if !d.text.is_empty() { l.push(("글자 수".into(), format!("{}자 (공백 빼고 {}자)", number(d.text.chars().count() as f64), number(d.text.chars().filter(|c| !c.is_whitespace()).count() as f64)))) } }
        l
    }

    /// 갈 수 있는 쪽 수와 그 단위
    pub fn jumps(&self) -> Option<(usize, &'static str)> { 
        let d = self.pages.as_ref().filter(|d| !d.roll && d.photo.is_none())?;
        if let Some(p) = &d.plain { return (!p.tail()).then(|| (p.rows().lines as usize, "줄")) }
        Some((d.pages.len(), if d.deck { "슬라이드" } else { "쪽" }))
    }
    pub fn jump(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        if let Some(p) = &d.plain {
            // 찾아간 줄을 골라 둔다.
            let r = p.rows();
            if i >= r.lines as usize { cx.emit(Say::Note(Note::new("line", format!("마지막 줄은 {}줄입니다", number(r.lines as f64))))) }
            let at = r.start((i as u32).min(r.lines - 1));
            self.text = if self.writing() { [at, at] } else { d.para(at) };
            if self.writing() { self.aimed(false, cx) }
            self.scroll_to([0.0, r.y(r.row(at)) * self.zoom - self.room()[1] * 0.3]);
            return cx.notify();
        }
        let p = &d.pages[i.min(d.pages.len() - 1)];
        let (y, h) = (p.y as f64 * self.zoom, p.h as f64 * self.zoom);
        self.hop([self.goal[0], y - if d.deck { ((self.room()[1] - h) / 2.0).max(8.0) } else { 12.0 }], cx);
    }

    /// 문서를 오른쪽으로 누르면 뜨는 것
    fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let (me, p) = (cx.entity(), self.local(e.position));
        let mut l = vec![];
        let mut picked = String::new();
        if self.photo().is_some() {
            let all = self.commands(&me, cx);
            for n in ["그림 복사", "", "창에 맞춤 / 실제 크기", "왼쪽으로 돌리기", "오른쪽으로 돌리기", "", "다음 그림", "이전 그림"] {
                if n.is_empty() { l.push(Cmd::line()) } else { l.extend(all.iter().find(|c| *c.name == *n).cloned().map(|c| Cmd { key: match n { "그림 복사" => "Ctrl+C", "다음 그림" => "Right", "이전 그림" => "Left", _ => c.key }, ..c })) }
            }
        } else if self.is_word() {
            l = self.word_menu(p, cx);
            let [a, b] = self.picked_text();
            picked = self.pages.as_ref().map_or(String::new(), |d| d.copy(a, b));
            if a < b { l.push(Cmd::line()) }
        } else if self.is_pad() {
            l = self.pad_menu(p, cx);
            let [a, b] = self.picked_text();
            picked = self.pages.as_ref().map_or(String::new(), |d| d.copy(a, b));
        } else if let Some(d) = self.pages.clone() {
            let ink = self.ink_menu(&me, p);
            let [a, b] = self.picked_text();
            if a < b { picked = d.copy(a, b); let t = picked.clone(); l.push(Cmd::new("복사", "Ctrl+C", act(&me, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone()))))) }
            if d.deck { if a < b { l.push(Cmd::line()) } l.extend(self.deck_menu(&me, d.over(self.sight(), p).map(|o| o.0))) }
            if a < b && !ink.is_empty() { l.push(Cmd::line()) }
            l.extend(ink);
        } else if self.sheet.clone().is_some_and(|s| p[0] >= 0.0 && p[1] >= 0.0 && self.fig_pick(&s, p)) {
            l = self.fig_menu(&me);
        } else if let Some(s) = self.sheet.clone() {
            // 고르지 않은 칸을 누르면 그 칸을 고른다.
            let (c, r, n) = (self.frame().hit(&s, 0, p[0]), self.frame().hit(&s, 1, p[1]), self.norm());
            let out = [p[1] >= 0.0 && !(n[0]..=n[2]).contains(&r), p[0] >= 0.0 && !(n[1]..=n[3]).contains(&c)];
            let to = match (p[0] < 0.0, p[1] < 0.0) { (true, true) => self.sel, (_, true) => [0, c, s.count[0] - 1, c], (true, _) => [r, 0, r, s.count[1] - 1], _ => [r, c, r, c] };
            if out[0] || out[1] { self.sel = to; self.picked(false, cx) }
            if s.single(self.norm()) { picked = s.cell(r, c).map_or(String::new(), |v| v.text.into()) }
            l.extend(self.cell_menu(&me));
            if !picked.is_empty() { l.push(Cmd::line()) }
        } else { return }
        if self.plain().is_some() || self.pages.as_ref().is_some_and(|d| d.html.is_some()) {
            if !l.is_empty() { l.push(Cmd::line()) }
            l.extend(self.commands(&me, cx).into_iter().filter(|c| c.group == "이 문서" && !c.off));
        }
        let short = picked.trim().to_string();
        if !short.is_empty() && short.chars().count() < 60 && !short.contains('\n') {
            let name = if short.chars().count() > 20 { short.chars().take(20).collect::<String>() + "…" } else { short.clone() };
            l.push(Cmd::new(format!("'{name}' 찾기"), "", act(&me, move |s, w, cx| { s.open_find(w, cx); if let Some(f) = &s.find { f.update(cx, |f, cx| { f.text = short.clone(); f.select_all(); cx.notify() }) } })));
        }
        l.push(Cmd::line());
        cx.emit(Say::Menu(e.position, l));
    }

    // ── 인쇄 ──

    /// `sure`: 아주 긴 글도 묻지 않고 찍는다. `per`: 유인물의 한 쪽에 넣을 슬라이드 수. 0이면 그대로 찍는다.
    fn print(&mut self, sure: bool, per: usize, cx: &mut Context<Self>) {
        if self.print.as_ref().is_some_and(|p| !p.1) { return }
        let mut what = if let Some(d) = &self.pages { What::Pages(d.clone()) } else if let Some(s) = &self.sheet { What::Book(s.clone()) } else { return };
        if let Some(n) = self.plain().map(|p| p.rows().lines).filter(|n| *n > 30_000 && !sure) {
            let part = if self.plain().is_some_and(|p| p.facts.cut.is_some()) { "보이는 부분만 인쇄합니다. " } else { "" };
            return cx.emit(Say::Note(Note::new("print", format!("{part}{}줄이라 종이로 {}쪽이 넘습니다", number(n as f64), number((n / 45) as f64))).act("그래도 인쇄", act(&cx.entity(), |s, _, cx| s.print(true, 0, cx)))));
        }
        let (name, ts, svg, owner) = (self.name.clone(), cx.text_system().clone(), cx.svg_renderer(), print::owner());
        self.print = Some(("인쇄 중".into(), false));
        // 쪽 없이 읽거나 바뀐 곳을 표시한 글은 종이에 맞게 새로 놓는다.
        let way = self.read.way;
        let fresh = (way.marks || way.read).then(|| (self.path.clone(), self.pass.clone(), self.ask.clone()));
        let word = self.pages.as_ref().filter(|_| self.is_word() && (fresh.is_some() || self.edit.stale)).and_then(|d| d.open.clone());
        if way.marks { cx.emit(Say::Note(Note::new("print", "바뀐 곳과 메모 표시는 빼고 인쇄합니다"))) }
        // 인쇄 창은 닫을 때까지 스레드를 붙잡는다. 화면은 그동안에도 그려야 한다.
        let work = cx.background_spawn(async move { if let Some(o) = word { what = What::Pages(Arc::new(now(o, Maker::new(ts.clone()))?)) } else if let Some((path, pass, ask)) = fresh { if let Opened::Pages(d) = read(&path, None, pass, "", &ask, &Default::default(), Maker::new(ts.clone()))?.0 { what = What::Pages(Arc::new(d)) } } let job = print::Job::with(name, what, ts, svg)?.hand(per); std::thread::spawn(move || print::run(&job, owner)).join().unwrap_or_else(|_| Err("인쇄하지 못했습니다".into())) });
        cx.spawn(async move |me, cx| {
            let done = work.await;
            let _ = me.update(cx, |s, cx| { s.print = done.err().map(|e| (e, true)); cx.notify() });
        }).detach();
        cx.notify();
    }

    // ── 찾기 ──

    /// 움직이는 것들을 한 장면만큼 옮긴다. 아직 움직이면 참.
    fn tick(&mut self) -> bool {
        // 오래 쉬다 움직이기 시작하면 첫 장면이 건너뛰지 않게 한다.
        let dt = self.last.elapsed().as_secs_f64().min(0.034);
        self.last = Instant::now();
        let mut busy = false;
        let mut step = |now: &mut f64, to: f64, speed: f64| { let (v, b) = ease(*now, to, dt, speed); *now = v; busy |= b };
        for i in [0, 1] { step(&mut self.scroll[i], self.goal[i], 18.0) }
        let to = self.target();
        for (now, to) in self.ring.iter_mut().zip(to) { step(now, to, 22.0) }
        self.edit.caret.is_some().then(|| self.glide(&mut step));
        self.slide *= (-14.0 * dt).exp();
        if self.slide.abs() < 0.01 { self.slide = 0.0 } else { busy = true }
        busy
    }

    // ── 화면 조각 ──

    fn button(&self, id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> { button(self.theme(), id, label) }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let (t, m, left) = (self.theme(), self.meta.clone().unwrap_or_default(), self.read_buttons(cx));
        let tabs = (0..m.names.len()).filter(|i| m.hide.get(*i) != Some(&true) || *i == self.tab).map(|i| {
            let on = i == self.tab;
            if let Some(d) = self.tag_box(i, cx) { return d.into_any_element() }
            self.button(("tab", i), m.names[i].clone()).relative().px(px(14.0)).when(on, |d| d.bg(rgba(t.pick)).text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD))
                .children(m.tint.get(i).copied().flatten().map(|c| div().absolute().left(px(12.0)).right(px(12.0)).bottom(px(1.0)).h(px(3.0)).rounded(px(2.0)).bg(rgba(c))))
                .on_click(cx.listener(move |s, e: &gpui::ClickEvent, w, cx| if e.click_count() == 2 { s.rename(i, w, cx) } else { s.go_tab(i, w, cx) }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |s, e: &MouseDownEvent, w, cx| { cx.stop_propagation(); s.go_tab(i, w, cx); let l = s.tab_commands(&cx.entity()); if !l.is_empty() { cx.emit(Say::List(e.position, l)) } }))
                .into_any_element()
        }).collect::<Vec<_>>();
        let more = self.is_sheets().then(|| self.button("add-tab", "").aria_label("새 시트").child(crate::icon::line("plus", t.ink2, 14.0)).on_click(cx.listener(|s, _, w, cx| s.add_tab(w, cx))));
        div().flex().flex_none().items_center().h(px(40.0)).px(px(6.0)).bg(rgba(t.surface)).border_t_1().border_color(rgba(t.line)).children(left)
            .child(div().id("tabs").flex().flex_1().min_w_0().overflow_x_scroll().children(tabs).children(more))
            .child(div().flex_none().px(px(12.0)).text_size(px(13.0)).text_color(rgba(if self.dark { 0xff9d92ff } else { 0xb3261eff })).children(self.sheet.as_ref().map(|s| s.cut.clone())))
            .child(div().flex_none().px(px(12.0)).text_size(px(13.0)).text_color(rgba(t.ink2)).children(self.pages.as_ref().map(|d| self.page_no(d))))
            .child(div().flex().flex_none().items_center().children(self.chips()).children(self.sums(cx)))
            .children(self.print.as_ref().map(|(p, bad)| div().flex_none().px(px(12.0)).text_size(px(13.0)).text_color(rgba(if !bad { t.ink2 } else if self.dark { 0xff9d92ff } else { 0xb3261eff })).child(p.clone())))
            .child(self.button("print", "인쇄").on_click(cx.listener(|s, _, _, cx| s.print(false, 0, cx))))
            .child(self.button("out", "−").on_click(cx.listener(|s, _, _, cx| s.step_zoom(1.0 / 1.1, cx))))
            .child(self.button("zoom", format!("{:.0}%", self.zoom * 100.0)).w(px(56.0)).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.zooms(e.position(), cx))))
            .child(self.button("in", "+").on_click(cx.listener(|s, _, _, cx| s.step_zoom(1.1, cx))))
    }

    fn tell(&self, i: usize, say: String, run: Option<(&'static str, crate::cmd::Act)>) -> Div {
        let t = self.theme();
        div().flex().flex_none().items_center().gap(px(10.0)).min_h(px(36.0)).px(px(16.0)).py(px(4.0)).bg(rgba(t.surface)).border_b_1().border_color(rgba(t.line)).text_size(px(13.0)).text_color(rgba(t.ink2)).child(div().min_w_0().child(say))
            .children(run.map(|(name, run)| self.button(("tell", i), name).h(px(26.0)).text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD).on_click(move |_, w, cx| run(w, cx))))
    }

    fn page_no(&self, d: &Doc) -> String {
        if let Some(p) = &d.photo { let [w, h] = p.size(); return format!("{} × {}", number(w as f64), number(h as f64)) }
        if let Some(p) = &d.plain { let r = p.rows(); return if p.tail() { "끝부분".into() } else { format!("{} / {}{}줄", number(r.line(self.edit.caret.as_ref().map_or_else(|| r.over(self.scroll[1] / self.zoom), |c| p.row(self.text[1], c.tail))) as f64 + 1.0), number(r.lines as f64), if p.facts.cut.is_some() { "+" } else { "" }) } }
        if d.roll { return String::new() }
        let r = d.row(d.at(self.sight()));
        let n = format!("{}{} / {}", number(r.start as f64 + 1.0), if r.len() > 1 { format!("–{}", number(r.end as f64)) } else { String::new() }, number(d.pages.len() as f64));
        if d.deck { format!("슬라이드 {n}") } else { n + "쪽" }
    }

    fn clear_shots(&self, keep: impl Fn(u32) -> bool, window: &mut Window) {
        sweep(&self.shots, keep, window);
    }

    /// 보이는 그림을 화면에 놓일 크기로 뒤에서 그려 둔다.
    fn want_shots(&mut self, d: &Arc<Doc>, near: Vec<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let scale = self.zoom as f32 * window.scale_factor();
        let mut want: HashMap<u32, [f32; 4]> = d.pics(near).map(|(k, [w, h])| (k, [0.0, 0.0, w, h])).collect();
        // 크게 키운 PDF 쪽은 통째로 그리면 너무 커서, 흐린 것을 깔고 보이는 부분만 또렷하게 그린다.
        // 큰 사진도 그렇게 하고, 4배가 넘으면 점이 보이게 그 부분만 키운다.
        let photo = d.photo.as_ref().filter(|p| !p.svg && !p.film);
        for i in Some(d.seen(self.sight())).filter(|_| d.pdf.is_some() || photo.is_some()).into_iter().flatten().filter(|i| d.pages[*i].w.max(d.pages[*i].h) * if photo.is_some() { scale.min(1.0) } else { scale } > BIG || photo.is_some() && scale >= 4.0) {
            let [x, y, w, h] = d.window(i, self.sight());
            let k = i as u32 | paper::SHARP;
            let old = self.shots.borrow().get(&k).filter(|s| s.scale == scale && s.area[0] <= x && s.area[1] <= y && s.area[0] + s.area[2] >= x + w && s.area[1] + s.area[3] >= y + h).map(|s| s.area);
            // 조금 밀어도 다시 그리지 않게 둘레를 넉넉히 잡고, 점에 맞춘다.
            let grid = |n: f32| if photo.is_some() { n.floor() } else { (n * scale).floor() / scale };
            let (l, t) = (grid((x - w * 0.25).max(0.0)), grid((y - h * 0.25).max(0.0)));
            want.insert(k, old.unwrap_or([l, t, grid(x + w * 1.25 + 1.0).min(d.pages[i].w) - l, grid(y + h * 1.25 + 1.0).min(d.pages[i].h) - t]));
        }
        self.clear_shots(|k| want.contains_key(&k), window);
        for (k, area) in want {
            let [_, _, w, h] = area;
            // 원래보다 크게는 그래픽 장치가 키운다.
            let scale = if d.photo.as_ref().is_some_and(|p| !p.svg) && k & paper::SHARP == 0 { scale.min(1.0) } else { scale };
            let mut shots = self.shots.borrow_mut();
            let shot = shots.entry(k).or_insert(Shot { scale: 0.0, area, at: area, image: None, frame: 0, parts: vec![], job: Task::ready(()) });
            if shot.scale == scale && shot.area == area || w < 0.5 || h < 0.5 { continue }
            (shot.scale, shot.area) = (scale, area);
            let (d, svg, tone) = (d.clone(), cx.svg_renderer(), self.theme().tone);
            // 두 변을 같은 비율로 줄여야 하는 것은 PDF뿐이다. SVG는 늘려서 맞춘다.
            let less = if (d.pdf.is_some() || photo.is_some()) && k & paper::SHARP == 0 { (BIG / (w.max(h) * scale)).min(1.0) } else { 1.0 };
            let n = [w, h].map(|n| gpui::DevicePixels((n * scale * less).round().clamp(1.0, if d.pdf.is_some() || photo.is_some() { 8192.0 } else { 4096.0 }) as i32));
            let work = cx.background_spawn(async move { shoot(&d, k, area, n, scale, tone, &svg) });
            let held = photo.cloned();
            shot.job = cx.spawn_in(window, async move |me, cx| {
                let image = work.await;
                let _ = me.update_in(cx, |s, window, cx| {
                    if image.is_none() && k & paper::SHARP == 0 && s.photo().is_some() { (s.pages, s.fail) = (None, Some(Fail { text: photo::BAD.into(), lock: None })) }
                    // 그 사이에 다른 문서를 열었거나 배율이 바뀌었으면 이 일은 버려져 여기 오지 않는다.
                    if let (Some(t), Some((image, parts))) = (s.shots.borrow_mut().get_mut(&k), image) {
                        (t.at, t.parts, t.frame) = (t.area, parts, 0);
                        if let Some(old) = t.image.replace(image) { let _ = window.drop_image(old); }
                    }
                    cx.notify();
                });
                // 다시 그릴 일이 생기면 이 일은 버려지고, 풀어 둔 그림은 남는다.
                if let Some(p) = held { cx.background_executor().timer(Duration::from_secs(3)).await; p.forget() }
            });
        }
        // 움직이는 그림은 장면마다 적힌 때에 맞춰 한 번씩만 깨어난다.
        let next = self.shots.borrow().get(&0).and_then(|s| { let i = s.image.as_ref().filter(|i| i.frame_count() > 1)?; let (a, b) = i.delay(s.frame).numer_denom_ms(); Some(a / b.max(1)) });
        if let Some(ms) = next.filter(|_| self.reel.is_none()) {
            // 0에 가까운 시간은 브라우저처럼 0.1초로 본다.
            let ms = if ms <= 10 { 100 } else { ms } as u64;
            self.reel = Some(cx.spawn(async move |me, cx| {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                let _ = me.update(cx, |s, cx| {
                    s.reel = None;
                    if let Some(t) = s.shots.borrow_mut().get_mut(&0) { t.frame = (t.frame + 1) % t.image.as_ref().map_or(1, |i| i.frame_count().max(1)) }
                    cx.notify();
                });
            }));
        }
    }

    /// 놓인 자리가 바뀌면 빈 데가 보이지 않게 다시 맞춘다.
    fn laid(&mut self, b: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.area == b { return }
        self.area = b;
        if let Some(z) = self.whole().filter(|_| self.fit) { self.zoom = z }
        if let Some(z) = self.snug().filter(|_| self.read.auto) { let k = z / self.zoom; self.zoom = z; self.goal[1] *= k; self.scroll[1] *= k }
        self.pin();
        let (goal, m) = (self.goal, self.limit());
        self.scroll_to(goal);
        self.scroll = [0, 1].map(|i| self.scroll[i].min(m[i]));
        // 그리는 동안의 알림은 버려진다. 다 그린 뒤에 새 배율로 다시 그린다.
        let me = cx.entity();
        cx.defer(move |cx| me.update(cx, |_, cx| cx.notify()));
    }

    /// 여는 중이거나 못 열었을 때
    fn blank(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.theme();
        let root = div().id("note").track_focus(&self.focus).flex().flex_col().flex_1().items_center().justify_center().gap(px(16.0)).px(px(40.0));
        let Some(f) = &self.fail else { return root.children(self.wait.then(|| div().text_size(px(18.0)).font_weight(FontWeight::BOLD).child(format!("{} 여는 중", self.name)))) };
        let line = |b: Stateful<Div>| b.h(px(34.0)).px(px(16.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink));
        let white = Theme { ink: 0xffffffff, ink2: 0xffffffff, ..t };
        let main = |id: &'static str, name: &'static str| button(white, id, name).h(px(34.0)).px(px(18.0)).bg(rgba(t.accent)).font_weight(FontWeight::SEMIBOLD);
        let shut = line(self.button("end", "닫기")).on_click(cx.listener(|_, _, _, cx| cx.emit(Say::Close)));
        let root = root.child(crate::icon::file(self.kind, 48.0)).child(div().text_size(px(20.0)).font_weight(FontWeight::BOLD).child(self.name.clone())).child(div().max_w(px(560.0)).text_color(rgba(t.ink2)).child(f.text.clone()));
        if let Some(l) = &f.lock {
            l.update(cx, |f, _| f.ink = t.ink);
            return root.child(div().flex().items_center().gap(px(8.0)).child(div().id("pass").w(px(240.0)).h(px(34.0)).px(px(11.0)).py(px(5.0)).rounded(px(8.0)).border_1().border_color(rgba(t.mark)).bg(rgba(t.surface)).aria_label("암호").child(l.clone())).child(main("unlock", "열기").on_click(cx.listener(|s, _, w, cx| s.unlock(w, cx)))).child(shut));
        }
        let path = self.path.clone();
        root.child(div().flex().gap(px(8.0)).child(main("retry", "다시 시도").on_click(cx.listener(|s, _, w, cx| s.open(w, cx)))).child(line(self.button("launch", "다른 앱으로 열기")).on_click(move |_, _, cx| crate::os::launch(&path, cx))).child(shut))
    }

    fn page_view(&mut self, d: &Arc<Doc>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.lay(cx);
        let seen = d.seen(self.sight());
        self.want_shots(d, (seen.start.saturating_sub(1)..(seen.end + 1).min(d.pages.len())).collect(), window, cx);
        let (me, doc, sight, t, sel, hits, on, shots) = (cx.entity(), d.clone(), self.sight(), self.theme(), self.picked_text(), self.hits.clone(), self.hit, self.shots.clone());
        let (slide, marks) = (self.slide, self.lit(d));
        let draw = canvas(move |b, _, cx| me.update(cx, |s, cx| s.laid(b, cx)), move |mut b, _, window, cx| {
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                b.origin.y += px((slide * 60.0) as f32);
                paper::paint(&doc, sight, t, (sel, &hits, on, &marks), &shots.borrow(), b, window, cx);
            });
        });
        self.place_films(d, window.scale_factor(), cx);
        let over = self.word_box(d, window, cx);
        self.stage(draw, cx).bg(rgba(self.theme().desk)).children(over).children(self.ink_box(d))
    }

    fn sheet_view(&mut self, s: &Arc<Sheet>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if let Some(d) = &s.art {
            let (f, [w, h]) = (self.frame(), self.room());
            // 고정한 쪽과 밀리는 쪽에 보이는 것을 모은다.
            let pane = |x: f64, y: f64| grid::Pane { s, v: f, hits: &[], x, y, cols: 0..0, rows: 0..0, lines: false };
            let mut near: Vec<usize> = [(0.0, 0.0), (f.scroll[0], 0.0), (0.0, f.scroll[1]), (f.scroll[0], f.scroll[1])].iter().enumerate().filter(|(i, _)| [s.freeze != [0, 0], s.freeze[0] > 0, s.freeze[1] > 0, true][*i])
                .flat_map(|(_, (x, y))| pane(-x, -y).seen([0.0, 0.0, w, h]).map(|p| p.0).collect::<Vec<_>>()).collect();
            near.sort_unstable();
            near.dedup();
            self.want_shots(d, near, window, cx);
        }
        let (me, sheet, f, hits, shots) = (cx.entity(), s.clone(), self.frame(), self.hits.clone(), self.shots.clone());
        let slide = self.slide;
        let draw = canvas(move |b, _, cx| me.update(cx, |s, cx| s.laid(b, cx)), move |mut b, _, window, cx| {
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                b.origin.x += px((slide * 34.0) as f32);
                grid::paint(&sheet, f, &hits, &shots.borrow(), b, window, cx);
            });
        });
        let pen = self.pen_box(s, window, cx);
        let held = self.fig_box(s);
        self.stage(draw, cx).bg(rgba(self.theme().tone.paper())).children(pen).children(held)
    }

    /// 그린 것을 놓고 스크롤 막대와 찾기 칸을 얹는다.
    fn stage<T: 'static>(&self, draw: gpui::Canvas<T>, cx: &mut Context<Self>) -> Div {
        let head = self.head();
        let bar = |axis: usize| self.thumb(axis).map(|(at, len)| {
            let on = matches!(self.drag, Drag::Bar(a, _) if a == axis);
            let d = div().absolute().rounded(px(4.0)).bg(rgba(if on { 0x4b5462cc } else { 0x4b546266 }));
            let (at, len) = (px((at + head[axis]) as f32), px(len as f32));
            if axis == 0 { d.left(at).w(len).bottom(px(3.0)).h(px(8.0)) } else { d.top(at).h(len).right(px(3.0)).w(px(8.0)) }
        });
        // 끄는 동안에는 새 자리를 선으로만 보인다.
        let line = if let Drag::Size(axis, _, p) = self.drag { let d = div().absolute().bg(rgba(self.theme().accent)); let p = px((p + head[axis]) as f32); Some(if axis == 0 { d.left(p).w(px(2.0)).top_0().bottom_0() } else { d.top(p).h(px(2.0)).left_0().right_0() }) } else { None };
        div().relative().flex_1().min_h_0().min_w_0().overflow_hidden()
            .child(div().id("grid").size_full().track_focus(&self.focus).opacity(1.0 - self.slide.abs() as f32).when_some(self.book.cursor, |d, c| d.cursor(c)).child(draw.size_full())
                .on_key_down(cx.listener(Self::grid_key)).on_scroll(cx.listener(Self::wheel)).on_pinch(cx.listener(Self::pinch))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::down)).on_mouse_down(MouseButton::Right, cx.listener(Self::menu)))
            .children(self.player.clone()).children(self.ticks()).children(bar(0)).children(bar(1))
            .children(line).children(self.note_card()).children(self.tip()).children(self.popped(cx)).children(self.dye_box(cx)).children(self.grid_box(cx))
            .children(self.find.as_ref().map(|f| self.find_box(f, cx)))
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(i) = self.hunt.go.take() { self.go_tab(i, window, cx) }
        self.exchange_due(window, cx);
        if self.tick() { window.request_animation_frame() }
        let root = div().id("view").size_full().flex().flex_col()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                s.edit.shift = e.modifiers.shift;
                if s.drag != Drag::None && e.pressed_button == Some(MouseButton::Left) { s.moved(s.local(e.position), cx) } else { s.hover(s.local(e.position), cx) }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, e: &gpui::MouseUpEvent, w, cx| {
                let p = s.local(e.position);
                s.drop_side(cx);
                s.drop_notes(cx);
                if s.sheet.is_some() { s.drop_fig(w, cx) } else { s.drop_shapes(cx) }
                if let Drag::Size(axis, i, at) = std::mem::replace(&mut s.drag, Drag::None) { s.sized(axis, i, at, cx) }
                s.click(p, w, cx);
                cx.notify();
            }));
        match (self.sheet.clone(), self.pages.clone()) {
            (Some(s), _) => root.children(self.tool_bar(window, cx)).child(self.formula(&s, cx)).child(div().flex().flex_1().min_h_0().child(self.sheet_view(&s, window, cx)).children(self.beside(cx))).child(self.foot(cx)),
            (_, Some(d)) => root.children(self.tool_bar(window, cx)).children(self.tells(cx).into_iter().enumerate().map(|(i, (say, run))| self.tell(i, say, run))).child(div().flex().flex_1().min_h_0().children(self.list_view(cx)).child(div().flex().flex_col().flex_1().min_w_0().h_full().child(self.page_view(&d, window, cx)).children(self.notes(cx))).children(self.memos(cx)).children(self.ink_list(cx))).child(self.foot(cx)),
            _ => root.child(self.blank(cx)).children(self.meta.is_some().then(|| self.foot(cx))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_motion() {
        assert_eq!([1234567.5, -12.0, 0.1 + 0.2, 999.0].map(number), ["1,234,567.5", "-12", "0.3", "999"]);
        let mut x = 0.0;
        for _ in 0..120 { x = ease(x, 100.0, 1.0 / 60.0, 18.0).0 }
        assert_eq!(x, 100.0);
    }
}
