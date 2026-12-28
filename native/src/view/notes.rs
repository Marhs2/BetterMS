//! 발표 문서를 볼 때의 일: 발표 시작, 슬라이드 아래의 노트 보고 적기, 목록의 구역 이름

use super::*;
use super::player::{Do, Fail, Place, Player};
use crate::page::{Film, Goal};
use crate::field::Field;
use gpui::CursorStyle;
use serde_json::json;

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
            Cmd::new("노트 고치기", "", act(me, |s, w, cx| { s.read.notes = true; s.pad(cx).read(cx).focus.clone().focus(w, cx); cx.notify() })).of("고치기").off(!self.is_deck()),
            Cmd::new("영상·소리 재생과 멈춤", "Alt+P", act(me, |s, _, cx| if let Some(f) = s.film() { s.run_film(f, cx) })).of("보기").off(self.film().is_none()),
        ];
        for (name, n) in [("유인물로 인쇄 (한 쪽에 3장)", 3), ("유인물로 인쇄 (한 쪽에 6장)", 6), ("노트와 함께 인쇄", 1)] { l.push(Cmd::new(name, "", act(me, move |s, _, cx| s.print(true, n, cx))).of("파일")) }
        l
    }
    pub(super) fn deck_menu(&self, me: &Entity<View>, i: Option<usize>) -> Vec<Cmd> {
        i.map(|i| Cmd::new("이 슬라이드부터 발표", "", act(me, move |s, _, cx| s.present(Some(i), false, cx)))).into_iter()
            .chain([Cmd::new(if self.read.notes { "노트 닫기" } else { "노트 보기" }, "Ctrl+Shift+N", act(me, Self::toggle_notes))]).collect()
    }

    /// 문서 화면에서 영상과 소리를 튼다. 하나를 틀면 나머지는 멈춘다.
    pub(super) fn run_film(&mut self, f: Arc<Film>, cx: &mut Context<Self>) {
        let p = self.player.get_or_insert_with(|| {
            let p = cx.new(|cx| Player::new(true, cx));
            cx.subscribe(&p, |s: &mut View, _, f: &Fail, cx| {
                let path = s.path.clone();
                cx.emit(Say::Note(Note::new("film", format!("이 {} 여기서 재생할 수 없습니다", if f.0 { "소리는" } else { "영상은" })).act("다른 앱으로 열기", std::rc::Rc::new(move |_, cx| crate::os::launch(&path, cx)))))
            }).detach();
            p
        });
        p.update(cx, |p, cx| p.run(f.key, &f, Do::Toggle, cx));
        cx.notify();
    }
    pub fn hush(&self, cx: &mut Context<Self>) { if let Some(p) = &self.player { p.update(cx, |p, cx| p.pause(cx)) } }
    /// 지금 슬라이드의 첫 영상이나 소리
    fn film(&self) -> Option<Arc<Film>> { let d = self.deck()?; d.talk[self.here_slide(d)].hot.iter().find_map(|h| match &h.2 { Goal::Play(f) => Some(f.clone()), _ => None }) }
    /// 재생기에 자리를 알려 준다.
    pub(super) fn place_films(&self, d: &Doc, scale: f32, cx: &mut Context<Self>) {
        let (Some(p), s) = (&self.player, self.sight()) else { return };
        let z = s.zoom as f32;
        p.update(cx, |p, _| p.place([f32::from(self.area.origin.x), f32::from(self.area.origin.y)], scale, true, |(i, k)| {
            let ([x, y], page) = (d.place(i, s)?.map(|n| n as f32), &d.pages[i]);
            let [l, t, r, b] = d.talk.get(i)?.hot.get(k)?.1;
            Some(Place { at: [x + l * z, y + t * z, (r - l) * z, (b - t) * z], page: [x, y, page.w * z, page.h * z], ink: 1.0 })
        }));
    }

    pub(super) fn drag_notes(&mut self, bottom: f32, y: f64) { self.read.tall = Some((bottom - f32::from(self.area.origin.y) - y as f32).clamp(90.0, 600.0)) }
    pub(super) fn drop_notes(&mut self, cx: &mut Context<Self>) { if let Some(h) = self.read.tall.take() { crate::prefs::change(cx, |p| p.notes[0] = h) } }

    /// 노트를 적는 칸. 처음 쓸 때 만든다.
    fn pad(&mut self, cx: &mut Context<Self>) -> Entity<Field> {
        if let Some(p) = &self.read.pad { return p.clone() }
        let roll = self.read.page.clone();
        let p = cx.new(|cx| { let mut f = Field::new(cx); (f.tall, f.roll) = (true, roll); f });
        cx.observe(&p, |s, _, cx| s.jot(cx)).detach();
        self.read.noted = usize::MAX;
        self.read.pad.insert(p).clone()
    }
    /// 칸에 적은 것을 바로 문서에 넣는다. 이어 적는 동안은 한 번에 되돌린다.
    fn jot(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.read.pad.clone() else { return };
        let (text, at) = { let f = p.read(cx); (f.text.clone(), f.text[..f.caret()].chars().count()) };
        if text == self.read.jotted { return }
        let was = self.read.jot.filter(|j| j.0 == self.edit.turn);
        let grew = text.chars().count() as i64 - self.read.jotted.chars().count() as i64;
        let blank = grew > 0 && text.chars().nth(at.wrapping_sub(1)).is_some_and(char::is_whitespace);
        let join = !blank && was.is_some_and(|j| j.1 as i64 + grew == at as i64);
        // 다른 일로 쪽을 다시 놓는 중이면 이 슬라이드가 몇 번째인지 아직 모른다.
        let lost = self.edit.stale && was.is_none();
        if lost || !self.write("/api/edit", json!({ "notes": { "slide": self.read.noted, "text": text }, "join": join }), cx) {
            let old = self.read.jotted.clone();
            return p.update(cx, |f, cx| { f.renew(old); cx.notify() });
        }
        self.edit.follow = false;
        (self.read.jotted, self.read.jot) = (text, Some((self.edit.turn, at)));
    }
    /// 되돌리기는 문서의 것을 쓴다.
    fn note_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        match k {
            "z" | "y" if ctrl(m) => { let again = k == "y" || m.shift; if self.edit.steps[again as usize] > 0 { self.undo_word(again, cx) } }
            "escape" => self.focus.focus(window, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn notes(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let (d, t) = (self.deck().filter(|_| self.read.notes)?.clone(), self.theme());
        let at = self.here_slide(&d);
        let pad = self.is_deck().then(|| self.pad(cx));
        // 슬라이드를 넘기면 노트도 처음부터 보인다.
        let turned = self.read.noted != at;
        if turned { self.read.noted = at; self.read.page.set_offset(Default::default()) }
        if let Some(p) = pad.as_ref().filter(|_| turned || !self.edit.stale && self.read.jotted.trim() != d.talk[at].notes) {
            (self.read.jotted, self.read.jot) = (d.talk[at].notes.clone(), None);
            p.update(cx, |f, _| if turned { f.fill(d.talk[at].notes.clone()) } else { f.renew(d.talk[at].notes.clone()) });
        }
        let [tall, font, _] = cx.global::<Prefs>().notes;
        let bottom = f32::from(self.area.origin.y + self.area.size.height) + self.read.tall.unwrap_or(tall);
        let talk = &d.talk[at];
        let text = if let Some(p) = &pad {
            let empty = p.update(cx, |f, _| { f.ink = t.ink; f.text.is_empty() });
            Some(div().relative().children(empty.then(|| div().absolute().left_0().top_0().text_color(rgba(t.ink2)).child("여기에 발표자 노트를 적으세요"))).child(p.clone()).on_key_down(cx.listener(Self::note_key)))
        } else if !talk.notes.is_empty() { Some(div().child(talk.notes.clone())) } else { talk.comments.is_empty().then(|| div().text_color(rgba(t.ink2)).child("이 슬라이드에는 노트가 없습니다")) };
        let step = |id: &'static str, name: &'static str, by: f32| self.button(id, if by < 0.0 { "가−" } else { "가+" }).aria_label(name).on_click(cx.listener(move |_, _, _, cx| { crate::prefs::change(cx, |p| p.notes[1] = (p.notes[1] + by).clamp(12.0, 40.0)); cx.notify() }));
        let said = talk.comments.iter().map(|c| div().mt(px(8.0)).pt(px(4.0)).border_t_1().border_color(rgba(t.line)).when(c.re, |d| d.ml(px(20.0))).children(self.thread(&[sheet::Said(Some(c.who.clone()), c.when.as_deref().map(read::when), c.text.clone())])));
        Some(div().relative().flex().flex_none().flex_col().h(px(self.read.tall.unwrap_or(tall))).max_h(gpui::relative(0.7)).bg(rgba(t.surface)).border_t_1().border_color(rgba(t.line))
            .child(div().flex().flex_none().items_center().h(px(36.0)).pl(px(16.0)).pr(px(6.0)).child(div().flex_1().text_size(px(13.0)).font_weight(FontWeight::BOLD).child(format!("슬라이드 {} 노트", at + 1)))
                .child(step("less", "노트 글자 작게", -2.0)).child(step("more", "노트 글자 크게", 2.0))
                .child(self.button("notes-shut", "").aria_label("노트 닫기").child(crate::icon::line("x", t.ink2, 14.0)).on_click(cx.listener(|s, _, w, cx| s.toggle_notes(w, cx)))))
            .child(div().id("notes").track_scroll(&self.read.page).flex_1().min_h_0().overflow_y_scroll().px(px(16.0)).pb(px(12.0)).text_size(px(font)).line_height(px(font * 1.55)).when_some(pad, |d, p| d.cursor_text().on_mouse_down(MouseButton::Left, move |_, w, cx| p.read(cx).focus.clone().focus(w, cx))).children(text).children(said))
            .child(div().id("notes-edge").absolute().left_0().right_0().top(px(-3.0)).h(px(6.0)).cursor(CursorStyle::ResizeUpDown).on_mouse_down(MouseButton::Left, cx.listener(move |s, _, _, cx| { s.drag = Drag::Notes(bottom); cx.stop_propagation() }))))
    }
}

#[cfg(test)]
mod tests {
    use crate::view::word::tests::{keys, open};
    use gpui::TestAppContext;

    #[gpui::test]
    fn notes_are_written(cx: &mut TestAppContext) {
        let (v, path, cx) = open("notes", "발표.pptx", cx);
        v.update_in(cx, |v, w, cx| { v.read.notes = true; v.pad(cx).read(cx).focus.clone().focus(w, cx); cx.notify() });
        cx.run_until_parked();
        cx.simulate_input("첫 줄");
        keys(cx, "enter");
        cx.simulate_input("둘째");
        cx.run_until_parked();
        let told = |cx: &mut gpui::VisualTestContext| v.read_with(cx, |v, cx| (v.deck().unwrap().talk[0].notes.clone(), v.read.pad.as_ref().unwrap().read(cx).text.clone()));
        assert_eq!(told(cx), ("첫 줄\n둘째".into(), "첫 줄\n둘째".into()));
        // 낱말마다 한 번씩 되돌아간다.
        for left in ["첫 줄", "첫", ""] { keys(cx, "ctrl-z"); assert_eq!(told(cx), (left.into(), left.into())) }
        keys(cx, "ctrl-shift-z ctrl-shift-z");
        assert_eq!(told(cx).1, "첫 줄");
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        let b = std::fs::read(&path).unwrap();
        assert!(String::from_utf8_lossy(&b).contains("ppt/notesSlides/notesSlide1.xml"));
        // 다른 슬라이드로 가면 그 슬라이드의 노트를 보인다.
        v.update(cx, |v, cx| v.jump(1, cx));
        cx.run_until_parked();
        assert_eq!(told(cx).1, "");
    }
}
