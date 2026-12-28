//! 나란히 보기: 두 문서를 한 창에 놓는다. 조작하는 문서는 언제나 `Shell::at`의 탭이고, 여기에는 그 옆의 것만 적는다.

use crate::cmd::{act, Cmd, Note};
use crate::grid::Theme;
use crate::view::View;
use crate::Shell;
use gpui::{div, prelude::*, px, relative, rgba, ClickEvent, Context, CursorStyle, Div, DragMoveEvent, Empty, Entity, MouseButton, MouseDownEvent, Window};

pub struct Pair { pub other: Entity<View>, /** 옆의 것이 왼쪽에 있다. */ pub left: bool }

impl Pair {
    /// `was`를 보다가 `to`를 고르면 어떻게 놓이는지. 옆의 것을 고르면 자리는 그대로 두고 조작하는 쪽만 바뀐다.
    fn turn<T: PartialEq + Clone>(other: &mut T, left: &mut bool, was: &T, to: &T) { if other == to { (*other, *left) = (was.clone(), !*left) } }
}

/// 끌고 있는 경계
struct Grip;
/// 한쪽이 가질 수 있는 가장 좁은 폭
const EDGE: f32 = 0.18;

impl Shell {
    pub fn two(&self) -> bool { self.pair.is_some() }
    /// 보고 있는 것을 바꾸기 바로 전에 부른다.
    pub fn turn(&mut self, to: Option<usize>) {
        let Some(was) = self.now().cloned() else { return };
        match to.map(|i| self.tabs[i].clone()) {
            None => self.pair = None,
            Some(to) => {
                if let Some(p) = &mut self.pair { Pair::turn(&mut p.other, &mut p.left, &was, &to) }
                if was != to { self.prior = Some(was.entity_id()) }
            }
        }
    }

