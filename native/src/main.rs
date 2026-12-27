//! WebView2 없이 엑셀·CSV·Word·한글·PowerPoint·PDF를 보여 주는 시제품. 문서는 BetterMS 엔진이 읽고, 화면은 GPUI가 GPU로 그린다.
#![windows_subsystem = "windows"]

mod art;
mod field;
mod grid;
mod html;
mod page;
mod paper;
mod sheet;

use field::Field;
use gpui::{canvas, div, prelude::*, px, rgba, size, AnimationExt, App, Bounds, ClipboardItem, Context, Div, Entity, ExternalPaths, FocusHandle, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, PathPromptOptions, Pixels, Point, ScrollDelta, ScrollEvent, SharedString, Stateful, Task, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowControlArea, WindowOptions};
use grid::{Frame, Theme, DARK, FONT, HEAD, LIGHT, PDF_DARK, PDF_LIGHT, SHOW_DARK, SHOW_LIGHT, WORD_DARK, WORD_LIGHT};
use page::{pdf, Doc, Maker};
use paper::{Shot, Sight};
use sheet::{col_name, Meta, Sheet};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 임시 계측
pub mod probe {
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static N: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    pub fn add(i: usize, t: std::time::Instant) { N[i].fetch_add(t.elapsed().as_micros() as u64, Relaxed); }
    pub fn on(c: char) -> bool { static T: std::sync::OnceLock<String> = std::sync::OnceLock::new(); T.get_or_init(|| std::env::var("TRY").unwrap_or_default()).contains(c) }
    pub fn start() { if let Ok(p) = std::env::var("STATS") { std::thread::spawn(move || loop { let _ = std::fs::write(&p, N.each_ref().map(|n| n.load(Relaxed).to_string()).join(" ")); std::thread::sleep(std::time::Duration::from_millis(50)) }); } }
}

/// 끌고 있는 것
#[derive(Clone, Copy, PartialEq)]
enum Drag { None, Cells, Cols, Rows, Text, Bar(usize, f64) }

/// 통째로 그리는 PDF 쪽의 긴 변(점)
const BIG: f32 = 3000.0;

/// 연 문서
enum Opened { Book(Meta, Sheet), Pages(Doc) }

