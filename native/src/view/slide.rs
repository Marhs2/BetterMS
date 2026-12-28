//! PowerPoint 고치기: 도형을 고르고 옮기고 넣는다. 슬라이드도 넣고 뺀다. 도형 안의 글은 `word`가 고친다.

use super::arrange::{angle, spun, SPIN};
use super::edit::note;
use super::*;
use crate::page::{Frame, Goal, Spot};
use gpui::{fill, point, CursorStyle, ExternalPaths, PathBuilder, PathPromptOptions};
use serde_json::{json, Value};
use std::ops::Range;

/// 고른 도형들: 몇 번째 슬라이드의 어느 것들인지
#[derive(Clone, Default)]
pub(super) struct Picked { pub slide: usize, pub l: Vec<u32> }

/// 끄는 중인 도형: 잡은 화면 자리, 잡은 손잡이(없으면 통째로), 새 상자들, 맞춰진 선(가로 0 세로 1, 자리), 정말 움직였는지, 돌린 각도
pub(super) struct Pull { from: [f64; 2], knob: Option<usize>, to: Vec<[f32; 4]>, lines: Vec<(usize, f32)>, on: bool, spin: f32 }

/// 복사한 도형: 클립보드에 적은 표시, 엔진이 준 조각, 베낀 슬라이드, 붙인 횟수
pub(super) struct Clip { pub mark: String, pub body: Value, pub slide: usize, pub n: usize }

/// 손잡이가 상자에서 놓이는 곳. 왼쪽 위부터 시계 방향이다.
pub(super) const KNOBS: [[f32; 2]; 8] = [[0.0, 0.0], [0.5, 0.0], [1.0, 0.0], [1.0, 0.5], [1.0, 1.0], [0.5, 1.0], [0.0, 1.0], [0.0, 0.5]];
const SHAPES: [(&str, &str); 7] = [("사각형", "rect"), ("둥근 사각형", "round"), ("타원", "ellipse"), ("삼각형", "triangle"), ("오른쪽 화살표", "right"), ("선", "line"), ("화살표 선", "arrow")];
const WIDES: [f64; 6] = [0.5, 1.0, 1.5, 2.25, 3.0, 6.0];

pub(super) fn photo_size(path: &std::path::Path) -> Option<[f64; 2]> {
    let (w, h) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).ok()?.into_dimensions().ok()?;
    Some([w.max(1) as f64, h.max(1) as f64])
}
fn to([a, b, c, d, e, f]: [f32; 6], [x, y]: [f32; 2]) -> [f32; 2] { [a * x + c * y + e, b * x + d * y + f] }
/// 쪽의 자리를 상자 안의 자리로
fn back([a, b, c, d, e, f]: [f32; 6], [x, y]: [f32; 2]) -> [f32; 2] {
    let (n, x, y) = (a * d - b * c, x - e, y - f);
    if n.abs() < 1e-6 { return [f32::MAX; 2] }
    [(d * x - c * y) / n, (a * y - b * x) / n]
}
/// 상자를 옮겼을 때의 셈. 상자는 가운데를 붙들고 돈다.
fn turned(t: [f32; 6], [x, y, w, h]: [f32; 4]) -> [f32; 6] {
    let [cx, cy] = to([t[0], t[1], t[2], t[3], 0.0, 0.0], [w / 2.0, h / 2.0]);
    [t[0], t[1], t[2], t[3], x + w / 2.0 - cx, y + h / 2.0 - cy]
}
/// 돌린 상자를 두르는 네모: 왼쪽, 위, 오른쪽, 아래
pub(super) fn hull(t: [f32; 6], [_, _, w, h]: [f32; 4]) -> [f32; 4] {
    let l = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]].map(|p| to(t, p));
    [0, 1].map(|i| l.iter().map(|p| p[i]).fold(f32::MAX, f32::min)).into_iter().chain([0, 1].map(|i| l.iter().map(|p| p[i]).fold(f32::MIN, f32::max))).collect::<Vec<_>>().try_into().unwrap()
}
/// 손잡이가 늘리는 쪽의 마우스 모양
pub(super) fn stretch(turn: [f32; 6], k: usize) -> CursorStyle {
    let (o, q) = (to(turn, [0.0; 2]), to(turn, [(KNOBS[k][0] - 0.5) * 2.0, (KNOBS[k][1] - 0.5) * 2.0]));
    let a = (q[1] - o[1]).atan2(q[0] - o[0]).to_degrees().rem_euclid(180.0);
    match ((a + 22.5) / 45.0) as u32 % 4 { 0 => CursorStyle::ResizeLeftRight, 1 => CursorStyle::ResizeUpLeftDownRight, 2 => CursorStyle::ResizeUpDown, _ => CursorStyle::ResizeUpRightDownLeft }
}
/// 손잡이 `k`를 `by`만큼(상자 안의 자리로) 끌었을 때의 새 상자. `same`이면 모서리는 비율을 지킨다.
pub(super) fn sized(turn: [f32; 6], n: [f32; 2], k: usize, by: [f32; 2], same: bool) -> [f32; 4] {
    let at = KNOBS[k];
    let mut m = [0, 1].map(|i| n[i] + by[i] * (at[i] * 2.0 - 1.0));
    if same && k % 2 == 0 && n[0] > 0.5 && n[1] > 0.5 { let r = (m[0] / n[0]).max(m[1] / n[1]); m = n.map(|n| n * r) }
    let m = [0, 1].map(|i| if at[i] == 0.5 { n[i] } else { m[i].max(n[i].min(6.0)) });
    // 맞은편은 제자리에 있다.
    let mid = to(turn, [0, 1].map(|i| n[i] / 2.0 + (m[i] - n[i]) * (at[i] - 0.5)));
    [mid[0] - m[0] / 2.0, mid[1] - m[1] / 2.0, m[0], m[1]]
}

/// 돌리는 손잡이의 자리와 이어진 변의 가운데(쪽의 자리). 위쪽이 화면 밖이면 아래에 둔다. 표와 차트, 선에는 없다.
fn handle(f: &Frame, turn: [f32; 6], at: [f32; 4], top: f32, z: f32) -> Option<[[f32; 2]; 2]> {
    if f.kind == "graphicFrame" || at[2] * z < 1.0 || at[3] * z < 1.0 { return None }
    let two = |y: f32, by: f32| [y + by / z, y].map(|y| to(turn, [at[2] / 2.0, y]));
    let up = two(0.0, -24.0);
    Some(if up[0][1] * z + top < 6.0 { two(at[3], 24.0) } else { up })
}

