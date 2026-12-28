//! 발표: 청중에게 보이는 화면과 발표자 보기, 슬라이드 고르기

use super::*;
use crate::over::{Done, Menu};
use crate::page::talk::{aim, beyond, ease, Pose, Talk, HERE};
use super::player::{Do, Fail, Place, Player};
use crate::page::{Film, Goal, Pin};
use crate::icon;
use gpui::{anchored, deferred, point, uniform_list, AnyWindowHandle, CursorStyle, LineCap, LineJoin, PathBuilder, PathStyle, ScrollStrategy, StrokeOptions, UniformListScrollHandle, WindowControlArea};
use std::ops::Range;

pub type Shots = Rc<RefCell<HashMap<u32, Shot>>>;
/// 왼쪽, 위, 너비, 높이
type Area = [f32; 4];

pub(super) const BACK: u32 = 0x1b1e24ff;
const DESK: u32 = 0x14161aff;
pub(super) const PALE: u32 = 0xe6e9eeff;
const SOFT: u32 = 0xc0c7d1ff;
pub(super) const EDGE: u32 = 0xffffff26;
const LIT: u32 = 0xffb27aff;
const INKS: [(&str, u32); 5] = [("빨강", 0xe5252aff), ("파랑", 0x1f6febff), ("노랑", 0xffd21fff), ("검정", 0x111111ff), ("흰색", 0xffffffff)];
/// 지우개가 닿는 거리(슬라이드의 px)
const NEAR: f32 = 14.0;
pub const KEYS: [(&str, &str); 16] = [
    ("Enter · Space · →", "다음"), ("Backspace · ←", "이전"), ("숫자 Enter", "그 번호의 슬라이드로 (숨긴 슬라이드도)"), ("Home · End", "처음 · 마지막 슬라이드"),
    ("G", "슬라이드 고르기"), ("B 또는 .", "검은 화면"), ("W 또는 ,", "흰 화면"), ("Alt+P", "영상·소리 재생과 멈춤"), ("Ctrl+휠", "확대와 축소 (+와 −도), 끌어서 옮기기"),
    ("L 또는 길게 누르기", "레이저 포인터"), ("P", "펜"), ("Ctrl+E", "지우개"), ("E", "모두 지우기"), ("Ctrl+Z", "마지막 선 지우기"), ("F11", "전체 화면"), ("Esc", "끝내기"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Veil { No, Black, White, Over }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool { No, Dot, Pen, Rub }

/// 그은 선. 자리는 슬라이드의 px이다.
struct Stroke { p: Vec<[f32; 2]>, color: u32 }

/// 넘어가는 중인 앞 슬라이드
struct Turn { from: usize, n: Option<usize>, /** 새 슬라이드가 들어오는 쪽. 없으면 겹쳐 바꾼다. */ way: Option<[f32; 2]>, how: How, /** 덮은 것을 도로 걷는다. */ back: bool, at: Instant }
/// 옛 슬라이드를 밀어내는지, 그 위에 덮는지, 닦아 내는지
#[derive(Clone, Copy, PartialEq, Debug)]
enum How { Push, Over, Wipe }
impl Turn { fn long(&self) -> f32 { if self.way.is_some() { 420.0 } else { 220.0 } } }

/// 발표가 끝났다.
pub struct End;
impl EventEmitter<End> for Show {}

pub struct Show {
    pub doc: Arc<Doc>,
    pub at: usize,
    /// 지난 단계 수
    pub n: usize,
    was: usize,
    pub veil: Veil,
    tool: Tool,
    typed: String,
    tell: Option<(String, Task<()>)>,
    ink: HashMap<usize, Vec<Stroke>>,
    color: u32,
    /// 배율과, 슬라이드의 왼쪽 위가 옮겨진 만큼
    zoom: (f32, [f32; 2]),
    /// 단계가 움직이기 시작한 때와 그 전에 기다릴 시간
    run: Option<(Instant, f32)>,
    turn: Option<Turn>,
    /// 처음 넘긴 때
    since: Option<Instant>,
    mouse: Point<Pixels>,
    from: Option<Point<Pixels>>,
    /// 끌거나 길게 눌러, 떼어도 넘기지 않는다.
    mute: bool,
    held: Option<Task<()>>,
    /// 길게 눌러 켠 레이저. 떼면 꺼진다.
    beam: bool,
    awake: bool,
    over: bool,
    idle: Task<()>,
    wheel: Instant,
    tiles: Option<Entity<Tiles>>,
    help: bool,
    menu: Option<Entity<Menu>>,
    shots: Shots,
    player: Entity<Player>,
    /// 영상과 소리를 저절로 트는 때를 기다린다.
    cue: Vec<Task<()>>,
    pub focus: FocusHandle,
    /// 발표자 보기와 함께일 때 청중에게 보이는 창
    pub window: Option<AnyWindowHandle>,
    /// 청중의 화면을 이미 채우고 있다.
    fixed: bool,
    calm: bool,
}
impl Drop for Show { fn drop(&mut self) { crate::os::awake(false) } }

fn stepped(cx: &gpui::App) -> bool { cx.try_global::<Prefs>().is_none_or(|p| p.stepped) }
/// 상자 안에 다 보이게 놓은 자리
fn fit(d: &Doc, i: usize, [x, y, w, h]: Area) -> Area {
    let p = &d.pages[i];
    let z = (w / p.w).min(h / p.h);
    [x + (w - p.w * z) / 2.0, y + (h - p.h * z) / 2.0, p.w * z, p.h * z]
}
fn abs(d: Div, [x, y, w, h]: Area) -> Div { d.absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)) }

/// 슬라이드 한 장. `n`은 지난 단계 수이고 없으면 모두 보인다. `ms`는 마지막 단계가 흐른 시간이다.
pub fn slide(d: &Arc<Doc>, i: usize, n: Option<usize>, ms: Option<f32>, area: Area, shots: &Shots) -> Div {
    let (p, t) = (&d.pages[i], d.talk.get(i));
    let mut runs: Vec<(f32, Vec<(usize, Pose)>)> = vec![];
    for (k, s) in p.slices.iter().enumerate().filter(|s| s.1.body || t.is_none()) {
        let o = n.zip(t).map_or(HERE, |(n, t)| t.pose(s.who, n, ms));
        if o.ink <= 0.0 { continue }
        match runs.last_mut() { Some(r) if r.0 == o.ink => r.1.push((k, o)), _ => runs.push((o.ink, vec![(k, o)])) }
    }
    let theme = theme("pptx", false);
    let theme = Theme { tone: Tone::White, ..theme };
    abs(div(), area).overflow_hidden().bg(rgba(0xffffffff)).children(runs.into_iter().map(|(ink, l)| {
        let (d, shots) = (d.clone(), shots.clone());
        div().absolute().inset_0().opacity(ink).child(canvas(|_, _, _| (), move |b, _, window, _| {
            let (p, shots, sf) = (&d.pages[i], shots.borrow(), window.scale_factor());
            let (w, h, z) = (f32::from(b.size.width), f32::from(b.size.height), f32::from(b.size.width) / p.w);
            let snap = |v: f32| (v * sf).round() / sf;
            for (k, o) in &l {
                let s = &p.slices[*k];
                let (mut left, mut top, mut z) = (f32::from(b.origin.x) + o.at[0] * w, f32::from(b.origin.y) + o.at[1] * h, z);
                if (o.big, o.cut) == (HERE.big, HERE.cut) { paper::slice(&d, s, [snap(left), snap(top)], z, theme, ([0; 2], &[], 0, &[]), &shots, b, window); continue }
                let Some([l, t, r, e]) = d.hull(i, |w| w == s.who || d.talk[i].mates(s.who, o.of, w)) else { continue };
                (left, top) = (left + (l + r) / 2.0 * z * (1.0 - o.big), top + (t + e) / 2.0 * z * (1.0 - o.big));
                z *= o.big;
                let (tall, wide) = ((e - t) * z, (r - l) * z);
                let at = Bounds::from_corners(point(px(left + l * z + o.cut[3] * wide), px(top + t * z + o.cut[0] * tall)), point(px(left + r * z - o.cut[1] * wide), px(top + e * z - o.cut[2] * tall)));
                let mask = (o.cut != HERE.cut).then_some(gpui::ContentMask { bounds: at });
                window.with_content_mask(mask, |window| paper::slice(&d, s, [left, top], z, theme, ([0; 2], &[], 0, &[]), &shots, b, window));
            }
        }).size_full())
    }))
}

