//! 문서 위에 뜨는 것: 메뉴와 가운데 창(검색, 단축키, 설정, 문서 정보, 물음).

use crate::cmd::{caps, Act, Cmd};
use crate::field::Field;
use crate::grid::Theme;
use crate::icon;
use crate::prefs::{self, Prefs, Tone};
use crate::seek::seek;
use crate::view::button;
use gpui::{div, prelude::*, px, rgba, Animation, AnimationExt, AnyElement, App, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, MouseButton, Pixels, Point, ScrollHandle, SharedString, Window};
use std::rc::Rc;
use std::time::Duration;

pub struct Done;

/// 누른 키 모양
fn key_caps(key: &str, t: Theme) -> Div {
    div().flex().flex_none().items_center().gap(px(3.0)).children(caps(key).into_iter().map(|k| div().px(px(5.0)).rounded(px(5.0)).border_1().border_color(rgba(t.line)).text_size(px(11.5)).text_color(rgba(t.ink2)).child(k.to_string())))
}

// ───────────── 메뉴 ─────────────

pub struct Menu { pub items: Vec<Cmd>, pub pos: Point<Pixels>, pub focus: FocusHandle, pub theme: Theme, at: Option<usize> }
impl EventEmitter<Done> for Menu {}

impl Menu {
    pub fn new(mut items: Vec<Cmd>, pos: Point<Pixels>, theme: Theme, cx: &mut Context<Self>) -> Menu {
        // 앞뒤와 잇달은 줄은 뺀다.
        items.dedup_by(|b, a| a.name.is_empty() && b.name.is_empty());
        if items.first().is_some_and(|c| c.name.is_empty()) { items.remove(0); }
        if items.last().is_some_and(|c| c.name.is_empty()) { items.pop(); }
        Menu { items, pos, focus: cx.focus_handle(), theme, at: None }
    }
    fn go(&mut self, d: i64) {
        let n = self.items.len() as i64;
        let mut i = self.at.map_or(if d > 0 { -1 } else { n }, |i| i as i64);
        for _ in 0..n {
            i = (i + d).rem_euclid(n);
            let c = &self.items[i as usize];
            if c.run.is_some() && !c.off { self.at = Some(i as usize); return }
        }
    }
    fn run(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.items.get(i).filter(|c| !c.off).and_then(|c| c.run.clone()) else { return };
        cx.emit(Done);
        window.defer(cx, move |w, cx| run(w, cx));
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "down" => self.go(1),
            "up" => self.go(-1),
            "home" => { self.at = None; self.go(1) }
            "end" => { self.at = None; self.go(-1) }
            "enter" | "space" => if let Some(i) = self.at { self.run(i, window, cx) },
            _ => cx.emit(Done),
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let mark = self.items.iter().any(|c| c.on.is_some() || !c.kind.is_empty());
        let rows: Vec<AnyElement> = self.items.iter().enumerate().map(|(i, c)| {
            if c.name.is_empty() { return div().h(px(1.0)).mx(px(8.0)).my(px(4.0)).bg(rgba(t.line)).into_any_element() }
            if c.run.is_none() { return div().px(px(11.0)).pt(px(6.0)).pb(px(2.0)).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(t.ink2)).child(c.name.clone()).into_any_element() }
            div().id(i).flex().items_center().gap(px(9.0)).h(px(30.0)).px(px(11.0)).rounded(px(7.0)).when(c.off, |d| d.opacity(0.42)).when(self.at == Some(i), |d| d.bg(rgba(t.pick)))
                .when(mark, |d| d.child(div().flex().flex_none().justify_center().w(px(15.0)).children(if !c.kind.is_empty() { Some(icon::file(c.kind, 13.0)) } else { (c.on == Some(true)).then(|| icon::line("check", t.mark, 14.0)) })))
                .child(div().flex_1().min_w_0().truncate().child(c.name.clone())).child(key_caps(c.key, t).pl(px(18.0)))
                .role(gpui::Role::MenuItem).aria_label(c.name.clone())
                .on_hover(cx.listener(move |s, on, _, cx| { s.at = Some(i).filter(|_| *on && !s.items[i].off); cx.notify() }))
                .on_click(cx.listener(move |s, _, w, cx| s.run(i, w, cx))).into_any_element()
        }).collect();
        div().id("menu").track_focus(&self.focus).key_context("menu").occlude().min_w(px(210.0)).max_w(px(420.0)).max_h(px(620.0)).overflow_y_scroll().p(px(5.0)).rounded(px(12.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).text_size(px(13.5)).shadow_lg()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(Done)))
            .children(rows).with_animation("menu-in", Animation::new(Duration::from_millis(150)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).mt(px(-6.0 * (1.0 - k))))
    }
}

