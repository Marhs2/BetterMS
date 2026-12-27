//! 문서 하나를 보여 주는 화면. 탭마다 하나씩 있다.

use crate::cmd::{act, Cmd, Note};
use crate::field::Field;
use gpui::{canvas, div, prelude::*, px, rgba, size, AnimationExt, Bounds, ClipboardItem, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollDelta, ScrollEvent, SharedString, Stateful, Task, Window};
use crate::grid::{self, theme, Frame, Theme, HEAD};
use crate::page::{pdf, Doc, Maker};
use crate::paper::{self, Shot, Sight};
use crate::prefs::{Prefs, Tone};
use crate::print::{self, What};
use crate::recent::Place;
use crate::sheet::{self, col_name, Meta, Sheet};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 끌고 있는 것
#[derive(Clone, Copy, PartialEq)]
enum Drag { None, Cells, Cols, Rows, Text, Bar(usize, f64) }

/// 통째로 그리는 PDF 쪽의 긴 변(점)
const BIG: f32 = 3000.0;

/// 연 문서
pub enum Opened { Book(Meta, Sheet), Pages(Doc) }

/// 파일에서 알게 된 것: 고친 때와 크기, 문서에 적힌 정보
#[derive(Clone, Default, serde::Deserialize)]
pub struct About { #[serde(default)] pub stamp: Option<(u64, u64)>, #[serde(default)] pub info: Vec<(String, String)> }

pub fn load(path: &str, maker: Maker) -> Result<Opened, String> { read(path, None, "", maker).map(|r| r.0) }

/// `tab`: 처음 보일 시트의 이름
fn read(path: &str, pass: Option<String>, tab: &str, maker: Maker) -> Result<(Opened, About), String> {
    #[derive(serde::Deserialize)]
    struct Head { id: u64, kind: Option<String>, r#type: String }
    let body = sheet::ask("/api/open", serde_json::json!({ "path": path, "password": pass }))?;
    let h: Head = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let about = serde_json::from_slice(&body).unwrap_or_default();
    let doc = match (h.r#type.as_str(), h.kind.as_deref()) {
        ("book", _) => { let mut m = sheet::meta(&body)?; m.active = m.names.iter().position(|n| n == tab).unwrap_or(m.active); let first = Sheet::load(&m, m.active)?; Ok(Opened::Book(m, first)) }
        ("pages", _) => maker.open(body).map(Opened::Pages),
        ("slides", _) => maker.slides(body).map(Opened::Pages),
        (kind, _) => { let _ = sheet::ask("/api/close", serde_json::json!({ "id": h.id })); if kind == "pdf" { pdf::open(path).map(Opened::Pages) } else { Err("이 시제품은 엑셀, CSV, Word, 한글, PowerPoint, PDF만 엽니다.".into()) } }
    }?;
    Ok((doc, about))
}

/// 창에게 하는 말
pub enum Say {
    /// 문서를 다 읽어 화면에 보인다.
    Ready,
    /// 이 자리에 메뉴를 띄워 달라
    Menu(Point<Pixels>, Vec<Cmd>),
    Note(Note),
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
    /// 고르기 시작한 글자와 끝낸 글자
    text: [u32; 2],
    shots: Rc<RefCell<HashMap<u32, Shot>>>,
    tab: usize,
    /// 처음 여는 중
    wait: bool,
    fail: Option<Fail>,
    pub about: About,
    pass: Option<String>,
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
    tally: String,
    find: Option<Entity<Field>>,
    asked: String,
    hits: Arc<Vec<(u32, u32)>>,
    hit: usize,
    /// 인쇄하는 중이거나 실패했을 때 아래에 띄우는 말
    print: Option<(String, bool)>,
    /// 새 일을 넣으면 앞의 일은 취소된다.
    job: Task<()>,
    search: Task<()>,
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
    pub fn new(path: String, back: Option<Place>, dark: bool, window: &mut Window, cx: &mut Context<Self>) -> View {
        let (name, kind) = name_of(&path);
        let mut v = View { dark, tone: cx.try_global::<Prefs>().map_or(Tone::White, |p| p.tone), focus: cx.focus_handle(), path, name, kind, peek: false, lost: false, told: false, meta: None, sheet: None, pages: None, text: [0; 2], shots: Default::default(), tab: 0, wait: false, fail: None, about: About::default(), pass: None, back, still: false, print: None, zoom: 1.0, scroll: [0.0; 2], goal: [0.0; 2], sel: [0; 4], ring: [0.0; 4], slide: 0.0, last: Instant::now(), drag: Drag::None, area: Bounds::default(), tally: String::new(), find: None, asked: String::new(), hits: Default::default(), hit: 0, job: Task::ready(()), search: Task::ready(()) };
        v.open(window, cx);
        v
    }

    /// 슬라이드는 배경까지 만든 이가 고른 것이라 종이 색을 바꾸지 않는다.
    pub fn theme(&self) -> Theme { Theme { tone: if self.pages.as_ref().is_some_and(|d| d.deck) { Tone::White } else { self.tone }, ..theme(self.kind, self.dark) } }
    pub fn look(&mut self, dark: bool, window: &mut Window, cx: &mut Context<Self>) {
        let tone = cx.global::<Prefs>().tone;
        // 종이 색에 맞춰 그려 둔 그림은 다시 그려야 한다.
        if tone != self.tone { self.rest(window) }
        (self.dark, self.tone) = (dark, tone);
        cx.notify();
    }
    /// 다른 탭에 가려지는 동안에는 그림을 놓는다. 돌아오면 다시 그린다.
    pub fn rest(&self, window: &mut Window) { self.clear_shots(|_| false, window) }
    /// 내용 앞에 놓인 머리글의 크기
    fn head(&self) -> [f64; 2] { if self.pages.is_some() { [0.0; 2] } else { HEAD } }
    fn sight(&self) -> Sight { Sight { zoom: self.zoom, scroll: self.scroll, room: self.room() } }

    pub fn ready(&self) -> bool { self.sheet.is_some() || self.pages.is_some() }

    /// 지금 보는 자리
    pub fn place(&self) -> Option<Place> {
        if !self.ready() { return self.back.clone() }
        Some(Place { tab: self.meta.as_ref().and_then(|m| m.names.get(self.tab).cloned()).unwrap_or_default(), zoom: self.zoom, scroll: self.goal, sel: self.sel, text: self.text })
    }
    /// 보던 자리로 돌아간다. 문서가 짧아졌으면 갈 수 있는 데까지 간다.
    fn restore(&mut self, p: &Place, cx: &mut Context<Self>) {
        self.zoom = p.zoom.clamp(0.1, 4.0);
        if let Some(s) = &self.sheet { self.sel = [0, 1, 2, 3].map(|i| p.sel[i].min(s.count[i % 2] - 1)); self.ring = self.target(); self.picked(false, cx) }
        if let Some(d) = &self.pages { self.text = p.text.map(|t| t.min(d.text.len() as u32)) }
        self.scroll_to(p.scroll);
        self.scroll = self.goal;
    }

    /// 처음 열거나, 보던 것을 둔 채 새로 읽어 바꾼다.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let again = self.ready();
        if again { self.back = self.place() } else { (self.wait, self.fail) = (true, None) }
        let (path, pass, tab) = (self.path.clone(), self.pass.clone(), self.back.as_ref().map(|b| b.tab.clone()).unwrap_or_default());
        let ts = cx.text_system().clone();
        let work = cx.background_spawn(async move { read(&path, pass, &tab, Maker::new(ts)) });
        cx.notify();
        self.job = cx.spawn_in(window, async move |me, cx| {
            let done = work.await;
            let _ = me.update_in(cx, |s, window, cx| {
                match done {
                    Ok((doc, about)) => {
                        (s.wait, s.fail, s.about, s.still) = (false, None, about, again);
                        s.clear_shots(|_| false, window);
                        let back = s.back.take();
                        match doc {
                            Opened::Book(meta, first) => {
                                (s.tab, s.meta, s.pages) = (meta.active, Some(Arc::new(meta)), None);
                                s.show(first, cx);
                            }
                            Opened::Pages(d) => {
                                // 창에 맞추되 너무 키우지 않는다. 슬라이드는 한 장이 다 보이게 한다. 지금 앱과 같다.
                                let [w, h] = [window.viewport_size().width, window.viewport_size().height].map(|n| f32::from(n) as f64);
                                // 84는 제목 줄과 아래 줄의 높이
                                s.zoom = if d.deck { (w / d.size()[0]).min((h - 84.0) / (d.pages[0].h + paper::TOP * 2.0) as f64).clamp(0.1, 4.0) } else { (w / d.size()[0]).clamp(0.25, 1.15) };
                                (s.meta, s.sheet, s.pages, s.text) = (None, None, Some(Arc::new(d)), [0; 2]);
                                (s.scroll, s.goal) = ([0.0; 2], [0.0; 2]);
                                if !again { s.slide = 0.3 }
                                (s.hits, s.hit) = Default::default();
                                s.asked.clear();
                                s.look_up(cx);
                                cx.notify();
                            }
                        }
                        if let Some(b) = back {
                            s.restore(&b, cx);
                            if !again && s.goal.iter().any(|g| *g > 40.0) { cx.emit(Say::Note(Note::new("place", "지난번에 보던 곳입니다").act("처음으로", act(&cx.entity(), |s, _, cx| s.top(cx))))) }
                        }
                        if std::mem::take(&mut s.told) { cx.emit(Say::Note(Note::new("reload", format!("{}: 바뀐 내용을 불러왔습니다", s.name)))) }
                        cx.emit(Say::Ready);
                    }
                    Err(e) if again => cx.emit(Say::Note(Note::new("reload", format!("{}: {}", s.name, if e.starts_with("암호") { "암호가 걸린 문서입니다. 탭을 닫고 다시 열어 주세요." } else { &e })))),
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
                s.pages = Some(Arc::new(words.onto(&d)));
                // 글을 읽기 전에 찾던 말이 있으면 다시 찾는다.
                s.asked.clear();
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

    fn show(&mut self, sheet: Sheet, cx: &mut Context<Self>) {
        self.sheet = Some(Arc::new(sheet));
        self.fail = None;
        (self.scroll, self.goal) = ([0.0; 2], [0.0; 2]);
        (self.hits, self.hit) = Default::default();
        self.asked.clear();
        self.sel = [0; 4];
        self.ring = self.target();
        self.picked(false, cx);
        self.look_up(cx);
    }

    fn go_tab(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(meta) = self.meta.clone().filter(|m| i < m.names.len() && i != self.tab) else { return };
        let from = if i > self.tab { 1.0 } else { -1.0 };
        self.tab = i;
        let work = cx.background_spawn(async move { Sheet::load(&meta, i) });
        self.job = cx.spawn_in(window, async move |me, cx| {
            let done = work.await;
            let _ = me.update(cx, |s, cx| match done {
                Ok(sheet) => { s.slide = from; s.show(sheet, cx) }
                Err(e) => { s.sheet = None; s.fail = Some(Fail { text: e, lock: None }); cx.notify() }
            });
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
        if let Some(d) = &self.pages { let (n, room) = (d.size(), self.room()); return [0, 1].map(|i| (n[i] * self.zoom - room[i]).max(0.0)) }
        let (Some(s), room) = (&self.sheet, self.room()) else { return [0.0; 2] };
        [(s.cols.pos(s.count[1]) * self.zoom - room[0]).max(0.0), (s.lines.pos(s.count[0]) * self.zoom - room[1]).max(0.0)]
    }

    fn scroll_to(&mut self, goal: [f64; 2]) {
        let m = self.limit();
        self.goal = [goal[0].clamp(0.0, m[0]), goal[1].clamp(0.0, m[1])];
    }

    /// 고른 칸이 바뀐 뒤: 합계를 내고, `reveal`이면 보이는 곳으로 민다.
    fn picked(&mut self, reveal: bool, cx: &mut Context<Self>) {
        let (Some(s), at) = (self.sheet.clone(), self.norm()) else { return };
        // shortcut: 수백만 칸을 모두 고르면 한순간 멈춘다. 느리면 뒤에서 세게 한다.
        self.tally = if s.single(at) { String::new() } else {
            let (n, k, sum) = s.tally(at);
            if k > 0 { format!("평균 {}   개수 {}   합계 {}", number(sum / k as f64), number(n as f64), number(sum)) } else { format!("개수 {}", number(n as f64)) }
        };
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
        let z = z.clamp(0.1, 4.0);
        let k = z / self.zoom;
        let g = [0, 1].map(|i| (self.scroll[i] + about[i]) * k - about[i]);
        self.zoom = z;
        self.scroll_to(g);
        self.scroll = self.goal;
        cx.notify();
    }

    fn frame(&self) -> Frame { Frame { zoom: self.zoom, scroll: self.scroll, sel: self.norm(), ring: self.ring, theme: self.theme() } }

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
        let (p, room) = (self.local(e.position), self.room());
        for axis in [0, 1] {
            if let Some((at, len)) = self.thumb(axis).filter(|_| p[1 - axis] > room[1 - axis] - 14.0 && p[axis] > 0.0) {
                let grab = if (at..at + len).contains(&p[axis]) { p[axis] - at } else { len / 2.0 };
                self.drag = Drag::Bar(axis, grab);
                return self.moved(p, cx);
            }
        }
        if let Some(d) = self.pages.clone() {
            let Some(at) = d.hit(self.sight(), p) else { return };
            self.text = match e.click_count { 2 => d.word(at), 3 => d.para(at), _ if e.modifiers.shift => [self.text[0], at], _ => [at, at] };
            self.drag = if e.click_count > 1 { Drag::None } else { Drag::Text };
            return cx.notify();
        }
        let (Some(s), f) = (self.sheet.clone(), self.frame()) else { return };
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
        let q = [p[0].clamp(0.0, room[0]), p[1].clamp(0.0, room[1])];
        if let Some(d) = self.pages.clone() {
            if let Some(at) = d.hit(self.sight(), q) { self.text[1] = at }
            self.scroll_to([self.goal[0], self.goal[1] + p[1] - q[1]]);
            return cx.notify();
        }
        let (Some(s), f) = (self.sheet.clone(), self.frame()) else { return };
        let (c, r) = (f.hit(&s, 0, q[0]), f.hit(&s, 1, q[1]));
        let to = match self.drag { Drag::Cols => [self.sel[2], c], Drag::Rows => [r, self.sel[3]], _ => [r, c] };
        // 끝까지 끌면 따라 민다.
        let push = [0, 1].map(|i| self.goal[i] + if self.drag == Drag::Cols && i == 1 || self.drag == Drag::Rows && i == 0 { 0.0 } else { p[i] - q[i] });
        self.scroll_to(push);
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
        if e.modifiers.control { return self.set_zoom(self.zoom * (d[1] / 360.0).exp(), self.local(e.position), cx) }
        let d = if e.modifiers.shift && d[0] == 0.0 { [d[1], 0.0] } else { d };
        self.scroll_to([self.goal[0] - d[0], self.goal[1] - d[1]]);
        // 터치패드는 스스로 부드럽게 보내므로 바로 따라간다.
        if matches!(e.delta, ScrollDelta::Pixels(_)) { self.scroll = self.goal }
        cx.notify();
    }

    /// 격자에 있을 때의 키
    fn grid_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.pages.clone() { return self.page_key(&d, e, cx) }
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
            "up" if m.control => jump(-1, 0),
            "down" if m.control => jump(1, 0),
            "left" if m.control => jump(0, -1),
            "right" if m.control => jump(0, 1),
            "up" => (s.lines.step(r, -1, rows), c),
            "down" | "enter" => (s.lines.step(r, 1, rows), c),
            "left" => (r, s.cols.step(c, -1, cols)),
            "right" | "tab" => (r, s.cols.step(c, 1, cols)),
            "pageup" if !m.control => (s.lines.at(s.lines.pos(r) - page, rows), c),
            "pagedown" if !m.control => (s.lines.at(s.lines.pos(r) + page, rows), c),
            "home" => (if m.control { 0 } else { r }, 0),
            "end" => (if m.control { last[0] } else { r }, last[1]),
            "a" if m.control => { self.sel = [0, 0, last[0], last[1]]; self.picked(false, cx); return cx.stop_propagation() }
            "c" if m.control => { self.copy_cells(cx); return cx.stop_propagation() }
            _ => return,
        };
        self.select(r, c, m.shift && k.key != "tab" && k.key != "enter", cx);
        cx.stop_propagation();
    }

    fn page_key(&mut self, d: &Doc, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let (k, m, [x, y], page) = (e.keystroke.key.as_str(), e.keystroke.modifiers, self.goal, self.room()[1] - 60.0);
        if d.deck && !m.control {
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
        match k {
            "c" if m.control => { let [a, b] = self.picked_text(); if a < b { cx.write_to_clipboard(ClipboardItem::new_string(d.copy(a, b))) } }
            "a" if m.control => self.text = [0, d.text.len() as u32],
            "up" => self.scroll_to([x, y - 60.0]),
            "down" => self.scroll_to([x, y + 60.0]),
            "left" => self.scroll_to([x - 60.0, y]),
            "right" => self.scroll_to([x + 60.0, y]),
            "pageup" if !m.control => self.scroll_to([x, y - page]),
            "pagedown" if !m.control => self.scroll_to([x, y + page]),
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
            "enter" if self.find.is_some() => self.go_hit(if e.keystroke.modifiers.shift { -1 } else { 1 }, cx),
            "enter" => match self.fail.as_ref().map(|f| f.lock.is_some()) { Some(true) => self.unlock(window, cx), Some(false) => self.open(window, cx), None => return },
            "escape" if self.find.is_some() => self.close_find(window, cx),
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
    pub fn commands(me: &Entity<View>, cx: &gpui::App) -> Vec<Cmd> {
        let (s, on) = (me.read(cx), me.read(cx).ready());
        let zoom = |k: f64| act(me, move |s, _, cx| s.set_zoom(if k == 0.0 { 1.0 } else { s.zoom * k }, [0.0; 2], cx));
        let mut l = vec![
            Cmd::new("인쇄 또는 PDF로 저장", "Ctrl+P", act(me, |s, _, cx| s.print(cx))).of("파일").off(!on),
            Cmd::new("찾기", "Ctrl+F", act(me, |s, w, cx| s.open_find(w, cx))).of("이동").off(!on),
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
        l
    }

    /// 문서 정보 창에 적을 것
    pub fn facts(&self) -> Vec<(String, String)> {
        let mut l = vec![];
        if let Some(m) = &self.meta { l.push(("시트".into(), format!("{}개", m.names.len()))) }
        if let Some(s) = &self.sheet { l.push(("이 시트".into(), format!("{}행 {}열", number(s.used[0] as f64 + 1.0), number(s.used[1] as f64 + 1.0)))) }
        if let Some(d) = &self.pages { l.push(if d.deck { ("슬라이드".into(), format!("{}장", d.pages.len())) } else { ("쪽수".into(), format!("{}쪽", d.pages.len())) }); if !d.text.is_empty() { l.push(("글자 수".into(), format!("{}자 (공백 빼고 {}자)", number(d.text.chars().count() as f64), number(d.text.chars().filter(|c| !c.is_whitespace()).count() as f64)))) } }
        l
    }

    /// 갈 수 있는 쪽 수와 그 단위
    pub fn jumps(&self) -> Option<(usize, &'static str)> { self.pages.as_ref().map(|d| (d.pages.len(), if d.deck { "슬라이드" } else { "쪽" })) }
    pub fn jump(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let p = &d.pages[i.min(d.pages.len() - 1)];
        let (y, h) = (p.y as f64 * self.zoom, p.h as f64 * self.zoom);
        self.scroll_to([self.goal[0], y - if d.deck { ((self.room()[1] - h) / 2.0).max(8.0) } else { 12.0 }]);
        cx.notify();
    }

    /// 문서를 오른쪽으로 누르면 뜨는 것
    fn menu(&mut self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (me, p) = (cx.entity(), self.local(e.position));
        let mut l = vec![];
        let mut picked = String::new();
        if let Some(d) = &self.pages {
            let [a, b] = self.picked_text();
            if a < b { picked = d.copy(a, b); let t = picked.clone(); l.push(Cmd::new("복사", "Ctrl+C", act(&me, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone()))))) }
        } else if let Some(s) = self.sheet.clone() {
            // 고르지 않은 칸을 누르면 그 칸을 고른다.
            let (c, r, n) = (self.frame().hit(&s, 0, p[0]), self.frame().hit(&s, 1, p[1]), self.norm());
            if p[0] >= 0.0 && p[1] >= 0.0 && !(n[0]..=n[2]).contains(&r) | !(n[1]..=n[3]).contains(&c) { self.sel = [r, c, r, c]; self.picked(false, cx) }
            if s.single(self.norm()) { picked = s.cell(r, c).map_or(String::new(), |v| v.text.into()) }
            l.push(Cmd::new("복사", "Ctrl+C", act(&me, |s, _, cx| s.copy_cells(cx))));
        } else { return }
        let short = picked.trim().to_string();
        if !short.is_empty() && short.chars().count() < 60 && !short.contains('\n') {
            let name = if short.chars().count() > 20 { short.chars().take(20).collect::<String>() + "…" } else { short.clone() };
            l.push(Cmd::new(format!("'{name}' 찾기"), "", act(&me, move |s, w, cx| { s.open_find(w, cx); if let Some(f) = &s.find { f.update(cx, |f, cx| { f.text = short.clone(); f.select_all(); cx.notify() }) } })));
        }
        l.push(Cmd::line());
        cx.emit(Say::Menu(e.position, l));
    }

    fn copy_cells(&self, cx: &mut Context<Self>) {
        if let Some(s) = &self.sheet { cx.write_to_clipboard(ClipboardItem::new_string(s.copy(self.norm()))) }
    }

    // ── 인쇄 ──

    fn print(&mut self, cx: &mut Context<Self>) {
        if self.print.as_ref().is_some_and(|p| !p.1) { return }
        let what = if let Some(d) = &self.pages { What::Pages(d.clone()) } else if let Some(s) = &self.sheet { What::Book(s.clone()) } else { return };
        let (job, owner) = (print::Job::new(self.name.clone(), what, cx), print::owner());
        self.print = Some(("인쇄 중".into(), false));
        // 인쇄 창은 닫을 때까지 스레드를 붙잡는다. 화면은 그동안에도 그려야 한다.
        let work = cx.background_spawn(async move { let job = job?; std::thread::spawn(move || print::run(&job, owner)).join().unwrap_or_else(|_| Err("인쇄하지 못했습니다".into())) });
        cx.spawn(async move |me, cx| {
            let done = work.await;
            let _ = me.update(cx, |s, cx| { s.print = done.err().map(|e| (e, true)); cx.notify() });
        }).detach();
        cx.notify();
    }

    // ── 찾기 ──

    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_none() && self.pages.is_none() { return }
        if self.find.is_none() {
            let f = cx.new(Field::new);
            cx.observe(&f, |s, _, cx| s.look_up(cx)).detach();
            self.find = Some(f);
        }
        let f = self.find.clone().unwrap();
        f.update(cx, |f, _| f.select_all());
        f.read(cx).focus.clone().focus(window, cx);
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.asked.clear();
        (self.hits, self.hit) = Default::default();
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn look_up(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.find else { self.still = false; return };
        let (sheet, pages) = (self.sheet.clone(), self.pages.clone());
        let q = f.read(cx).text.clone();
        if q == self.asked { return }
        self.asked = q.clone();
        let work = cx.background_spawn(async move { pages.map(|d| d.find(&q)).or(sheet.map(|s| s.find(&q))).unwrap_or_default() });
        self.search = cx.spawn(async move |me, cx| {
            let found = work.await;
            let _ = me.update(cx, |s, cx| {
                // 지금 보는 곳 다음부터 찾는다.
                let here = if s.pages.is_some() { (s.text[0].min(s.text[1]), 0) } else { (s.sel[0], s.sel[1]) };
                let at = found.partition_point(|h| *h < here);
                s.hits = Arc::new(found);
                s.hit = at;
                if std::mem::take(&mut s.still) { cx.notify() } else { s.go_hit(0, cx) }
            });
        });
    }

    fn go_hit(&mut self, d: i64, cx: &mut Context<Self>) {
        let n = self.hits.len() as i64;
        if n > 0 {
            self.hit = (self.hit as i64 + d).rem_euclid(n) as usize;
            let (r, c) = self.hits[self.hit];
            if let Some(d) = self.pages.clone() {
                self.text = [r, r];
                if let Some((y, h)) = d.spot(r) {
                    let (top, room) = (y as f64 * self.zoom, self.room()[1]);
                    // 이미 보이면 움직이지 않는다.
                    if top < self.goal[1] + 60.0 || top + h as f64 * self.zoom > self.goal[1] + room - 40.0 { self.scroll_to([self.goal[0], top - room * 0.35]) }
                }
                return cx.notify();
            }
            self.select(r, c, false, cx);
        }
        cx.notify();
    }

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
        self.slide *= (-14.0 * dt).exp();
        if self.slide.abs() < 0.01 { self.slide = 0.0 } else { busy = true }
        busy
    }

    // ── 화면 조각 ──

    fn button(&self, id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> { button(self.theme(), id, label) }

    /// 고른 칸의 이름과 값
    fn formula(&self, s: &Sheet) -> Div {
        let (t, [r0, c0, r1, c1]) = (self.theme(), self.norm());
        let at = |r: u32, c: u32| format!("{}{}", col_name(c), r + 1);
        let name = if s.single([r0, c0, r1, c1]) { at(r0, c0) } else { format!("{}:{}", at(r0, c0), at(r1, c1)) };
        let value = s.cell(self.sel[0], self.sel[1]).map_or(String::new(), |v| v.raw.unwrap_or(v.text).chars().take(500).map(|c| if c == '\n' { ' ' } else { c }).collect());
        div().flex().flex_none().items_center().h(px(36.0)).bg(rgba(t.surface)).border_b_1().border_color(rgba(t.line))
            .child(div().flex().flex_none().items_center().justify_center().min_w(px(92.0)).px(px(10.0)).h_full().border_r_1().border_color(rgba(t.line)).font_weight(FontWeight::SEMIBOLD).child(name))
            .child(div().flex_1().min_w_0().px(px(14.0)).truncate().child(value))
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let (t, m) = (self.theme(), self.meta.clone().unwrap_or_default());
        let tabs = (0..m.names.len()).filter(|i| m.hide.get(*i) != Some(&true) || *i == self.tab).map(|i| {
            let on = i == self.tab;
            self.button(("tab", i), m.names[i].clone()).relative().px(px(14.0)).when(on, |d| d.bg(rgba(t.pick)).text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD))
                .children(m.tint.get(i).copied().flatten().map(|c| div().absolute().left(px(12.0)).right(px(12.0)).bottom(px(1.0)).h(px(3.0)).rounded(px(2.0)).bg(rgba(c))))
                .on_click(cx.listener(move |s, _, w, cx| s.go_tab(i, w, cx)))
        });
        div().flex().flex_none().items_center().h(px(40.0)).px(px(6.0)).bg(rgba(t.surface)).border_t_1().border_color(rgba(t.line))
            .child(div().id("tabs").flex().flex_1().min_w_0().overflow_x_scroll().children(tabs))
            .child(div().flex_none().px(px(12.0)).text_size(px(13.0)).text_color(rgba(if self.dark { 0xff9d92ff } else { 0xb3261eff })).children(self.sheet.as_ref().map(|s| s.cut.clone())))
            .child(div().flex_none().px(px(12.0)).text_size(px(13.0)).text_color(rgba(t.ink2)).child(match &self.pages { Some(d) => self.page_no(d), None => self.tally.clone() }))
            .children(self.print.as_ref().map(|(p, bad)| div().flex_none().px(px(12.0)).text_size(px(13.0)).text_color(rgba(if !bad { t.ink2 } else if self.dark { 0xff9d92ff } else { 0xb3261eff })).child(p.clone())))
            .child(self.button("print", "인쇄").on_click(cx.listener(|s, _, _, cx| s.print(cx))))
            .child(self.button("out", "−").on_click(cx.listener(|s, _, _, cx| s.set_zoom(s.zoom / 1.1, [0.0; 2], cx))))
            .child(self.button("zoom", format!("{:.0}%", self.zoom * 100.0)).w(px(56.0)).on_click(cx.listener(|s, _, _, cx| s.set_zoom(1.0, [0.0; 2], cx))))
            .child(self.button("in", "+").on_click(cx.listener(|s, _, _, cx| s.set_zoom(s.zoom * 1.1, [0.0; 2], cx))))
    }

    fn find_box(&self, f: &Entity<Field>, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        f.update(cx, |f, _| f.ink = t.ink);
        let empty = f.read(cx).text.is_empty();
        let count = if empty { String::new() } else if self.hits.is_empty() { "없음".into() } else { format!("{} / {}", number(self.hit as f64 + 1.0), number(self.hits.len() as f64)) };
        div().absolute().top(px(34.0)).right(px(26.0)).flex().items_center().gap(px(4.0)).p(px(7.0)).rounded(px(12.0)).bg(rgba(t.surface)).border_1().border_color(rgba(t.line)).shadow_lg().occlude()
            .child(div().relative().w(px(220.0)).h(px(26.0)).mx(px(6.0)).py(px(2.0)).children(empty.then(|| div().absolute().left(px(3.0)).top(px(3.0)).text_color(rgba(t.ink2)).child("문서에서 찾기"))).child(f.clone()))
            .child(div().min_w(px(64.0)).text_size(px(13.0)).text_color(rgba(t.ink2)).child(count))
            .child(self.button("prev", "이전").on_click(cx.listener(|s, _, _, cx| s.go_hit(-1, cx))))
            .child(self.button("next", "다음").on_click(cx.listener(|s, _, _, cx| s.go_hit(1, cx))))
            .child(self.button("shut", "닫기").on_click(cx.listener(|s, _, w, cx| s.close_find(w, cx))))
            .with_animation("find-in", gpui::Animation::new(Duration::from_millis(180)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).top(px(34.0 - 8.0 * (1.0 - k))))
    }

    fn page_no(&self, d: &Doc) -> String {
        let n = format!("{} / {}", number(d.at(self.sight()) as f64 + 1.0), number(d.pages.len() as f64));
        if d.deck { format!("슬라이드 {n}") } else { n + "쪽" }
    }

    /// 남길 그림만 두고 나머지는 그래픽 메모리에서도 치운다.
    fn clear_shots(&self, keep: impl Fn(u32) -> bool, window: &mut Window) {
        self.shots.borrow_mut().retain(|k, s| {
            let keep = keep(*k);
            if let Some(i) = s.image.take_if(|_| !keep) { let _ = window.drop_image(i); }
            keep
        });
    }

    /// 보이는 그림을 화면에 놓일 크기로 뒤에서 그려 둔다.
    fn want_shots(&mut self, d: &Arc<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        let seen = d.seen(self.sight());
        let scale = self.zoom as f32 * window.scale_factor();
        let near = seen.start.saturating_sub(1)..(seen.end + 1).min(d.pages.len());
        let mut want: HashMap<u32, [f32; 4]> = d.pics(near).map(|(k, [w, h])| (k, [0.0, 0.0, w, h])).collect();
        // 크게 키운 PDF 쪽은 통째로 그리면 너무 커서, 흐린 것을 깔고 보이는 부분만 또렷하게 그린다.
        for i in seen.filter(|i| d.pdf.is_some() && d.pages[*i].w.max(d.pages[*i].h) * scale > BIG) {
            let [x, y, w, h] = d.window(i, self.sight());
            let k = i as u32 | paper::SHARP;
            let old = self.shots.borrow().get(&k).filter(|s| s.scale == scale && s.area[0] <= x && s.area[1] <= y && s.area[0] + s.area[2] >= x + w && s.area[1] + s.area[3] >= y + h).map(|s| s.area);
            // 조금 밀어도 다시 그리지 않게 둘레를 넉넉히 잡고, 점에 맞춘다.
            let grid = |n: f32| (n * scale).floor() / scale;
            let (l, t) = (grid((x - w * 0.25).max(0.0)), grid((y - h * 0.25).max(0.0)));
            want.insert(k, old.unwrap_or([l, t, grid(x + w * 1.25).min(d.pages[i].w) - l, grid(y + h * 1.25).min(d.pages[i].h) - t]));
        }
        self.clear_shots(|k| want.contains_key(&k), window);
        for (k, area) in want {
            let [_, _, w, h] = area;
            let mut shots = self.shots.borrow_mut();
            let shot = shots.entry(k).or_insert(Shot { scale: 0.0, area, at: area, image: None, parts: vec![], job: Task::ready(()) });
            if shot.scale == scale && shot.area == area || w < 0.5 || h < 0.5 { continue }
            (shot.scale, shot.area) = (scale, area);
            let (d, svg, tone) = (d.clone(), cx.svg_renderer(), self.theme().tone);
            // 두 변을 같은 비율로 줄여야 하는 것은 PDF뿐이다. SVG는 늘려서 맞춘다.
            let less = if d.pdf.is_some() && k & paper::SHARP == 0 { (BIG / (w.max(h) * scale)).min(1.0) } else { 1.0 };
            let n = [w, h].map(|n| gpui::DevicePixels((n * scale * less).round().clamp(1.0, if d.pdf.is_some() { 8192.0 } else { 4096.0 }) as i32));
            let work = cx.background_spawn(async move {
                let image = if let Some(p) = &d.pdf { pdf::paint(p, (k & !paper::SHARP) as usize, area, n.map(|n| n.0 as u16), tone).map(Arc::new)? } else {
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
                let parts = paper::parts(image.as_bytes(0)?, n.width.0 as usize, n.height.0 as usize);
                Some((image, parts))
            });
            shot.job = cx.spawn_in(window, async move |me, cx| {
                let image = work.await;
                let _ = me.update_in(cx, |s, window, cx| {
                    // 그 사이에 다른 문서를 열었거나 배율이 바뀌었으면 이 일은 버려져 여기 오지 않는다.
                    if let (Some(t), Some((image, parts))) = (s.shots.borrow_mut().get_mut(&k), image) {
                        (t.at, t.parts) = (t.area, parts);
                        if let Some(old) = t.image.replace(image) { let _ = window.drop_image(old); }
                    }
                    cx.notify();
                });
            });
        }
    }

    /// 놓인 자리가 바뀌면 빈 데가 보이지 않게 다시 맞춘다.
    fn laid(&mut self, b: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.area == b { return }
        self.area = b;
        let (goal, m) = (self.goal, self.limit());
        self.scroll_to(goal);
        self.scroll = [0, 1].map(|i| self.scroll[i].min(m[i]));
        cx.notify();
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
        self.want_shots(d, window, cx);
        let (me, doc, sight, t, sel, hits, on, shots) = (cx.entity(), d.clone(), self.sight(), self.theme(), self.picked_text(), self.hits.clone(), self.hit, self.shots.clone());
        let slide = self.slide;
        let draw = canvas(move |b, _, cx| me.update(cx, |s, cx| s.laid(b, cx)), move |mut b, _, window, cx| {
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                b.origin.y += px((slide * 60.0) as f32);
                paper::paint(&doc, sight, t, sel, &hits, on, &shots.borrow(), b, window, cx);
            });
        });
        self.stage(draw, cx).bg(rgba(self.theme().desk))
    }

    fn sheet_view(&self, s: &Arc<Sheet>, cx: &mut Context<Self>) -> Div {
        let (me, sheet, f, hits) = (cx.entity(), s.clone(), self.frame(), self.hits.clone());
        let slide = self.slide;
        let draw = canvas(move |b, _, cx| me.update(cx, |s, cx| s.laid(b, cx)), move |mut b, _, window, cx| {
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                b.origin.x += px((slide * 34.0) as f32);
                grid::paint(&sheet, f, &hits, b, window, cx);
            });
        });
        self.stage(draw, cx).bg(rgba(self.theme().tone.paper()))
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
        div().relative().flex_1().min_h_0().overflow_hidden()
            .child(div().id("grid").size_full().track_focus(&self.focus).opacity(1.0 - self.slide.abs() as f32).child(draw.size_full())
                .on_key_down(cx.listener(Self::grid_key)).on_scroll(cx.listener(Self::wheel))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::down)).on_mouse_down(MouseButton::Right, cx.listener(Self::menu)))
            .children(bar(0)).children(bar(1))
            .children(self.find.as_ref().map(|f| self.find_box(f, cx)))
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tick() { window.request_animation_frame() }
        let root = div().id("view").size_full().flex().flex_col()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.drag != Drag::None && e.pressed_button == Some(MouseButton::Left) { s.moved(s.local(e.position), cx) }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, cx| { s.drag = Drag::None; cx.notify() }));
        match (self.sheet.clone(), self.pages.clone()) {
            (Some(s), _) => root.child(self.formula(&s)).child(self.sheet_view(&s, cx)).child(self.foot(cx)),
            (_, Some(d)) => root.child(self.page_view(&d, window, cx)).child(self.foot(cx)),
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