fn load(path: &str, maker: Maker) -> Result<Opened, String> {
    #[derive(serde::Deserialize)]
    struct Head { id: u64, kind: Option<String>, r#type: String }
    let body = sheet::ask("/api/open", serde_json::json!({ "path": path }))?;
    let h: Head = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    match (h.r#type.as_str(), h.kind.as_deref()) {
        ("book", _) => { let m = sheet::meta(&body)?; let first = Sheet::load(&m, m.active)?; Ok(Opened::Book(m, first)) }
        ("pages", _) => maker.open(body).map(Opened::Pages),
        ("slides", _) => maker.slides(body).map(Opened::Pages),
        (kind, _) => { let _ = sheet::ask("/api/close", serde_json::json!({ "id": h.id })); if kind == "pdf" { pdf::open(path).map(Opened::Pages) } else { Err("이 시제품은 엑셀, CSV, Word, 한글, PowerPoint, PDF만 엽니다.".into()) } }
    }
}

struct Shell {
    dark: bool,
    focus: FocusHandle,
    name: String,
    meta: Option<Arc<Meta>>,
    sheet: Option<Arc<Sheet>>,
    pages: Option<Arc<Doc>>,
    /// 고르기 시작한 글자와 끝낸 글자
    text: [u32; 2],
    shots: Rc<RefCell<HashMap<u32, Shot>>>,
    tab: usize,
    /// 여는 중이거나 실패했을 때 화면에 띄우는 말
    note: Option<String>,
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
    /// 새 일을 넣으면 앞의 일은 취소된다.
    job: Task<()>,
    search: Task<()>,
}

/// 끝에서 부드럽게 멈춘다. 두 번째 값은 아직 움직이는지.
fn ease(now: f64, to: f64, dt: f64, speed: f64) -> (f64, bool) {
    let d = to - now;
    if d.abs() < 0.4 { (to, false) } else { (to - d * (-speed * dt).exp(), true) }
}

fn number(n: f64) -> String {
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

impl Shell {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Shell {
        let dark = |w: &Window| matches!(w.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        cx.observe_window_appearance(window, move |s, w, cx| { s.dark = dark(w); cx.notify() }).detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Shell { dark: dark(window), focus, name: String::new(), meta: None, sheet: None, pages: None, text: [0; 2], shots: Default::default(), tab: 0, note: None, zoom: 1.0, scroll: [0.0; 2], goal: [0.0; 2], sel: [0; 4], ring: [0.0; 4], slide: 0.0, last: Instant::now(), drag: Drag::None, area: Bounds::default(), tally: String::new(), find: None, asked: String::new(), hits: Arc::default(), hit: 0, job: Task::ready(()), search: Task::ready(()) }
    }

    fn theme(&self) -> Theme {
        match (self.pages.is_some(), self.dark) { _ if self.pages.as_ref().is_some_and(|d| d.deck) => if self.dark { SHOW_DARK } else { SHOW_LIGHT }, _ if self.pages.as_ref().is_some_and(|d| d.pdf.is_some()) => if self.dark { PDF_DARK } else { PDF_LIGHT }, (true, true) => WORD_DARK, (true, _) => WORD_LIGHT, (_, true) => DARK, _ => LIGHT }
    }
    /// 내용 앞에 놓인 머리글의 크기
    fn head(&self) -> [f64; 2] { if self.pages.is_some() { [0.0; 2] } else { HEAD } }
    fn sight(&self) -> Sight { Sight { zoom: self.zoom, scroll: self.scroll, room: self.room() } }

    fn open(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = std::path::Path::new(&path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned());
        self.note = Some(format!("{name} 여는 중"));
        cx.notify();
        let ts = cx.text_system().clone();
        let work = cx.background_spawn(async move { load(&path, Maker::new(ts)) });
        self.job = cx.spawn_in(window, async move |me, cx| {
            let done = work.await;
            let _ = me.update_in(cx, |s, window, cx| {
                match done {
                    Ok(doc) => {
                        window.set_window_title(&format!("{name} - BetterMS"));
                        s.name = name;
                        s.slide = 0.0;
                        s.close_find(window, cx);
                        s.clear_shots(|_| false, window);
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
                                (s.meta, s.sheet, s.pages, s.note, s.text) = (None, None, Some(Arc::new(d)), None, [0; 2]);
                                (s.scroll, s.goal) = ([0.0; 2], [0.0; 2]);
                                s.slide = 0.3;
                                cx.notify();
                            }
                        }
                    }
                    Err(e) => { s.note = Some(e); cx.notify() }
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

    fn show(&mut self, sheet: Sheet, cx: &mut Context<Self>) {
        self.sheet = Some(Arc::new(sheet));
        self.note = None;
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
                Err(e) => { s.sheet = None; s.note = Some(e); cx.notify() }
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

    fn pick_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some("열기".into()) });
        cx.spawn_in(window, async move |me, cx| {
            if let Ok(Ok(Some(p))) = ask.await {
                let _ = me.update_in(cx, |s, window, cx| if let Some(p) = p.first() { s.open(p.to_string_lossy().into_owned(), window, cx) });
            }
        }).detach();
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
            "c" if m.control => { cx.write_to_clipboard(ClipboardItem::new_string(s.copy(self.norm()))); return cx.stop_propagation() }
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
            if let Some(i) = to {
                let p = &d.pages[i.min(d.pages.len() - 1)];
                self.scroll_to([x, p.y as f64 * self.zoom - ((self.room()[1] - p.h as f64 * self.zoom) / 2.0).max(8.0)]);
                cx.notify();
                return cx.stop_propagation();
            }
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

    /// 어디에 있든 통하는 키
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        match k {
            "o" if m.control => self.pick_file(window, cx),
            "f" if m.control => self.open_find(window, cx),
            "=" | "+" if m.control => self.set_zoom(self.zoom * 1.1, [0.0; 2], cx),
            "-" if m.control => self.set_zoom(self.zoom / 1.1, [0.0; 2], cx),
            "0" if m.control => self.set_zoom(1.0, [0.0; 2], cx),
            "pagedown" if m.control => self.next_tab(1, window, cx),
            "pageup" if m.control => self.next_tab(-1, window, cx),
            "enter" | "f3" if self.find.is_some() => self.go_hit(if m.shift { -1 } else { 1 }, cx),
            "escape" => self.close_find(window, cx),
            _ => return,
        }
        cx.stop_propagation();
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
        let Some(f) = &self.find else { return };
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
                s.go_hit(0, cx);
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

    fn button(&self, id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
        let (label, t) = (label.into(), self.theme());
        div().id(id).flex().flex_none().items_center().justify_center().h(px(28.0)).px(px(9.0)).rounded(px(8.0)).text_color(rgba(t.ink2)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x17)).text_color(rgba(t.ink))).aria_label(label.clone()).role(gpui::Role::Button).child(label)
    }

    fn title(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let icon = |id: &'static str, glyph: &'static str, area| {
            div().id(id).flex().items_center().justify_center().w(px(46.0)).h_full().font_family("Segoe MDL2 Assets").text_size(px(10.0)).hover(|s| if area == WindowControlArea::Close { s.bg(rgba(0xc42b1cff)).text_color(rgba(0xffffffff)) } else { s.bg(rgba(t.ink & !0xff | 0x17)) }).window_control_area(area).child(glyph)
        };
        let doc = div().flex().items_center().gap(px(8.0)).h(px(38.0)).px(px(14.0)).rounded_t(px(10.0)).bg(rgba(t.surface)).text_color(rgba(t.ink)).font_weight(FontWeight::SEMIBOLD).max_w(px(420.0))
            .child(div().flex_none().size(px(12.0)).rounded(px(3.0)).bg(rgba(t.accent))).child(div().truncate().child(self.name.clone()));
        div().flex().flex_none().items_end().h(px(44.0)).bg(rgba(t.bar))
            .child(self.button("home", "BetterMS").mb(px(8.0)).mx(px(6.0)).font_weight(FontWeight::BOLD).text_color(rgba(t.ink)).on_click(cx.listener(|s, _, w, cx| s.pick_file(w, cx))))
            .children((!self.name.is_empty()).then_some(doc))
            .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
            .children(cfg!(windows).then(|| div().flex().h_full().child(icon("min", "\u{e921}", WindowControlArea::Min)).child(icon("max", if window.is_maximized() { "\u{e923}" } else { "\u{e922}" }, WindowControlArea::Max)).child(icon("close", "\u{e8bb}", WindowControlArea::Close))))
    }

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
            let shot = shots.entry(k).or_insert(Shot { scale: 0.0, area, at: area, image: None, job: Task::ready(()) });
            if shot.scale == scale && shot.area == area || w < 0.5 || h < 0.5 { continue }
            (shot.scale, shot.area) = (scale, area);
            let (d, svg) = (d.clone(), cx.svg_renderer());
            // 두 변을 같은 비율로 줄여야 하는 것은 PDF뿐이다. SVG는 늘려서 맞춘다.
            let less = if d.pdf.is_some() && k & paper::SHARP == 0 { (BIG / (w.max(h) * scale)).min(1.0) } else { 1.0 };
            let n = [w, h].map(|n| gpui::DevicePixels((n * scale * less).round().clamp(1.0, if d.pdf.is_some() { 8192.0 } else { 4096.0 }) as i32));
            let work = cx.background_spawn(async move {
                let from = Instant::now(); let r = (|| {
                if let Some(p) = &d.pdf { return pdf::paint(p, (k & !paper::SHARP) as usize, area, n.map(|n| n.0 as u16)).map(Arc::new) }
                let tree = svg.parse_svg(d.svg(k).as_bytes()).ok()?;
                svg.render_parsed(&tree, gpui::SvgSize::ExactSize(size(n[0], n[1]))).ok()
                })(); probe::add(3, from); r
            });
            shot.job = cx.spawn_in(window, async move |me, cx| {
                let image = work.await;
                let _ = me.update_in(cx, |s, window, cx| {
                    // 그 사이에 다른 문서를 열었거나 배율이 바뀌었으면 이 일은 버려져 여기 오지 않는다.
                    if let Some(t) = s.shots.borrow_mut().get_mut(&k).filter(|_| image.is_some()) {
                        t.at = t.area;
                        if let Some(old) = std::mem::replace(&mut t.image, image) { let _ = window.drop_image(old); }
                    }
                    cx.notify();
                });
            });
        }
    }

    fn page_view(&mut self, d: &Arc<Doc>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.want_shots(d, window, cx);
        let (me, doc, sight, t, sel, hits, on, shots) = (cx.entity(), d.clone(), self.sight(), self.theme(), self.picked_text(), self.hits.clone(), self.hit, self.shots.clone());
        let slide = self.slide;
        let draw = canvas(move |b, _, cx| me.update(cx, |s, cx| if s.area != b { s.area = b; cx.notify() }), move |mut b, _, window, cx| {
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                b.origin.y += px((slide * 60.0) as f32);
                let from = Instant::now();
                paper::paint(&doc, sight, t, sel, &hits, on, &shots.borrow(), b, window, cx);
                probe::add(2, from);
            });
        });
        self.stage(draw, cx).bg(rgba(self.theme().desk))
    }

    fn sheet_view(&self, s: &Arc<Sheet>, cx: &mut Context<Self>) -> Div {
        let (me, sheet, f, hits) = (cx.entity(), s.clone(), self.frame(), self.hits.clone());
        let slide = self.slide;
        let draw = canvas(move |b, _, cx| me.update(cx, |s, _| s.area = b), move |mut b, _, window, cx| {
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                b.origin.x += px((slide * 34.0) as f32);
                grid::paint(&sheet, f, &hits, b, window, cx);
            });
        });
        self.stage(draw, cx).bg(rgba(0xffffffff))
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
                .on_mouse_down(MouseButton::Left, cx.listener(Self::down)))
            .children(bar(0)).children(bar(1))
            .children(self.find.as_ref().map(|f| self.find_box(f, cx)))
    }

    fn empty(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        let busy = self.note.as_deref().is_some_and(|n| n.ends_with("여는 중"));
        div().flex().flex_1().flex_col().items_center().justify_center().gap(px(14.0))
            .child(div().text_size(px(20.0)).font_weight(FontWeight::BOLD).child(self.note.clone().unwrap_or("엑셀, CSV, Word, 한글, PowerPoint, PDF 파일을 여기에 놓으세요".into())))
            .children((!busy).then(|| self.button("open", "파일 열기").h(px(36.0)).px(px(18.0)).bg(rgba(t.accent)).text_color(rgba(0xffffffff)).hover(|s| s.bg(rgba(0x0b6039ff)).text_color(rgba(0xffffffff))).on_click(cx.listener(|s, _, w, cx| s.pick_file(w, cx)))))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        probe::N[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if self.tick() { window.request_animation_frame() }
        let t = self.theme();
        let root = div().id("root").size_full().flex().flex_col().bg(rgba(t.desk)).font_family(FONT).text_size(px(14.0)).text_color(rgba(t.ink))
            .on_key_down(cx.listener(Self::key))
            .on_drop(cx.listener(|s, p: &ExternalPaths, w, cx| if let Some(p) = p.paths().first() { s.open(p.to_string_lossy().into_owned(), w, cx) }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.drag != Drag::None && e.pressed_button == Some(MouseButton::Left) { s.moved(s.local(e.position), cx) }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, cx| { s.drag = Drag::None; cx.notify() }))
            .child(self.title(window, cx));
        // 열려 있는 문서 위에서 다른 파일을 여는 중이거나 실패했으면 띠로 알린다.
        let note = self.note.clone().map(|n| div().flex_none().px(px(14.0)).py(px(6.0)).bg(rgba(t.pick)).child(n));
        match (self.sheet.clone(), self.pages.clone()) {
            (Some(s), _) => root.child(self.formula(&s)).children(note).child(self.sheet_view(&s, cx)).child(self.foot(cx)),
            (_, Some(d)) => root.children(note).child(self.page_view(&d, window, cx)).child(self.foot(cx)),
            _ => root.child(self.empty(cx)),
        }
    }
}

fn main() {
    probe::start();
    gpui_platform::application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { cx.quit() }).detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.0), px(820.0)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("BetterMS".into()), appears_transparent: true, traffic_light_position: None }),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            let shell = cx.new(|cx| Shell::new(window, cx));
            if let Some(p) = std::env::args().nth(1) { shell.update(cx, |s, cx| s.open(p, window, cx)) }
            shell
        }).detach();
        cx.activate(true);
    });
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
