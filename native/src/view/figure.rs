//! 시트 위의 그림과 도형, 차트를 골라 옮기고 크기를 바꾸고 지운다.

use super::edit::note;
use super::slide::{shown, sized, stretch, KNOBS};
use super::*;
use gpui::{fill, point, CursorStyle, ExternalPaths, PathPromptOptions};
use crate::page::Still;
use serde_json::{json, Value};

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
        let f = &s.figs[i];
        self.edit.haul = Some(Haul { from: [0.0; 2], scroll: [0.0; 2], knob: None, was: to, to, on: true });
        self.fig_put(&s, was, to, json!({ "n": f.n, "id": f.id, "join": join }), window, cx);
    }
    /// 상자 `was`를 `to`에 놓게 한다. `ask`는 무엇을 놓을지다.
    pub(super) fn fig_put(&mut self, s: &Sheet, was: [f64; 4], to: [f64; 4], mut ask: Value, window: &mut Window, cx: &mut Context<Self>) {
        // 아직 적지 않은 열 너비와 행 높이가 있으면 자리가 어긋난다.
        self.flush(window, cx);
        let [x, y, w, h] = to;
        let col = |x: f64| { let c = s.cols.at(x, 1 << 14); (c, x - s.cols.pos(c)) };
        let (l, (c, dx), (c2, dx2)) = (s.lines.at(y, 1 << 20), col(x), col(x + w));
        let (r, dy) = (s.file(l), y - s.lines.pos(l));
        let (r2, dy2) = s.below(r, dy + h);
        let grown = |a: f64, b: f64| if a > 0.0 { b / a } else { 1.0 };
        for (k, v) in [("at", json!([r, dy, c, dx])), ("to", json!([r2, dy2, c2, dx2])), ("pos", json!([x, y])), ("size", json!([w, h])), ("by", json!([x - was[0], y - was[1]])), ("scale", json!([grown(was[2], w), grown(was[3], h)]))] { ask[k] = v }
        self.put(json!({ "sheet": self.tab, "fig": ask }), None, false, window, cx);
    }
    /// 엔진이 새로 놓거나 차례를 바꾼 그림을 고른다. 다시 읽으면 보인다.
    pub(super) fn fig_placed(&mut self, v: &Value) {
        if let Some((n, id)) = serde_json::from_value(v["fig"].clone()).ok().filter(|_| v["sheet"] == self.tab) { self.edit.fig = Some((self.tab, n, id)) }
    }
    /// 새로 놓을 자리: 고른 그림에서 조금 비킨 곳, 없으면 고른 칸
    fn fig_spot(&self, s: &Sheet) -> [f64; 2] {
        if let Some((_, [x, y, ..])) = self.fig_at(s) { return [x + 16.0, y + 16.0] }
        let n = self.norm();
        [s.cols.pos(n[1]), s.lines.pos(n[0])]
    }

    // ── 넣기와 복사 ──

    pub(super) fn ask_fig(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("넣기".into()) });
        cx.spawn_in(window, async move |me, cx| if let Ok(Ok(Some(l))) = ask.await { let _ = me.update_in(cx, |s, w, cx| s.add_figs(&l, w, cx)); }).detach();
    }
    fn add_figs(&mut self, l: &[std::path::PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone().filter(|_| self.can_edit()) else { return };
        let (at, room) = (self.fig_spot(&s), self.room().map(|n| n / self.zoom * 0.8));
        for (i, p) in l.iter().enumerate() {
            let Some([w, h]) = super::slide::photo_size(p) else { return cx.emit(note("그림 파일을 읽지 못했습니다")) };
            let k = (room[0] / w).min(room[1] / h).clamp(0.01, 1.0);
            let to = [at[0] + i as f64 * 16.0, at[1] + i as f64 * 16.0, w * k, h * k];
            self.fig_put(&s, to, to, json!({ "add": p.to_string_lossy() }), window, cx);
        }
    }
    fn copy_fig(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((s, i)) = self.sheet.clone().and_then(|s| { let i = self.fig(&s)?; Some((s, i)) }) else { return false };
        let (Some(id), Some([l, t, r, b])) = (self.meta.as_ref().map(|m| m.id), s.place(i)) else { return false };
        let f = &s.figs[i];
        let mut ask = json!({ "id": id, "sheet": self.tab, "take": { "n": f.n, "id": f.id } });
        if let Some(k) = self.meta.as_ref().and_then(|m| m.keys.get(self.tab)) { ask["key"] = json!(k) }
        let mut body = match sheet::ask("/api/edit", ask).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())) { Ok(v) => v, Err(e) => { cx.emit(note(e)); return false } };
        body["box"] = json!([l, t, r - l, b - t]);
        let mark = format!("betterms-fig-{id}-{}-{}", self.edit.turn, f.id.as_deref().unwrap_or(""));
        // shortcut: 이 문서 안에서만 붙는다. 다른 문서로 옮기려면 조각에 그림과 차트의 파일까지 담아야 한다.
        cx.write_to_clipboard(ClipboardItem::new_string_with_metadata("그림".into(), mark.clone()));
        self.edit.clip_at = Some(super::slide::Clip { mark, body, slide: 0, n: 0 });
        true
    }
    fn cut_fig(&mut self, window: &mut Window, cx: &mut Context<Self>) { if self.can_edit() && self.copy_fig(cx) { self.fig_del(window, cx) } }
    /// 클립보드의 그림을 붙인다. 칸에 넣을 글이면 거짓
    pub(super) fn paste_fig(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(s), Some(c)) = (self.sheet.clone().filter(|s| s.csv.is_none()), cx.read_from_clipboard()) else { return false };
        if let Some(k) = self.edit.clip_at.as_ref().filter(|k| c.metadata() == Some(&k.mark)) {
            let Ok(was) = serde_json::from_value::<[f64; 4]>(k.body["box"].clone()) else { return false };
            let ([x, y], clip) = (self.fig_spot(&s), k.body["clip"].clone());
            self.fig_put(&s, was, [x, y, was[2], was[3]], json!({ "paste": clip }), window, cx);
            return true;
        }
        // 표를 복사하면 글과 함께 그 모습의 그림도 담는 프로그램이 있다.
        if c.text().is_some_and(|t| !t.is_empty()) { return false }
        for e in c.entries() {
            match e {
                gpui::ClipboardEntry::Image(m) => {
                    let p = std::env::temp_dir().join(format!("betterms-{}-{}", std::process::id(), m.id));
                    if std::fs::write(&p, &m.bytes).is_err() { cx.emit(note("그림을 붙여 넣지 못했습니다")); return true }
                    self.add_figs(std::slice::from_ref(&p), window, cx);
                    // 엔진이 읽은 뒤에 지운다.
                    self.later(cx, move |_, _, _| { let _ = std::fs::remove_file(&p); });
                    return true;
                }
                gpui::ClipboardEntry::ExternalPaths(ExternalPaths(l)) => { self.add_figs(l, window, cx); return true }
                _ => {}
            }
        }
        false
    }
    fn fig_order(&mut self, to: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone().filter(|_| self.can_edit()) else { return };
        if let Some(f) = self.fig(&s).map(|i| &s.figs[i]) { self.put(json!({ "sheet": self.tab, "fig": { "n": f.n, "id": f.id, "order": to, "at": [f.at.0, 0, f.at.2, 0] } }), None, false, window, cx) }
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
            "c" if ctrl(m) => { self.copy_fig(cx); cx.stop_propagation(); return true }
            "x" if ctrl(m) => { self.cut_fig(window, cx); cx.stop_propagation(); return true }
            _ => return false,
        };
        cx.stop_propagation();
        if !self.can_edit() || self.drag != Drag::None { return true }
        let join = std::mem::replace(&mut self.edit.near, true);
        self.fig_send(at, [(at[0] + by[0]).max(0.0), (at[1] + by[1]).max(0.0), at[2], at[3]], join, window, cx);
        true
    }
    pub(super) fn fig_menu(&self, me: &Entity<View>) -> Vec<Cmd> {
        vec![
            Cmd::new("복사", "Ctrl+C", act(me, |s, _, cx| { s.copy_fig(cx); })), Cmd::new("잘라내기", "Ctrl+X", act(me, |s, w, cx| s.cut_fig(w, cx))), Cmd::new("붙여넣기", "Ctrl+V", act(me, |s, w, cx| s.paste(w, cx))), Cmd::line(),
            Cmd::new("맨 앞으로", "", act(me, |s, w, cx| s.fig_order("front", w, cx))), Cmd::new("맨 뒤로", "", act(me, |s, w, cx| s.fig_order("back", w, cx))), Cmd::line(),
            Cmd::new("그림 지우기", "Delete", act(me, |s, w, cx| s.fig_del(w, cx))),
        ]
    }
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
        Some(rim([x, y, w, h], moving, ink, HEAD, cut))
    }

    // ── 글 속의 그림 ──

    /// 고른 것이 그림 하나면 그 그림
    fn still<'a>(&self, d: &'a Doc) -> Option<&'a Still> {
        let [a, b] = [self.text[0].min(self.text[1]), self.text[0].max(self.text[1])];
        d.stills.iter().find(|f| self.writing() && !self.is_deck() && f.at == a && f.at + '\u{fffc}'.len_utf8() as u32 == b)
    }
    fn still_knob(&self, d: &Doc, p: [f64; 2]) -> Option<usize> {
        let [x, y, w, h] = d.still(self.sight(), self.still(d)?)?;
        (0..8).find(|k| shown(&[0.0, 0.0, w as f32, h as f32], *k, 1.0) && (x + w * KNOBS[*k][0] as f64 - p[0]).hypot(y + h * KNOBS[*k][1] as f64 - p[1]) <= 7.0)
    }
    fn still_under(&self, d: &Doc, p: [f64; 2]) -> Option<u32> {
        if !self.is_word() || self.is_deck() { return None }
        let at = d.under(self.sight(), p)?;
        let [x, y, w, h] = d.still(self.sight(), d.stills.iter().find(|f| f.at == at)?)?;
        ((x..x + w).contains(&p[0]) && (y..y + h).contains(&p[1])).then_some(at)
    }
    /// 누른 자리의 그림을 고른다. 없으면 거짓
    pub(super) fn pick_still(&mut self, d: &Doc, p: [f64; 2], cx: &mut Context<Self>) -> bool {
        // 고치지 않는 동안에는 그림에 걸린 링크가 먼저다.
        let Some(at) = self.still_under(d, p).filter(|_| self.writing() || self.link(d, p).is_none()) else { return false };
        self.text = [at, at + '\u{fffc}'.len_utf8() as u32];
        self.aimed(false, cx);
        true
    }
    pub(super) fn still_down(&mut self, d: &Doc, p: [f64; 2], cx: &mut Context<Self>) -> bool {
        self.edit.haul = None;
        if let Some((k, f)) = self.still_knob(d, p).zip(self.still(d)) {
            let was = [0.0, 0.0, f.seat[2] as f64, f.seat[3] as f64];
            self.edit.haul = Some(Haul { from: p, scroll: self.scroll, knob: Some(k), was, to: was, on: false });
            self.drag = Drag::Shape;
            return true;
        }
        self.drag = Drag::None;
        self.pick_still(d, p, cx)
    }
    pub(super) fn pull_still(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        let Some(Haul { from, scroll, knob: Some(k), was, to, on }) = &mut self.edit.haul else { return };
        let by = [0, 1].map(|i| (p[i] - from[i] + self.scroll[i] - scroll[i]) / self.zoom);
        *on |= by[0].hypot(by[1]) * self.zoom >= 3.0;
        if *on { *to = sized(STILL, [was[2] as f32, was[3] as f32], *k, by.map(|n| n as f32), !self.edit.shift).map(|n| n as f64) }
        cx.notify();
    }
    pub(super) fn drop_still(&mut self, cx: &mut Context<Self>) {
        self.drag = Drag::None;
        let size = self.edit.haul.as_ref().filter(|m| m.on).map(|m| [m.to[2], m.to[3]]);
        let at = self.edit.caret.as_ref().map(|c| [c.pick[0].min(c.pick[1]), c.pick[0].max(c.pick[1])]);
        // 쪽을 다시 놓을 때까지 새 크기를 보여 둔다.
        if !size.zip(at).is_some_and(|(n, at)| self.write("/api/edit", json!({ "at": at, "grow": n }), cx)) { self.edit.haul = None }
    }
    pub(super) fn still_cursor(&self, d: &Doc, p: [f64; 2]) -> Option<CursorStyle> {
        self.still_knob(d, p).map(|k| stretch(STILL, k)).or_else(|| self.still_under(d, p).filter(|_| self.writing() || self.link(d, p).is_none()).map(|_| CursorStyle::Arrow))
    }
    pub(super) fn still_box(&self, d: &Doc) -> Option<gpui::AnyElement> {
        let [x, y, w, h] = d.still(self.sight(), self.still(d)?)?;
        let (moved, z, ink) = (self.edit.haul.as_ref().filter(|m| m.on), self.zoom, rgba(self.theme().accent));
        Some(rim(moved.map_or([x, y, w, h], |m| [x + m.to[0] * z, y + m.to[1] * z, m.to[2] * z, m.to[3] * z]), moved.is_some(), ink, [0.0; 2], [0.0; 2]))
    }
    /// 고른 것이 그림 하나면 그 파일을 복사한다.
    pub(super) fn copy_still(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((src, size)) = self.pages.as_ref().and_then(|d| { let f = self.still(d)?; Some((f.src.clone()?, [f.seat[2] as f64, f.seat[3] as f64])) }) else { return false };
        let r = betterms::handle(&src, b"");
        let Some(kind) = gpui::ImageFormat::from_mime_type(&r.mime).filter(|_| r.status == 200) else { return false };
        let m = gpui::Image::from_bytes(kind, r.body.into());
        self.edit.photo = Some((m.id, size));
        cx.write_to_clipboard(ClipboardItem::new_image(&m));
        true
    }
}

