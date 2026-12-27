//! 발표 문서를 볼 때의 일: 발표 시작, 슬라이드 아래의 노트, 목록의 구역 이름

use super::*;
use gpui::CursorStyle;

impl View {
    pub fn deck(&self) -> Option<&Arc<Doc>> { self.leaf().filter(|d| d.deck) }
    pub(super) fn here_slide(&self, d: &Doc) -> usize { d.at(Sight { scroll: self.goal, ..self.sight() }) }

    /// 발표를 시작한다. `at`이 없으면 처음부터.
    fn present(&mut self, at: Option<usize>, aside: bool, cx: &mut Context<Self>) {
        let Some(d) = self.deck() else { return };
        let first = d.talk.iter().position(|t| !t.hidden);
        match at.or(first) { Some(at) => cx.emit(Say::Show(at, aside)), None => cx.emit(Say::Note(Note::new("show", "모든 슬라이드가 숨겨져 있어 발표할 것이 없습니다"))) }
    }
    fn toggle_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) { self.read.notes ^= true; self.focus.focus(w, cx); cx.notify() }

    pub(super) fn deck_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let t = self.theme();
        self.deck().map(|_| self.button("show", "").aria_label("처음부터 발표").gap(px(6.0)).text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD).child(crate::icon::line("play", t.mark, 14.0)).child("발표").on_click(cx.listener(|s, _, _, cx| s.present(None, false, cx))))
    }
    pub(super) fn deck_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        if self.deck().is_none() { return vec![] }
        let mut l = vec![
            Cmd::new("처음부터 발표", "F5", act(me, |s, _, cx| s.present(None, false, cx))).of("발표"),
            Cmd::new("지금 슬라이드부터 발표", "Shift+F5", act(me, |s, _, cx| { let at = s.deck().map(|d| s.here_slide(d)); s.present(at, false, cx) })).of("발표"),
            Cmd::new("발표자 보기로 발표", "Alt+F5", act(me, |s, _, cx| s.present(None, true, cx))).of("발표"),
            Cmd::new("슬라이드 노트", "Ctrl+Shift+N", act(me, Self::toggle_notes)).of("보기").on(self.read.notes),
        ];
        for (name, n) in [("유인물로 인쇄 (한 쪽에 3장)", 3), ("유인물로 인쇄 (한 쪽에 6장)", 6), ("노트와 함께 인쇄", 1)] { l.push(Cmd::new(name, "", act(me, move |s, _, cx| s.print(true, n, cx))).of("파일")) }
        l
    }
    pub(super) fn deck_menu(&self, me: &Entity<View>, i: Option<usize>) -> Vec<Cmd> {
        i.map(|i| Cmd::new("이 슬라이드부터 발표", "", act(me, move |s, _, cx| s.present(Some(i), false, cx)))).into_iter()
            .chain([Cmd::new(if self.read.notes { "노트 닫기" } else { "노트 보기" }, "Ctrl+Shift+N", act(me, Self::toggle_notes))]).collect()
    }

    pub(super) fn drag_notes(&mut self, bottom: f32, y: f64) { self.read.tall = Some((bottom - f32::from(self.area.origin.y) - y as f32).clamp(90.0, 600.0)) }
    pub(super) fn drop_notes(&mut self, cx: &mut Context<Self>) { if let Some(h) = self.read.tall.take() { crate::prefs::change(cx, |p| p.notes[0] = h) } }

    pub(super) fn notes(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let (d, t) = (self.deck().filter(|_| self.read.notes)?.clone(), self.theme());
        let at = self.here_slide(&d);
        // 슬라이드를 넘기면 노트도 처음부터 보인다.
        if self.read.noted != at { self.read.noted = at; self.read.page.set_offset(Default::default()) }
        let [tall, font, _] = cx.global::<Prefs>().notes;
        let bottom = f32::from(self.area.origin.y + self.area.size.height) + self.read.tall.unwrap_or(tall);
        let talk = &d.talk[at];
        let step = |id: &'static str, name: &'static str, by: f32| self.button(id, if by < 0.0 { "가−" } else { "가+" }).aria_label(name).on_click(cx.listener(move |_, _, _, cx| { crate::prefs::change(cx, |p| p.notes[1] = (p.notes[1] + by).clamp(12.0, 40.0)); cx.notify() }));
        let said = talk.comments.iter().map(|c| div().mt(px(8.0)).pt(px(4.0)).border_t_1().border_color(rgba(t.line)).when(c.re, |d| d.ml(px(20.0))).children(self.thread(&[sheet::Said(Some(c.who.clone()), c.when.as_deref().map(read::when), c.text.clone())])));
        let text = if !talk.notes.is_empty() { Some(div().child(talk.notes.clone())) } else { talk.comments.is_empty().then(|| div().text_color(rgba(t.ink2)).child("이 슬라이드에는 노트가 없습니다")) };
        Some(div().relative().flex().flex_none().flex_col().h(px(self.read.tall.unwrap_or(tall))).max_h(gpui::relative(0.7)).bg(rgba(t.surface)).border_t_1().border_color(rgba(t.line))
            .child(div().flex().flex_none().items_center().h(px(36.0)).pl(px(16.0)).pr(px(6.0)).child(div().flex_1().text_size(px(13.0)).font_weight(FontWeight::BOLD).child(format!("슬라이드 {} 노트", at + 1)))
                .child(step("less", "노트 글자 작게", -2.0)).child(step("more", "노트 글자 크게", 2.0))
                .child(self.button("notes-shut", "").aria_label("노트 닫기").child(crate::icon::line("x", t.ink2, 14.0)).on_click(cx.listener(|s, _, w, cx| s.toggle_notes(w, cx)))))
            .child(div().id("notes").track_scroll(&self.read.page).flex_1().min_h_0().overflow_y_scroll().px(px(16.0)).pb(px(12.0)).text_size(px(font)).line_height(px(font * 1.55)).children(text).children(said))
            .child(div().id("notes-edge").absolute().left_0().right_0().top(px(-3.0)).h(px(6.0)).cursor(CursorStyle::ResizeUpDown).on_mouse_down(MouseButton::Left, cx.listener(move |s, _, _, cx| { s.drag = Drag::Notes(bottom); cx.stop_propagation() }))))
    }
}