impl View {
    pub(super) fn is_deck(&self) -> bool { self.pages.as_ref().is_some_and(|d| d.layouts.is_some()) }
    pub(super) fn picks<'a>(&self, d: &'a Doc) -> Vec<&'a Frame> { d.frames.iter().filter(|f| f.page == self.edit.picked.slide && self.edit.picked.l.contains(&f.n)).collect() }

    // ── 글과 도형 ──

    /// 커서가 든 도형의 문단들. 슬라이드가 아니면 모든 문단이다.
    pub(super) fn home(&self) -> [u32; 2] {
        if let Some(b) = self.pages.as_ref().and_then(|d| d.band.as_ref()) { return b.0 }
        self.pages.as_ref().filter(|_| self.is_deck()).and_then(|d| self.picks(d).first()?.paras).unwrap_or([0, u32::MAX]) }
    pub(super) fn home_text(&self) -> Range<u32> {
        if let Some(b) = self.pages.as_ref().and_then(|d| d.band.as_ref()) { return b.1.clone() }
        self.pages.as_ref().filter(|_| self.is_deck()).and_then(|d| Some(self.picks(d).first()?.text.clone())).unwrap_or(0..u32::MAX) }
    /// 커서를 놓은 문단이 든 도형을 고른다.
    pub(super) fn pick_home(&mut self, para: u32) {
        let Some(d) = self.pages.as_ref().filter(|_| self.is_deck()) else { return };
        if let Some(f) = d.frames.iter().find(|f| f.paras.is_some_and(|[a, b]| (a..=b).contains(&para))) { self.edit.picked = Picked { slide: f.page, l: vec![f.n] } }
    }
    pub(super) fn drop_picks(&mut self, cx: &mut Context<Self>) -> bool {
        self.edit.near = false;
        let had = !self.edit.picked.l.is_empty();
        self.edit.picked.l.clear();
        self.leave_caret(cx);
        cx.notify();
        had
    }
    /// 고른 도형들 가운데 처음 것의 글
    pub(super) fn shape_text(&self) -> Option<Range<u32>> { self.pages.as_ref().and_then(|d| self.picks(d).into_iter().find(|f| f.paras.is_some()).map(|f| f.text.clone())) }
    pub(super) fn first_para(&self) -> Option<&Spot> {
        let d = self.pages.as_ref().filter(|_| self.is_deck())?;
        let p = self.picks(d).into_iter().find_map(|f| f.paras)?[0];
        d.spots.iter().find(|s| s.para == p)
    }
    /// 고른 도형들의 글을 모두 고친다. 글이 든 도형이 없으면 거짓
    pub(super) fn each_shape(&mut self, what: &str, v: &Value, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.pages.clone().filter(|_| self.is_deck()) else { return false };
        let l: Vec<_> = self.picks(&d).into_iter().filter_map(|f| self.whole_text(f.paras?)).collect();
        for (i, at) in l.iter().enumerate() { if !self.write("/api/edit", json!({ "at": at, what: v, "join": i > 0 }), cx) { break } }
        !l.is_empty()
    }
    fn whole_text(&self, [a, b]: [u32; 2]) -> Option<[[u32; 2]; 2]> {
        let d = self.pages.as_ref()?;
        let first = |p: u32| d.seats.iter().filter(|s| s.at[0] == p).map(|s| s.at).min();
        Some([first(a)?, d.units(b).last().map(|u| [b, u.0.end]).or(first(b))?])
    }
    /// 고른 도형의 글에 커서를 놓는다. `all`이면 글을 모두 고른다.
    fn enter_shape(&mut self, all: bool, cx: &mut Context<Self>) -> bool {
        let Some([a, b]) = self.pages.as_ref().and_then(|d| self.picks(d).first()?.paras).and_then(|p| self.whole_text(p)) else { return false };
        self.set_caret([if all { a } else { b }, b], false, cx);
        self.show_pick();
        true
    }

    // ── 마우스 ──

    /// 화면의 자리에 있는 도형. 글이나 칠한 것이 비치는 상자보다 먼저다.
    fn shape_at<'a>(&self, d: &'a Doc, p: [f64; 2]) -> Option<&'a Frame> {
        let ((i, q), text) = (d.over(self.sight(), p)?, d.under(self.sight(), p));
        let inside = |f: &&Frame| { let ([x, y], [_, _, w, h], m) = (back(f.turn, q), f.at, 4.0 / self.zoom as f32); let edge = |v: f32, n: f32| { let m = if n < m * 2.0 { m } else { 0.0 }; (-m..=n + m).contains(&v) }; edge(x, w) && edge(y, h) };
        let l = || d.frames.iter().rev().filter(|f| f.page == i);
        l().find(|f| text.is_some_and(|t| f.text.contains(&t)) || f.solid && inside(f)).or_else(|| l().find(inside))
    }
    /// 고른 도형에서 잡을 수 있는 것: 손잡이의 번호, 테두리면 안쪽이 `None`
    fn knob(&self, d: &Doc, p: [f64; 2]) -> Option<Option<usize>> {
        let s = self.sight();
        let (l, z) = (self.picks(d), s.zoom as f32);
        let top = d.place(self.edit.picked.slide, s)?[1] as f32;
        let q = d.inside(self.edit.picked.slide, s, p);
        if let [f] = l[..] {
            if let Some(k) = (0..8).find(|k| shown(&f.at, *k, z) && { let [x, y] = to(f.turn, [KNOBS[*k][0] * f.at[2], KNOBS[*k][1] * f.at[3]]); ((x - q[0]) * z).hypot((y - q[1]) * z) <= 7.0 }) { return Some(Some(k)) }
            if handle(f, f.turn, f.at, top, z).filter(|_| !self.writing()).is_some_and(|[[x, y], _]| ((x - q[0]) * z).hypot((y - q[1]) * z) <= 8.0) { return Some(Some(SPIN)) }
        }
        let near = |f: &&Frame| { let ([x, y], [_, _, w, h], m) = (back(f.turn, q), f.at, 5.0 / z); (-m..=w + m).contains(&x) && (-m..=h + m).contains(&y) && (x.min(w - x) <= m || y.min(h - y) <= m) };
        l.iter().any(near).then_some(None)
    }
    pub(super) fn deck_down(&mut self, d: &Arc<Doc>, e: &MouseDownEvent, p: [f64; 2], cx: &mut Context<Self>) {
        self.drag = Drag::None;
        if e.click_count == 1 && !e.modifiers.shift {
            if let Some(k) = self.knob(d, p) { self.leave_caret(cx); return self.grab(d, p, k) }
        }
        let busy = self.writing() || !self.edit.picked.l.is_empty();
        let film = matches!(self.goal_at(d, p), Some(Goal::Play(_) | Goal::App));
        self.book.press = (e.click_count == 1 && !e.modifiers.shift && (!busy || film || ctrl(e.modifiers))).then_some(p);
        if self.touch(d, p, e.click_count, e.modifiers.shift, cx) { self.drag = if e.click_count > 1 { Drag::None } else { Drag::Text } } else if e.click_count == 1 && !self.edit.picked.l.is_empty() { self.grab(d, p, None) }
    }
    fn grab(&mut self, d: &Doc, p: [f64; 2], knob: Option<usize>) {
        self.edit.near = false;
        self.edit.pull = Some(Pull { from: p, knob, to: self.picks(d).iter().map(|f| f.at).collect(), lines: vec![], on: false, spin: 0.0 });
        self.drag = Drag::Shape;
    }
    /// 누른 자리의 글에 커서를 놓거나 도형을 고른다. 글이면 참
    fn touch(&mut self, d: &Arc<Doc>, p: [f64; 2], count: usize, more: bool, cx: &mut Context<Self>) -> bool {
        let Some(f) = self.shape_at(d, p) else { self.drop_picks(cx); return false };
        let (slide, one) = (self.edit.picked.slide == f.page, self.edit.picked.l == [f.n]);
        let (home, empty) = (self.writing() && slide && one, d.text[f.text.start as usize..f.text.end as usize].trim().is_empty());
        let on = d.under(self.sight(), p).is_some_and(|t| f.text.contains(&t));
        if more && !home {
            if self.writing() { self.leave_caret(cx); }
            if !slide { self.edit.picked = Picked { slide: f.page, l: vec![] } }
            let l = &mut self.edit.picked.l;
            if let Some(i) = l.iter().position(|n| *n == f.n) { l.remove(i); } else { l.push(f.n) }
            self.edit.near = false;
            return false;
        }
        // 표는 칸의 빈 곳을 눌러도 그 칸에 쓴다.
        let grid = f.paras.is_some_and(|[a, b]| d.spots.iter().any(|s| s.cell > 0 && (a..=b).contains(&s.para)));
        if f.paras.is_some() && (on || home || grid || empty && !f.ask.is_empty() || count == 2) {
            if let Some((at, tail)) = d.aim_in(self.sight(), p, &f.text) {
                self.text = match count { 2 if on => d.word(at), 3 => d.para(at), _ if more => [self.text[0], at], _ => [at, at] };
                self.aimed(tail, cx);
                return true;
            }
        }
        let had = slide && self.edit.picked.l.contains(&f.n) && !self.writing();
        self.leave_caret(cx);
        if !had { self.edit.picked = Picked { slide: f.page, l: vec![f.n] }; self.edit.near = false }
        self.text = [0; 2];
        false
    }
    pub(super) fn pull_shapes(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        let (Some(d), Some(mut m), z) = (self.pages.clone(), self.edit.pull.take(), self.zoom as f32) else { return };
        let mut by = [0, 1].map(|i| (p[i] - m.from[i]) as f32 / z);
        m.on |= by[0].hypot(by[1]) * z >= 3.0;
        m.lines.clear();
        let l = self.picks(&d);
        if let (true, Some(SPIN), [f]) = (m.on, m.knob, &l[..]) {
            let (s, c) = (self.sight(), to(f.turn, [f.at[2] / 2.0, f.at[3] / 2.0]));
            let at = |p: [f64; 2]| { let q = d.inside(self.edit.picked.slide, s, p); (q[1] - c[1]).atan2(q[0] - c[0]).to_degrees() };
            // Shift를 누르면 15도씩 돈다.
            let (now, step) = (angle(f.turn), if self.edit.shift { 15.0 } else { 1.0 });
            m.spin = ((now + at(p) - at(m.from)) / step).round() * step - now;
        } else if let (true, Some(k), [f]) = (m.on, m.knob, &l[..]) {
            let t = f.turn;
            m.to = vec![sized(f.turn, [f.at[2], f.at[3]], k, back([t[0], t[1], t[2], t[3], 0.0, 0.0], by), self.edit.shift != f.photo)];
        } else if m.on && !l.is_empty() {
            // Shift를 누르면 한 방향으로만 간다.
            if self.edit.shift { by[(by[0].abs() > by[1].abs()) as usize] = 0.0 }
            let all = l.iter().map(|f| hull(f.turn, f.at)).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap();
            let page = &d.pages[self.edit.picked.slide];
            let near: Vec<[f32; 4]> = d.frames.iter().filter(|f| f.page == self.edit.picked.slide && !self.edit.picked.l.contains(&f.n)).map(|f| hull(f.turn, f.at)).chain([[0.0, 0.0, page.w, page.h]]).collect();
            for i in [0, 1] {
                let three = |q: &[f32; 4]| [q[i], (q[i] + q[i + 2]) / 2.0, q[i + 2]];
                // 가까운 선에 달라붙는다: 슬라이드와 다른 도형의 양 끝과 가운데
                let best = three(&all).into_iter().flat_map(|a| near.iter().flat_map(three).map(move |b| (b - a, b))).min_by(|a, b| (a.0 - by[i]).abs().total_cmp(&(b.0 - by[i]).abs()));
                if let Some((n, at)) = best.filter(|b| (b.0 - by[i]).abs() * z <= 5.0 && !(self.edit.shift && by[i] == 0.0)) { by[i] = n; m.lines.push((i, at)) }
            }
            m.to = l.iter().map(|f| [f.at[0] + by[0], f.at[1] + by[1], f.at[2], f.at[3]]).collect();
        }
        self.edit.pull = Some(m);
        cx.notify();
    }
    pub(super) fn drop_shapes(&mut self, cx: &mut Context<Self>) {
        if self.drag != Drag::Shape { return }
        if !self.is_deck() { return self.drop_still(cx) }
        self.drag = Drag::None;
        let Some((to, spin)) = self.edit.pull.as_mut().filter(|m| m.on).map(|m| { m.lines.clear(); (m.to.clone(), (m.knob == Some(SPIN)).then_some(m.spin)) }) else { self.edit.pull = None; return };
        self.book.press = None;
        // 쪽을 다시 놓을 때까지 새 자리를 보여 둔다.
        let done = match spin { Some(by) => self.arrange(json!({ "do": "turn", "by": by }), cx), None => self.shapes(json!({ "do": "move", "boxes": to }), cx) };
        if !done { self.edit.pull = None }
    }
    pub(super) fn shape_cursor(&self, d: &Doc, p: [f64; 2]) -> Option<Option<CursorStyle>> {
        if !self.is_deck() { return self.still_cursor(d, p).map(Some) }
        let k = self.knob(d, p);
        if k == Some(Some(SPIN)) { return Some(Some(CursorStyle::PointingHand)) }
        if let Some(Some(k)) = k {
            let f = *self.picks(d).first()?;
            return Some(Some(stretch(f.turn, k)));
        }
        k.map(|_| Some(CursorStyle::OpenHand))
    }

    // ── 키 ──

    /// 도형을 골랐을 때의 키. 받았으면 참
    pub(super) fn shape_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let (k, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let Some(d) = self.pages.clone().filter(|_| !m.alt) else { return false };
        let step = if ctrl(m) { 1.0 } else { 8.0 };
        match k {
            "left" => self.nudge_shapes([-step, 0.0], cx), "right" => self.nudge_shapes([step, 0.0], cx), "up" => self.nudge_shapes([0.0, -step], cx), "down" => self.nudge_shapes([0.0, step], cx),
            "backspace" | "delete" => { self.shapes(json!({ "do": "del" }), cx); }
            "enter" | "f2" => if !self.enter_shape(true, cx) { return false },
            "c" if ctrl(m) && !m.shift => self.copy_shapes(cx),
            "a" if ctrl(m) => { let i = self.edit.picked.slide; self.edit.picked.l = d.frames.iter().filter(|f| f.page == i).map(|f| f.n).collect() }
            "tab" if !ctrl(m) && !m.control => {
                let l: Vec<u32> = d.frames.iter().filter(|f| f.page == self.edit.picked.slide).map(|f| f.n).collect();
                let at = l.iter().position(|n| self.edit.picked.l.last() == Some(n)).unwrap_or(0);
                if let Some(n) = l.get((at + if m.shift { l.len() - 1 } else { 1 }) % l.len().max(1)) { self.edit.picked.l = vec![*n] }
                self.edit.near = false;
            }
            _ => return false,
        }
        cx.stop_propagation();
        cx.notify();
        true
    }
    fn nudge_shapes(&mut self, by: [f32; 2], cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let to: Vec<_> = self.picks(&d).iter().map(|f| [f.at[0] + by[0], f.at[1] + by[1], f.at[2], f.at[3]]).collect();
        let join = self.edit.near;
        self.edit.near = self.shapes(json!({ "do": "move", "boxes": to, "join": join }), cx);
    }

    // ── 고치기 ──

    /// 고른 도형들에 시킨다. `boxes`는 화면의 차례이고 엔진은 번호의 차례로 짝을 짓는데, 둘은 같다.
    pub(super) fn shapes(&mut self, mut ask: Value, cx: &mut Context<Self>) -> bool {
        let join = ask["join"] == true;
        if ask["slide"].is_null() { ask["slide"] = json!(self.edit.picked.slide) }
        ask["pick"] = json!(self.edit.picked.l);
        self.edit.near = false;
        self.write("/api/edit", json!({ "shapes": ask, "join": join }), cx)
    }
    pub(super) fn slides(&mut self, ask: Value, cx: &mut Context<Self>) { self.stop_pen(cx); self.write("/api/edit", json!({ "slides": ask }), cx); }
    /// 엔진이 고친 도형과 슬라이드를 알려 왔다.
    pub(super) fn landed_shapes(&mut self, at: &Value, cx: &mut Context<Self>) {
        self.leave_caret(cx);
        self.text = [0; 2];
        let Some(slide) = at["slide"].as_u64() else { return };
        self.edit.picked = Picked { slide: slide as usize, l: at["shapes"].as_array().into_iter().flatten().filter_map(|n| Some(n.as_u64()? as u32)).collect() };
    }
    /// 쪽을 다시 놓았다.
    pub(super) fn laid_shapes(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone().filter(|_| self.is_deck()) else { return };
        self.edit.pull = None;
        if self.writing() { return }
        let i = self.edit.picked.slide;
        // 슬라이드를 넣거나 되돌렸으면 그 슬라이드를 보인다.
        if std::mem::take(&mut self.edit.follow) && i < d.pages.len() && i != self.here_slide(&d) { self.jump(i, cx) }
        if std::mem::take(&mut self.edit.enter) { self.enter_shape(false, cx); }
    }
    /// 지금 슬라이드의 가운데에 넣는다. 이미 도형이 놓인 자리면 조금 비킨다.
    fn add_kind(&mut self, kind: &str, [w, h]: [f32; 2], mut ask: Value, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.pages.clone().filter(|_| self.is_deck()) else { return false };
        self.leave_caret(cx);
        let i = self.here_slide(&d);
        let k = (d.pages[i].w * 0.8 / w).min(d.pages[i].h * 0.8 / h).min(1.0);
        let (w, h) = (w * k, h * k);
        let mut at = [(d.pages[i].w - w) / 2.0, (d.pages[i].h - h) / 2.0];
        while d.frames.iter().any(|f| f.page == i && (f.at[0] - at[0]).abs() < 4.0 && (f.at[1] - at[1]).abs() < 4.0) { at = at.map(|n| n + 16.0) }
        (ask["do"], ask["kind"], ask["slide"], ask["box"]) = ("add".into(), kind.into(), json!(i), json!([at[0], at[1], w, h]));
        self.edit.enter = kind == "text";
        let done = self.shapes(ask, cx);
        self.edit.enter &= done;
        done
    }
    pub(super) fn add_shape(&mut self, kind: &str, cx: &mut Context<Self>) { self.add_kind(kind, match kind { "text" => [320.0, 40.0], "line" | "arrow" => [220.0, 0.0], "right" => [180.0, 100.0], "rect" | "round" => [200.0, 120.0], _ => [150.0, 130.0] }, json!({}), cx); }
    pub(super) fn add_table(&mut self, mut ask: Value, cx: &mut Context<Self>) {
        let (r, c) = (ask["rows"].as_u64().unwrap_or(3) as f32, ask["cols"].as_u64().unwrap_or(3) as f32);
        ask["join"] = false.into();
        self.add_kind("table", [(c * 160.0).min(860.0), r * 40.0], ask, cx);
    }
    fn add_photo(&mut self, path: &std::path::Path, cx: &mut Context<Self>) -> bool {
        let Some([w, h]) = photo_size(path) else { cx.emit(note("그림 파일을 읽지 못했습니다")); return false };
        if !self.is_deck() { return self.put_photo(path, [w, h], cx) }
        self.add_kind("pic", [w as f32, h as f32], json!({ "path": path.to_string_lossy() }), cx)
    }
    pub(super) fn ask_photo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("넣기".into()) });
        cx.spawn_in(window, async move |me, cx| if let Ok(Ok(Some(l))) = ask.await { let _ = me.update(cx, |s, cx| for p in l { if !s.add_photo(&p, cx) { break } }); }).detach();
    }
    fn paint_shapes(&mut self, v: Value, cx: &mut Context<Self>) {
        if self.edit.picked.l.is_empty() { return cx.emit(note("색을 바꿀 도형을 먼저 골라 주세요")) }
        let mut v = v;
        v["do"] = "paint".into();
        self.shapes(v, cx);
    }
    /// 도형의 채우기나 선의 색. 없음이면 빈 글이다.
    pub(super) fn dye_shapes(&mut self, line: bool, hex: String, cx: &mut Context<Self>) { self.paint_shapes(if line { json!({ "line": hex }) } else { json!({ "fill": hex }) }, cx) }

    // ── 복사 ──

    fn taken(&self, cx: &mut Context<Self>) -> Option<Value> {
        let d = self.pages.as_ref()?;
        let r = sheet::ask("/api/edit", json!({ "id": d.id, "take": { "slide": self.edit.picked.slide, "pick": self.edit.picked.l } })).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()));
        match r { Ok(mut v) => Some(v["clip"].take()), Err(e) => { cx.emit(note(e)); None } }
    }
    pub(super) fn copy_shapes(&mut self, cx: &mut Context<Self>) {
        let (Some(body), Some(d)) = (self.taken(cx), self.pages.clone()) else { return };
        let text = self.picks(&d).iter().map(|f| d.copy(f.text.start, f.text.end)).collect::<String>().trim().to_string();
        let mark = format!("betterms-{}-{}-{}", d.id, self.edit.turn, self.edit.picked.l.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("."));
        // shortcut: 도형은 이 문서 안에서만 붙는다. 다른 문서로 옮기려면 조각에 그림과 차트의 파일까지 담아야 한다.
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata(if text.is_empty() { "도형".into() } else { text }, mark.clone()));
        self.edit.clip_at = Some(Clip { mark, body, slide: self.edit.picked.slide, n: 0 });
    }
    /// 클립보드의 도형이나 그림을 붙인다. 글이면 거짓
    pub(super) fn paste_shapes(&mut self, cx: &mut Context<Self>) -> bool {
        let (Some(c), Some(d)) = (cx.read_from_clipboard(), self.pages.clone()) else { return false };
        let i = self.here_slide(&d);
        if let Some(k) = self.edit.clip_at.as_mut().filter(|k| c.metadata() == Some(&k.mark)) {
            if k.slide == i || k.n > 0 { k.n += 1 }
            let (n, body) = (k.n as f32 * 16.0, k.body.clone());
            if k.slide != i { (k.slide, k.n) = (i, 0) }
            self.leave_caret(cx);
            self.shapes(json!({ "do": "paste", "slide": i, "clip": body, "by": [n, n] }), cx);
            return true;
        }
        self.paste_photos(&c, cx)
    }
    /// 클립보드의 그림이나 그림 파일을 넣는다. 없으면 거짓
    pub(super) fn paste_photos(&mut self, c: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        for e in c.entries() {
            match e {
                gpui::ClipboardEntry::Image(m) => {
                    let p = std::env::temp_dir().join(format!("betterms-{}-{}", std::process::id(), m.id));
                    if std::fs::write(&p, &m.bytes).is_err() { cx.emit(note("그림을 붙여 넣지 못했습니다")); return true }
                    // 여기서 복사한 그림은 크기도 그대로다.
                    match self.edit.photo.filter(|k| k.0 == m.id && !self.is_deck()) { Some((_, n)) => self.put_photo(&p, n, cx), None => self.add_photo(&p, cx) };
                    let _ = std::fs::remove_file(&p);
                    return true;
                }
                gpui::ClipboardEntry::ExternalPaths(ExternalPaths(l)) => { for p in l { if !self.add_photo(p, cx) { break } } return true }
                _ => {}
            }
        }
        false
    }
    fn twin(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        if self.edit.picked.l.is_empty() { let at = self.here_slide(&d); return self.slides(json!({ "do": "copy", "at": at }), cx) }
        if let Some(clip) = self.taken(cx) { self.leave_caret(cx); self.shapes(json!({ "do": "paste", "clip": clip, "by": [16, 16] }), cx); }
    }

    // ── 명령 ──

    pub(super) fn shape_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let off = self.edit.picked.l.is_empty() || self.writing();
        let one = |n: &'static str, key: &'static str, v: Value| Cmd::new(n, key, act(me, move |s, _, cx| { s.shapes(v.clone(), cx); })).of("도형").off(off);
        let mut l = vec![one("도형 삭제", "", json!({ "do": "del" })), one("맨 앞으로", "", json!({ "do": "front" })), one("맨 뒤로", "", json!({ "do": "back" }))];
        l.extend(self.arrange_commands(me));
        l
    }
    pub(super) fn slide_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let Some(d) = &self.pages else { return vec![] };
        let mut l = vec![
            Cmd::new("새 슬라이드", "Ctrl+M", act(me, |s, _, cx| if let Some(at) = s.pages.clone().map(|d| s.here_slide(&d)) { s.slides(json!({ "do": "add", "at": at }), cx) })).of("슬라이드"),
            Cmd::new("복제", "Ctrl+D", act(me, |s, _, cx| s.twin(cx))).of("고치기"),
            Cmd::new("글상자 넣기", "", act(me, |s, _, cx| s.add_shape("text", cx))).of("넣기"),
            Cmd::new("그림 넣기", "", act(me, |s, w, cx| s.ask_photo(w, cx))).of("넣기"),
        ];
        l.extend(self.shape_list(me));
        l.extend(self.shape_commands(me));
        l.extend(self.slide_list(me, self.here_slide(d)));
        l.extend(self.trans_commands(me, self.here_slide(d)));
        l.extend(self.move_commands(me));
        l
    }
    pub(super) fn shape_list(&self, me: &Entity<View>) -> Vec<Cmd> { SHAPES.map(|(n, k)| Cmd::new(format!("{n} 넣기"), "", act(me, move |s, _, cx| s.add_shape(k, cx))).of("넣기")).into() }
    pub(super) fn wide_list(&self, me: &Entity<View>) -> Vec<Cmd> { WIDES.map(|n| Cmd::new(format!("선 굵기 {n}pt"), "", act(me, move |s, _, cx| s.paint_shapes(json!({ "wide": n }), cx)))).into() }
    /// 슬라이드 하나에 하는 일
    fn slide_list(&self, me: &Entity<View>, at: usize) -> Vec<Cmd> {
        let Some(d) = self.pages.as_ref().filter(|d| at < d.pages.len()) else { return vec![] };
        let (n, hidden) = (d.pages.len(), d.talk.get(at).is_some_and(|t| t.hidden));
        let one = |name: &'static str, v: Value| Cmd::new(name, "", act(me, move |s, _, cx| s.slides(v.clone(), cx))).of("슬라이드");
        vec![
            one("슬라이드 복제", json!({ "do": "copy", "at": at })), one("슬라이드 삭제", json!({ "do": "del", "at": at })).off(n < 2),
            one("슬라이드 앞으로 옮기기", json!({ "do": "move", "at": at, "to": at.saturating_sub(1) })).off(at == 0), one("슬라이드 뒤로 옮기기", json!({ "do": "move", "at": at, "to": at + 1 })).off(at + 1 >= n),
            one("발표에서 숨기기", json!({ "do": "hide", "at": at, "on": !hidden })).on(hidden),
        ]
    }
    /// 레이아웃을 골라 슬라이드를 넣는 목록. `at` 다음에 넣는다.
    pub(super) fn layout_list(&self, me: &Entity<View>) -> Vec<Cmd> {
        let Some(d) = &self.pages else { return vec![] };
        let at = self.here_slide(d);
        d.layouts.iter().flatten().enumerate().map(|(i, n)| Cmd::new(n.clone(), "", act(me, move |s, _, cx| s.slides(json!({ "do": "add", "at": at, "layout": i }), cx)))).collect()
    }
    /// 목록에서 슬라이드를 오른쪽으로 누르면 뜨는 것
    pub(super) fn thumb_menu(&self, me: &Entity<View>, at: usize) -> Vec<Cmd> {
        if !self.is_deck() { return vec![] }
        let mut l = vec![Cmd::new("새 슬라이드", "", act(me, move |s, _, cx| s.slides(json!({ "do": "add", "at": at }), cx)))];
        l.extend(self.slide_list(me, at));
        l.push(Cmd::new("화면 전환 고르기", "", act(me, move |s, w, cx| s.drop_list(w.mouse_position(), s.trans_commands(&cx.entity(), at), cx))));
        l.push(Cmd::line());
        l
    }
    pub(super) fn move_slide(&mut self, from: usize, to: usize, cx: &mut Context<Self>) { if from != to { self.slides(json!({ "do": "move", "at": from, "to": to }), cx) } }
    /// 슬라이드를 오른쪽으로 누르면 뜨는 것
    pub(super) fn slide_menu(&mut self, d: &Arc<Doc>, p: [f64; 2], cx: &mut Context<Self>) -> Vec<Cmd> {
        let [a, b] = self.picked_text();
        // 고른 글이나 고른 도형을 눌렀으면 그대로 둔다.
        let kept = self.writing() && d.under(self.sight(), p).is_some_and(|t| (a..b).contains(&t)) || !self.writing() && self.shape_at(d, p).is_some_and(|f| f.page == self.edit.picked.slide && self.edit.picked.l.contains(&f.n));
        if !kept && !self.edit.stale { self.touch(d, p, 1, false, cx); }
        let (me, all) = (cx.entity(), self.word_commands(&cx.entity()));
        let (held, on) = (!self.edit.picked.l.is_empty() && !self.writing(), self.writing());
        let pick = |names: &[&str]| all.iter().filter(|c| names.contains(&&*c.name)).cloned().collect::<Vec<_>>();
        let mut l = pick(&["잘라내기", "붙여넣기"]);
        l.insert(1, Cmd::new("복사", "Ctrl+C", act(&me, |s, _, cx| s.copy_text(cx))).off(!held && self.text[0] == self.text[1]));
        if held { l.extend(pick(&["복제"])); l.push(Cmd::line());
            l.extend(pick(&["도형 삭제", "맨 앞으로", "맨 뒤로"]));
            l.extend(pick(&["도형 묶기", "도형 묶음 풀기"]).into_iter().filter(|c| !c.off));
            l.push(Cmd::new("줄 맞추기와 돌리기", "", act(&me, |s, w, cx| s.drop_list(w.mouse_position(), s.arrange_list(&cx.entity()), cx))));
            l.push(Cmd::new("애니메이션 넣기", "", act(&me, |s, w, cx| s.drop_list(w.mouse_position(), s.move_commands(&cx.entity()), cx))));
        }
        if on || held { l.push(Cmd::line()); l.extend(self.link_menu(&all)) }
        if on && self.shaped().cell > 0 { l.push(Cmd::line()); l.extend(self.table_commands(&me)) }
        l.push(Cmd::line());
        l.extend(self.deck_menu(&me, d.over(self.sight(), p).map(|o| o.0)));
        l
    }

    // ── 화면 ──

    /// 슬라이드 위에 얹는 것: 고른 도형의 테두리와 손잡이, 맞춤 선, 빈 자리에 적힌 말
    pub(super) fn slide_box(&mut self, d: &Doc, window: &mut Window, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        if !self.is_deck() { return vec![] }
        let (s, t) = (self.sight(), self.theme());
        let z = s.zoom as f32;
        let place = |i: usize| d.place(i, s).map(|p| p.map(|n| n as f32));
        let mut l = vec![];
        for f in d.frames.iter().filter(|f| !f.ask.is_empty()) {
            let home = self.writing() && self.edit.picked.slide == f.page && self.edit.picked.l.contains(&f.n);
            if !d.text[f.text.start as usize..f.text.end as usize].trim().is_empty() { continue }
            let Some([x, y]) = place(f.page) else { continue };
            l.push(div().absolute().left(px(x + f.at[0] * z)).top(px(y + f.at[1] * z)).w(px(f.at[2] * z)).h(px(f.at[3] * z)).border_1().border_dashed().border_color(rgba(t.line)).into_any_element());
            let Some([cx, a, b]) = d.caret(s, f.text.start, false).filter(|_| !home) else { continue };
            let (align, w) = (d.spots.iter().find(|p| f.paras.is_some_and(|q| q[0] == p.para)).map_or("", |p| &p.align), f.at[2] * z);
            let (left, tall) = (cx as f32 - match align { "center" => w / 2.0, "right" => w, _ => 0.0 }, (b - a) as f32);
            let say = div().absolute().left(px(left)).top(px(a as f32)).w(px(w)).h(px(tall)).line_height(px(tall)).text_size(px(tall / 1.18)).text_color(rgba(t.ink2 & !0xff | 0x99)).whitespace_nowrap();
            l.push(match align { "center" => say.text_center(), "right" => say.text_right(), _ => say }.child(f.ask.clone()).into_any_element());
        }
        let picks = self.picks(d);
        let Some(o) = place(self.edit.picked.slide).filter(|_| !picks.is_empty()) else { return l };
        let on = |p: [f32; 2]| [o[0] + p[0] * z, o[1] + p[1] * z];
        let pull = self.edit.pull.as_ref().filter(|m| m.on && m.to.len() == picks.len());
        let (single, writing) = (picks.len() == 1, self.writing());
        let mut edges = vec![];
        let mut knobs = vec![];
        let mut spin = None;
        let deg = pull.map_or(0.0, |m| m.spin);
        for (i, f) in picks.iter().enumerate() {
            let at = pull.map_or(f.at, |m| m.to[i]);
            let turn = turned(spun(f.turn, deg), at);
            edges.push([[0.0, 0.0], [at[2], 0.0], [at[2], at[3]], [0.0, at[3]]].map(|p| on(to(turn, p))));
            if single { knobs.extend((0..8).filter(|k| shown(&f.at, *k, z)).map(|k| on(to(turn, [KNOBS[k][0] * at[2], KNOBS[k][1] * at[3]])))) }
            // 옮기거나 크기를 바꾸는 동안에는 돌리는 손잡이를 감춘다.
            if single && !writing && pull.is_none_or(|m| m.knob == Some(SPIN)) { spin = handle(f, turn, at, o[1], z).map(|p| p.map(on)) }
            let turns = self.turns_of(d, f);
            if !turns.is_empty() && !writing && pull.is_none() {
                let ([x, _, _, y], said) = (hull(f.turn, f.at), turns.iter().map(|n| if *n == 0 { "자동".into() } else { n.to_string() }).collect::<Vec<String>>().join(", "));
                let [x, y] = on([x, y]);
                l.push(div().absolute().left(px(x)).top(px(y + 8.0)).px(px(7.0)).py(px(2.0)).rounded(px(6.0)).bg(rgba(t.ink)).text_color(rgba(t.surface)).text_size(px(12.0)).whitespace_nowrap().child(format!("애니메이션 {said}")).into_any_element())
            }
            if let Some([[x, y], _]) = spin.filter(|_| pull.is_some()) { l.push(div().absolute().left(px(x + 14.0)).top(px(y - 12.0)).px(px(7.0)).py(px(2.0)).rounded(px(6.0)).bg(rgba(t.ink)).text_color(rgba(t.surface)).text_size(px(12.0)).child(format!("{:.0}°", angle(turn).rem_euclid(360.0).round() % 360.0)).into_any_element()) }
        }
        let lines: Vec<_> = pull.iter().flat_map(|m| &m.lines).copied().collect();
        let (page, moving) = (on([d.pages[self.edit.picked.slide].w, d.pages[self.edit.picked.slide].h]), pull.is_some());
        let _ = (window, cx);
        l.push(gpui::canvas(|_, _, _| (), move |b, _, window, _| window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
            let at = |[x, y]: [f32; 2]| b.origin + point(px(x), px(y));
            for q in &edges {
                if moving { let mut p = PathBuilder::fill(); p.move_to(at(q[0])); for k in &q[1..] { p.line_to(at(*k)) } p.close(); if let Ok(p) = p.build() { window.paint_path(p, rgba(t.accent & !0xff | 0x1c)) } }
                let mut p = PathBuilder::stroke(px(if writing { 1.0 } else { 1.5 }));
                p.move_to(at(q[0]));
                for k in &q[1..] { p.line_to(at(*k)) }
                p.close();
                if let Ok(p) = p.build() { window.paint_path(p, rgba(t.accent)) }
            }
            for (axis, n) in &lines {
                let n = o[*axis] + n * z;
                let q = if *axis == 0 { Bounds { origin: at([n - 0.5, o[1]]), size: gpui::size(px(1.0), px(page[1] - o[1])) } } else { Bounds { origin: at([o[0], n - 0.5]), size: gpui::size(px(page[0] - o[0]), px(1.0)) } };
                window.paint_quad(fill(q, rgba(0xe5487eff)));
            }
            if let Some([a, b]) = spin {
                let mut p = PathBuilder::stroke(px(1.0));
                p.move_to(at(a));
                p.line_to(at(b));
                if let Ok(p) = p.build() { window.paint_path(p, rgba(t.accent)) }
            }
            for k in knobs.iter().chain(spin.iter().map(|s| &s[0])) {
                let q = Bounds { origin: at([k[0] - 4.5, k[1] - 4.5]), size: gpui::size(px(9.0), px(9.0)) };
                window.paint_quad(fill(q, rgba(0xffffffff)).corner_radii(px(4.5)).border_widths(px(1.5)).border_color(rgba(t.accent)));
            }
        })).absolute().top_0().left_0().size_full().into_any_element());
        l
    }
}