// ───────────── 가운데 창 ─────────────

/// 검색 상자의 한 줄. `plus`는 찾은 점수에 더하고, `more`는 찾을 때만 보인다.
pub struct Entry { pub cmd: Cmd, pub sub: String, pub plus: i32, pub more: bool }

pub type Told = Rc<dyn Fn(String, &mut Window, &mut App)>;

pub enum Kind {
    /// 문서와 기능 찾기. 뒤는 옮겨 갈 수 있는 쪽 수와 단위, 할 일
    Find(Vec<Entry>, Option<(usize, &'static str, Told)>),
    Keys(Vec<Entry>),
    Settings,
    /// (묶음, [이름, 값])과 단추
    Info(Vec<(&'static str, Vec<(String, String)>)>, Vec<Cmd>),
    /// 까닭과 고를 것. Enter는 첫 번째다.
    Sure(String, Vec<Cmd>),
    /// 한 줄로 답하는 물음
    Ask(Told),
}

pub struct Panel { kind: Kind, title: SharedString, hint: SharedString, ask: Entity<Field>, pub theme: Theme, at: usize, list: ScrollHandle, wiped: bool, /** "기억 지우기"가 할 일 */ pub forget: Option<Act> }
impl EventEmitter<Done> for Panel {}

/// "3", "3쪽", "쪽 3" → 3
fn page_of(q: &str) -> Option<usize> {
    let n: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
    let rest = q.replace(&n, "");
    (q.contains(&n) && ["", "쪽", "페이지", "슬라이드", "번", "p", "줄"].contains(&rest.trim())).then(|| n.parse().ok())?
}

impl Panel {
    pub fn new(kind: Kind, title: &str, hint: &str, theme: Theme, window: &mut Window, cx: &mut Context<Self>) -> Panel {
        let ask = cx.new(Field::new);
        cx.observe(&ask, |s, _, cx| { s.at = 0; s.list.set_offset(Default::default()); cx.notify() }).detach();
        ask.read(cx).focus.clone().focus(window, cx);
        Panel { kind, title: title.to_string().into(), hint: hint.to_string().into(), ask, theme, at: 0, list: ScrollHandle::new(), wiped: false, forget: None }
    }
    pub fn fill(&mut self, text: String, cx: &mut Context<Self>) { self.ask.update(cx, |f, cx| { f.fill(text); f.select_all(); cx.notify() }) }
    /// 뒤늦게 읽은 것을 검색에 더한다.
    pub fn add(&mut self, more: Vec<Entry>, cx: &mut Context<Self>) { if let Kind::Find(l, _) = &mut self.kind { l.extend(more); cx.notify() } }

    /// 보일 줄을 묶음끼리 모아 차례로
    fn found(&self, cx: &App) -> Vec<Cmd> {
        let q = self.ask.read(cx).text.trim().to_string();
        let (all, jump) = match &self.kind { Kind::Find(a, j) => (a, j.as_ref()), Kind::Keys(a) => (a, None), _ => return vec![] };
        let help = matches!(self.kind, Kind::Keys(_));
        let mut got: Vec<(i32, Cmd)> = if q.is_empty() { all.iter().filter(|e| !e.more).map(|e| (0, e.cmd.clone())).collect() } else {
            all.iter().filter_map(|e| { let sub = if help { format!("{} {}", e.cmd.group, e.cmd.key) } else { e.sub.clone() }; Some((seek(&q, &e.cmd.name, &sub)? + e.plus * 10, e.cmd.clone())) }).collect()
        };
        // 단축키는 늘 정해진 차례로 보인다.
        if !help { got.sort_by_key(|g| -g.0) }
        if let (Some(n), Some((max, unit, go))) = (page_of(&q), jump) {
            if (1..=*max).contains(&n) { let go = go.clone(); got.insert(0, (9999, Cmd::new(if *unit == "쪽" { format!("{n}쪽으로 이동") } else { format!("{n}번 {unit}로 이동") }, "", Rc::new(move |w, cx| go(n.to_string(), w, cx))).of("이동"))) }
        }
        got.truncate(if help { 200 } else { 80 });
        // 가장 잘 맞는 것이 든 묶음부터
        let mut groups: Vec<&'static str> = vec![];
        for g in &got { if !groups.contains(&g.1.group) { groups.push(g.1.group) } }
        groups.iter().flat_map(|g| got.iter().filter(move |c| c.1.group == *g).map(|c| c.1.clone())).collect()
    }

    fn run(&mut self, c: Option<Cmd>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Cmd { run: Some(run), name, .. }) = c else { return };
        if matches!(self.kind, Kind::Find(..)) { prefs::change(cx, |p| { let n = name.to_string(); p.ran.retain(|r| *r != n); p.ran.insert(0, n); p.ran.truncate(6) }) }
        cx.emit(Done);
        window.defer(cx, move |w, cx| run(w, cx));
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.found(cx);
        let n = found.len();
        match e.keystroke.key.as_str() {
            "escape" => cx.emit(Done),
            // 여러 줄로 적을 때. 칸에는 ↵로 보인다.
            "enter" if e.keystroke.modifiers.shift && matches!(self.kind, Kind::Ask(_)) => self.ask.update(cx, |f, cx| { f.insert("\n"); cx.notify() }),
            "enter" => if let Kind::Ask(f) = &self.kind {
                let (f, text) = (f.clone(), self.ask.read(cx).text.trim().to_string());
                cx.emit(Done);
                if !text.is_empty() { window.defer(cx, move |w, cx| f(text, w, cx)) }
            } else if let Kind::Sure(_, l) = &self.kind { self.run(l.first().cloned(), window, cx) } else { self.run(found.get(self.at).cloned(), window, cx) },
            "down" if n > 0 => self.at = (self.at + 1) % n,
            "up" if n > 0 => self.at = (self.at + n - 1) % n,
            "pagedown" if n > 0 => self.at = (self.at + 8).min(n - 1),
            "pageup" => self.at = self.at.saturating_sub(8),
            _ => return,
        }
        // 제목 줄까지 센 자리로 민다.
        let heads = (0..=self.at.min(n.saturating_sub(1))).filter(|i| found.get(*i).is_some_and(|c| *i == 0 || found[i - 1].group != c.group)).count();
        self.list.scroll_to_item(if self.at == 0 { 0 } else { self.at + heads });
        cx.stop_propagation();
        cx.notify();
    }

    fn rows(&self, cx: &mut Context<Self>) -> Div {
        let (t, found, mut out) = (self.theme, self.found(cx), Vec::<AnyElement>::new());
        for (i, c) in found.iter().enumerate() {
            if i == 0 || found[i - 1].group != c.group { out.push(div().px(px(12.0)).pt(px(if i == 0 { 4.0 } else { 12.0 })).pb(px(3.0)).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(t.ink2)).child(c.group).into_any_element()) }
            let sub = match &self.kind { Kind::Find(a, _) => a.iter().find(|e| e.cmd.name == c.name && e.cmd.group == c.group).map_or("", |e| &e.sub), _ => "" };
            let side = c.on.map(|on| if on { "켜짐" } else { "꺼짐" });
            let go = c.clone();
            out.push(div().id(("hit", i)).flex().items_center().gap(px(11.0)).min_h(px(34.0)).px(px(12.0)).py(px(4.0)).rounded(px(8.0)).when(self.at == i && c.run.is_some(), |d| d.bg(rgba(t.pick)))
                .children((!c.kind.is_empty()).then(|| icon::file(c.kind, 17.0)))
                .child(div().flex_1().min_w_0().child(div().truncate().child(c.name.clone())).children((!sub.is_empty()).then(|| div().whitespace_nowrap().overflow_hidden().text_ellipsis_start().text_size(px(12.0)).text_color(rgba(t.ink2)).child(sub.to_string()))))
                .children(side.map(|s| div().flex_none().text_size(px(12.0)).text_color(rgba(t.ink2)).child(s))).child(key_caps(c.key, t))
                .role(gpui::Role::ListBoxOption).aria_label(c.name.clone())
                .on_mouse_move(cx.listener(move |s, _, _, cx| if s.at != i { s.at = i; cx.notify() }))
                .on_click(cx.listener(move |s, _, w, cx| s.run(Some(go.clone()), w, cx))).into_any_element());
        }
        if found.is_empty() {
            let q = self.ask.read(cx).text.trim().to_string();
            let max = match &self.kind { Kind::Find(_, Some((n, unit, _))) if page_of(&q).is_some() => Some(format!("이 문서는 {n}{}까지 있습니다", if *unit == "쪽" { "쪽" } else { "장" })), _ => None };
            out.push(div().p(px(16.0)).text_color(rgba(t.ink2)).child(max.unwrap_or(format!("'{q}'에 맞는 것이 없습니다"))).into_any_element());
        }
        div().flex().flex_col().min_h_0().child(div().id("hits").min_h_0().overflow_y_scroll().track_scroll(&self.list).px(px(7.0)).pb(px(9.0)).children(out))
    }

    fn settings(&self, cx: &mut Context<Self>) -> Div {
        let (t, p) = (self.theme, cx.global::<Prefs>().clone());
        type Set = Rc<dyn Fn(&mut Prefs)>;
        let line = |name: &'static str, sub: &'static str| div().flex().items_center().gap(px(20.0)).py(px(11.0)).border_b_1().border_color(rgba(t.line & !0xff | 0x80)).child(div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(name)).children((!sub.is_empty()).then(|| div().mt(px(1.0)).text_size(px(12.5)).text_color(rgba(t.ink2)).child(sub))));
        let seg = |id: &'static str, all: Vec<(&'static str, bool, Set)>| div().flex().flex_none().p(px(2.0)).rounded(px(9.0)).bg(rgba(t.ink & !0xff | 0x12)).children(all.into_iter().enumerate().map(|(i, (name, on, set))| {
            div().id((id, i)).px(px(12.0)).py(px(4.0)).rounded(px(7.0)).text_size(px(13.0)).text_color(rgba(if on { t.ink } else { t.ink2 })).when(on, |d| d.bg(rgba(t.surface)).font_weight(FontWeight::SEMIBOLD).shadow_sm()).role(gpui::Role::RadioButton).aria_label(name).child(name).on_click(move |_, _, cx| prefs::change(cx, |p| set(p)))
        }));
        let onoff = |id: &'static str, on: bool, set: Set| div().id(id).flex().flex_none().items_center().w(px(40.0)).h(px(23.0)).p(px(3.0)).rounded(px(12.0)).bg(rgba(if on { t.accent } else { t.ink & !0xff | 0x40 })).role(gpui::Role::Switch).aria_label(id).child(div().size(px(17.0)).rounded(px(9.0)).bg(rgba(0xffffffff)).when(on, |d| d.ml(px(17.0)))).on_click(move |_, _, cx| prefs::change(cx, |p| set(p)));
        let looks = [("시스템", None), ("밝게", Some(false)), ("어둡게", Some(true))].map(|(n, v)| (n, p.dark == v, Rc::new(move |p: &mut Prefs| p.dark = v) as Set)).to_vec();
        let tones = [("흰색", Tone::White), ("미색", Tone::Sepia), ("회색", Tone::Grey), ("어둡게", Tone::Dark)].map(|(n, v)| (n, p.tone == v, Rc::new(move |p: &mut Prefs| p.tone = v) as Set)).to_vec();
        div().px(px(20.0)).pb(px(14.0))
            .child(line("화면", "").child(seg("look", looks)))
            .child(line("종이 색", "문서의 바탕색만 바꿉니다. 파일은 그대로입니다.").child(seg("tone", tones)))
            .child(line("시작할 때 지난번 문서 열기", "파일을 골라 시작하면 그 파일만 엽니다").child(onoff("restore", p.restore, Rc::new(|p| p.restore = !p.restore))))
            .child(line("바뀐 파일 자동으로 다시 불러오기", "끄면 바뀌었다고 알리기만 합니다").child(onoff("reload", p.reload, Rc::new(|p| p.reload = !p.reload))))
            .child(line("새 버전 자동으로 받기", "켤 때 GitHub에서 찾아 받고, 앱을 끌 때 바꿉니다. 문서는 보내지 않습니다.").child(onoff("update", p.update, Rc::new(|p| p.update = !p.update))))
            .child(line("기억 지우기", if self.wiped { "지웠습니다" } else { "최근 문서와 문서마다 보던 자리를 지웁니다. 파일은 그대로 있습니다." }).children((!self.wiped).then(|| button(t, "wipe", "지우기").border_1().border_color(rgba(t.line)).on_click(cx.listener(|s, _, w, cx| { s.wiped = true; if let Some(f) = s.forget.clone() { w.defer(cx, move |w, cx| f(w, cx)) } cx.notify() })))))
            .child(div().mt(px(14.0)).text_size(px(12.5)).text_color(rgba(t.ink2)).child("문서는 이 컴퓨터 안에서만 읽고 저장합니다."))
    }