/// 쪽의 그림을 뒤에서 그려 둔다. `big`보다 긴 변은 줄인다.
pub fn want<T: 'static>(shots: &Shots, d: &Arc<Doc>, i: usize, scale: f32, big: f32, tone: Tone, window: &mut Window, cx: &mut Context<T>) {
    for (k, [w, h]) in d.pics(vec![i]).collect::<Vec<_>>() {
        let (mut l, area) = (shots.borrow_mut(), [0.0, 0.0, w, h]);
        let shot = l.entry(k).or_insert(Shot { scale: 0.0, area, at: area, image: None, frame: 0, parts: vec![], job: Task::ready(()) });
        if shot.scale == scale || w < 0.5 || h < 0.5 { continue }
        shot.scale = scale;
        let (d, svg, shots) = (d.clone(), cx.svg_renderer(), shots.clone());
        let n = [w, h].map(|n| gpui::DevicePixels((n * scale).round().clamp(1.0, big) as i32));
        let work = cx.background_spawn(async move { shoot(&d, k, area, n, scale, tone, &svg) });
        shot.job = cx.spawn_in(window, async move |me, cx| {
            let image = work.await;
            let _ = me.update_in(cx, |_, window, cx| {
                if let (Some(t), Some((image, parts))) = (shots.borrow_mut().get_mut(&k), image) { t.parts = parts; if let Some(old) = t.image.replace(image) { let _ = window.drop_image(old); } }
                cx.notify();
            });
        });
    }
}
/// 이 쪽들에 쓰는 그림만 남긴다.
fn only(shots: &Shots, d: &Doc, pages: Vec<usize>, window: &mut Window) {
    let on: std::collections::HashSet<u32> = d.pics(pages).map(|p| p.0).collect();
    sweep(shots, |k| on.contains(&k), window);
}

/// 어두운 막대에 놓는 단추
pub(super) fn tool(id: &'static str, name: &'static str, on: bool, text: &'static str, tall: f32) -> Stateful<Div> {
    let ink = if on { BACK } else { PALE };
    div().id(id).flex().flex_none().items_center().justify_center().gap(px(6.0)).min_w(px(36.0)).h(px(tall)).px(px(10.0)).rounded(px(8.0)).text_color(rgba(ink)).when(on, |d| d.bg(rgba(PALE))).when(!on, |d| d.hover(|s| s.bg(rgba(0xffffff1f))))
        .role(gpui::Role::Button).aria_label(name).tooltip(move |_, cx| cx.new(|_| crate::Tip(name.into(), theme("pptx", true))).into())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children((!id.starts_with('=')).then(|| icon::line(match id { "prev" => "left", "next" => "right", "end" => "x", i => i }, ink, 16.0))).children((!text.is_empty()).then_some(text))
}
fn gap() -> Div { div().flex_none().w(px(1.0)).h(px(20.0)).mx(px(5.0)).bg(rgba(0xffffff2e)) }
fn bar() -> Div { div().flex().flex_none().items_center().gap(px(2.0)).p(px(5.0)).rounded(px(12.0)).bg(rgba(BACK)).border_1().border_color(rgba(EDGE)).text_size(px(14.0)).text_color(rgba(PALE)).shadow_lg() }

/// 누른 키의 이름. 한글 자판으로 눌러도 같은 자리의 글쇠로 본다.
fn named(e: &gpui::Keystroke) -> String {
    let key = match e.key.as_str() { "ㅎ" => "g", "ㅠ" => "b", "ㅈ" => "w", "ㅣ" => "l", "ㅔ" => "p", "ㄷ" => "e", k => k };
    crate::cmd::combo(&gpui::Keystroke { key: key.into(), ..e.clone() })
}

impl Show {
    pub fn new(doc: Arc<Doc>, at: usize, fixed: bool, cx: &mut Context<Self>) -> Show {
        crate::os::awake(true);
        let n = if stepped(cx) { doc.talk[at].floor() } else { 0 };
        let now = Instant::now();
        // 처음부터 저절로 시작하는 단계는 곧바로 움직인다.
        let run = (n == 1 && !cx.reduce_motion()).then_some((now, 250.0));
        let player = cx.new(|cx| Player::new(false, cx));
        cx.subscribe(&player, |s: &mut Show, _, f: &Fail, cx| s.say(format!("이 {} 여기서 재생할 수 없습니다", if f.0 { "소리는" } else { "영상은" }), cx)).detach();
        let mut s = Show { player, cue: vec![], doc, at, n, was: at, veil: Veil::No, tool: Tool::No, typed: String::new(), tell: None, ink: HashMap::new(), color: INKS[0].1, zoom: (1.0, [0.0; 2]), run, turn: None, since: None, mouse: Point::default(), from: None, mute: false, held: None, beam: false, awake: false, over: false, idle: Task::ready(()), wheel: now, tiles: None, help: false, menu: None, shots: Default::default(), focus: cx.focus_handle(), window: None, fixed, calm: cx.reduce_motion() };
        if n == 1 { s.cue(cx) }
        s
    }
    fn talk(&self) -> &Talk { &self.doc.talk[self.at] }
    fn steps(&self, cx: &gpui::App) -> usize { if stepped(cx) { self.talk().steps.len() } else { 0 } }
    fn floor(&self, cx: &gpui::App) -> usize { if stepped(cx) { self.talk().floor() } else { 0 } }

    /// 창에 올려 둔 그림을 내린다.
    pub fn rest(&self, window: &mut Window) { sweep(&self.shots, |_| false, window) }
    /// 발표하는 동안 파일이 바뀌었다. 보던 자리를 지킨다.
    pub fn swap(&mut self, doc: Arc<Doc>, window: &mut Window, cx: &mut Context<Self>) {
        if Arc::ptr_eq(&self.doc, &doc) || doc.talk.is_empty() { return }
        sweep(&self.shots, |_| false, window);
        self.doc = doc;
        self.hush(cx);
        (self.turn, self.run, self.tiles) = (None, None, None);
        self.at = self.at.min(self.doc.pages.len() - 1);
        self.was = self.was.min(self.doc.pages.len() - 1);
        self.n = self.n.min(self.steps(cx)).max(self.floor(cx));
        cx.notify();
    }

    pub fn go(&mut self, i: usize, by: i32, done: bool, cx: &mut Context<Self>) {
        if i >= self.doc.talk.len() { return }
        self.since.get_or_insert_with(Instant::now);
        let (old, n) = (self.at, stepped(cx).then_some(self.n));
        self.veil = Veil::No;
        if i != old { self.was = old }
        self.at = i;
        self.hush(cx);
        self.n = if done { self.steps(cx) } else { self.floor(cx) };
        self.zoom = (1.0, [0.0; 2]);
        let now = Instant::now();
        // 문서에 전환이 없으면 짧게 겹쳐 바꾼다. 뒤로 갈 때는 온 길을 되밟는다.
        let kind = match by { 0 => "", 1.. => self.doc.talk[i].trans.as_str(), _ => self.doc.talk[old].trans.as_str() };
        let how = if kind.starts_with("over") { How::Over } else if kind.starts_with("wipe") { How::Wipe } else { How::Push };
        let way = kind.split_once('-').map(|d| match d.1 { "r" => [-1.0, 0.0], "u" => [0.0, 1.0], "d" => [0.0, -1.0], _ => [1.0, 0.0] }.map(|n: f32| if by < 0 && how == How::Push { -n } else { n }));
        self.turn = (i != old && kind != "cut" && !self.calm).then_some(Turn { from: old, n, way, how, back: by < 0, at: now });
        self.run = (by >= 0 && self.n == 1 && self.floor(cx) == 1 && !self.calm).then_some((now, if self.turn.is_some() { 250.0 } else { 0.0 }));
        if by >= 0 && !done && self.n == 1 { self.cue(cx) }
        cx.notify();
    }