/// 작은 도형에서는 모서리의 손잡이만 보인다. 선은 두 끝만 있다.
pub(super) fn shown(at: &[f32; 4], k: usize, z: f32) -> bool {
    let ([kx, ky], w, h) = (KNOBS[k], at[2] * z, at[3] * z);
    if w < 1.0 { return kx == 0.0 && ky != 0.5 }
    if h < 1.0 { return ky == 0.0 && kx != 0.5 }
    (kx != 0.5 || w > 36.0) && (ky != 0.5 || h > 36.0)
}

/// 목록에서 끌고 있는 슬라이드
pub(super) struct Lift(pub usize);

#[cfg(test)]
mod tests {
    use super::super::word::tests::{keys, line, open};
    use super::*;
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    fn doc(v: &Entity<View>, cx: &mut VisualTestContext) -> Arc<Doc> { v.read_with(cx, |v, _| v.pages.clone().unwrap()) }
    fn picked(v: &Entity<View>, cx: &mut VisualTestContext) -> (usize, Vec<u32>, bool) { v.read_with(cx, |v, _| (v.edit.picked.slide, v.edit.picked.l.clone(), v.writing())) }
    /// 슬라이드의 자리를 창의 자리로
    fn spot(v: &Entity<View>, i: usize, p: [f32; 2], cx: &mut VisualTestContext) -> Point<Pixels> {
        v.read_with(cx, |v, _| { let (s, o) = (v.sight(), v.area.origin); let [x, y] = v.pages.as_ref().unwrap().place(i, s).unwrap(); o + point(px(x as f32 + p[0] * s.zoom as f32), px(y as f32 + p[1] * s.zoom as f32)) })
    }
    fn click(v: &Entity<View>, i: usize, p: [f32; 2], m: Modifiers, cx: &mut VisualTestContext) { let p = spot(v, i, p, cx); cx.simulate_click(p, m); cx.run_until_parked() }
    fn drag(v: &Entity<View>, i: usize, from: [f32; 2], by: [f32; 2], cx: &mut VisualTestContext) {
        let (a, b) = (spot(v, i, from, cx), spot(v, i, [from[0] + by[0], from[1] + by[1]], cx));
        cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
    }
    fn show(v: &Entity<View>, i: usize, cx: &mut VisualTestContext) { v.update_in(cx, |v, _, cx| { v.jump(i, cx); v.scroll = v.goal; cx.notify() }); cx.run_until_parked(); }
    fn frame(v: &Entity<View>, i: usize, n: u32, cx: &mut VisualTestContext) -> [f32; 4] { doc(v, cx).frames.iter().find(|f| f.page == i && f.n == n).unwrap().at }