    fn info(&self, parts: &[(&'static str, Vec<(String, String)>)], acts: &[Cmd], cx: &mut Context<Self>) -> Div {
        let t = self.theme;
        let body = parts.iter().filter(|p| !p.1.is_empty()).map(|(name, l)| div().mt(px(12.0)).child(div().mb(px(3.0)).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(t.ink2)).child(*name)).children(l.iter().map(|(k, v)| div().flex().gap(px(14.0)).py(px(3.0)).child(div().flex_none().w(px(128.0)).text_color(rgba(t.ink2)).child(k.clone())).child(div().flex_1().min_w_0().child(v.clone())))));
        let acts: Vec<_> = acts.iter().enumerate().map(|(i, c)| { let c = c.clone(); button(t, ("act", i), c.name.clone()).border_1().border_color(rgba(t.line)).on_click(cx.listener(move |s, _, w, cx| s.run(Some(c.clone()), w, cx))) }).collect();
        div().flex().flex_col().min_h_0().child(div().id("facts").min_h_0().overflow_y_scroll().px(px(20.0)).children(body)).child(div().flex().flex_none().gap(px(8.0)).p(px(18.0)).children(acts))
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let field = matches!(self.kind, Kind::Find(..) | Kind::Keys(_) | Kind::Ask(_));
        self.ask.update(cx, |f, _| f.ink = t.ink);
        let empty = self.ask.read(cx).text.is_empty();
        let body = match &self.kind {
            Kind::Find(..) | Kind::Keys(_) => self.rows(cx),
            Kind::Settings => self.settings(cx),
            Kind::Info(p, a) => self.info(p, a, cx),
            Kind::Ask(_) => div().h(px(8.0)),
            Kind::Sure(why, acts) => div().px(px(20.0)).pb(px(18.0)).child(div().text_color(rgba(t.ink2)).child(why.clone())).child(div().flex().justify_end().gap(px(8.0)).mt(px(20.0))
                .child(button(t, "none", "취소").border_1().border_color(rgba(t.line)).on_click(cx.listener(|_, _, _, cx| cx.emit(Done))))
                .children(acts.iter().enumerate().rev().map(|(i, c)| { let c = c.clone(); button(t, ("sure", i), c.name.clone()).border_1().border_color(rgba(t.line)).when(i == 0, |d| d.bg(rgba(t.accent)).text_color(rgba(0xffffffff)).font_weight(FontWeight::SEMIBOLD)).on_click(cx.listener(move |s, _, w, cx| s.run(Some(c.clone()), w, cx))) }))),
        };
        let h = f32::from(window.viewport_size().height);
        let head = div().flex().flex_none().items_center().justify_between().pl(px(20.0)).pr(px(12.0)).pt(px(13.0)).pb(px(7.0)).child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).child(self.title.clone()))
            .child(button(t, "shut", "").aria_label("닫기").child(icon::line("x", t.ink2, 14.0)).on_click(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let ask = div().relative().flex().flex_none().items_center().gap(px(9.0)).mx(px(14.0)).mb(px(9.0)).px(px(12.0)).h(px(38.0)).rounded(px(9.0)).border_1().border_color(rgba(t.mark)).children((!matches!(self.kind, Kind::Ask(_))).then(|| icon::line("find", t.ink2, 15.0)))
            .child(div().relative().flex_1().h(px(24.0)).py(px(1.0)).children(empty.then(|| div().absolute().left_0().top(px(1.0)).text_color(rgba(t.ink2)).child(self.hint.clone()))).child(self.ask.clone()));
        let card = div().id("panel").occlude().flex().flex_col().w(px(match self.kind { Kind::Ask(_) => 380.0, Kind::Sure(..) => 460.0, _ => 600.0 })).max_w_full().max_h(px((h - 130.0).min(640.0))).rounded(px(16.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).shadow_2xl()
            .on_key_down(cx.listener(Self::key)).role(gpui::Role::Dialog).aria_label(self.title.clone())
            .child(head).children(field.then_some(ask)).child(body)
            // 칸이 없는 창도 Esc를 받을 곳이 있어야 한다.
            .children((!field).then(|| div().absolute().size(px(1.0)).opacity(0.0).child(self.ask.clone())));
        div().id("shade").occlude().absolute().inset_0().flex().justify_center().items_start().pt(px(66.0)).px(px(20.0)).bg(rgba(0x0000003d))
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(Done)))
            .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(card).with_animation("panel-in", Animation::new(Duration::from_millis(200)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).mt(px(-10.0 * (1.0 - k)))))
    }
}