/// 고른 그림의 테두리와 손잡이. `head`는 겉에서 비켜난 만큼, `cut`은 가릴 만큼이다.
fn rim([x, y, w, h]: [f64; 4], moving: bool, ink: gpui::Rgba, head: [f64; 2], cut: [f64; 2]) -> gpui::AnyElement {
        canvas(|_, _, _| (), move |b, _, window, _| {
            let o = b.origin + point(px(head[0] as f32), px(head[1] as f32));
            let on = |x: f64, y: f64, w: f64, h: f64| Bounds { origin: o + point(px(x as f32), px(y as f32)), size: size(px(w as f32), px(h as f32)) };
            let clip = Bounds::from_corners(o + point(px(cut[0] as f32), px(cut[1] as f32)), b.bottom_right());
            window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
                window.paint_quad(fill(on(x - 1.0, y - 1.0, w + 2.0, h + 2.0), if moving { rgba(u32::from(ink) & !0xff | 0x24) } else { rgba(0) }).border_widths(px(1.5)).border_color(ink));
                for [a, c] in (0..8).filter(|k| shown(&[0.0, 0.0, w as f32, h as f32], *k, 1.0)).map(|k| KNOBS[k]) {
                    window.paint_quad(fill(on(x + w * a as f64 - 4.5, y + h * c as f64 - 4.5, 9.0, 9.0), rgba(0xffffffff)).corner_radii(px(4.5)).border_widths(px(1.5)).border_color(ink));
                }
            });
        }).absolute().top_0().left_0().size_full().into_any_element()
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
        // 복사해 붙이면 조금 비켜 놓이고, 골라진 채로 맨 앞에 온다.
        let twin = |p: [i32; 4], n: i32| p.map(|v| v + 16 * n);
        let keys = |s: &str| if crate::cmd::MAC { s.replace("ctrl", "cmd") } else { s.into() };
        drag(&v, [x + 120, y + 20], [0, 0], cx);
        let one = v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); v.fig(s).unwrap() });
        cx.simulate_keystrokes(&keys("ctrl-c ctrl-v"));
        let more = boxes(&v, cx);
        assert_eq!(more, [left.clone(), vec![twin(left[one], 1)]].concat());
        v.update_in(cx, |v, w, cx| v.fig_order("back", w, cx));
        assert_eq!(boxes(&v, cx), [vec![twin(left[one], 1)], left.clone()].concat());
        cx.simulate_keystrokes(&keys("ctrl-x ctrl-v"));
        let n = v.read_with(cx, |v, _| v.norm());
        let spot = v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); [s.cols.pos(n[1]) as i32, s.lines.pos(n[0]) as i32] });
        let now = boxes(&v, cx);
        assert_eq!((now.len(), &now[..3], [now[3][0], now[3][1]]), (4, &left[..], spot));
        // 그림 파일은 고른 칸에 놓인다.
        cx.simulate_keystrokes("escape");
        let png = dir.join("새 그림.png");
        image::RgbaImage::from_pixel(120, 40, image::Rgba([200, 30, 30, 255])).save(&png).unwrap();
        v.update_in(cx, |v, w, cx| v.add_figs(&[png], w, cx));
        assert_eq!(boxes(&v, cx)[4], [spot[0], spot[1], spot[0] + 120, spot[1] + 40]);
        cx.simulate_keystrokes(&keys("ctrl-z ctrl-z ctrl-z ctrl-z ctrl-z"));
        assert_eq!(boxes(&v, cx), left);
        // 빈 칸을 누르거나 글을 적으면 놓는다.
        drag(&v, [x + 120, y + 20], [0, 0], cx);
        v.read_with(cx, |v, _| assert!(v.edit.fig.is_some()));
        drag(&v, [x + 20, y + 400], [0, 0], cx);
        v.read_with(cx, |v, _| assert!(v.edit.fig.is_none() && v.sel != [0; 4]));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