    pub fn step(&mut self, by: i32, cx: &mut Context<Self>) {
        cx.notify();
        // 가린 화면에서는 가리개만 걷는다.
        if self.veil != Veil::No { if self.veil == Veil::Over && by > 0 { cx.emit(End) } else { self.veil = Veil::No } return }
        let n = self.n as i32 + by;
        if n >= self.floor(cx) as i32 && n <= self.steps(cx) as i32 {
            self.since.get_or_insert_with(Instant::now);
            self.n = n as usize;
            self.turn = None;
            self.run = (by > 0 && !self.calm).then(|| (Instant::now(), 0.0));
            if by > 0 { self.cue(cx) }
            return;
        }
        match beyond(&self.doc.talk, self.at, by) {
            Some(i) => self.go(i, by, by < 0, cx),
            // 마지막에서 한 번 더 눌러도 창이 드러나지 않는다.
            None => if by > 0 { self.veil = Veil::Over; self.cue.clear(); self.player.update(cx, |p, cx| p.pause(cx)) },
        }
    }

    /// 이 슬라이드의 영상과 소리
    fn films(&self) -> impl Iterator<Item = (u32, &Arc<Film>)> { self.talk().hot.iter().filter_map(|h| match &h.2 { Goal::Play(f) => Some((h.0, f)), _ => None }) }
    /// 영상과 소리를 치운다. 슬라이드를 떠날 때 부른다.
    fn hush(&mut self, cx: &mut Context<Self>) { self.cue.clear(); self.player.update(cx, |p, cx| p.clear(cx)) }
    /// 방금 지난 단계가 영상과 소리에 시키는 일을 한다.
    fn cue(&mut self, cx: &mut Context<Self>) {
        let t = self.talk();
        let l: Vec<_> = t.steps.get(self.n.wrapping_sub(1)).into_iter().flatten().filter_map(|f| Some((f, match f.act.as_str() { "play" => Do::Play, "stop" => Do::Stop, "toggle" => Do::Toggle, _ => return None })))
            .flat_map(|(f, what)| self.films().filter(|(who, _)| t.pieces.get((*who as usize).wrapping_sub(1)).is_some_and(|p| p.boxes.last() == Some(&f.s))).map(move |(_, m)| (f.at, what, m.clone()))).collect();
        for (wait, what, film) in l {
            self.cue.push(cx.spawn(async move |me, cx| {
                if wait > 0.0 { cx.background_executor().timer(Duration::from_millis(wait as u64)).await }
                let _ = me.update(cx, |s, cx| s.player.update(cx, |p, cx| p.run(film.key, &film, what, cx)));
            }));
        }
    }

    /// 링크를 따라간다.
    fn follow(&mut self, g: Goal, cx: &mut Context<Self>) {
        match g {
            Goal::Show(go) => match aim(&self.doc.talk, &go, self.at, self.was) {
                None => cx.emit(End),
                Some(Some(i)) => self.go(i, match go.as_str() { "next" => 1, "prev" => -1, _ => 0 }, false, cx),
                Some(None) => self.say("이 링크가 가리키는 슬라이드가 없습니다".into(), cx),
            },
            Goal::Url(u) => if !crate::os::browse(&u, cx) { self.say("이 링크는 열 수 없습니다".into(), cx) },
            Goal::Play(f) => self.player.update(cx, |p, cx| p.run(f.key, &f, Do::Toggle, cx)),
            _ => self.step(1, cx),
        }
    }

