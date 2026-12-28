//! 시트 위의 그림과 도형, 차트를 골라 옮기고 크기를 바꾸고 지운다.

use super::edit::note;
use super::slide::{shown, sized, stretch, KNOBS};
use super::*;
use gpui::{fill, point, CursorStyle};
use serde_json::json;

const STILL: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// 끄는 중인 그림: 잡은 화면 자리와 그때 밀려 있던 만큼, 잡은 손잡이(없으면 통째로), 처음 상자와 새 상자(시트 자리의 왼쪽, 위, 폭, 높이), 정말 움직였는지
pub(super) struct Haul { from: [f64; 2], scroll: [f64; 2], knob: Option<usize>, was: [f64; 4], to: [f64; 4], on: bool }

impl View {
    fn fig(&self, s: &Sheet) -> Option<usize> {
        let (tab, n, id) = self.edit.fig.as_ref()?;
        (*tab == self.tab).then(|| s.figs.iter().position(|f| f.n == Some(*n) && f.id == *id))?
    }
    /// 그림의 상자. 옮긴 것을 다시 읽기 전이면 옮긴 자리다.
    fn fig_at(&self, s: &Sheet) -> Option<(usize, [f64; 4])> {
        let i = self.fig(s)?;
        let [l, t, r, b] = s.place(i)?;
        Some((i, self.edit.haul.as_ref().filter(|h| h.on).map_or([l, t, r - l, b - t], |h| h.to)))
    }
    /// 상자가 놓인 화면 자리. 고정한 쪽에서 시작하는 것은 밀리지 않는다.
    fn fig_seat(&self, s: &Sheet, at: [f64; 4]) -> [f64; 4] {
        let [x, y] = [0, 1].map(|i| at[i] * self.zoom - if at[i] < s.edge(i) { 0.0 } else { self.scroll[i] });
        [x, y, at[2] * self.zoom, at[3] * self.zoom]
    }
    fn fig_under(&self, s: &Sheet, p: [f64; 2]) -> Option<usize> {
        (0..s.figs.len()).rev().filter(|i| s.figs[*i].n.is_some()).find(|i| {
            let Some([l, t, r, b]) = s.place(*i) else { return false };
            // 고정한 쪽 뒤로 밀려 들어간 부분은 보이지 않는다.
            if [l, t].iter().enumerate().any(|(k, v)| *v >= s.edge(k) && p[k] < s.edge(k) * self.zoom) { return false }
            let [x, y, w, h] = self.fig_seat(s, [l, t, r - l, b - t]);
            let (x, y) = (p[0] - x, p[1] - y);
            let near = |m: f64| (-m..=w + m).contains(&x) && (-m..=h + m).contains(&y);
            if s.figs[*i].solid { near(0.0) } else { near(4.0) && (x.min(w - x) <= 4.0 || y.min(h - y) <= 4.0) }
        })
    }
    fn fig_knob(&self, s: &Sheet, p: [f64; 2]) -> Option<usize> {
        let [x, y, w, h] = self.fig_seat(s, self.fig_at(s)?.1);
        (0..8).find(|k| shown(&[0.0, 0.0, w as f32, h as f32], *k, 1.0) && (x + w * KNOBS[*k][0] as f64 - p[0]).hypot(y + h * KNOBS[*k][1] as f64 - p[1]) <= 7.0)
    }
    /// 누른 자리의 그림을 고른다. 없으면 거짓
    pub(super) fn fig_pick(&mut self, s: &Sheet, p: [f64; 2]) -> bool {
        let Some(i) = self.fig_under(s, p).filter(|_| self.can_edit()) else { return false };
        if self.fig(s) != Some(i) { (self.edit.fig, self.edit.haul, self.edit.near) = (Some((self.tab, s.figs[i].n.unwrap_or(0), s.figs[i].id.clone())), None, false) }
        true
    }
    pub(super) fn fig_down(&mut self, s: &Sheet, p: [f64; 2], cx: &mut Context<Self>) -> bool {
        let knob = self.fig_knob(s, p).filter(|_| self.can_edit());
        if knob.is_none() && !self.fig_pick(s, p) { self.leave_fig(cx); return false }
        let Some((_, was)) = self.fig_at(s) else { return false };
        self.edit.haul = Some(Haul { from: p, scroll: self.scroll, knob, was, to: was, on: false });
        (self.drag, self.edit.near, self.book.press) = (Drag::Shape, false, None);
        cx.notify();
        true
    }
    pub(super) fn pull_fig(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        let (Some(s), room) = (self.sheet.clone(), self.room()) else { return };
        // 끝까지 끌면 따라 민다.
        self.scroll_to([0, 1].map(|i| self.goal[i] + p[i] - p[i].clamp(0.0, room[i])));
        self.scroll = self.goal;
        let (Some(i), Some(m)) = (self.fig(&s), &mut self.edit.haul) else { return };
        let mut by = [0, 1].map(|i| (p[i] - m.from[i] + if m.was[i] < s.edge(i) { 0.0 } else { self.scroll[i] - m.scroll[i] }) / self.zoom);
        m.on |= by[0].hypot(by[1]) * self.zoom >= 3.0;
        if !m.on { return }
        let w = m.was;
        m.to = if let Some(k) = m.knob {
            let n = sized(STILL, [w[2] as f32, w[3] as f32], k, by.map(|n| n as f32), self.edit.shift != s.figs[i].pic).map(|n| n as f64);
            [w[0] + n[0], w[1] + n[1], n[2], n[3]]
        } else {
            // Shift를 누르면 한 방향으로만 간다.
            if self.edit.shift { by[(by[0].abs() > by[1].abs()) as usize] = 0.0 }
            [w[0] + by[0], w[1] + by[1], w[2], w[3]]
        };
        for i in [0, 1] { m.to[i] = m.to[i].max(0.0) }
        cx.notify();
    }
    pub(super) fn drop_fig(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag != Drag::Shape { return }
        self.drag = Drag::None;
        match self.edit.haul.as_ref().filter(|m| m.on).map(|m| (m.was, m.to)) { Some((was, to)) => self.fig_send(was, to, false, window, cx), None => self.edit.haul = None }
    }
    /// 그림을 `was`에서 `to`로 옮기게 한다. 다시 읽을 때까지 테두리는 새 자리에 둔다.
    fn fig_send(&mut self, was: [f64; 4], to: [f64; 4], join: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((s, i)) = self.sheet.clone().and_then(|s| { let i = self.fig(&s)?; Some((s, i)) }) else { self.edit.haul = None; return };
        // 아직 적지 않은 열 너비와 행 높이가 있으면 자리가 어긋난다.
        self.flush(window, cx);
        let ([x, y, w, h], f) = (to, &s.figs[i]);
        let col = |x: f64| { let c = s.cols.at(x, 1 << 14); (c, x - s.cols.pos(c)) };
        let (l, (c, dx), (c2, dx2)) = (s.lines.at(y, 1 << 20), col(x), col(x + w));
        let (r, dy) = (s.file(l), y - s.lines.pos(l));
        let (r2, dy2) = s.below(r, dy + h);
        let grown = |a: f64, b: f64| if a > 0.0 { b / a } else { 1.0 };
        self.edit.haul = Some(Haul { from: [0.0; 2], scroll: [0.0; 2], knob: None, was: to, to, on: true });
        self.put(json!({ "sheet": self.tab, "fig": { "n": f.n, "id": f.id, "at": [r, dy, c, dx], "to": [r2, dy2, c2, dx2], "pos": [x, y], "size": [w, h], "by": [x - was[0], y - was[1]], "scale": [grown(was[2], w), grown(was[3], h)], "join": join } }), None, false, window, cx);
    }
    fn fig_del(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone().filter(|_| self.can_edit()) else { return };
        if let Some(f) = self.fig(&s).map(|i| &s.figs[i]) { self.put(json!({ "sheet": self.tab, "fig": { "n": f.n, "id": f.id, "del": true, "at": [f.at.0, 0, f.at.2, 0] } }), None, false, window, cx) }
        self.leave_fig(cx);
    }
    pub(super) fn leave_fig(&mut self, cx: &mut Context<Self>) -> bool {
        let had = self.edit.fig.take().is_some();
        self.edit.haul = None;
        if had { cx.notify() }
        had
    }

