//! 보는 문서와 같은 폴더의 파일 목록. 고르면 미리 보기 탭으로 열린다.

use crate::field::Field;
use crate::grid::Theme;
use crate::icon;
use crate::prefs::{self, Prefs};
use crate::seek::seek;
use crate::sheet::ask;
use crate::view::button;
use gpui::{div, prelude::*, px, rgba, uniform_list, Context, Entity, EventEmitter, FontWeight, KeyDownEvent, ScrollStrategy, Task, UniformListScrollHandle, Window};
use serde::Deserialize;

#[derive(Clone, Deserialize, PartialEq)]
pub struct File { pub name: String, pub path: String, pub kind: String, #[serde(default)] pub t: f64 }

/// 같은 폴더에서 열 수 있는 파일들. 느린 드라이브일 수 있어 뒤에서 부른다.
pub fn read(path: &str, by_date: bool) -> Result<Vec<File>, String> {
    #[derive(Deserialize)]
    struct Reply { files: Vec<File> }
    let mut l = serde_json::from_slice::<Reply>(&ask("/api/folder", serde_json::json!({ "path": path }))?).map_err(|e| e.to_string())?.files;
    if by_date { l.sort_by(|a, b| b.t.total_cmp(&a.t)) } else { l.sort_by_cached_key(|f| natural(&f.name)) }
    Ok(l)
}

/// 숫자는 크기로 견준다: 2월 < 10월
fn natural(s: &str) -> Vec<(u64, char)> {
    let (mut o, mut it) = (vec![], s.to_lowercase().chars().collect::<Vec<_>>().into_iter().peekable());
    while let Some(c) = it.next() {
        let Some(d) = c.to_digit(10) else { o.push((u64::MAX, c)); continue };
        let mut n = d as u64;
        while let Some(d) = it.peek().and_then(|c| c.to_digit(10)) { n = n.saturating_mul(10).saturating_add(d as u64).min(u64::MAX - 1); it.next(); }
        o.push((n, '0'));
    }
    o
}

/// 참이면 미리 보기가 아니라 보통 탭으로
pub struct Pick(pub String, pub bool);
impl EventEmitter<Pick> for Folder {}

pub struct Folder { pub theme: Theme, path: String, dir: String, files: Vec<File>, ask: Entity<Field>, list: UniformListScrollHandle, job: Task<()> }

fn dir_of(p: &str) -> String { std::path::Path::new(p).parent().map_or(String::new(), |d| d.to_string_lossy().into_owned()) }

impl Folder {
    pub fn new(theme: Theme, cx: &mut Context<Self>) -> Folder {
        let ask = cx.new(Field::new);
        cx.observe(&ask, |_, _, cx| cx.notify()).detach();
        Folder { theme, path: String::new(), dir: String::new(), files: vec![], ask, list: UniformListScrollHandle::new(), job: Task::ready(()) }
    }
    /// 보는 문서를 따라간다. 폴더가 같으면 표시만 옮긴다.
    pub fn follow(&mut self, path: &str, again: bool, cx: &mut Context<Self>) {
        let dir = dir_of(path);
        self.path = path.into();
        if dir != self.dir || again {
            if dir != self.dir { self.files.clear() }
            self.dir = dir;
            let (p, by) = (path.to_string(), cx.global::<Prefs>().by_date);
            let work = cx.background_spawn(async move { read(&p, by) });
            self.job = cx.spawn(async move |me, cx| { let l = work.await.unwrap_or_default(); let _ = me.update(cx, |s, cx| { s.files = l; s.mark(cx) }); });
        }
        self.mark(cx);
    }
    fn mark(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.shown(cx).iter().position(|f| f.path == self.path) { self.list.scroll_to_item(i, ScrollStrategy::Nearest) }
        cx.notify();
    }
    fn shown(&self, cx: &gpui::App) -> Vec<File> {
        let q = self.ask.read(cx).text.trim().to_string();
        self.files.iter().filter(|f| q.is_empty() || seek(&q, &f.name, "").is_some()).cloned().collect()
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let l = self.shown(cx);
        let at = l.iter().position(|f| f.path == self.path);
        let to = match e.keystroke.key.as_str() {
            "down" => at.map_or(0, |i| i + 1),
            "up" => at.map_or(0, |i| i.saturating_sub(1)),
            "enter" => { if let Some(f) = at.or(Some(0)).and_then(|i| l.get(i)) { cx.emit(Pick(f.path.clone(), true)) } return cx.stop_propagation() }
            "escape" if !self.ask.read(cx).text.is_empty() => { self.ask.update(cx, |f, cx| { f.clear(); cx.notify() }); return cx.stop_propagation() }
            _ => return,
        };
        if let Some(f) = l.get(to) { cx.emit(Pick(f.path.clone(), false)) }
        cx.stop_propagation();
    }
}

impl Render for Folder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, l, now, by) = (self.theme, self.shown(cx), self.path.clone(), cx.global::<Prefs>().by_date);
        self.ask.update(cx, |f, _| f.ink = t.ink);
        let empty = self.ask.read(cx).text.is_empty();
        let name = std::path::Path::new(&self.dir).file_name().map_or(self.dir.clone(), |n| n.to_string_lossy().into_owned());
        let order = |id: &'static str, label: &'static str, date: bool| button(t, id, label).h(px(24.0)).text_size(px(12.5)).when(by == date, |d| d.bg(rgba(t.pick)).text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD)).on_click(cx.listener(move |s, _, _, cx| { prefs::change(cx, |p| p.by_date = date); let p = s.path.clone(); s.follow(&p, true, cx) }));
        let none = l.is_empty().then(|| div().p(px(14.0)).text_size(px(13.0)).text_color(rgba(t.ink2)).child(if empty { "열 수 있는 파일이 없습니다" } else { "맞는 파일이 없습니다" }));
        let n = l.len();
        div().id("folder").flex().flex_none().flex_col().w(px(248.0)).h_full().border_r_1().border_color(rgba(t.line)).bg(rgba(t.surface)).on_key_down(cx.listener(Self::key))
            .child(div().flex().items_center().gap(px(4.0)).pl(px(14.0)).pr(px(6.0)).pt(px(8.0)).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::BOLD).child(name)).child(order("name", "이름", false)).child(order("date", "날짜", true)))
            .child(div().relative().h(px(30.0)).mx(px(10.0)).my(px(8.0)).px(px(9.0)).py(px(4.0)).rounded(px(8.0)).border_1().border_color(rgba(t.line)).children(empty.then(|| div().absolute().left(px(10.0)).top(px(4.0)).text_size(px(13.0)).text_color(rgba(t.ink2)).child("이름으로 찾기"))).child(self.ask.clone()))
            .children(none)
            .child(uniform_list("files", n, cx.processor(move |_, r: std::ops::Range<usize>, _, cx| r.map(|i| {
                let f = &l[i];
                let (on, p) = (f.path == now, f.path.clone());
                div().id(("file", i)).w_full().flex().items_center().gap(px(9.0)).h(px(32.0)).px(px(9.0)).mx(px(6.0)).rounded(px(7.0)).text_size(px(13.0)).when(on, |d| d.bg(rgba(t.pick)).font_weight(FontWeight::SEMIBOLD)).when(!on, |d| d.hover(|s| s.bg(rgba(t.ink & !0xff | 0x10)))).role(gpui::Role::Button).aria_label(f.name.clone())
                    .child(icon::file(kind(&f.kind), 14.0)).child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().text_ellipsis_middle().child(f.name.clone()))
                    .on_click(cx.listener(move |_, e: &gpui::ClickEvent, _, cx| cx.emit(Pick(p.clone(), e.click_count() > 1))))
            }).collect::<Vec<_>>())).flex_1().min_h_0().track_scroll(&self.list))
    }
}

/// 엔진이 말하는 종류를 오래 쓸 수 있는 이름으로
pub fn kind(k: &str) -> &'static str { ["docx", "xlsx", "pptx", "hwp", "pdf", "image", "text"].into_iter().find(|n| *n == k).unwrap_or("text") }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_a_folder_by_number() {
        let mut l = ["10월.xlsx", "2월.xlsx", "1월.xlsx", "가.pdf"];
        l.sort_by_cached_key(|s| natural(s));
        assert_eq!(l, ["1월.xlsx", "2월.xlsx", "10월.xlsx", "가.pdf"]);
        let l = read(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/매출.xlsx"), false).unwrap();
        assert!(l.iter().any(|f| f.name == "보고서.pdf" && f.kind == "pdf") && l.iter().all(|f| !f.name.ends_with(".py")));
    }
}