    fn say(&mut self, s: String, cx: &mut Context<Self>) {
        self.tell = (!s.is_empty()).then(|| (s, cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(3500)).await;
            let _ = me.update(cx, |s, cx| { s.typed.clear(); s.tell = None; cx.notify() });
        })));
        cx.notify();
    }

    // ── 누르기와 끌기 ──

    fn toggle(&mut self, t: Tool, cx: &mut Context<Self>) { self.tool = if self.tool == t { Tool::No } else { t }; cx.notify() }
    fn cover(&mut self, v: Veil, cx: &mut Context<Self>) { self.veil = if self.veil == v { Veil::No } else { v }; cx.notify() }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tiles.take().is_some() { self.focus.focus(window, cx); return cx.notify() }
        let t = cx.new(|cx| Tiles::new(self.doc.clone(), self.at, window, cx));
        t.read(cx).focus.clone().focus(window, cx);
        cx.subscribe_in(&t, window, |s, _, e: &Pick, w, cx| { s.tiles = None; s.focus.focus(w, cx); if let Some(i) = e.0 { s.go(i, 0, false, cx) } cx.notify() }).detach();
        self.tiles = Some(t);
        cx.notify();
    }

    /// 발표자 보기에서 누른 키도 여기로 온다. 쓰지 않는 키면 거짓.
    pub fn press(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() {
            if self.typed.len() >= 4 { self.typed.remove(0); }
            self.typed += k;
            self.say(format!("{}번 슬라이드로 가려면 Enter", self.typed), cx);
            return true;
        }
        if k == "enter" && !self.typed.is_empty() {
            let n: usize = std::mem::take(&mut self.typed).parse().unwrap_or(0);
            let all = self.doc.pages.len();
            self.say(if (1..=all).contains(&n) { String::new() } else { format!("{all}번까지 있습니다") }, cx);
            self.go(n.wrapping_sub(1), 0, false, cx);
            return true;
        }
        if !self.typed.is_empty() && k != "escape" { self.typed.clear(); self.tell = None }
        let l = &self.doc.talk;
        match k.to_lowercase().as_str() {
            "right" | "down" | "pagedown" | "space" | "enter" => self.step(1, cx),
            "left" | "up" | "pageup" | "backspace" | "shift+space" => self.step(-1, cx),
            "home" => if let Some(Some(i)) = aim(l, "first", self.at, 0) { self.go(i, 0, false, cx) },
            "end" => if let Some(Some(i)) = aim(l, "last", self.at, 0) { self.go(i, 0, false, cx) },
            "g" => self.pick(window, cx),
            "b" | "." => self.cover(Veil::Black, cx),
            "w" | "," => self.cover(Veil::White, cx),
            "l" | "ctrl+l" => self.toggle(Tool::Dot, cx),
            "alt+p" => { let f = self.films().next().map(|f| f.1.clone()); if let Some(f) = f { self.follow(Goal::Play(f), cx) } }
            "p" | "ctrl+p" => self.toggle(Tool::Pen, cx),
            "ctrl+e" => self.toggle(Tool::Rub, cx),
            "e" => { self.ink.remove(&self.at); }
            "ctrl+z" => { self.ink.get_mut(&self.at).and_then(Vec::pop); }
            "=" | "+" | "shift+=" | "shift++" | "ctrl+=" | "ctrl++" | "ctrl+shift+=" | "ctrl+shift++" => self.scale(1.25, None, window),
            "-" | "ctrl+-" => self.scale(0.8, None, window),
            "ctrl+0" => self.zoom = (1.0, [0.0; 2]),
            // 발표자 보기와 함께면 창이 이미 청중 화면을 채우고 있다. 풀면 슬라이드가 그 화면을 떠난다.
            "f11" => if !self.fixed { window.toggle_fullscreen() },
            "f1" | "?" | "shift+/" | "shift+?" => { self.help = !self.help; cx.notify() }
            "f5" | "shift+f5" | "alt+f5" => {}
            "escape" => {
                if !self.typed.is_empty() { self.typed.clear(); self.tell = None }
                else if self.help { self.help = false }
                else if self.tiles.is_some() { self.pick(window, cx) }
                else if self.zoom.0 > 1.0 { self.zoom = (1.0, [0.0; 2]) }
                else if self.tool != Tool::No { self.tool = Tool::No }
                else if !matches!(self.veil, Veil::No | Veil::Over) { self.veil = Veil::No }
                else { cx.emit(End) }
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) { if self.press(&named(&e.keystroke), window, cx) { cx.stop_propagation() } }

    fn room(window: &Window) -> Area { let s = window.viewport_size(); [0.0, 0.0, f32::from(s.width), f32::from(s.height)] }
    /// 확대하지 않은 자리와 지금 자리
    fn places(&self, window: &Window) -> [Area; 2] {
        let a = fit(&self.doc, self.at, Self::room(window));
        let (k, [x, y]) = self.zoom;
        [a, [a[0] + x, a[1] + y, a[2] * k, a[3] * k]]
    }
    /// `about`은 그대로 있어야 할 화면의 자리
    fn scale(&mut self, by: f32, about: Option<Point<Pixels>>, window: &Window) {
        let ([x, y, w, h], room, (k, o)) = (self.places(window)[0], Self::room(window), self.zoom);
        let p = about.map_or([room[2] / 2.0, room[3] / 2.0], |p| [f32::from(p.x), f32::from(p.y)]);
        let mut to = (k * by).clamp(1.0, 8.0);
        if to < 1.02 { to = 1.0 }
        self.zoom = (to, bound([0, 1].map(|i| { let q = p[i] - [x, y][i]; q - (q - o[i]) * to / k }), to, [w, h]));
    }
    /// 화면 자리를 슬라이드의 자리로
    fn inside(&self, p: Point<Pixels>, window: &Window) -> [f32; 2] {
        let [x, y, w, _] = self.places(window)[1];
        let z = w / self.doc.pages[self.at].w;
        [(f32::from(p.x) - x) / z, (f32::from(p.y) - y) / z]
    }
    fn rub(&mut self, q: [f32; 2]) { if let Some(l) = self.ink.get_mut(&self.at) { l.retain(|s| !touches(&s.p, q)) } }

    fn wake(&mut self, cx: &mut Context<Self>) {
        if !self.awake { self.awake = true; cx.notify() }
        self.idle = cx.spawn(async move |me, cx| {
            // 막대 위에 있는 동안은 숨기지 않는다.
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let Ok(over) = me.update(cx, |s, cx| { if !s.over { s.awake = false; crate::os::hide_mouse(); cx.notify() } s.over }) else { return };
                if !over { return }
            }
        });
    }

    fn down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if self.help { self.help = false; self.mute = true; return cx.notify() }
        self.mute = false;
        self.mouse = e.position;
        self.from = Some(e.position);
        // 가린 화면에서는 긋거나 지우는 것이 보이지 않는다.
        if self.veil != Veil::No { return }
        let q = self.inside(e.position, window);
        match self.tool {
            Tool::Pen => { let color = self.color; self.ink.entry(self.at).or_default().push(Stroke { p: vec![q], color }) }
            Tool::Rub => self.rub(q),
            Tool::No if self.zoom.0 == 1.0 => self.held = Some(cx.spawn(async move |me, cx| {
                cx.background_executor().timer(Duration::from_millis(350)).await;
                let _ = me.update(cx, |s, cx| { (s.mute, s.beam, s.tool) = (true, true, Tool::Dot); cx.notify() });
            })),
            _ => {}
        }
        cx.notify();
    }
    fn moved(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let far = e.position != self.mouse;
        self.mouse = e.position;
        let held = e.pressed_button == Some(MouseButton::Left);
        if held && self.from.is_none() { return }
        if self.tool == Tool::Dot { crate::os::hide_mouse(); cx.notify() }
        if far && !(held && self.tool == Tool::Pen) { self.wake(cx) }
        let Some(from) = self.from.filter(|_| held && self.veil == Veil::No) else { return };
        match self.tool {
            Tool::Pen => { let q = self.inside(e.position, window); if let Some(s) = self.ink.get_mut(&self.at).and_then(|l| l.last_mut()) { s.p.push(q) } }
            Tool::Rub => { let q = self.inside(e.position, window); self.rub(q) }
            Tool::No if self.zoom.0 > 1.0 => {
                let ([_, _, w, h], (k, o), d) = (self.places(window)[0], self.zoom, e.position - from);
                self.zoom = (k, bound([o[0] + f32::from(d.x), o[1] + f32::from(d.y)], k, [w, h]));
                (self.from, self.mute) = (Some(e.position), true);
            }
            // 조금 움직인 것은 누른 것으로 본다.
            _ => return,
        }
        cx.notify();
    }
    fn up(&mut self, e: &gpui::MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.held = None;
        if std::mem::take(&mut self.beam) { self.tool = Tool::No; cx.notify() }
        if self.from.take().is_none() || self.mute || matches!(self.tool, Tool::Pen | Tool::Rub) { return }
        if let Some(g) = self.link(e.position, window, cx) { return self.follow(g, cx) }
        if self.zoom.0 == 1.0 { self.step(1, cx) }
    }
    fn link(&self, p: Point<Pixels>, window: &Window, cx: &gpui::App) -> Option<Goal> {
        if self.veil != Veil::No { return None }
        let (d, t, page, q) = (&self.doc, self.talk(), &self.doc.pages[self.at], self.inside(p, window));
        let n = stepped(cx).then_some(self.n);
        let place = |who: u32| { let o = n.map_or(HERE, |n| t.pose(who, n, None)); (o.ink > 0.0).then_some([q[0] - o.at[0] * page.w, q[1] - o.at[1] * page.h]) };
        let text = d.letter(self.at, place).and_then(|at| d.pinned(at).find_map(|p| match &p.1 { Pin::Link(g) => Some(g.clone()), _ => None }));
        text.or_else(|| t.hot.iter().rev().find(|(who, r, g)| *g != Goal::App && place(*who).is_some_and(|q| (r[0]..r[2]).contains(&q[0]) && (r[1]..r[3]).contains(&q[1]))).map(|h| h.2.clone()))
    }
    fn wheel(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (dy, notch) = match e.delta { ScrollDelta::Pixels(p) => (f32::from(p.y), false), ScrollDelta::Lines(p) => (p.y, true) };
        if ctrl(e.modifiers) { self.scale(if notch { 1.2f32.powf(dy.signum()) } else { (dy * 0.01).exp() }, Some(e.position), window); return cx.notify() }
        // 터치패드는 손을 뗀 뒤에도 한동안 움직임을 보낸다. 끊기지 않고 이어지는 동안은 한 번으로 친다.
        let fresh = self.wheel.elapsed() > Duration::from_millis(if notch { 350 } else { 150 });
        if !notch || fresh { self.wheel = Instant::now() }
        if fresh && (notch && dy != 0.0 || dy.abs() > 3.0) { self.step(if dy < 0.0 { 1 } else { -1 }, cx) }
    }
    fn pinch(&mut self, e: &PinchEvent, window: &mut Window, cx: &mut Context<Self>) { self.scale(e.delta.exp(), Some(e.position), window); cx.notify() }
    fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        let one = |name: &'static str, key: &'static str, k: &'static str| Cmd::new(name, key, act(&me, move |s: &mut Show, w, cx| { s.press(k, w, cx); }));
        let l = vec![one("다음", "PageDown", "pagedown"), one("이전", "PageUp", "pageup"), one("슬라이드 고르기", "G", "g"), Cmd::line(), one("레이저 포인터", "L", "l").on(self.tool == Tool::Dot), one("펜", "P", "p").on(self.tool == Tool::Pen), one("영상·소리 재생과 멈춤", "Alt+P", "alt+p").off(self.films().next().is_none()), one("검은 화면", "B", "b").on(self.veil == Veil::Black), Cmd::line(), one("단축키", "F1", "f1"), Cmd::new("발표 끝내기", "Escape", act(&me, |_, _, cx| cx.emit(End)))];
        let m = cx.new(|cx| Menu::new(l, e.position, theme("pptx", true), cx));
        m.read(cx).focus.clone().focus(window, cx);
        cx.subscribe_in(&m, window, |s, _, _: &Done, w, cx| { s.menu = None; s.focus.focus(w, cx); cx.notify() }).detach();
        self.menu = Some(m);
        self.from = None;
        cx.notify();
    }

    // ── 그리기 ──

    /// 움직임이 끝났으면 치운다. 아직 움직이면 참.
    fn tick(&mut self) -> bool {
        let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
        self.turn.take_if(|t| ms(t.at) >= t.long());
        let long = self.doc.talk[self.at].long(self.n.wrapping_sub(1));
        self.run.take_if(|r| ms(r.0) - r.1 >= long);
        self.turn.is_some() || self.run.is_some()
    }

    fn tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let press = |k: &'static str| cx.listener(move |s: &mut Show, _: &gpui::ClickEvent, w, cx| { s.press(k, w, cx); });
        let on = stepped(cx);
        let tray = matches!(self.tool, Tool::Pen | Tool::Rub).then(|| bar()
            .children(INKS.iter().map(|(name, c)| tool("=ink", name, false, "", 36.0).id(*name).px_0().when(self.tool == Tool::Pen && self.color == *c, |d| d.bg(rgba(0xffffff33)).border_2().border_color(rgba(PALE)))
                .child(div().size(px(18.0)).rounded_full().bg(rgba(*c)).border_1().border_color(rgba(0xffffff80))).on_click(cx.listener(move |s, _, _, cx| { (s.color, s.tool) = (*c, Tool::Pen); cx.notify() }))))
            .child(gap()).child(tool("rub", if MAC { "지우개 (⌘E)" } else { "지우개 (Ctrl+E)" }, self.tool == Tool::Rub, "", 36.0).on_click(press("ctrl+e"))).child(tool("=wipe", "이 슬라이드의 선 모두 지우기 (E)", false, "모두 지우기", 36.0).on_click(press("e"))));
        let steps = self.doc.talk.iter().any(|t| !t.steps.is_empty()).then(|| tool("=steps", "누를 때마다 하나씩 보입니다. 끄면 처음부터 모두 보입니다.", false, "", 36.0)
            .child(div().flex().items_center().justify_center().size(px(14.0)).rounded(px(4.0)).border_1().border_color(rgba(SOFT)).when(on, |d| d.bg(rgba(PALE)).child(icon::line("check", BACK, 11.0)))).child("단계별로 보이기")
            .on_click(cx.listener(|s, _, _, cx| { crate::prefs::change(cx, |p| p.stepped = !p.stepped); (s.run, s.turn) = (None, None); s.n = s.steps(cx); cx.notify() })));
        let main = bar().child(tool("prev", "이전", false, "", 36.0).on_click(press("pageup")))
            .child(div().min_w(px(62.0)).text_center().child(format!("{} / {}", self.at + 1, self.doc.pages.len())))
            .child(tool("next", "다음", false, "", 36.0).on_click(press("pagedown"))).child(gap())
            .child(tool("all", "슬라이드 고르기 (G)", false, "", 36.0).on_click(press("g"))).child(tool("dot", "레이저 포인터 (L)", self.tool == Tool::Dot, "", 36.0).on_click(press("l")))
            .child(tool("pen", "펜 (P)", self.tool == Tool::Pen, "", 36.0).on_click(press("p"))).child(tool("dark", "검은 화면 (B)", self.veil == Veil::Black, "", 36.0).on_click(press("b"))).children(steps).child(gap())
            .child(tool("help", "단축키 (F1)", self.help, "", 36.0).on_click(press("f1"))).child(tool("end", "발표 끝내기 (Esc)", false, "끝내기", 36.0).on_click(cx.listener(|_, _, _, cx| cx.emit(End))));
        div().id("tools").absolute().bottom(px(22.0)).left_0().right_0().flex().flex_col().items_center().gap(px(8.0)).children(tray)
            .child(div().id("bar").on_hover(cx.listener(|s, on, _, _| s.over = *on)).cursor(CursorStyle::Arrow).child(main))
            .with_animation("tools-in", gpui::Animation::new(Duration::from_millis(220)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).bottom(px(22.0 - 12.0 * (1.0 - k))))
    }
}

