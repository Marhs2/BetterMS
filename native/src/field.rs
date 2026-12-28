//! 한 줄 입력칸. 한글처럼 조합하는 글자는 운영체제의 입력기가 `EntityInputHandler`로 넣어 준다.

use crate::grid::FONT;
use crate::cmd::ctrl;
use gpui::{canvas, div, fill, font, point, prelude::*, px, rgba, size, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, FocusHandle, KeyDownEvent, Pixels, ShapedLine, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window};
use std::ops::Range;

pub struct Field {
    pub text: String,
    pub focus: FocusHandle,
    pub ink: u32,
    /// 암호라서 점으로 보인다.
    pub secret: bool,
    /// 고른 글 (바이트). 비어 있으면 커서 자리
    pick: Range<usize>,
    /// 조합 중인 글 (바이트)
    mark: Option<Range<usize>>,
    line: Option<ShapedLine>,
}

fn to8(s: &str, n: usize) -> usize {
    let mut k = 0;
    s.char_indices().find(|(_, c)| { let hit = k >= n; k += c.len_utf16(); hit }).map_or(s.len(), |(i, _)| i)
}
fn to16(s: &str, n: usize) -> usize {
    s[..n].encode_utf16().count()
}

impl Field {
    pub fn new(cx: &mut Context<Self>) -> Field {
        Field { text: String::new(), focus: cx.focus_handle(), ink: 0xff, secret: false, pick: 0..0, mark: None, line: None }
    }
    pub fn clear(&mut self) { (self.text, self.pick, self.mark) = (String::new(), 0..0, None) }
    pub fn select_all(&mut self) {
        self.pick = 0..self.text.len();
    }
    fn range8(&self, r: Range<usize>) -> Range<usize> {
        to8(&self.text, r.start)..to8(&self.text, r.end)
    }
    /// 넣고 난 뒤 넣은 글이 놓인 자리를 돌려준다.
    fn put(&mut self, r: Option<Range<usize>>, new: &str) -> Range<usize> {
        let r = r.map(|r| self.range8(r)).or(self.mark.take()).unwrap_or(self.pick.clone());
        self.text.replace_range(r.clone(), new);
        let at = r.start..r.start + new.len();
        self.pick = at.end..at.end;
        at
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (&e.keystroke, e.keystroke.modifiers);
        let before = self.text[..self.pick.start].char_indices().next_back().map_or(0, |c| c.0);
        let after = self.text[self.pick.end..].chars().next().map_or(self.pick.end, |c| self.pick.end + c.len_utf8());
        let mut go = |to: usize| self.pick = to..to;
        match k.key.as_str() {
            "left" => go(before),
            "right" => go(after),
            "home" => go(0),
            "end" => go(self.text.len()),
            "backspace" | "delete" => {
                if self.pick.is_empty() { self.pick = if k.key == "delete" { self.pick.end..after } else { before..self.pick.start } }
                self.put(None, "");
            }
            "a" if ctrl(m) => self.select_all(),
            "c" if ctrl(m) && !self.pick.is_empty() && !self.secret => cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.pick.clone()].into())),
            "v" if ctrl(m) => if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) { self.put(None, &t.replace(['\n', '\r', '\t'], " ")); },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(&mut self, r: Range<usize>, real: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let r = self.range8(r);
        *real = Some(to16(&self.text, r.start)..to16(&self.text, r.end));
        Some(self.text[r].into())
    }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: to16(&self.text, self.pick.start)..to16(&self.text, self.pick.end), reversed: false })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.pick = self.range8(r);
        cx.notify();
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.mark.as_ref().map(|r| to16(&self.text, r.start)..to16(&self.text, r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.mark = None;
        cx.notify();
    }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.put(r, new);
        self.mark = None;
        cx.notify();
    }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, pick: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let at = self.put(r, new);
        if let Some(p) = pick { self.pick = at.start + to8(new, p.start)..at.start + to8(new, p.end) }
        self.mark = Some(at).filter(|a| !a.is_empty());
        cx.notify();
    }
    fn bounds_for_range(&mut self, r: Range<usize>, b: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let (r, l) = (self.range8(r), self.line.as_ref()?);
        let x = |i: usize| b.origin.x + l.x_for_index(i.min(l.len()));
        Some(Bounds { origin: point(x(r.start), b.origin.y), size: size(x(r.end) - x(r.start), b.size.height) })
    }
    fn character_index_for_point(&mut self, _: gpui::Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let draw = move |b: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut gpui::App| {
            let (focus, mut text, ink, mut pick, mut mark, secret) = { let f = me.read(cx); (f.focus.clone(), f.text.clone(), rgba(f.ink), f.pick.clone(), f.mark.clone(), f.secret) };
            if secret {
                let dots = |i: usize| text[..i].chars().count() * '•'.len_utf8();
                (pick, mark) = (dots(pick.start)..dots(pick.end), mark.map(|m| dots(m.start)..dots(m.end)));
                text = "•".repeat(text.chars().count());
            }
            window.handle_input(&focus, ElementInputHandler::new(b, me.clone()), cx);
            let part = |len: usize, on: bool| TextRun { len, font: font(FONT), color: ink.into(), background_color: None, underline: on.then_some(UnderlineStyle { thickness: px(1.0), color: None, wavy: false }), strikethrough: None };
            let m = mark.unwrap_or(0..0);
            let runs: Vec<TextRun> = [part(m.start, false), part(m.len(), true), part(text.len() - m.end, false)].into_iter().filter(|r| r.len > 0).collect();
            let line = window.text_system().shape_line(text.into(), px(14.0), &runs, None);
            // 커서가 늘 보이도록 긴 글은 왼쪽으로 민다.
            let over = (line.x_for_index(pick.end) - b.size.width + px(3.0)).max(px(0.0));
            let x = |i: usize| b.origin.x + line.x_for_index(i) - over;
            window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                if !pick.is_empty() { window.paint_quad(fill(Bounds { origin: point(x(pick.start), b.origin.y), size: size(x(pick.end) - x(pick.start), b.size.height) }, rgba(0x0e7a4840))) }
                let _ = line.paint(point(b.origin.x - over, b.origin.y), b.size.height, TextAlign::Left, None, window, cx);
                if focus.is_focused(window) { window.paint_quad(fill(Bounds { origin: point(x(pick.end), b.origin.y + px(2.0)), size: size(px(1.5), b.size.height - px(4.0)) }, ink)) }
            });
            me.update(cx, |f, _| f.line = Some(line));
        };
        div().size_full().track_focus(&self.focus).cursor_text().on_key_down(cx.listener(Self::key)).child(canvas(|_, _, _| (), draw).size_full())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    /// 입력기가 "한글"을 조합하는 차례: ㅎ → 하 → 한, 확정, ㄱ → 그 → 글, 확정
    #[gpui::test]
    fn composes_hangul(cx: &mut TestAppContext) {
        let (f, cx) = cx.add_window_view(|_, cx| Field::new(cx));
        f.update_in(cx, |f, w, cx| {
            for (parts, done) in [(["ㅎ", "하", "한"], "한"), (["ㄱ", "그", "글"], "글")] {
                for p in parts { f.replace_and_mark_text_in_range(None, p, Some(1..1), w, cx) }
                f.replace_text_in_range(None, done, w, cx);
            }
            assert_eq!((f.text.as_str(), &f.mark, f.pick.clone()), ("한글", &None, 6..6));
            f.replace_and_mark_text_in_range(None, "ㅇ", None, w, cx);
            assert_eq!(f.marked_text_range(w, cx), Some(2..3));
            f.replace_and_mark_text_in_range(None, "", None, w, cx);
            assert_eq!((f.text.as_str(), &f.mark), ("한글", &None));
            f.replace_text_in_range(Some(0..1), "😀", w, cx);
            assert_eq!(f.text_for_range(2..3, &mut None, w, cx).unwrap(), "글");
        });
    }
}