    /// `d`를 지금 문서 옆에 놓는다.
    fn beside(&mut self, d: Entity<View>, left: bool, window: &mut Window, cx: &mut Context<Self>) {
        // 훑어보던 탭은 나란히 놓으면 보통 탭이 된다. 그러지 않으면 다음에 훑어볼 때 사라진다.
        for v in [Some(d.clone()), self.now().cloned()].into_iter().flatten() {
            if v.read(cx).peek { let p = v.read(cx).path.clone(); v.update(cx, |v, _| v.peek = false); self.home.update(cx, |h, _| h.remember(&p)) }
        }
        d.update(cx, |v, _| v.share = 0.5);
        self.pair = Some(Pair { other: d, left });
        self.keep(cx);
        self.show(self.at, window, cx);
    }
    /// 옆에 볼 것: 바로 전에 보던 탭, 없으면 다른 탭
    fn mate(&self) -> Option<Entity<View>> {
        let rest = || self.tabs.iter().enumerate().filter(|(i, _)| Some(*i) != self.at).map(|(_, v)| v);
        rest().find(|v| Some(v.entity_id()) == self.prior).or_else(|| rest().next()).cloned()
    }
    pub fn split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.pair.take() { self.prior = Some(p.other.entity_id()); return self.show(self.at, window, cx) }
        let Some(path) = self.now().map(|v| v.read(cx).path.clone()) else { return };
        // 하나뿐이면 같은 문서를 한 번 더 연다.
        if self.tabs.len() == 1 && self.tabs[0].read(cx).fresh() { return self.say(Note::new("split", "새 문서는 저장한 뒤에 나란히 볼 수 있습니다"), cx) }
        let d = self.mate().unwrap_or_else(|| { let v = self.add(path, window, cx); self.tabs.push(v.clone()); v });
        self.beside(d, false, window, cx);
    }
    /// 탭 메뉴에서 고른 문서를 오른쪽에 놓고 그것을 조작한다.
    pub fn put(&mut self, d: Entity<View>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|v| *v == d) else { return };
        let Some(other) = (if self.at == Some(i) || self.at.is_none() { self.pair.take(); let at = self.at; self.at = Some(i); let m = self.mate(); self.at = at; m } else { self.now().cloned() }) else { return };
        self.pair = None;
        self.show(Some(i), window, cx);
        self.beside(other, true, window, cx);
    }

    pub fn pair_commands(&self, cx: &Context<Self>) -> Vec<Cmd> {
        let (me, on, two) = (cx.entity(), self.at.is_some(), self.two());
        vec![
            Cmd::new("나란히 보기", "Ctrl+\\", act(&me, |s, w, cx| s.split(w, cx))).of("보기").off(!on).on(two),
            Cmd::new("나란히 보기 좌우 바꾸기", "", act(&me, |s, _, cx| if let Some(p) = &mut s.pair { p.left = !p.left; cx.notify() })).of("보기").off(!two),
            Cmd::new("나란히 보기 같이 스크롤", "", act(&me, |s, _, cx| { s.together = !s.together; s.say(Note::new("together", if s.together { "두 문서가 같이 움직입니다" } else { "따로 스크롤합니다" }), cx) })).of("보기").off(!two).on(self.together),
            Cmd::new("옆 문서로", "F6", act(&me, |s, w, cx| if let Some(p) = &s.pair { let i = s.tabs.iter().position(|v| *v == p.other); s.show(i, w, cx) })).of("이동").off(!two),
        ]
    }
    /// 나란히 보기 단추와 경계를 오른쪽 클릭했을 때
    pub fn pair_menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        let mut l: Vec<Cmd> = self.pair_commands(cx).into_iter().filter(|c| c.group == "보기").collect();
        let near = self.pair.as_ref().map(|p| p.other.clone());
        let rest: Vec<_> = self.tabs.iter().enumerate().filter(|(i, _)| Some(*i) != self.at).map(|(_, v)| {
            let (d, r) = (v.clone(), v.read(cx));
            Cmd { kind: r.kind, ..Cmd::new(r.name.clone(), "", act(&me, move |s: &mut Shell, w, cx| if s.tabs.contains(&d) && s.now() != Some(&d) { let left = s.pair.as_ref().is_some_and(|p| p.left); s.beside(d.clone(), left, w, cx) })) }.on(near.as_ref() == Some(v))
        }).collect();
        if !rest.is_empty() && self.at.is_some() { l.push(Cmd::head("옆에 볼 문서")); l.extend(rest) }
        self.menu(l, e.position, window, cx);
    }

    /// 문서가 움직였다. 같이 스크롤이 켜져 있으면 움직인 만큼 옆의 것도 민다.
    pub fn moved(&mut self, v: &Entity<View>, cx: &mut Context<Self>) {
        let by = v.update(cx, |v, _| v.went());
        let Some(p) = self.pair.as_ref().filter(|_| self.together && by != [0.0; 2]) else { return };
        let to = if p.other == *v { self.now() } else if self.now() == Some(v) { Some(&p.other) } else { None };
        if let Some(to) = to { to.clone().update(cx, |v, cx| v.nudge(by, cx)) }
    }

    /// 문서 자리: 하나 또는 둘
    pub fn panes(&self, t: Theme, cx: &mut Context<Self>) -> Div {
        let row = div().flex().flex_1().min_w_0().h_full();
        let Some(now) = self.now().cloned() else { return row.child(div().size_full().child(self.home.clone())) };
        let Some(p) = &self.pair else { return row.child(div().size_full().child(now)) };
        let pane = |v: &Entity<View>, on: bool, cx: &mut Context<Self>| {
            let d = v.clone();
            div().relative().h_full().min_w_0().child(v.clone())
                .when(on, |e| e.child(div().absolute().top_0().left_0().right_0().h(px(2.0)).bg(rgba(t.mark))))
                // 누른 쪽이 조작하는 문서가 된다. 문서가 그 누름을 받기 전에 바꾼다.
                .when(!on, |e| e.capture_any_mouse_down(cx.listener(move |s, _, w, cx| { let i = s.tabs.iter().position(|v| *v == d); s.show(i, w, cx) })))
        };
        let (a, b) = (pane(&p.other, false, cx), pane(&now, true, cx));
        let (a, b) = if p.left { (a, b) } else { (b, a) };
        let grip = div().id("grip").relative().flex_none().w(px(5.0)).h_full().bg(rgba(t.line)).hover(|s| s.bg(rgba(t.mark))).cursor(CursorStyle::ResizeLeftRight)
            .on_drag(Grip, |_, _, _, cx| { cx.new(|_| Empty) })
            .on_click(cx.listener(|s, e: &ClickEvent, _, cx| if e.click_count() == 2 { s.cut = 0.5; cx.notify() }))
            .on_mouse_down(MouseButton::Right, cx.listener(|s, e, w, cx| s.pair_menu(e, w, cx)));
        row.on_drag_move(cx.listener(|s, e: &DragMoveEvent<Grip>, w, cx| {
            s.cut = ((e.event.position.x - e.bounds.left()) / e.bounds.size.width).clamp(EDGE, 1.0 - EDGE);
            cx.set_active_drag_cursor_style(CursorStyle::ResizeLeftRight, w);
            cx.notify();
        })).child(a.w(relative(self.cut)).flex_none()).child(grip).child(b.flex_1())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking_a_pane_keeps_both_in_place() {
        // 왼쪽 1을 보며 오른쪽에 2
        let (mut other, mut left) = (2, false);
        Pair::turn(&mut other, &mut left, &1, &2);
        assert_eq!((other, left), (1, true));
        // 다른 탭 3을 고르면 조작하던 자리(오른쪽)에 온다.
        Pair::turn(&mut other, &mut left, &2, &3);
        assert_eq!((other, left), (1, true));
        Pair::turn(&mut other, &mut left, &3, &1);
        assert_eq!((other, left), (3, false));
    }
}