fn bound(o: [f32; 2], k: f32, size: [f32; 2]) -> [f32; 2] { [0, 1].map(|i| o[i].clamp(size[i] * (1.0 - k), 0.0)) }
/// 점이 선에 닿는지
fn touches(p: &[[f32; 2]], [x, y]: [f32; 2]) -> bool {
    (0..p.len()).any(|i| {
        let ([ax, ay], [bx, by]) = (p[i.saturating_sub(1)], p[i]);
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
        (ax + dx * t - x).hypot(ay + dy * t - y) < NEAR
    })
}
/// 점들을 부드럽게 잇는다. 점 하나만 찍어도 보인다.
fn trace(s: &Stroke, [x, y]: [f32; 2], z: f32, window: &mut Window) {
    let at = |p: [f32; 2]| point(px(x + p[0] * z), px(y + p[1] * z));
    let mut b = PathBuilder::stroke(px(5.0 * z)).with_style(PathStyle::Stroke(StrokeOptions { line_width: 5.0 * z, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }));
    b.move_to(at(s.p[0]));
    for w in s.p.windows(2) { b.curve_to(at([(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0]), at(w[0])) }
    let end = *s.p.last().unwrap();
    b.line_to(at([end[0] + 0.01, end[1]]));
    if let Ok(p) = b.build() { window.paint_path(p, rgba(s.color)) }
}

impl Render for Show {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tick() { window.request_animation_frame() }
        let ([base, now], d, sf) = (self.places(window), self.doc.clone(), window.scale_factor());
        let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
        let near = beyond(&d.talk, self.at, 1);
        let from = self.turn.as_ref().map(|t| t.from);
        only(&self.shots, &d, [Some(self.at), near, from].into_iter().flatten().collect(), window);
        // 다음 슬라이드를 미리 그려 두면 그림이 늦게 뜨지 않는다.
        for (i, k) in [(Some(self.at), self.zoom.0), (near, 1.0)] { if let Some(i) = i { let z = fit(&d, i, Self::room(window))[2] / d.pages[i].w; want(&self.shots, &d, i, z * k * sf, 4096.0, Tone::White, window, cx) } }
        let n = stepped(cx).then_some(self.n);
        let run = self.run.map(|r| ms(r.0) - r.1);
        let whole = [0.0, 0.0, now[2], now[3]];
        let one = |i: usize, n, run, dx: f32, dy: f32| { let a = fit(&d, i, whole); slide(&d, i, n, run, [a[0] + dx * now[2], a[1] + dy * now[3], a[2], a[3]], &self.shots) };
        let shown: Vec<Div> = match &self.turn {
            None => vec![one(self.at, n, run, 0.0, 0.0)],
            Some(t) => {
                let k = ease(ms(t.at) / t.long());
                match t.way {
                    None => vec![one(t.from, t.n, None, 0.0, 0.0), one(self.at, n, run, 0.0, 0.0).opacity(k)],
                    Some([x, y]) if t.how != How::Push => {
                        // 되돌아갈 때는 위의 것이 온 쪽으로 물러난다.
                        let (low, top, k) = if t.back { ((self.at, n, run), (t.from, t.n, None), 1.0 - k) } else { ((t.from, t.n, None), (self.at, n, run), k) };
                        let (dx, dy) = (x * (1.0 - k), y * (1.0 - k));
                        let top = if t.how == How::Over { one(top.0, top.1, top.2, dx, dy) } else {
                            // 가리개만 움직이고 그 안의 슬라이드는 제자리에 있다.
                            abs(div(), [dx * now[2], dy * now[3], now[2], now[3]]).overflow_hidden().child(one(top.0, top.1, top.2, -dx, -dy))
                        };
                        vec![one(low.0, low.1, low.2, 0.0, 0.0), top]
                    }
                    Some([x, y]) => vec![one(t.from, t.n, None, -x * k, -y * k), one(self.at, n, run, x * (1.0 - k), y * (1.0 - k))],
                }
            }
        };
        let _ = base;
        let z = now[2] / d.pages[self.at].w;
        let hands = self.tool == Tool::No && self.veil == Veil::No;
        self.player.update(cx, |p, _| p.place([now[0], now[1]], sf, hands, |(i, k)| {
            let (who, [l, t, r, b], _) = d.talk.get(i).filter(|_| i == self.at)?.hot.get(k)?;
            let o = n.map_or(HERE, |n| d.talk[i].pose(*who, n, run));
            Some(Place { at: [l * z + o.at[0] * now[2], t * z + o.at[1] * now[3], (r - l) * z, (b - t) * z], page: whole, ink: o.ink })
        }));
        let (me, at) = (cx.entity(), self.at);
        let ink = self.ink.get(&at).is_some_and(|l| !l.is_empty()).then(|| canvas(|_, _, _| (), move |b, _, window, cx| {
            let s = me.read(cx);
            let z = f32::from(b.size.width) / s.doc.pages[at].w;
            for l in s.ink.get(&at).into_iter().flatten() { trace(l, [f32::from(b.origin.x), f32::from(b.origin.y)], z, window) }
        }).absolute().inset_0().size_full());
        let veil = match self.veil {
            Veil::No => None,
            Veil::White => Some(div().absolute().inset_0().bg(rgba(0xffffffff))),
            v => Some(div().absolute().inset_0().flex().items_center().justify_center().bg(rgba(0x000000ff)).text_size(px(20.0)).text_color(rgba(0xc9ced6ff)).children((v == Veil::Over).then_some("발표가 끝났습니다. Esc를 누르면 돌아갑니다"))),
        };
        let dot = (self.tool == Tool::Dot && self.veil == Veil::No).then(|| div().absolute().left(self.mouse.x - px(10.0)).top(self.mouse.y - px(10.0)).size(px(20.0)).rounded_full().bg(rgba(0xff2a2aff)).border_2().border_color(rgba(0xffffffff)).shadow_md());
        let help = self.help.then(|| div().absolute().inset_0().flex().items_center().justify_center().child(div().w(px(460.0)).max_w_full().px(px(24.0)).py(px(20.0)).rounded(px(14.0)).bg(rgba(BACK)).border_1().border_color(rgba(EDGE)).shadow_lg().text_size(px(14.0))
            .child(div().mb(px(10.0)).text_size(px(16.0)).font_weight(FontWeight::BOLD).child("발표 단축키")).children(KEYS.map(|(k, t)| div().flex().justify_between().gap(px(20.0)).py(px(4.0)).child(div().text_color(rgba(SOFT)).child(keys(k))).child(t)))));
        let cursor = match self.tool { Tool::Pen | Tool::Rub => CursorStyle::Crosshair, Tool::No if self.zoom.0 > 1.0 => if self.from.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand }, _ => if self.link(self.mouse, window, cx).is_some() { CursorStyle::PointingHand } else { CursorStyle::Arrow } };
        div().id("show").track_focus(&self.focus).absolute().inset_0().size_full().overflow_hidden().occlude().bg(rgba(0x000000ff)).text_color(rgba(0xffffffff)).font_family(grid::FONT).cursor(cursor).aria_label(format!("슬라이드 {} {}", self.at + 1, self.talk().title))
            .on_key_down(cx.listener(Self::key)).on_scroll(cx.listener(Self::wheel)).on_pinch(cx.listener(Self::pinch))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down)).on_mouse_down(MouseButton::Right, cx.listener(Self::menu))
            .on_mouse_move(cx.listener(Self::moved)).on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .child(abs(div(), now).overflow_hidden().children(shown).child(self.player.clone()).children(ink))
            .children(veil).children(dot).children(self.tell.as_ref().map(|t| div().absolute().left(px(24.0)).bottom(px(20.0)).px(px(14.0)).py(px(6.0)).rounded(px(9.0)).bg(rgba(BACK)).border_1().border_color(rgba(EDGE)).text_size(px(15.0)).child(t.0.clone())))
            .children(self.awake.then(|| self.tools(cx))).children(help).children(self.tiles.clone())
            .children(self.menu.as_ref().map(|m| deferred(anchored().position(m.read(cx).pos).snap_to_window_with_margin(px(8.0)).child(m.clone()))))
    }
}