    #[gpui::test]
    fn write_in_shape(cx: &mut TestAppContext) {
        let (v, path, cx) = open("deck", "발표.pptx", cx);
        let d = doc(&v, cx);
        let f = d.frames.iter().find(|f| f.page == 0 && f.paras.is_some()).unwrap();
        let ([p, _], was) = (f.paras.unwrap(), d.text.clone());
        let text = line(&v, p, cx);
        let at = { let s = Sight { zoom: 1.0, scroll: [0.0; 2], room: [1e4; 2] }; let ([x, a, b], o) = (d.caret(s, f.text.start, false).unwrap(), d.place(0, s).unwrap()); [(x - o[0]) as f32 + 2.0, ((a + b) / 2.0 - o[1]) as f32] };
        click(&v, 0, at, Modifiers::default(), cx);
        assert_eq!(picked(&v, cx), (0, vec![f.n], true));
        keys(cx, "home");
        cx.simulate_input("가나");
        cx.run_until_parked();
        assert_eq!(line(&v, p, cx), format!("가나{text}"));
        // 쪽을 다시 놓기 전에 다른 도형을 눌러도 친 글은 앞의 도형에 남는다.
        let g = d.frames.iter().find(|g| g.page == 0 && g.n != f.n && g.paras.is_some()).unwrap();
        let q = spot(&v, 0, [g.at[0] + 14.0, g.at[1] + g.at[3] / 2.0], cx);
        cx.simulate_input("다");
        cx.update(|w, cx| { w.dispatch_event(gpui::PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: q, modifiers: Modifiers::default(), click_count: 2, first_mouse: false }), cx); });
        cx.run_until_parked();
        assert_eq!((picked(&v, cx).1, line(&v, p, cx)), (vec![g.n], format!("가나다{text}")));
        click(&v, 0, at, Modifiers::default(), cx);
        // 도형 밖으로는 나가지 않는다.
        keys(cx, "ctrl-a ctrl-b");
        let all = v.read_with(cx, |v, _| v.home_text());
        assert!(v.read_with(cx, |v, _| all.contains(&v.text[0]) && v.text[1] <= all.end));
        keys(cx, "escape");
        assert_eq!(picked(&v, cx), (0, vec![f.n], false));
        // 고른 도형의 글을 모두 고친다. 도형은 그대로 고른 채다.
        keys(cx, "ctrl-i");
        assert_eq!(picked(&v, cx), (0, vec![f.n], false));
        assert!(v.read_with(cx, |v, _| v.wears().italic));
        keys(cx, "escape");
        assert_eq!(picked(&v, cx).1, Vec::<u32>::new());
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        assert_eq!(line(&again, p, cx), format!("가나다{text}"));
        for _ in 0..4 { v.update_in(cx, |v, _, cx| v.undo_word(false, cx)); cx.run_until_parked() }
        assert_eq!(doc(&v, cx).text, was);
    }

    #[gpui::test]
    fn move_shapes(cx: &mut TestAppContext) {
        let (v, _, cx) = open("move", "발표.pptx", cx);
        show(&v, 2, cx);
        let d = doc(&v, cx);
        let l: Vec<_> = d.frames.iter().filter(|f| f.page == 2 && f.solid && f.at[3] > 50.0).collect();
        let ((a, at), (b, bt)) = ((l[0].n, l[0].at), (l[1].n, l[1].at));
        let low = |at: [f32; 4]| [at[0] + at[2] / 2.0, at[1] + at[3] * 0.85];
        click(&v, 2, low(at), Modifiers::default(), cx);
        assert_eq!(picked(&v, cx), (2, vec![a], false));
        keys(cx, "right right right");
        assert!((frame(&v, 2, a, cx)[0] - at[0] - 24.0).abs() < 0.1);
        // 이어서 누른 화살표는 한 번에 되돌린다.
        keys(cx, "ctrl-z");
        assert!((frame(&v, 2, a, cx)[0] - at[0]).abs() < 0.1);
        // 오른쪽 아래 손잡이는 왼쪽 위를 붙들고 키운다.
        drag(&v, 2, [at[0] + at[2], at[1] + at[3]], [30.0, 20.0], cx);
        let n = frame(&v, 2, a, cx);
        assert!(n.iter().zip([at[0], at[1], at[2] + 30.0, at[3] + 20.0]).all(|(a, b)| (a - b).abs() < 0.5), "{n:?} {at:?}");
        keys(cx, "ctrl-z");
        // 둘을 골라 함께 옮긴다.
        click(&v, 2, low(bt), Modifiers::shift(), cx);
        assert_eq!(picked(&v, cx).1, vec![a, b]);
        drag(&v, 2, low(at), [40.0, 210.0], cx);
        let (n, m) = (frame(&v, 2, a, cx), frame(&v, 2, b, cx));
        assert!((n[0] - at[0] - (m[0] - bt[0])).abs() < 0.1 && (n[1] - at[1] - 210.0).abs() < 8.0 && (m[1] - bt[1] - 210.0).abs() < 8.0);
        keys(cx, "ctrl-c ctrl-v");
        assert_eq!(doc(&v, cx).frames.len(), d.frames.len() + 2);
        keys(cx, "delete");
        assert_eq!(doc(&v, cx).frames.len(), d.frames.len());
        click(&v, 2, low(n), Modifiers::default(), cx);
        keys(cx, "ctrl-a ctrl-x");
        assert_eq!(doc(&v, cx).frames.iter().filter(|f| f.page == 2).count(), 0);
        for _ in 0..4 { keys(cx, "ctrl-z") }
        assert_eq!(doc(&v, cx).text, d.text);
        assert!(v.read_with(cx, |v, cx| !v.unsaved(cx)));
    }

    #[gpui::test]
    fn turn_and_group(cx: &mut TestAppContext) {
        let (v, path, cx) = open("turn", "발표.pptx", cx);
        show(&v, 2, cx);
        let d = doc(&v, cx);
        let l: Vec<_> = d.frames.iter().filter(|f| f.page == 2 && f.solid && f.at[3] > 50.0).collect();
        let ((a, at), (b, bt), (c, ct)) = ((l[0].n, l[0].at), (l[1].n, l[1].at), (l[8].n, l[8].at));
        let low = |at: [f32; 4]| [at[0] + at[2] / 2.0, at[1] + at[3] * 0.85];
        let turn = |n: u32, cx: &mut VisualTestContext| angle(doc(&v, cx).frames.iter().find(|f| f.page == 2 && f.n == n).unwrap().turn);
        click(&v, 2, low(at), Modifiers::default(), cx);
        // 위의 손잡이를 오른쪽으로 끌면 그만큼 돈다. 가운데는 그대로다.
        let up = 24.0 / v.read_with(cx, |v, _| v.zoom as f32);
        let r = at[3] / 2.0 + up;
        drag(&v, 2, [at[0] + at[2] / 2.0, at[1] - up], [r, r], cx);
        assert!((turn(a, cx) - 90.0).abs() < 0.01 && (0..4).all(|i| (frame(&v, 2, a, cx)[i] - at[i]).abs() < 0.1), "{} {:?}", turn(a, cx), frame(&v, 2, a, cx));
        keys(cx, "ctrl-z");
        assert!(turn(a, cx).abs() < 0.01);
        click(&v, 2, low(bt), Modifiers::shift(), cx);
        click(&v, 2, low(ct), Modifiers::shift(), cx);
        v.update_in(cx, |v, _, cx| { v.align("top", cx) });
        cx.run_until_parked();
        for n in [b, c] { assert!((frame(&v, 2, n, cx)[1] - at[1].min(bt[1])).abs() < 0.1) }
        // 묶으면 하나가 되고, 풀면 모두 제자리에서 다시 골라진다.
        let was = [a, b, c].map(|n| frame(&v, 2, n, cx));
        keys(cx, "ctrl-g");
        let (_, l, _) = picked(&v, cx);
        assert_eq!((l.len(), doc(&v, cx).frames.len()), (1, d.frames.len() - 2));
        keys(cx, "ctrl-shift-g");
        let (_, l, _) = picked(&v, cx);
        assert_eq!(l.len(), 3);
        for (n, w) in l.iter().zip(was) { assert!(frame(&v, 2, *n, cx).iter().zip(w).all(|(a, b)| (a - b).abs() < 0.1)) }
        // 쪽을 다시 놓기를 기다리지 않고 잇달아 시켜도 차례대로 된다.
        v.update_in(cx, |v, _, cx| for ask in [json!({ "do": "group" }), json!({ "do": "turn", "by": 90 }), json!({ "do": "flip", "way": "h" })] { v.when_laid(|v, cx| { v.arrange(ask, cx); }, cx) });
        cx.run_until_parked();
        let (_, l, _) = picked(&v, cx);
        assert!((turn(l[0], cx).abs() - 90.0).abs() < 0.01);
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        assert_eq!(doc(&again, cx).frames.iter().filter(|f| f.page == 2 && f.kind == "grpSp").count(), 1);
        for _ in 0..6 { v.update_in(cx, |v, _, cx| v.undo_word(false, cx)); cx.run_until_parked() }
        assert_eq!(doc(&v, cx).frames.iter().map(|f| f.at).collect::<Vec<_>>(), d.frames.iter().map(|f| f.at).collect::<Vec<_>>());
    }

    #[gpui::test]
    fn transitions_and_moves(cx: &mut TestAppContext) {
        let (v, path, cx) = open("motion", "발표.pptx", cx);
        show(&v, 2, cx);
        let me = v.clone();
        let run = |name: &str, cx: &mut VisualTestContext| {
            let c = v.read_with(cx, |v, _| v.slide_commands(&me).into_iter().find(|c| *c.name == *name).unwrap());
            assert!(!c.off, "{name}");
            cx.update(|w, cx| (c.run.unwrap())(w, cx));
            cx.run_until_parked();
        };
        let trans = |cx: &mut VisualTestContext| doc(&v, cx).talk.iter().map(|t| t.trans.clone()).collect::<Vec<_>>();
        let had = trans(cx);
        run("전환: 닦아내기", cx);
        assert_eq!((trans(cx)[2].as_str(), &trans(cx)[1]), ("wipe-l", &had[1]));
        run("이 전환을 모든 슬라이드에", cx);
        assert!(trans(cx).iter().all(|t| t == "wipe-l"));
        // 애니메이션을 넣으면 발표에서 그 차례에 나온다.
        let d = doc(&v, cx);
        let f = d.frames.iter().find(|f| f.page == 2 && f.solid && f.at[3] > 50.0).unwrap();
        click(&v, 2, [f.at[0] + f.at[2] / 2.0, f.at[1] + f.at[3] * 0.85], Modifiers::default(), cx);
        let turns = |cx: &mut VisualTestContext| { let d = doc(&v, cx); let f = d.frames.iter().find(|g| g.page == 2 && g.n == f.n).unwrap(); v.read_with(cx, |v, _| v.turns_of(&d, f)) };
        v.update_in(cx, |v, _, cx| for (fx, when) in [("in-fly", "click"), ("em-grow", "after"), ("out-fade", "click")] { v.when_laid(move |v, cx| v.animate(fx, when, cx), cx) });
        cx.run_until_parked();
        assert_eq!((turns(cx), picked(&v, cx).1), (vec![1, 2], vec![f.n]));
        let d = doc(&v, cx);
        let t = &d.talk[2];
        let who = d.pages[2].slices.iter().map(|s| s.who).find(|w| t.pieces.get((*w as usize).wrapping_sub(1)).is_some_and(|p| p.boxes == [doc(&v, cx).frames.iter().find(|g| g.page == 2 && g.n == f.n).unwrap().who.clone()])).unwrap();
        assert_eq!([0, 1, 2].map(|n| { let o = t.pose(who, n, None); (o.ink, o.big) }), [(0.0, 1.0), (1.0, 1.5), (0.0, 1.5)]);
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        assert_eq!((doc(&again, cx).talk[2].steps.clone(), doc(&again, cx).talk[0].trans.as_str()), (t.steps.clone(), "wipe-l"));
        run("애니메이션 없애기", cx);
        assert!(turns(cx).is_empty() && doc(&v, cx).talk[2].steps.is_empty());
        for _ in 0..6 { v.update_in(cx, |v, _, cx| v.undo_word(false, cx)); cx.run_until_parked() }
        assert_eq!((trans(cx), doc(&v, cx).talk[2].steps.len()), (had, 0));
    }

    #[gpui::test]
    fn slides_and_boxes(cx: &mut TestAppContext) {
        let (v, _, cx) = open("slides", "발표연습.pptx", cx);
        let n = doc(&v, cx).pages.len();
        keys(cx, "ctrl-m");
        assert_eq!((doc(&v, cx).pages.len(), v.read_with(cx, |v, _| v.here_slide(v.pages.as_ref().unwrap()))), (n + 1, 1));
        // 빈 제목 자리는 누르면 바로 쓴다.
        let d = doc(&v, cx);
        let f = d.frames.iter().find(|f| f.page == 1 && !f.ask.is_empty()).unwrap();
        show(&v, 1, cx);
        click(&v, 1, [f.at[0] + 20.0, f.at[1] + f.at[3] / 2.0], Modifiers::default(), cx);
        cx.simulate_input("새 제목");
        cx.run_until_parked();
        assert_eq!(line(&v, f.paras.unwrap()[0], cx), "새 제목");
        // 글상자를 넣으면 커서가 들어간다.
        v.update_in(cx, |v, _, cx| v.add_shape("text", cx));
        cx.run_until_parked();
        assert!(picked(&v, cx).2);
        cx.simulate_input("상자");
        cx.run_until_parked();
        assert!(doc(&v, cx).text.contains("상자"));
        v.update_in(cx, |v, _, cx| v.table(json!({ "do": "new", "rows": 2, "cols": 2 }), cx));
        cx.run_until_parked();
        let (at, k) = { let p = picked(&v, cx); (frame(&v, 1, p.1[0], cx), p.1[0]) };
        // 칸의 빈 곳을 눌러도 그 칸에 쓴다.
        click(&v, 1, [at[0] + at[2] * 0.9, at[1] + at[3] * 0.8], Modifiers::default(), cx);
        assert_eq!(picked(&v, cx), (1, vec![k], true));
        cx.simulate_input("칸");
        keys(cx, "tab");
        cx.simulate_input("새 행");
        cx.run_until_parked();
        let d = doc(&v, cx);
        let [a, b] = d.frames.iter().find(|f| f.page == 1 && f.n == k).unwrap().paras.unwrap();
        let cells: Vec<_> = (a..=b).map(|p| line(&v, p, cx)).collect();
        assert_eq!(cells, ["", "", "", "칸", "새 행", ""]);
        v.update_in(cx, |v, _, cx| { v.drop_picks(cx); v.move_slide(1, 3, cx) });
        cx.run_until_parked();
        assert_eq!(picked(&v, cx).0, 3);
        for (what, len) in [("copy", n + 2), ("del", n + 1)] { v.update_in(cx, |v, _, cx| v.slides(json!({ "do": what, "at": 3 }), cx)); cx.run_until_parked(); assert_eq!(doc(&v, cx).pages.len(), len) }
        let m = v.update_in(cx, |v, _, cx| v.thumb_menu(&cx.entity(), 0).len());
        assert!(m > 4);
        for _ in 0..40 { keys(cx, "ctrl-z") }
        assert_eq!((doc(&v, cx).pages.len(), v.read_with(cx, |v, cx| v.unsaved(cx))), (n, false));
    }

    #[gpui::test]
    fn photo_and_link(cx: &mut TestAppContext) {
        let (v, path, cx) = open("photo", "발표연습.pptx", cx);
        // 고른 것이 없으면 링크는 보던 대로 눌린다.
        let d = doc(&v, cx);
        let f = d.frames.iter().find(|f| f.page == 0 && d.text[f.text.start as usize..f.text.end as usize].contains("예비")).unwrap();
        click(&v, 0, [f.at[0] + f.at[2] / 2.0, f.at[1] + f.at[3] * 0.9], Modifiers::default(), cx);
        assert_eq!((v.read_with(cx, |v, _| v.here_slide(v.pages.as_ref().unwrap())), picked(&v, cx).1), (3, vec![]));
        let p = std::path::Path::new(&path).with_file_name("그림.png");
        image::RgbaImage::from_pixel(400, 100, image::Rgba([200, 30, 30, 255])).save(&p).unwrap();
        v.update_in(cx, |v, _, cx| assert!(v.add_photo(&p, cx)));
        cx.run_until_parked();
        let (i, l, _) = picked(&v, cx);
        let at = frame(&v, i, l[0], cx);
        assert!((at[2] - 400.0).abs() < 0.5 && (at[3] - 100.0).abs() < 0.5, "{at:?}");
        assert!(doc(&v, cx).frames.iter().any(|f| f.page == i && f.n == l[0] && f.photo));
        show(&v, i, cx);
        // 그림은 비율을 지키며 커진다.
        drag(&v, i, [at[0] + at[2], at[1] + at[3]], [100.0, 0.0], cx);
        let n = frame(&v, i, l[0], cx);
        assert!((n[2] - 500.0).abs() < 1.0 && (n[3] - 125.0).abs() < 1.0, "{n:?}");
    }

    /// 쪽을 다시 놓기를 기다리며 한 것과, 기다렸다가 한 것이 같아야 한다.
    #[gpui::test]
    fn quick_decks(cx: &mut TestAppContext) {
        let list = ["left", "right", "backspace", "enter", "a", "b", "c", "up", "down", "home", "end", "shift-right", "ctrl-z", "ctrl-y", "tab", "ctrl-b", "escape", "ctrl-d", "delete", "ctrl-a", "ctrl-m", "ctrl-e", "f2", "ctrl-g", "ctrl-shift-g", "arrange", "arrange", "move", "move", "click", "click", "click", "shift-click"];
        let mut seed: u64 = std::env::var("SEED").map_or(7, |s| s.parse().unwrap());
        let mut roll = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as usize % n };
        for (round, f) in ["발표.pptx", "발표연습.pptx"].into_iter().enumerate() {
            let hand: Vec<(&str, [f32; 2])> = (0..100).map(|_| (list[roll(list.len())], [roll(1000) as f32 / 1000.0, roll(1000) as f32 / 1000.0])).collect();
            let gulps: Vec<usize> = (0..30).map(|_| 1 + roll(6)).collect();
            let mut out = vec![];
            for slow in [true, false] {
                let (v, _, cx) = open(&format!("hands{round}{slow}"), f, cx);
                let (first, start) = (doc(&v, cx), if round == 0 { 3 } else { 1 });
                v.update_in(cx, |v, _, _| (v.zoom, v.fit) = (0.4, false));
                show(&v, start, cx);
                let (mut at, mut trail) = (0, vec![]);
                for g in &gulps {
                    for (k, p) in hand.iter().skip(at).take(*g) {
                        // 움직이는 중에 누르면 자리가 그때그때 다르다.
                        if k.ends_with("click") { cx.run_until_parked() }
                        v.update_in(cx, |v, _, _| v.scroll = v.goal);
                        if k.ends_with("click") {
                            let b = v.read_with(cx, |v, _| v.area);
                            let q = b.origin + point(b.size.width * p[0], b.size.height * p[1]);
                            let m = if k.starts_with("shift") { Modifiers::shift() } else { Modifiers::default() };
                            // 링크와 영상은 따라가지 않는다.
                            cx.update(|w, cx| { w.dispatch_event(gpui::PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: q, modifiers: m, click_count: 1, first_mouse: false }), cx); });
                            v.update_in(cx, |v, _, _| v.book.press = None);
                            cx.update(|w, cx| { w.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button: MouseButton::Left, position: q, modifiers: m, click_count: 1 }), cx); });
                        } else if *k == "move" {
                            let p = *p;
                            let (fx, when) = (["in-fly", "out-fade", "em-grow"][(p[0] * 100.0) as usize % 3], ["click", "with", "after"][(p[1] * 100.0) as usize % 3]);
                            v.update_in(cx, |v, _, cx| if !v.edit.picked.l.is_empty() && !v.writing() { v.when_laid(move |v, cx| if p[1] > 0.8 { v.shapes(json!({ "do": "still" }), cx); } else { v.animate(fx, when, cx) }, cx) });
                        } else if *k == "arrange" {
                            // 메뉴에서 고르는 것은 고른 도형이 있을 때만 켜져 있다.
                            let i = (p[0] * 100.0) as usize;
                            v.update_in(cx, |v, w, cx| { let l: Vec<_> = v.arrange_commands(&cx.entity()).into_iter().chain(v.trans_commands(&cx.entity(), 0)).filter(|c| !c.off).collect(); if let Some(f) = l.get(i % l.len().max(1)).and_then(|c| c.run.clone()) { w.defer(cx, move |w, cx| f(w, cx)) } });
                        } else {
                            let k = if MAC { k.replace("ctrl", "cmd") } else { k.to_string() };
                            let k = gpui::Keystroke::parse(k.leak()).unwrap();
                            cx.update(|w, cx| w.dispatch_keystroke(k, cx));
                        }
                        if slow { cx.run_until_parked() }
                    }
                    at += g;
                    cx.run_until_parked();
                    trail.push(v.read_with(cx, |v, _| {
                        assert!(!v.edit.stale && v.edit.held.is_empty() && v.edit.pull.is_none());
                        let d = v.pages.as_ref().unwrap();
                        (v.edit.caret.as_ref().map(|c| c.pick), v.edit.picked.slide, v.edit.picked.l.clone(), d.pages.len(), d.text.clone(), d.frames.iter().map(|f| f.at).collect::<Vec<_>>())
                    }));
                    // 고른 것은 언제나 있는 것이다.
                    let (i, l, _) = picked(&v, cx);
                    let d = doc(&v, cx);
                    assert!(l.iter().all(|n| d.frames.iter().any(|f| f.page == i && f.n == *n)), "{i} {l:?}");
                }
                out.push(trail);
                v.read_with(cx, |v, cx| {
                    let (a, s) = (v.pages.as_ref().unwrap(), v.sight());
                    let b = now(a.open.clone().unwrap(), Maker::new(cx.text_system().clone())).unwrap();
                    assert_eq!(a.text, b.text);
                    for i in (0..a.text.len()).filter(|i| a.text.is_char_boundary(*i)) { assert_eq!(a.caret(s, i as u32, false), b.caret(s, i as u32, false), "{f} {i}") }
                });
                for _ in 0..200 { if !v.read_with(cx, |v, cx| v.unsaved(cx)) { break } v.update_in(cx, |v, _, cx| v.undo_word(false, cx)); cx.run_until_parked() }
                assert!(doc(&v, cx).text == first.text && doc(&v, cx).pics == first.pics);
            }
            for (i, (a, b)) in out[0].iter().zip(&out[1]).enumerate() { let n: usize = gulps[..=i].iter().sum(); let near = |s: &str, t: &str| { let n = s.chars().zip(t.chars()).take_while(|(a, b)| a == b).count(); s.chars().skip(n.saturating_sub(20)).take(60).collect::<String>() }; let odd: Vec<_> = a.5.iter().zip(&b.5).enumerate().filter(|(_, (a, b))| a != b).take(3).collect(); assert!(a == b, "{f} {i}: {:?} {:?} {odd:?}\n{:?}\n{:?}\n{:?}", near(&a.4, &b.4), near(&b.4, &a.4), hand[..n.min(100)].iter().map(|h| h.0).collect::<Vec<_>>(), (&a.0, a.1, &a.2, a.3), (&b.0, b.1, &b.2, b.3)) }
        }
    }
}
