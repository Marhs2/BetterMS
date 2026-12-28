//! 처음 화면: 파일을 놓는 곳, 지난번 문서, 최근 문서.

use crate::field::Field;
use crate::grid::{theme, Theme};
use crate::icon;
use crate::recent::{self, now, when, Doc, Place, Recent};
use crate::view::{button, name_of};
use crate::cmd::{caps, ctrl};
use gpui::{div, prelude::*, px, rgba, Animation, AnimationExt, AnyElement, Context, Div, Entity, EventEmitter, FontWeight, KeyDownEvent, ScrollHandle, Task, Window};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub enum Go { Open(Vec<String>), Pick, /** 이 확장자의 새 문서 */ New(&'static str) }
/// 새로 만들 수 있는 것: (확장자, 그림, 이름)
pub const NEW: [(&str, &str, &str); 6] = [("docx", "docx", "Word"), ("xlsx", "xlsx", "Excel"), ("pptx", "pptx", "PowerPoint"), ("hwpx", "hwp", "한글"), ("txt", "text", "텍스트"), ("md", "text", "Markdown")];
impl EventEmitter<Go> for Home {}

pub struct Home {
    pub dark: bool,
    /// 파일을 창 위로 끌고 온 동안
    pub over: bool,
    /// 열어 둔 탭이 있으면 지난번 문서를 권하지 않는다.
    pub tabs: bool,
    pub ask: Entity<Field>,
    recent: Recent,
    file: Option<PathBuf>,
    again: Vec<String>,
    lost: HashSet<String>,
    /// 화살표로 고른 줄
    at: Option<usize>,
    hover: bool,
    open: f64,
    last: Instant,
    /// 줄이 차례로 나타나는 움직임을 화면이 다시 보일 때마다 새로 한다.
    turn: usize,
    undo: Option<(String, Vec<Doc>)>,
    list: ScrollHandle,
    job: Task<()>,
}

fn folder(path: &str) -> String { Path::new(path).parent().map_or(String::new(), |p| p.to_string_lossy().into_owned()) }

/// 친 낱말이 이름이나 폴더에 모두 있는 것. 이름에 있는 것이 먼저다.
fn sift(docs: &[Doc], q: &str) -> Vec<Doc> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() { return docs.iter().filter(|d| d.pin).chain(docs.iter().filter(|d| !d.pin)).cloned().collect() }
    let has = |t: &str| { let t = t.to_lowercase(); words.iter().all(|w| t.contains(w)) };
    let mut found: Vec<Doc> = docs.iter().filter(|d| has(&d.path)).cloned().collect();
    found.sort_by_key(|d| !has(&name_of(&d.path).0));
    found
}

impl Home {
    pub fn new(dark: bool, cx: &mut Context<Self>) -> Home {
        let ask = cx.new(Field::new);
        cx.observe(&ask, |s, _, cx| { s.at = None; cx.notify() }).detach();
        let file = recent::file();
        let recent = file.as_deref().map(Recent::load).unwrap_or_default();
        Home { dark, over: false, tabs: false, ask, again: recent.open.clone(), recent, file, lost: HashSet::new(), at: None, hover: false, open: 0.0, last: Instant::now(), turn: 0, undo: None, list: ScrollHandle::new(), job: Task::ready(()) }
    }

    /// 화면에 다시 보일 때마다 부른다.
    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask.update(cx, |f, _| f.clear());
        (self.at, self.undo, self.turn) = (None, None, self.turn + 1);
        // 바로 치면 찾기가 되도록 늘 찾기 칸에 초점을 둔다.
        self.ask.read(cx).focus.clone().focus(window, cx);
        let paths: Vec<String> = self.recent.docs.iter().map(|d| d.path.clone()).collect();
        // shortcut: 끊긴 네트워크 드라이브가 하나라도 있으면 없어진 파일 표시가 모두 늦는다. 문제가 되면 드라이브마다 따로 묻는다.
        let work = cx.background_spawn(async move { paths.into_iter().filter(|p| !Path::new(p).exists()).collect() });
        self.job = cx.spawn(async move |me, cx| { let lost = work.await; let _ = me.update(cx, |s, cx| { s.lost = lost; cx.notify() }); });
        cx.notify();
    }

    fn change(&mut self, f: impl FnOnce(&mut Recent)) { self.recent.change(self.file.as_deref(), f) }
    pub fn remember(&mut self, path: &str) { self.change(|r| r.add(path, now().timestamp().as_millisecond())) }
    /// 문서마다 보던 자리를 적어 둔다.
    pub fn mark(&mut self, at: Vec<(String, Place)>) { self.change(|r| for (p, at) in at { if let Some(d) = r.docs.iter_mut().find(|d| d.path == p) { d.at = Some(at) } }) }
    pub fn place(&self, path: &str) -> Option<Place> { self.recent.docs.iter().find(|d| d.path == path)?.at.clone() }
    pub fn docs(&self) -> &[Doc] { &self.recent.docs }
    pub fn again(&self) -> &[String] { &self.again }
    pub fn forget(&mut self, cx: &mut Context<Self>) { self.change(|r| r.docs.clear()); (self.again, self.undo) = (vec![], None); cx.notify() }
    /// 열어 둔 문서를 적어 둔다.
    pub fn keep(&mut self, open: Vec<String>) { self.tabs = !open.is_empty(); self.change(|r| r.open = open) }

    fn pin(&mut self, path: &str, cx: &mut Context<Self>) {
        self.change(|r| for d in &mut r.docs { if d.path == path { d.pin = !d.pin } });
        cx.notify();
    }
    fn remove(&mut self, path: &str, cx: &mut Context<Self>) {
        let was = self.recent.docs.clone();
        self.change(|r| r.docs.retain(|d| d.path != path));
        self.undo = Some((format!("{}: 목록에서 지웠습니다", name_of(path).0), was));
        self.at = self.at.map(|i| i.min(self.recent.docs.len().saturating_sub(1))).filter(|_| !self.recent.docs.is_empty());
        cx.notify();
    }
    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some((_, was)) = self.undo.take() else { return };
        self.change(|r| { r.docs.retain(|d| was.iter().all(|w| w.path != d.path)); r.docs.extend(was) });
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        if ctrl(m) || m.alt { return }
        let q = self.ask.read(cx).text.trim().to_string();
        let list = sift(&self.recent.docs, &q);
        match (k, self.at) {
            ("down", at) => self.at = at.map_or(Some(0), |i| Some(i + 1)).map(|i| i.min(list.len().saturating_sub(1))).filter(|_| !list.is_empty()),
            ("up", at) => self.at = at.and_then(|i| i.checked_sub(1)),
            ("delete", Some(i)) if i < list.len() => self.remove(&list[i].path, cx),
            ("enter", at) if at.is_some() || !q.is_empty() => if let Some(d) = list.get(at.unwrap_or(0)) { cx.emit(Go::Open(vec![d.path.clone()])) },
            ("enter", _) => cx.emit(Go::Pick),
            ("escape", _) => { self.ask.update(cx, |f, _| f.clear()); self.at = None }
            _ => return,
        }
        // 제목은 줄로 세지 않으므로 고른 줄의 자리를 화면에서 찾아 민다.
        if let Some(i) = self.at { self.list.scroll_to_item(spots(&list, !q.is_empty())[i]) }
        cx.stop_propagation();
        cx.notify();
    }

    fn row(&self, i: usize, d: &Doc, time: String, k: f32, t: Theme, cx: &mut Context<Self>) -> Div {
        let (name, kind) = name_of(&d.path);
        let (lost, pin) = (self.lost.contains(&d.path), d.pin);
        let group = format!("row{i}");
        let small = |id: &'static str, glyph, color: u32, say: &'static str| div().id((id, i)).flex().items_center().justify_center().size(px(30.0)).rounded(px(7.0)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x17))).role(gpui::Role::Button).aria_label(say).child(icon::line(glyph, color, 15.0));
        let (a, b, c) = (d.path.clone(), d.path.clone(), d.path.clone());
        let surface = rgba(t.surface & !0xff | if self.dark { 0x60 } else { 0xb8 });
        div().relative().group(group.clone())
            .child(div().id(("open", i)).flex().items_center().gap(px(14.0 * k)).px(px(12.0 * k)).py(px(7.0 * k)).rounded(px(10.0)).group_hover(group.clone(), move |s| s.bg(surface)).when(self.at == Some(i), |s| s.bg(rgba(t.surface))).role(gpui::Role::Button).aria_label(name.clone())
                .child(div().when(lost, |s| s.opacity(0.4)).child(icon::file(kind, 27.0 * k)))
                .child(div().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::SEMIBOLD).when(lost, |s| s.text_color(rgba(t.ink2))).child(name)).child(div().whitespace_nowrap().overflow_hidden().text_ellipsis_start().text_size(px(12.5 * k)).text_color(rgba(t.ink2)).child(folder(&d.path))))
                .child(div().flex_none().min_w(px(66.0 * k)).flex().justify_end().text_size(px(12.5 * k)).text_color(rgba(t.ink2)).group_hover(group.clone(), |s| s.opacity(0.0)).child(if lost { "파일이 없습니다".into() } else { time }))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Go::Open(vec![a.clone()])))))
            .child(div().absolute().right(px(8.0)).top_0().h_full().flex().items_center().gap(px(2.0)).when(self.at != Some(i), |s| s.invisible()).group_hover(group, |s| s.visible())
                .when(self.at == Some(i), |s| s.opacity(0.0).hover(|s| s.opacity(1.0)))
                .child(small("pin", if pin { "pinned" } else { "pin" }, if pin { t.mark } else { t.ink2 }, if pin { "고정 풀기" } else { "위에 고정" }).on_click(cx.listener(move |s, _, _, cx| s.pin(&b, cx))))
                .child(small("rm", "x", t.ink2, "목록에서 지우기").on_click(cx.listener(move |s, _, _, cx| s.remove(&c, cx)))))
    }

    fn hero(&self, first: bool, k: f32, t: Theme, cx: &mut Context<Self>) -> Div {
        let key = |s: &'static str| div().px(px(6.0)).rounded(px(5.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_size(px(12.0 * k)).child(s);
        let drop = div().id("drop").flex().flex_col().items_center().gap(px(4.0)).pt(px(if first { 40.0 } else { 34.0 } * k)).pb(px(28.0 * k)).px(px(if first { 56.0 } else { 20.0 } * k)).rounded(px(18.0)).hover(|s| s.bg(rgba(t.surface & !0xff | 0x8c))).role(gpui::Role::Button).aria_label("파일 열기")
            .on_hover(cx.listener(|s, on, _, cx| { s.hover = *on; cx.notify() })).on_click(cx.listener(|_, _, _, cx| cx.emit(Go::Pick)))
            .child(icon::fan(self.open as f32, if first { 1.2 } else { 1.0 } * k))
            .child(div().mt(px(if first { 34.0 } else { 26.0 } * k)).text_size(px(if first { 25.0 } else { 21.0 } * k)).font_weight(FontWeight::BOLD).child(if self.over { "놓으면 엽니다" } else { "파일을 여기에 놓으세요" }))
            .child(div().flex().items_center().gap(px(4.0)).text_color(rgba(t.ink2)).when(self.over, |s| s.opacity(0.0)).child(div().mr(px(5.0)).child("눌러서 고르기")).children(caps("Ctrl+O").into_iter().map(key)));
        let again = (!self.tabs && !self.again.is_empty()).then(|| {
            let names: Vec<_> = self.again.iter().map(|p| name_of(p)).collect();
            div().id("again").flex().items_center().gap(px(14.0)).w_full().max_w(px(320.0 * k)).px(px(14.0)).py(px(11.0)).rounded(px(12.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface & !0xff | 0xb8)).hover(|s| s.bg(rgba(t.surface))).role(gpui::Role::Button).aria_label("지난번 문서 다시 열기")
                .child(div().flex().flex_none().children(names.iter().take(3).enumerate().map(|(i, n)| div().when(i > 0, |s| s.ml(px(-8.0))).child(icon::file(n.1, 23.0)))))
                .child(div().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(format!("지난번 문서 {}개 다시 열기", names.len()))).child(div().truncate().text_size(px(12.5 * k)).text_color(rgba(t.ink2)).child(names.iter().map(|n| n.0.as_str()).collect::<Vec<_>>().join(", "))))
                .on_click(cx.listener(|s, _, _, cx| cx.emit(Go::Open(s.again.clone()))))
        });
        let make = div().flex().flex_col().items_center().gap(px(6.0)).child(div().text_size(px(12.5 * k)).text_color(rgba(t.ink2)).child("새로 만들기"))
            .child(div().flex().flex_wrap().justify_center().max_w(px(260.0 * k)).gap(px(4.0)).children(NEW.map(|(ext, kind, name)| div().id(ext).flex().flex_col().items_center().gap(px(6.0)).w(px(80.0 * k)).py(px(9.0)).rounded(px(12.0)).hover(|s| s.bg(rgba(t.surface & !0xff | 0xb8))).role(gpui::Role::Button).aria_label(format!("새 {name} 문서"))
                .child(icon::file(kind, 24.0 * k)).child(div().text_size(px(12.5 * k)).font_weight(FontWeight::MEDIUM).child(name)).on_click(cx.listener(move |_, _, _, cx| cx.emit(Go::New(ext)))))));
        div().flex().flex_none().flex_col().items_center().gap(px(22.0)).when(!first, |s| s.w(px(340.0 * k))).child(drop.when(!first, |s| s.w_full())).child(make).children(again)
    }

    /// 처음 쓰는 사람에게는 목록 대신 무엇을 열 수 있고 무엇을 하지 않는지 말한다.
    fn intro(&self, k: f32, t: Theme) -> Div {
        let words = [("열어서 바로 고침", "저장하기 전에는 원본이 그대로입니다"), ("파일을 잠그지 않음", "보는 동안에도 다른 프로그램에서 저장할 수 있습니다"), ("밖으로 보내지 않음", "문서는 이 PC 안에서만 읽습니다"), ("광고 없음", "로그인도 필요 없습니다")]
            .map(|(a, b)| div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(a)).child(div().mt(px(2.0)).text_size(px(13.0 * k)).text_color(rgba(t.ink2)).child(b)));
        div().flex().flex_col().items_center().gap(px(24.0 * k)).w(px(760.0 * k)).max_w_full()
            .child(div().text_size(px(13.0 * k)).text_color(rgba(t.ink2)).child("PDF, CSV, 텍스트, 그림도 열 수 있습니다. 옛 형식(.doc, .xls, .ppt)은 Office에서 새 형식으로 저장한 뒤 여세요."))
            .child(div().flex().w_full().gap(px(22.0)).pt(px(24.0)).border_t_1().border_color(rgba(t.line)).children(words))
    }

    fn rows(&self, q: &str, list: &[Doc], k: f32, room: f32, t: Theme, cx: &mut Context<Self>) -> Div {
        let (now, mut group, mut out) = (now(), "", Vec::<AnyElement>::new());
        for (i, d) in list.iter().enumerate() {
            let (g, time) = when(d.t, &now);
            let g = if d.pin { "고정" } else { g };
            if q.is_empty() && g != group {
                group = g;
                out.push(div().mt(px(16.0 * k)).mb(px(4.0)).mx(px(12.0 * k)).text_size(px(12.5 * k)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(t.ink2)).child(g).into_any_element());
            }
            // 위에서부터 조금씩 늦게 떠오른다.
            let late = i.min(12) as f32 * 0.026;
            out.push(self.row(i, d, time, k, t, cx).with_animation(("row", self.turn * 1000 + i), Animation::new(Duration::from_millis(800)), move |d, n| {
                let n = 1.0 - (1.0 - ((n * 0.8 - late) / 0.45).clamp(0.0, 1.0)).powi(4);
                d.opacity(n).top(px(12.0 * (1.0 - n)))
            }).into_any_element());
        }
        if list.is_empty() { out.push(div().mt(px(14.0)).mx(px(12.0 * k)).text_color(rgba(t.ink2)).child(format!("'{q}'에 맞는 최근 문서가 없습니다")).into_any_element()) }
        let show = !q.is_empty() || self.recent.docs.len() > 8;
        self.ask.update(cx, |f, _| f.ink = t.ink);
        let ask = div().relative().w(px(210.0)).h(px(32.0)).px(px(11.0)).py(px(5.0)).rounded(px(8.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface & !0xff | 0xb8)).when(!show, |s| s.opacity(0.0))
            .children(q.is_empty().then(|| div().absolute().left(px(13.0)).top(px(5.0)).text_color(rgba(t.ink2)).child("이름이나 폴더로 찾기"))).child(self.ask.clone());
        div().flex().flex_col().min_h_0().flex_1().max_w(px(600.0 * k)).max_h(px(room)).when(!q.is_empty(), |s| s.h_full())
            .child(div().flex().flex_none().items_center().justify_between().h(px(34.0)).px(px(12.0 * k)).child(div().text_size(px(17.0 * k)).font_weight(FontWeight::BOLD).child("최근 문서")).child(ask))
            .child(div().id("rows").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.list).pb(px(24.0)).children(out))
    }
}