/// 닫을 때 앞의 초점으로 돌아가게 묶어 둔 것
pub struct Held<T> { pub what: Entity<T>, pub back: Option<FocusHandle> }

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn finds_commands_and_pages(cx: &mut TestAppContext) {
        assert_eq!(["3", "3쪽", "쪽 12", "보고서3", "x"].map(page_of), [Some(3), Some(3), Some(12), None, None]);
        cx.set_global(Prefs::default());
        let (p, cx) = cx.add_window_view(|w, cx| {
            let e = |n: &'static str, g| Entry { cmd: Cmd::new(n, "", Rc::new(|_, _| {})).of(g), sub: String::new(), plus: 0, more: false };
            Panel::new(Kind::Find(vec![e("인쇄", "기능"), e("인사.docx", "열린 문서"), e("찾기", "기능")], Some((5, "쪽", Rc::new(|_, _, _| {})))), "", "", crate::grid::theme("", false), w, cx)
        });
        let names = |p: &Panel, cx: &App| p.found(cx).iter().map(|c| c.name.to_string()).collect::<Vec<_>>();
        p.update(cx, |p, cx| { assert_eq!(names(p, cx), ["인쇄", "찾기", "인사.docx"]); p.ask.update(cx, |f, _| f.text = "인사".into()); assert_eq!(names(p, cx), ["인사.docx"]); p.ask.update(cx, |f, _| f.text = "5쪽".into()); assert_eq!(names(p, cx), ["5쪽으로 이동"]); p.ask.update(cx, |f, _| f.text = "6".into()); assert!(names(p, cx).is_empty()) });
    }
}