// ───────────── 슬라이드 고르기 ─────────────

/// 고른 슬라이드. 그만두면 없다.
pub struct Pick(pub Option<usize>);
/// 모든 슬라이드를 펼쳐 놓고 고른다. 숨긴 슬라이드도 고를 수 있다.
pub struct Tiles { doc: Arc<Doc>, now: usize, at: usize, cols: usize, list: UniformListScrollHandle, shots: Shots, pub focus: FocusHandle }
impl EventEmitter<Pick> for Tiles {}

impl Tiles {
    fn new(doc: Arc<Doc>, at: usize, window: &Window, cx: &mut Context<Self>) -> Tiles { cx.on_release_in(window, |s, w, _| sweep(&s.shots, |_| false, w)).detach(); Tiles { doc, now: at, at, cols: 1, list: UniformListScrollHandle::new(), shots: Default::default(), focus: cx.focus_handle() } }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (i, row, last) = (self.at as i64, self.cols as i64, self.doc.pages.len() as i64 - 1);
        let to = match named(&e.keystroke).as_str() {
            "right" | "tab" => i + 1, "left" | "Shift+tab" => i - 1, "down" => i + row, "up" => i - row, "pagedown" => i + row * 3, "pageup" => i - row * 3, "home" => 0, "end" => last,
            "enter" | "space" => { cx.emit(Pick(Some(self.at))); return cx.stop_propagation() }
            "escape" | "g" => { cx.emit(Pick(None)); return cx.stop_propagation() }
            _ => return,
        };
        self.at = to.clamp(0, last) as usize;
        self.list.scroll_to_item(self.at / self.cols, ScrollStrategy::Nearest);
        cx.stop_propagation();
        cx.notify();
    }
}
impl Render for Tiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (room, d) = (f32::from(window.viewport_size().width) - 64.0, self.doc.clone());
        let cols = (((room + 18.0) / 228.0) as usize).max(1);
        // 처음 열거나 창의 폭이 바뀌면 고른 것이 보이게 한다.
        if cols != self.cols { self.cols = cols; self.list.scroll_to_item(self.at / cols, ScrollStrategy::Center) }
        let w = (room + 18.0) / cols as f32 - 18.0 - 12.0;
        let h = d.pages.iter().map(|p| p.h / p.w).fold(0.0, f32::max).min(2.0) * w;
        let rows = uniform_list("tiles", d.pages.len().div_ceil(cols), cx.processor(move |s, r: Range<usize>, window, cx| {
            let (d, sf) = (s.doc.clone(), window.scale_factor());
            if s.shots.borrow().len() > 400 { only(&s.shots, &d, (r.start * cols..(r.end * cols).min(d.pages.len())).collect(), window) }
            r.map(|row| div().flex().gap(px(18.0)).pb(px(22.0)).children((row * cols..((row + 1) * cols).min(d.pages.len())).map(|i| {
                let a = fit(&d, i, [0.0, 0.0, w, h]);
                want(&s.shots, &d, i, a[2] / d.pages[i].w * sf, 1024.0, Tone::White, window, cx);
                let hidden = d.talk[i].hidden;
                div().id(i).flex().flex_col().gap(px(6.0)).p(px(6.0)).rounded(px(8.0)).border_2().border_color(rgba(if i == s.at { LIT } else { 0 })).when(i == s.now, |d| d.bg(rgba(0xffffff2e))).when(i != s.now, |d| d.hover(|s| s.bg(rgba(0xffffff1a)))).role(gpui::Role::Button).aria_label(format!("슬라이드 {} {}", i + 1, d.talk[i].title))
                    .child(div().relative().w(px(w - 4.0)).h(px(h)).when(hidden, |d| d.opacity(0.5)).child(slide(&d, i, None, None, [a[0], a[1], a[2] - 4.0, a[3]], &s.shots)))
                    .child(div().flex().gap(px(6.0)).text_size(px(13.0)).child(div().font_weight(FontWeight::BOLD).child((i + 1).to_string())).child(div().truncate().text_color(rgba(SOFT)).child(if hidden { "숨김".into() } else { d.talk[i].title.clone() })))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(Pick(Some(i)))))
            }).collect::<Vec<_>>())).collect::<Vec<_>>()
        }));
        div().id("tiles-back").track_focus(&self.focus).absolute().inset_0().size_full().occlude().bg(rgba(DESK)).text_color(rgba(PALE)).px(px(32.0)).pt(px(32.0)).cursor(CursorStyle::Arrow).aria_label("슬라이드 고르기").on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()).on_mouse_move(|_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Pick(None)))).child(rows.track_scroll(&self.list).size_full())
    }
}

