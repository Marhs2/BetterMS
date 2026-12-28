//! 한 줄 입력칸. 한글처럼 조합하는 글자는 운영체제의 입력기가 `EntityInputHandler`로 넣어 준다.

use crate::grid::FONT;
use crate::cmd::ctrl;
use gpui::{canvas, div, fill, font, point, prelude::*, px, rgba, size, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, ShapedLine, TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window};
use std::ops::Range;

pub struct Field {
    pub text: String,
    pub focus: FocusHandle,
    pub ink: u32,
    /// 암호라서 점으로 보인다.
    pub secret: bool,
    /// 시트의 칸을 고치는 입력칸. 초점과 키는 시트가 쥐고 있고, 줄을 바꿀 수 있다.
    pub guest: bool,
    /// 글만 받고 그리지 않는다.
    pub quiet: bool,
    pub size: f32,
    /// 고른 글 (바이트). 비어 있으면 커서 자리
    pick: Range<usize>,
    /// 고른 글의 앞쪽 끝에 커서가 있다.
    back: bool,
    /// 조합 중인 글 (바이트)
    mark: Option<Range<usize>>,
    /// 그린 줄과 그 왼쪽 끝
    line: Option<(ShapedLine, Pixels)>,
    /// 되돌릴 글
    past: Vec<(String, Range<usize>)>,
    /// 조합하던 도중에 거둬 간 글. 입력기가 뒤늦게 한 번 더 넣으면 버린다.
    late: Option<String>,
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
        Field { text: String::new(), focus: cx.focus_handle(), ink: 0xff, secret: false, guest: false, quiet: false, size: 14.0, pick: 0..0, back: false, mark: None, line: None, past: vec![], late: None }
    }
    pub fn clear(&mut self) { (self.text, self.pick, self.mark, self.past) = (String::new(), 0..0, None, vec![]) }
    pub fn select_all(&mut self) {
        (self.pick, self.back) = (0..self.text.len(), false);
    }
    /// 글을 넣고 커서를 끝에 둔다.
    pub fn fill(&mut self, text: String) { self.clear(); self.pick = text.len()..text.len(); self.text = text }
    /// 적은 글을 가져가고 비운다. 조합하던 글자도 적힌 데까지 가져간다.
    pub fn take(&mut self) -> String {
        self.late = self.mark.take().map(|m| self.text[m].to_string());
        let t = std::mem::take(&mut self.text);
        self.clear();
        t
    }
    /// 입력기가 글자를 조합하는 중인지
    pub fn composing(&self) -> bool { self.mark.is_some() }
    pub fn caret(&self) -> usize { if self.back { self.pick.start } else { self.pick.end } }
    /// `r`에 있는 글을 바꾼다. 넣은 글이 놓인 자리를 돌려준다.
    pub fn swap(&mut self, r: Range<usize>, new: &str) -> Range<usize> { (self.pick, self.mark) = (r, None); self.put(None, new) }
    pub fn insert(&mut self, new: &str) { self.put(None, new); }
    fn undo(&mut self) { if let Some((t, p)) = self.past.pop() { (self.text, self.pick, self.back, self.mark) = (t, p, false, None) } }
    fn range8(&self, r: Range<usize>) -> Range<usize> {
        to8(&self.text, r.start)..to8(&self.text, r.end)
    }
    /// 넣고 난 뒤 넣은 글이 놓인 자리를 돌려준다.
    fn put(&mut self, r: Option<Range<usize>>, new: &str) -> Range<usize> {
        let mark = self.mark.take();
        // 한 글자를 조합하는 동안은 한 번으로 친다.
        if mark.is_none() && !self.secret { self.past.push((self.text.clone(), self.pick.clone())); if self.past.len() > 100 { self.past.remove(0); } }
        let r = r.map(|r| self.range8(r)).or(mark).unwrap_or(self.pick.clone());
        self.text.replace_range(r.clone(), new);
        let at = r.start..r.start + new.len();
        (self.pick, self.back) = (at.end..at.end, false);
        at
    }
    /// 커서를 옮긴다. `more`면 고르던 데서 넓힌다.
    fn go(&mut self, to: usize, more: bool) {
        let from = if !more { to } else if self.back { self.pick.end } else { self.pick.start };
        (self.pick, self.back) = (from.min(to)..from.max(to), to < from);
    }
    /// 커서에서 한 글자나 한 낱말 떨어진 자리
    fn beside(&self, ahead: bool, word: bool) -> usize {
        let (at, mut seen) = (self.caret(), false);
        let mut stop = |c: char| { let w = c.is_alphanumeric(); let end = seen && !w; seen |= w; end };
        if ahead { let t = &self.text[at..]; let i = if word { t.char_indices().find(|c| stop(c.1)).map(|c| c.0) } else { t.char_indices().nth(1).map(|c| c.0) }; at + i.unwrap_or(t.len()) }
        else { let t = &self.text[..at]; if word { t.char_indices().rev().find(|c| stop(c.1)).map_or(0, |(i, c)| i + c.len_utf8()) } else { t.char_indices().next_back().map_or(0, |c| c.0) } }
    }
    /// 화면에 적는 글: 암호는 점으로, 줄 바꿈은 ↵로
    fn seen(&self, t: &str) -> String { if self.secret { "•".repeat(t.chars().count()) } else { t.replace('\n', "↵") } }
    fn seen_at(&self, i: usize) -> usize { self.seen(&self.text[..i.min(self.text.len())]).len() }
    fn under(&self, x: Pixels) -> usize {
        let Some((l, left)) = &self.line else { return self.text.len() };
        let k = l.closest_index_for_x(x - *left);
        self.text.char_indices().map(|c| c.0).find(|i| self.seen_at(*i) >= k).unwrap_or(self.text.len())
    }
    fn press(&mut self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if e.click_count > 1 { self.select_all() } else { self.go(self.under(e.position.x), e.modifiers.shift) }
        if self.guest { cx.stop_propagation() }
        cx.notify();
    }
    fn drag(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) { if e.pressed_button == Some(MouseButton::Left) { self.go(self.under(e.position.x), true); cx.notify() } }
    pub fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (&e.keystroke, e.keystroke.modifiers);
        let word = if crate::cmd::MAC { m.alt } else { m.control };
        let cut = |s: &Self, cx: &mut Context<Self>| cx.write_to_clipboard(ClipboardItem::new_string(s.text[s.pick.clone()].into()));
        match k.key.as_str() {
            // 고른 것이 있으면 먼저 그 끝으로 간다.
            "left" if !m.shift && !self.pick.is_empty() => self.go(self.pick.start, false),
            "right" if !m.shift && !self.pick.is_empty() => self.go(self.pick.end, false),
            d @ ("left" | "right") => self.go(self.beside(d == "right", word), m.shift),
            "home" => self.go(0, m.shift),
            "end" => self.go(self.text.len(), m.shift),
            "backspace" | "delete" => {
                if self.pick.is_empty() { self.go(self.beside(k.key == "delete", word), true) }
                self.put(None, "");
            }
            "a" if ctrl(m) => self.select_all(),
            "c" if ctrl(m) && !self.pick.is_empty() && !self.secret => cut(self, cx),
            "x" if ctrl(m) && !self.pick.is_empty() && !self.secret => { cut(self, cx); self.put(None, ""); }
            "z" if ctrl(m) && !m.shift => self.undo(),
            "v" if ctrl(m) => if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) { let t = t.replace("\r\n", "\n"); self.put(None, &if self.guest { t.trim_end_matches('\n').to_string() } else { t.replace(['\n', '\r', '\t'], " ") }); },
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
        Some(UTF16Selection { range: to16(&self.text, self.pick.start)..to16(&self.text, self.pick.end), reversed: self.back })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        (self.pick, self.back) = (self.range8(r), false);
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
        if self.late.take().is_some_and(|l| l == new) { return }
        self.put(r, new);
        self.mark = None;
        cx.notify();
    }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, pick: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        // 조합을 끝내는 빈 글은 고친 것으로 치지 않는다.
        if new.is_empty() && self.mark.is_none() && r.is_none() { return }
        let at = self.put(r, new);
        if let Some(p) = pick { self.pick = at.start + to8(new, p.start)..at.start + to8(new, p.end) }
        self.mark = Some(at).filter(|a| !a.is_empty());
        cx.notify();
    }
    fn bounds_for_range(&mut self, r: Range<usize>, b: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let (r, (l, left)) = (self.range8(r), self.line.as_ref()?);
        let x = |i: usize| *left + l.x_for_index(self.seen_at(i).min(l.len()));
        Some(Bounds { origin: point(x(r.start), b.origin.y), size: size(x(r.end) - x(r.start), b.size.height) })
    }
    /// 거둬 간 글을 조합하던 입력기를 멈추게 한다.
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool { self.late.is_none() }
    fn character_index_for_point(&mut self, _: gpui::Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        if self.late.is_some() { cx.on_next_frame(window, |f, _, cx| { f.late = None; cx.notify() }) }
        let draw = move |b: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut gpui::App| {
            let (focus, text, ink, pick, mark, at, high, quiet) = { let f = me.read(cx); let at = |r: &Range<usize>| f.seen_at(r.start)..f.seen_at(r.end); (f.focus.clone(), f.seen(&f.text), rgba(f.ink), at(&f.pick), f.mark.as_ref().map(at), f.seen_at(f.caret()), f.size, f.quiet) };
            window.handle_input(&focus, ElementInputHandler::new(b, me.clone()), cx);
            let part = |len: usize, on: bool| TextRun { len, font: font(FONT), color: ink.into(), background_color: None, underline: on.then_some(UnderlineStyle { thickness: px(1.0), color: None, wavy: false }), strikethrough: None };
            let m = mark.unwrap_or(0..0);
            let runs: Vec<TextRun> = [part(m.start, false), part(m.len(), true), part(text.len() - m.end, false)].into_iter().filter(|r| r.len > 0).collect();
            let line = window.text_system().shape_line(text.into(), px(high), &runs, None);
            // 커서가 늘 보이도록 긴 글은 왼쪽으로 민다.
            let over = (line.x_for_index(at) - b.size.width + px(3.0)).max(px(0.0));
            let x = |i: usize| b.origin.x + line.x_for_index(i) - over;
            if !quiet { window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                if !pick.is_empty() { window.paint_quad(fill(Bounds { origin: point(x(pick.start), b.origin.y), size: size(x(pick.end) - x(pick.start), b.size.height) }, rgba(0x0e7a4840))) }
                let _ = line.paint(point(b.origin.x - over, b.origin.y), b.size.height, TextAlign::Left, None, window, cx);
                if focus.is_focused(window) { window.paint_quad(fill(Bounds { origin: point(x(at), b.origin.y + px(2.0)), size: size(px(1.5), b.size.height - px(4.0)) }, ink)) }
            }) }
            me.update(cx, |f, _| f.line = Some((line, b.origin.x - over)));
        };
        if self.quiet { return div().size_full().child(canvas(|_, _, _| (), draw).size_full()) }
        let root = div().size_full().cursor_text().on_mouse_down(MouseButton::Left, cx.listener(Self::press)).on_mouse_move(cx.listener(Self::drag));
        (if self.guest { root } else { root.track_focus(&self.focus).on_key_down(cx.listener(Self::key)) }).child(canvas(|_, _, _| (), draw).size_full())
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
            // 조합하던 글자를 거둬 간 뒤 입력기가 다시 넣어도 한 번뿐이다.
            f.replace_and_mark_text_in_range(None, "하", None, w, cx); // 커서는 바꾼 글 뒤에 있다
            assert_eq!((f.take().as_str(), f.accepts_text_input(w, cx)), ("😀하글", false));
            f.replace_text_in_range(None, "하", w, cx);
            f.replace_text_in_range(None, "나", w, cx);
            assert_eq!(f.text, "나");
        });
    }

    #[gpui::test]
    fn keys_select_and_undo(cx: &mut TestAppContext) {
        let (f, cx) = cx.add_window_view(|_, cx| Field::new(cx));
        f.update_in(cx, |f, w, cx| { f.focus.clone().focus(w, cx); f.fill("가나 abc".into()) });
        let word = if crate::cmd::MAC { "alt-shift-left" } else { "ctrl-shift-left" };
        cx.simulate_keystrokes(&format!("{word} shift-right"));
        f.update_in(cx, |f, w, cx| { assert_eq!((f.pick.clone(), f.back), (8..10, true)); f.replace_text_in_range(None, "\n", w, cx); assert_eq!((f.text.as_str(), f.seen_at(9)), ("가나 a\n", 11)) });
        cx.simulate_keystrokes(if crate::cmd::MAC { "cmd-z left" } else { "ctrl-z left" });
        f.update(cx, |f, _| assert_eq!((f.text.as_str(), f.pick.clone()), ("가나 abc", 8..8)));
    }
}