    /// 그림을 골랐을 때의 키. 받았으면 참
    pub(super) fn fig_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (k, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let Some((_, at)) = self.sheet.clone().filter(|_| !m.alt && !self.editing()).and_then(|s| self.fig_at(&s)) else { return false };
        let step = if ctrl(m) { 1.0 } else { 8.0 };
        let by = match k {
            "left" => [-step, 0.0], "right" => [step, 0.0], "up" => [0.0, -step], "down" => [0.0, step],
            "backspace" | "delete" => { self.fig_del(window, cx); cx.stop_propagation(); return true }
            // 칸이 대신 복사되거나 잘리지 않게 한다.
            "c" | "x" if ctrl(m) => { cx.emit(note("시트의 그림은 아직 복사할 수 없습니다")); cx.stop_propagation(); return true }
            _ => return false,
        };
        cx.stop_propagation();
        if !self.can_edit() || self.drag != Drag::None { return true }
        let join = std::mem::replace(&mut self.edit.near, true);
        self.fig_send(at, [(at[0] + by[0]).max(0.0), (at[1] + by[1]).max(0.0), at[2], at[3]], join, window, cx);
        true
    }
    pub(super) fn fig_menu(&self, me: &Entity<View>) -> Vec<Cmd> { vec![Cmd::new("그림 지우기", "Delete", act(me, |s, w, cx| s.fig_del(w, cx)))] }
    pub(super) fn fig_cursor(&self, s: &Sheet, p: [f64; 2]) -> Option<CursorStyle> {
        if !self.can_edit() || self.editing() { return None }
        self.fig_knob(s, p).map(|k| stretch(STILL, k)).or_else(|| self.fig_under(s, p).map(|_| CursorStyle::OpenHand))
    }
    /// 고른 그림의 테두리와 손잡이
    pub(super) fn fig_box(&self, s: &Sheet) -> Option<gpui::AnyElement> {
        let at = self.fig_at(s)?.1;
        let ([x, y, w, h], moving, ink) = (self.fig_seat(s, at), self.edit.haul.as_ref().is_some_and(|m| m.on), rgba(self.theme().accent));
        // 고정한 쪽 뒤로 밀려 들어간 테두리는 가린다.
        let cut = [0, 1].map(|i| if at[i] < s.edge(i) { 0.0 } else { s.edge(i) * self.zoom });
        Some(canvas(|_, _, _| (), move |b, _, window, _| {
            let o = b.origin + point(px(HEAD[0] as f32), px(HEAD[1] as f32));
            let on = |x: f64, y: f64, w: f64, h: f64| Bounds { origin: o + point(px(x as f32), px(y as f32)), size: size(px(w as f32), px(h as f32)) };
            let clip = Bounds::from_corners(o + point(px(cut[0] as f32), px(cut[1] as f32)), b.bottom_right());
            window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
                window.paint_quad(fill(on(x - 1.0, y - 1.0, w + 2.0, h + 2.0), if moving { rgba(u32::from(ink) & !0xff | 0x24) } else { rgba(0) }).border_widths(px(1.5)).border_color(ink));
                for [a, c] in (0..8).filter(|k| shown(&[0.0, 0.0, w as f32, h as f32], *k, 1.0)).map(|k| KNOBS[k]) {
                    window.paint_quad(fill(on(x + w * a as f64 - 4.5, y + h * c as f64 - 4.5, 9.0, 9.0), rgba(0xffffffff)).corner_radii(px(4.5)).border_widths(px(1.5)).border_color(ink));
                }
            });
        }).absolute().top_0().left_0().size_full().into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    fn boxes(v: &Entity<View>, cx: &mut VisualTestContext) -> Vec<[i32; 4]> {
        cx.run_until_parked();
        v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); (0..s.figs.len()).map(|i| s.place(i).unwrap().map(|n| n.round() as i32)).collect() })
    }
    /// 시트의 자리를 잡아 끈다.
    fn drag(v: &Entity<View>, from: [i32; 2], by: [i32; 2], cx: &mut VisualTestContext) {
        let at = |p: [i32; 2]| v.read_with(cx, |v, _| v.area.origin + point(px((HEAD[0] + p[0] as f64 * v.zoom - v.scroll[0]) as f32), px((HEAD[1] + p[1] as f64 * v.zoom - v.scroll[1]) as f32)));
        let (a, b) = (at(from), at([from[0] + by[0], from[1] + by[1]]));
        cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn pictures_move_resize_and_go(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("betterms-fig-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("시트.xlsx").to_string_lossy().into_owned();
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/시트.xlsx"), &path).unwrap();
        cx.set_global(Prefs::default());
        let p = path.clone();
        let (v, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
        cx.run_until_parked();
        let tabs = v.read_with(cx, |v, _| v.meta.as_ref().unwrap().names.len());
        let tab = (0..tabs).find(|i| { v.update_in(cx, |v, w, cx| { v.focus.focus(w, cx); v.go_tab(*i, w, cx) }); boxes(&v, cx).len() == 4 }).unwrap();
        let was = boxes(&v, cx);
        let k = v.read_with(cx, |v, _| v.sheet.as_ref().unwrap().figs.iter().position(|f| f.pic).unwrap());
        let ([x, y, r, b], sel) = (was[k], v.read_with(cx, |v, _| v.sel));
        drag(&v, [x + 20, y + 20], [200, 90], cx);
        let now = boxes(&v, cx);
        assert_eq!(now, was.iter().enumerate().map(|(i, p)| if i == k { [x + 200, y + 90, r + 200, b + 90] } else { *p }).collect::<Vec<_>>());
        // 고른 칸은 그대로고, 그림은 골라져 있다.
        v.read_with(cx, |v, cx| assert!(v.sel == sel && v.edit.fig.is_some() && v.edit.haul.is_none() && v.unsaved(cx)));
        // 모서리를 끌면 비율을 지킨다.
        drag(&v, [r + 200, b + 90], [r - x, 0], cx);
        let [x1, y1, r1, b1] = boxes(&v, cx)[k];
        assert_eq!([x1, y1, r1 - x1, b1 - y1], [x + 200, y + 90, (r - x) * 2, (b - y) * 2]);
        // 잇달아 누른 화살표는 한 번에 되돌린다.
        cx.simulate_keystrokes("right right down");
        assert_eq!(boxes(&v, cx)[k], [x1 + 16, y1 + 8, r1 + 16, b1 + 8]);
        let undo = if crate::cmd::MAC { "cmd-z" } else { "ctrl-z" };
        cx.simulate_keystrokes(undo);
        assert_eq!(boxes(&v, cx)[k], [x1, y1, r1, b1]);
        cx.simulate_keystrokes(undo);
        cx.simulate_keystrokes(undo);
        assert_eq!(boxes(&v, cx), was);
        v.read_with(cx, |v, cx| assert!(!v.unsaved(cx)));
        // 지운 것과 옮긴 것이 파일에 남는다.
        drag(&v, [x + 20, y + 20], [100, 0], cx);
        let gone = (k + 1) % 4;
        let (x2, y2) = (was[gone][0] + 20, was[gone][1] + 20);
        drag(&v, [x2, y2], [0, 0], cx);
        cx.simulate_keystrokes("delete");
        let left = boxes(&v, cx);
        assert_eq!(left, (0..4).filter(|i| *i != gone).map(|i| if i == k { [x + 100, y, r + 100, b] } else { was[i] }).collect::<Vec<_>>());
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        let (v, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.go_tab(tab, w, cx));
        assert_eq!(boxes(&v, cx), left);
        // 빈 칸을 누르거나 글을 적으면 놓는다.
        drag(&v, [x + 120, y + 20], [0, 0], cx);
        v.read_with(cx, |v, _| assert!(v.edit.fig.is_some()));
        drag(&v, [x + 20, y + 400], [0, 0], cx);
        v.read_with(cx, |v, _| assert!(v.edit.fig.is_none() && v.sel != [0; 4]));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