// ───────────── 발표자 보기 ─────────────

/// 지난 시간. 처음 넘길 때부터 세고, 멈춘 만큼은 뺀다.
#[derive(Default)]
struct Watch { from: Option<Instant>, held: Duration, stop: Option<Instant> }
impl Watch {
    fn read(&self, since: Option<Instant>) -> Duration { self.from.or(since).map_or(Duration::ZERO, |t| self.stop.unwrap_or_else(Instant::now).saturating_duration_since(t).saturating_sub(self.held)) }
    fn hold(&mut self) { match self.stop.take() { Some(t) => self.held += t.elapsed(), None => self.stop = Some(Instant::now()) } }
    fn zero(&mut self) { let now = Instant::now(); (self.from, self.held) = (Some(now), Duration::ZERO); if self.stop.is_some() { self.stop = Some(now) } }
}
pub(super) fn clock(s: u64) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

pub struct Aside { show: Entity<Show>, pub focus: FocusHandle, watch: Watch, tiles: Option<Entity<Tiles>>, shots: [Shots; 2], page: usize, notes: gpui::ScrollHandle, _tick: Task<()> }

impl Aside {
    pub fn new(show: Entity<Show>, window: &Window, cx: &mut Context<Self>) -> Aside {
        cx.on_release_in(window, |s, w, _| for l in &s.shots { sweep(l, |_| false, w) }).detach();
        cx.observe(&show, |_, _, cx| cx.notify()).detach();
        let tick = cx.spawn(async move |me, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if me.update(cx, |_, cx| cx.notify()).is_err() { return }
        });
        Aside { show, focus: cx.focus_handle(), watch: Watch::default(), tiles: None, shots: Default::default(), page: usize::MAX, notes: gpui::ScrollHandle::new(), _tick: tick }
    }
    fn font(&self, by: f32, cx: &mut Context<Self>) { crate::prefs::change(cx, |p| p.notes[2] = (p.notes[2] + by).clamp(14.0, 72.0)); cx.notify() }
    /// 청중에게 보이지 않게 이 창에서만 고른다.
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tiles.take().is_some() { self.focus.focus(window, cx); return cx.notify() }
        let (doc, at) = { let s = self.show.read(cx); (s.doc.clone(), s.at) };
        let t = cx.new(|cx| Tiles::new(doc, at, window, cx));
        t.read(cx).focus.clone().focus(window, cx);
        cx.subscribe_in(&t, window, |s, _, e: &Pick, w, cx| { s.tiles = None; s.focus.focus(w, cx); if let Some(i) = e.0 { s.show.update(cx, |s, cx| s.go(i, 0, false, cx)) } cx.notify() }).detach();
        self.tiles = Some(t);
        cx.notify();
    }
    fn press(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match k {
            "g" => self.pick(window, cx),
            "Ctrl+=" | "Ctrl++" | "Ctrl+Shift+=" | "Ctrl+Shift++" => self.font(3.0, cx),
            "Ctrl+-" => self.font(-3.0, cx),
            // 단축키 안내는 청중 화면에 뜨므로 여기서는 부르지 않는다.
            "f1" | "?" | "Shift+/" | "Shift+?" => {}
            // 확대는 청중 화면의 크기로 셈한다.
            k => { let (show, k) = (self.show.clone(), k.to_string()); if let Some(h) = show.read(cx).window { return h.update(cx, |_, w, cx| show.update(cx, |s, cx| s.press(&k, w, cx))).unwrap_or(false) } return false }
        }
        true
    }
}