/// 줄마다 화면에서 몇 번째 조각인지. 묶음 제목도 한 조각이다.
fn spots(list: &[Doc], found: bool) -> Vec<usize> {
    let (now, mut group, mut n) = (now(), "", 0);
    list.iter().map(|d| {
        let g = if d.pin { "고정" } else { when(d.t, &now).0 };
        if !found && g != group { group = g; n += 1 }
        n += 1;
        n - 1
    }).collect()
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dt = self.last.elapsed().as_secs_f64().min(0.034);
        self.last = Instant::now();
        let to = if self.over { 2.0 } else if self.hover { 1.0 } else { 0.0 };
        self.open = to + (self.open - to) * (-11.0 * dt).exp();
        if (self.open - to).abs() < 0.003 { self.open = to } else { window.request_animation_frame() }
        let t = theme("", self.dark);
        let [w, h] = [window.viewport_size().width, window.viewport_size().height].map(f32::from);
        let k = (w / 1360.0).min(h / 840.0).clamp(1.0, 1.35);
        let q = self.ask.read(cx).text.trim().to_string();
        let first = self.recent.docs.is_empty();
        let root = div().id("home").relative().size_full().flex().items_center().justify_center().px(px(36.0)).text_size(px(14.0 * k)).capture_key_down(cx.listener(Self::key));
        let root = if first {
            root.flex_col().gap(px(30.0 * k)).child(self.hero(true, k, t, cx)).child(self.intro(k, t).when(self.over, |s| s.opacity(0.3)))
                // 목록이 없어도 키를 받을 곳은 있어야 한다.
                .child(div().absolute().size(px(1.0)).opacity(0.0).child(self.ask.clone()))
        } else {
            let list = sift(&self.recent.docs, &q);
            root.gap(px((w * 0.06).clamp(32.0, 84.0))).child(self.hero(false, k, t, cx)).child(self.rows(&q, &list, k, h - 84.0, t, cx).when(self.over, |s| s.opacity(0.3)))
        };
        let undo = self.undo.as_ref().map(|(say, _)| div().absolute().bottom(px(24.0)).left_0().w_full().flex().justify_center().child(
            div().flex().items_center().gap(px(10.0)).pl(px(16.0)).pr(px(8.0)).py(px(7.0)).rounded(px(12.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).shadow_lg().child(say.clone()).child(button(t, "undo", "되돌리기").text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD).on_click(cx.listener(|s, _, _, cx| s.undo(cx))))));
        root.children(undo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sifts_names_before_folders() {
        let docs = [("/보고서/매출.xlsx", 3, false), ("/일/보고서.docx", 2, false), ("/일/발표.pptx", 1, true)].map(|(p, t, pin)| Doc { path: p.into(), t, pin, at: None });
        let names = |q: &str| sift(&docs, q).iter().map(|d| name_of(&d.path).0).collect::<Vec<_>>();
        assert_eq!(names(""), ["발표.pptx", "매출.xlsx", "보고서.docx"]);
        assert_eq!(names("보고서"), ["보고서.docx", "매출.xlsx"]);
        assert_eq!(names("일 PPTX"), ["발표.pptx"]);
        assert_eq!(spots(&sift(&docs, ""), false), [1, 3, 4]);
    }
}