impl Render for Aside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let (w, h, sf) = (f32::from(size.width), f32::from(size.height), window.scale_factor());
        let (d, at, n, veil, since) = { let s = self.show.read(cx); (s.doc.clone(), s.at, s.n, s.veil, s.since) };
        if self.page != at { self.page = at; self.notes.set_offset(Default::default()) }
        let (t, on, size) = (&d.talk[at], stepped(cx), cx.global::<Prefs>().notes[2]);
        let steps = if on { t.steps.len() } else { 0 };
        let (more, next) = (n < steps, if n < steps { Some(at) } else { beyond(&d.talk, at, 1) });
        // 왼쪽은 지금 슬라이드, 오른쪽 위는 다음 것, 오른쪽 아래는 노트
        let (top, foot, wide) = (62.0, 70.0, w - 72.0);
        let (left, right, tall) = (wide * 0.6, wide * 0.4, h - top - foot - 12.0);
        let up = tall * 0.4;
        let room = [[0.0, 0.0, left, tall], [0.0, 0.0, right, (up - 38.0).max(20.0)]];
        let show = |k: usize, i: usize, n: Option<usize>, window: &mut Window, cx: &mut Context<Self>| {
            let a = fit(&d, i, room[k]);
            only(&self.shots[k], &d, vec![i], window);
            want(&self.shots[k], &d, i, a[2] / d.pages[i].w * sf, 4096.0, Tone::White, window, cx);
            slide(&d, i, n, None, [0.0, 0.0, a[2], a[3]], &self.shots[k])
        };
        let here = show(0, at, on.then_some(n), window, cx);
        let then = next.map(|i| show(1, i, on.then(|| if more { n + 1 } else { d.talk[i].floor() }), window, cx));
        let label = |s: String| div().flex_none().mb(px(8.0)).text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(SOFT)).child(s);
        let small = |id: &'static str, name: &'static str| tool(id, name, false, "", 28.0).border_1().border_color(rgba(EDGE)).text_size(px(13.0)).child(name);
        let say = match veil { Veil::No => None, Veil::Black => Some("검은 화면을 보이는 중"), Veil::White => Some("흰 화면을 보이는 중"), Veil::Over => Some("마지막 슬라이드가 끝났습니다") };
        let hold = self.watch.stop.is_some();
        let now = jiff::Zoned::now();
        let press = |k: &'static str| cx.listener(move |s: &mut Aside, _: &gpui::ClickEvent, w, cx| { s.press(k, w, cx); });
        let head = div().flex().flex_none().items_center().h(px(top)).px(px(24.0)).gap(px(8.0))
            .child(div().min_w(px(92.0)).text_size(px(30.0)).font_weight(FontWeight::SEMIBOLD).when(hold, |d| d.text_color(rgba(LIT))).child(clock(self.watch.read(since).as_secs())))
            .child(small("=hold", if hold { "계속" } else { "멈춤" }).on_click(cx.listener(|s, _, _, cx| { s.watch.hold(); cx.notify() })))
            .child(small("=zero", "처음부터").on_click(cx.listener(|s, _, _, cx| { s.watch.zero(); cx.notify() })))
            .child(div().flex_1().h_full().flex().items_center().justify_center().text_size(px(17.0)).window_control_area(WindowControlArea::Drag).child(format!("슬라이드 {} / {}{}", at + 1, d.pages.len(), if t.hidden { " · 숨긴 슬라이드" } else { "" })))
            .child(div().min_w(px(180.0)).text_right().text_size(px(20.0)).text_color(rgba(SOFT)).child(format!("{} {}:{:02}", if now.hour() < 12 { "오전" } else { "오후" }, (now.hour() + 11) % 12 + 1, now.minute())));
        let title = match next { None => "다음".into(), Some(_) if more => format!("다음 단계 ({}/{steps})", n + 1), Some(i) => format!("다음 슬라이드 ({})", i + 1) };
        let quiet = t.notes.is_empty();
        let side = div().flex().flex_none().flex_col().w(px(right)).h(px(tall))
            .child(div().flex_none().h(px(up)).child(label(title)).child(match then { Some(s) => div().relative().size_full().child(s), None => div().text_color(rgba(SOFT)).child("마지막 슬라이드입니다") }))
            .child(div().flex().flex_none().items_center().child(label("노트".into()).mb_0().flex_1()).child(small("=less", "가−").aria_label("노트 글자 작게").on_click(cx.listener(|s, _, _, cx| s.font(-3.0, cx)))).child(small("=more", "가+").ml(px(4.0)).aria_label("노트 글자 크게").on_click(cx.listener(|s, _, _, cx| s.font(3.0, cx)))))
            .child(div().id("notes").track_scroll(&self.notes).flex_1().min_h_0().mt(px(4.0)).overflow_y_scroll().text_size(px(if quiet { 16.0 } else { size })).line_height(px(if quiet { 24.0 } else { size * 1.55 })).when(quiet, |d| d.text_color(rgba(SOFT))).child(if quiet { "이 슬라이드에는 노트가 없습니다".to_string() } else { t.notes.clone() }));
        let foot = div().flex().flex_none().items_center().justify_center().h(px(foot)).child(bar().child(tool("prev", "이전", false, "", 42.0).on_click(press("pageup"))).child(tool("next", "다음", false, "다음", 42.0).on_click(press("pagedown"))).child(gap())
            .child(tool("all", "슬라이드 고르기 (G)", false, "", 42.0).on_click(press("g"))).child(tool("dark", "검은 화면 (B)", veil == Veil::Black, "", 42.0).on_click(press("b"))).child(gap())
            .child(tool("end", "발표 끝내기 (Esc)", false, "끝내기", 42.0).on_click(cx.listener(|s, _, _, cx| s.show.update(cx, |_, cx| cx.emit(End))))));
        div().id("aside").track_focus(&self.focus).absolute().inset_0().size_full().occlude().flex().flex_col().bg(rgba(DESK)).text_color(rgba(PALE)).font_family(grid::FONT).text_size(px(14.0))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| if s.press(&named(&e.keystroke), w, cx) { cx.stop_propagation() }))
            .child(head).child(div().flex().flex_none().gap(px(24.0)).px(px(24.0)).h(px(tall + 12.0))
                .child(div().id("here").relative().flex_none().w(px(left)).h(px(tall)).cursor(CursorStyle::PointingHand).aria_label("지금 슬라이드. 누르면 다음으로 넘깁니다").child(here.when(say.is_some(), |d| d.opacity(0.35))).children(say.map(|s| div().absolute().left_0().top_0().px(px(16.0)).py(px(8.0)).rounded_br(px(8.0)).bg(rgba(BACK)).text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child(s))).on_click(press("pagedown")))
                .child(side)).child(foot).children(self.tiles.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(slides: serde_json::Value, cx: &mut gpui::TestAppContext) -> Entity<Show> {
        let m = Maker::new(Arc::new(gpui::TextSystem::new(crate::grid::test_text())));
        let d = m.slides(serde_json::json!({ "id": 0, "w": 400, "h": 300, "slides": slides }).to_string().into_bytes()).unwrap();
        cx.update(|cx| { cx.set_global(Prefs::default()); cx.new(|cx| Show::new(Arc::new(d), 0, false, cx)) })
    }
    fn show(cx: &mut gpui::TestAppContext) -> Entity<Show> {
        let step = |s: &str| serde_json::json!([{ "s": s, "p": null, "do": "in", "fx": "fade", "ms": 300.0 }]);
        made(serde_json::json!([{ "html": "", "steps": [step("1"), step("2")] }, { "html": "", "hidden": true }, { "html": "", "auto": true, "steps": [step("1")], "trans": "push-l" }]), cx)
    }

    #[gpui::test]
    fn steps_walk_through_the_slides(cx: &mut gpui::TestAppContext) {
        let s = show(cx);
        s.update(cx, |s, cx| {
            let mut at = |by: i32, s: &mut Show| { s.step(by, cx); (s.at, s.n, s.veil) };
            // 단계를 지나 숨긴 슬라이드를 건너뛰고, 저절로 시작하는 단계는 이미 지난 것으로 본다.
            assert_eq!([at(1, s), at(1, s), at(1, s), at(1, s), at(-1, s), at(-1, s), at(-1, s)], [(0, 1, Veil::No), (0, 2, Veil::No), (2, 1, Veil::No), (2, 1, Veil::Over), (2, 1, Veil::No), (0, 2, Veil::No), (0, 1, Veil::No)]);
            assert!(s.since.is_some());
            s.go(1, 0, false, cx);
            assert_eq!((s.at, s.was, s.turn.as_ref().map(|t| t.way)), (1, 0, Some(None)));
            s.go(2, 1, false, cx);
            assert_eq!(s.turn.as_ref().and_then(|t| t.way), Some([1.0, 0.0]));
            // 덮거나 닦은 것은 되돌아갈 때 온 쪽으로 물러난다.
            Arc::get_mut(&mut s.doc).unwrap().talk[2].trans = "wipe-l".into();
            s.go(0, -1, true, cx);
            assert_eq!(s.turn.as_ref().map(|t| (t.way, t.how, t.back)), Some((Some([1.0, 0.0]), How::Wipe, true)));
        });
    }

    #[gpui::test]
    fn films_follow_the_steps(cx: &mut gpui::TestAppContext) {
        let film = |s: &str, tag: &str| format!("<div class=\"sp\" data-s=\"{s}\" style=\"left:10px;top:20px;width:100px;height:50px\"><{tag} src=\"/m/0/a&amp;b.mp4\"></{tag}></div>");
        let step = |s: &str, act: &str| serde_json::json!([{ "s": s, "p": null, "do": act, "at": 0.0, "ms": 1.0 }]);
        let s = made(serde_json::json!([{ "html": film("7", "video") + &film("8", "audio"), "auto": true, "steps": [step("7", "play"), step("8", "play"), step("7", "toggle")] }, { "html": "" }]), cx);
        let on = |cx: &mut gpui::TestAppContext| { cx.run_until_parked(); s.read_with(cx, |s, cx| s.player.read(cx).playing()) };
        s.read_with(cx, |s, _| assert_eq!(s.films().map(|f| (f.1.key, f.1.sound, f.1.src.as_str())).collect::<Vec<_>>(), [((0, 0), false, "/m/0/a&b.mp4"), ((0, 1), true, "/m/0/a&b.mp4")]));
        // 저절로 시작하는 단계는 들어오자마자, 나머지는 누를 때마다 튼다.
        assert_eq!(on(cx), [((0, 0), true)]);
        s.update(cx, |s, cx| s.step(1, cx));
        assert_eq!(on(cx), [((0, 0), true), ((0, 1), true)]);
        s.update(cx, |s, cx| s.step(1, cx));
        assert_eq!(on(cx), [((0, 0), false), ((0, 1), true)]);
        // 뒤로 갈 때는 틀지 않고, 슬라이드를 떠나면 치운다.
        s.update(cx, |s, cx| s.step(-1, cx));
        assert_eq!(on(cx), [((0, 0), false), ((0, 1), true)]);
        s.update(cx, |s, cx| s.go(1, 1, false, cx));
        assert_eq!(on(cx), []);
    }

    #[test]
    fn zoom_stays_on_the_slide_and_rubber_finds_lines() {
        assert_eq!((bound([50.0, -900.0], 2.0, [400.0, 300.0]), bound([-10.0, -10.0], 1.0, [400.0, 300.0])), ([0.0, -300.0], [0.0, 0.0]));
        let l = [[0.0, 0.0], [100.0, 0.0]];
        assert_eq!([[50.0, 10.0], [50.0, 20.0], [120.0, 0.0], [-5.0, 5.0]].map(|q| touches(&l, q)), [true, false, false, true]);
        assert_eq!((touches(&[[5.0, 5.0]], [9.0, 5.0]), clock(65), clock(3725)), (true, "1:05".into(), "1:02:05".into()));
    }
}
