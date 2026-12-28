//! Word 글 고치기: 커서와 고르기, 적기, 지우기, 서식. 고치는 일은 엔진이 바로 하고, 쪽은 뒤에서 다시 놓는다.

use super::edit::note;
use super::*;
use crate::cmd::combo;
use crate::page::{Pos, Spot, Wear};
use serde_json::{json, Value};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

pub(super) type Units = Vec<(Range<u32>, char)>;

/// 되돌리기 한 번으로 묶을 수 있는 일
#[derive(Clone, Copy, PartialEq)]
enum Did { Type, Erase }

/// 글을 고치는 자리
pub(super) struct Caret {
    /// 붙든 끝과 커서
    pub(super) pick: [Pos; 2],
    /// 커서가 이어지는 줄의 끝에 있다. 다음 줄의 처음과 글에서는 같은 자리다.
    pub(super) tail: bool,
    /// 위아래로 옮기는 동안 지키는 가로 자리 (배율 1에서)
    pub(super) x: Option<f64>,
    /// 글이 없는 자리에서 고른 서식. 다음에 적는 글에 입힌다.
    wear: Value,
    /// 입력기가 아직 조합하는 글이 문서에서 놓인 곳
    typed: Option<[Pos; 2]>,
    last: Option<(Did, Pos)>,
    /// 쪽을 다시 놓기 전에도 아는 문단의 글
    units: Option<(u32, Units)>,
    on: bool,
    blink: Task<()>,
    /// 부드럽게 옮겨 가는 화면의 커서: 지금 자리와 갈 자리 (왼쪽, 위, 아래. 배율 1에서)
    now: [f64; 3],
    pub to: [f64; 3],
}

/// 쪽을 다시 놓은 다음에 할 일
pub(super) enum Held { Key(KeyDownEvent), Down(MouseDownEvent), Text(String), Cell(u32), /** 그만두기 */ Esc, Link, Do(Box<dyn FnOnce(&mut View, &mut Context<View>)>) }

fn sorted([a, b]: [Pos; 2]) -> [Pos; 2] { [a.min(b), a.max(b)] }

/// 스타일의 이름을 우리말로
pub(super) fn style_name(s: &str) -> String {
    let low = s.to_lowercase();
    match low.as_str() { "" | "normal" => "본문".into(), "title" => "문서 제목".into(), "subtitle" => "부제".into(), "list paragraph" => "목록 단락".into(), "no spacing" => "간격 없음".into(), "list bullet" => "글머리 목록".into(), "list number" => "번호 목록".into(), _ => low.strip_prefix("heading ").map_or(s.into(), |n| format!("제목 {n}")) }
}

impl View {
    /// 글을 고칠 수 있는 문서
    pub fn is_word(&self) -> bool { self.is_deck() || self.pages.as_ref().is_some_and(|d| !d.seats.is_empty()) }
    pub(super) fn can_write(&self) -> bool { (self.is_word() || self.is_pad()) && !self.edit.moving }
    pub(super) fn writing(&self) -> bool { self.edit.caret.is_some() }
    pub(super) fn caret(&self) -> Option<Pos> { self.edit.caret.as_ref().map(|c| c.pick[1]) }

    // ── 커서 ──

    /// 고르거나 누른 글(`self.text`)로 커서를 옮긴다. 고칠 수 없는 곳이면 커서를 거둔다.
    pub(super) fn aimed(&mut self, tail: bool, cx: &mut Context<Self>) {
        if !self.can_write() { return }
        let to = self.pages.as_ref().and_then(|d| Some([d.pos(self.text[0])?, d.pos(self.text[1])?]));
        self.stop_pen(cx);
        match to { Some(p) => { self.set_caret(p, tail, cx); self.show_pick() } None => { self.edit.caret = None; cx.notify() } }
    }
    pub(super) fn set_caret(&mut self, pick: [Pos; 2], tail: bool, cx: &mut Context<Self>) {
        let old = self.edit.caret.take();
        let (now, to) = old.as_ref().map_or(([f64::NAN; 3], [f64::NAN; 3]), |c| (c.now, c.to));
        let units = old.and_then(|c| c.units);
        self.pick_home(pick[1][0]);
        self.edit.caret = Some(Caret { pick, tail, x: None, wear: Value::Null, typed: None, last: None, units, on: true, blink: Task::ready(()), now, to });
        self.wink(cx);
    }
    /// 글을 고치던 것을 그만두고 읽는 화면으로 돌아간다.
    pub(super) fn leave_caret(&mut self, cx: &mut Context<Self>) -> bool {
        let band = self.read.way.band.take().is_some();
        if band { self.relay(cx) }
        if self.edit.caret.is_none() { return band }
        self.stop_pen(cx);
        (self.edit.caret, self.text) = (None, [self.text[1]; 2]);
        // 슬라이드에서는 글이 든 도형을 고른 채로 둔다.
        if !self.is_deck() { self.edit.shapes = Default::default() }
        self.edit.held.clear();
        cx.notify();
        true
    }
    /// 조합하던 글자를 적힌 그대로 끝낸다.
    pub(super) fn stop_pen(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = &mut self.edit.caret { if c.typed.take().is_some() { self.edit.pen.update(cx, |p, cx| { p.take(); cx.notify() }) } }
    }
    /// 막 움직인 커서는 켜 두고, 가만히 있으면 깜빡인다. 오래 두면 켠 채로 쉰다.
    fn wink(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &mut self.edit.caret else { return };
        c.on = true;
        c.blink = cx.spawn(async move |me, cx| for _ in 0..40 {
            cx.background_executor().timer(Duration::from_millis(530)).await;
            if me.update(cx, |s, cx| { if let Some(c) = &mut s.edit.caret { c.on = !c.on } cx.notify() }).is_err() { return }
        });
        cx.notify();
    }
    /// 문서의 자리를 화면의 글로 옮긴다.
    pub(super) fn show_pick(&mut self) {
        let (Some(c), Some(d)) = (&self.edit.caret, &self.pages) else { return };
        if let [Some(a), Some(b)] = c.pick.map(|p| d.byte(p)) { self.text = [a, b] }
    }
    pub(super) fn go(&mut self, to: Pos, tail: bool, more: bool, cx: &mut Context<Self>) {
        let Some(c) = &self.edit.caret else { return };
        self.set_caret([if more { c.pick[0] } else { to }, to], tail, cx);
        self.show_pick();
        self.follow_caret();
    }
    /// 커서가 보이게 민다.
    pub(super) fn follow_caret(&mut self) {
        let (Some(c), Some(d), room) = (&self.edit.caret, &self.pages, self.room()) else { return };
        let Some([x, a, b]) = d.caret(Sight { scroll: self.goal, ..self.sight() }, self.text[1], c.tail) else { return };
        let push = |a: f64, b: f64, room: f64, edge: f64| if a < edge { a - edge } else { (b - room + edge).max(0.0) };
        self.scroll_to([self.goal[0] + if x < 0.0 || x > room[0] { push(x, x, room[0], 40.0) } else { 0.0 }, self.goal[1] + push(a, b, room[1], 28.0)]);
    }
    pub(super) fn glide(&mut self, mut step: impl FnMut(&mut f64, f64, f64)) {
        let Some(c) = &mut self.edit.caret else { return };
        // 같은 줄에서만 미끄러지고, 다른 줄로는 바로 간다.
        if c.now[0].is_nan() || (c.now[2] - c.to[2]).abs() > 2.0 { c.now = c.to }
        if c.to[0].is_nan() { return }
        c.now[1..].copy_from_slice(&c.to[1..]);
        let to = c.to[0];
        step(&mut c.now[0], to, 45.0);
    }

    // ── 글자와 낱말 ──

    /// 문단의 글. 쪽을 다시 놓기 전이라 모르면 없다.
    pub(super) fn units(&self, para: u32) -> Option<Units> {
        if let Some((p, u)) = self.edit.caret.as_ref().and_then(|c| c.units.as_ref()) { if *p == para { return Some(u.clone()) } }
        if self.edit.stale { return None }
        self.pages.as_ref().map(|d| d.units(para))
    }
    /// 커서 옆의 글자나 낱말이 차지하는 자리. 문단의 끝이면 빈 것이고, 모르면 `None`이다.
    fn near(&self, [para, off]: Pos, ahead: bool, word: bool) -> Option<Range<u32>> {
        let u = self.units(para)?;
        let i = if ahead { u.partition_point(|u| u.0.start < off) } else { u.partition_point(|u| u.0.end <= off) };
        let part = if ahead { &u[i..] } else { &u[..i] };
        let n = if word {
            let mut seen = false;
            let mut stop = |c: char| { let w = c.is_alphanumeric(); let end = seen && !w; seen |= w; end };
            let n = if ahead { part.iter().position(|u| stop(u.1)) } else { part.iter().rev().position(|u| stop(u.1)) };
            n.unwrap_or(part.len())
        } else {
            // 이모지처럼 여러 글자가 한 모양인 것은 함께 움직인다.
            let s: String = if ahead { part.iter().take(64).map(|u| u.1).collect() } else { part[part.len().saturating_sub(64)..].iter().map(|u| u.1).collect() };
            let mut g = s.graphemes(true);
            (if ahead { g.next() } else { g.next_back() }).map_or(0, |g| g.chars().count())
        };
        let l = if ahead { &part[..n] } else { &part[part.len() - n..] };
        Some(l.first().map_or(off, |u| u.0.start)..l.last().map_or(off, |u| u.0.end))
    }
    /// 앞이나 뒤 문단의 가까운 끝. 문서의 끝이면 없다.
    fn next_para(&self, para: u32, ahead: bool) -> Option<Pos> {
        let d = self.pages.as_ref()?;
        let on = self.home();
        let l = d.spots.iter().map(|s| s.para).filter(|p| (on[0]..=on[1]).contains(p));
        let p = if ahead { l.filter(|p| *p > para).min() } else { l.filter(|p| *p < para).max() }?;
        let first = d.seats.iter().filter(|s| s.at[0] == p).map(|s| s.at).min()?;
        Some(if ahead { first } else { d.units(p).last().map_or(first, |u| [p, u.0.end]) })
    }
    fn para_at(&self) -> Option<&Spot> { let p = self.caret()?[0]; self.pages.as_ref()?.spots.iter().find(|s| s.para == p) }

    // ── 키 ──

    /// 글을 고치는 동안의 키. 받았으면 참
    pub(super) fn word_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_text() { return self.pad_key(e, window, cx) }
        if !self.can_write() { return false }
        let combo = combo(&e.keystroke);
        // 앞의 일을 마쳐야 할 수 있게 되는 명령도 있다.
        let late = self.is_deck() && self.edit.stale;
        let own = self.word_commands(&cx.entity()).into_iter().find(|c| c.own && c.takes(&combo) && (self.writing() || !c.off || late));
        let Some(at) = self.caret() else {
            // 읽는 동안에는 되돌리기만 받는다. 나머지 키는 보는 데 쓴다. 도형을 골랐으면 도형이 받는다.
            let shapes = !self.edit.picked.l.is_empty();
            let own = own.filter(|c| ["되돌리기", "다시 하기"].contains(&&*c.name) || self.is_deck());
            // 창이 받을 단축키는 붙들지 않는다. Esc는 `escape`가 붙든다.
            let mine = own.is_some() || e.keystroke.key != "escape" && (!ctrl(e.keystroke.modifiers) || matches!(e.keystroke.key.as_str(), "left" | "right" | "up" | "down" | "a" | "c"));
            if late && mine {
                cx.stop_propagation();
                // 미뤄 둔 일이 커서를 놓으면 그 자리에 적을 글이다.
                let t = e.keystroke.key_char.clone().filter(|t| own.is_none() && !ctrl(e.keystroke.modifiers) && !t.chars().any(char::is_control) && t != " ");
                self.edit.held.push_back(t.map_or_else(|| Held::Key(e.clone()), Held::Text));
                return true;
            }
            let Some(run) = own.and_then(|c| c.run) else { return shapes && self.shape_key(e, cx) };
            window.defer(cx, move |w, cx| run(w, cx));
            cx.stop_propagation();
            return true;
        };
        let (k, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let word = if MAC { m.alt } else { m.control };
        // 맥은 ⌘과 화살표로 줄과 문서의 끝에 간다.
        let k = match k { "left" if MAC && m.platform => "home", "right" if MAC && m.platform => "end", "up" if MAC && m.platform => "top", "down" if MAC && m.platform => "bottom", "home" if ctrl(m) => "top", "end" if ctrl(m) => "bottom", k => k };
        let named = matches!(k, "left" | "right" | "up" | "down" | "home" | "end" | "top" | "bottom" | "pageup" | "pagedown" | "backspace" | "delete" | "enter" | "tab");
        if (matches!(k, "left" | "right") && m.alt && !MAC) || matches!(k, "pageup" | "pagedown") && (ctrl(m) || self.is_deck()) || k == "tab" && (ctrl(m) || m.control) { return false }
        // 나머지는 글자라 입력기가 받는다. 다른 단축키는 창이 받는다.
        if !named && own.is_none() && !(ctrl(m) && matches!(k, "a" | "c")) { return !ctrl(m) || e.keystroke.key_char.is_some() && m.alt }
        cx.stop_propagation();
        // 쪽을 다시 놓아야 할 수 있는 일은 그때 한다. 앞의 일을 기다리는 동안에는 모두 차례를 지킨다.
        let quick = matches!(k, "backspace" | "delete" | "enter" | "left" | "right") && self.units(at[0]).is_some_and(|u| !u.is_empty());
        if !self.edit.held.is_empty() || self.edit.stale && !quick { self.hold(Held::Key(e.clone()), cx); return true }
        self.stop_pen(cx);
        let pick = self.edit.caret.as_ref().map_or([at; 2], |c| sorted(c.pick));
        let none = pick[0] == pick[1];
        match k {
            "a" if ctrl(m) => { let l = [self.edge(false), self.edge(true)]; if let [Some(a), Some(b)] = l { self.set_caret([a, b], false, cx); self.show_pick() } }
            "c" if ctrl(m) && !m.shift => self.copy_text(cx),
            _ if own.is_some() => if let Some(run) = own.filter(|c| !c.off).and_then(|c| c.run) { window.defer(cx, move |w, cx| run(w, cx)) },
            // 고른 것이 있으면 먼저 그 끝으로 간다.
            "left" | "right" if !m.shift && !none => self.go(pick[(k == "right") as usize], false, false, cx),
            "left" | "right" => {
                let ahead = k == "right";
                let Some(r) = self.near(at, ahead, word) else { self.hold(Held::Key(e.clone()), cx); return true };
                let to = if !r.is_empty() { Some([at[0], if ahead { r.end } else { r.start }]) } else if self.edit.stale { self.hold(Held::Key(e.clone()), cx); return true } else { self.next_para(at[0], ahead) };
                if let Some(to) = to { self.go(to, false, m.shift, cx) } else if !m.shift { self.go(at, false, false, cx) }
            }
            "backspace" | "delete" if !none => { self.erase(pick, false, k == "delete", cx); }
            "backspace" if !word && self.at_start(at) && self.para_at().is_some_and(|s| !s.list.is_empty()) => { if self.edit.stale { self.hold(Held::Key(e.clone()), cx) } else { self.shape(json!({ "list": false }), cx) } }
            "backspace" | "delete" => {
                let ahead = k == "delete";
                let Some(r) = self.near(at, ahead, word) else { self.hold(Held::Key(e.clone()), cx); return true };
                if !r.is_empty() { self.erase([[at[0], r.start], [at[0], r.end]], true, ahead, cx) }
                else if self.edit.stale { self.hold(Held::Key(e.clone()), cx) }
                else if let Some(to) = self.next_para(at[0], ahead) { self.erase(sorted([at, to]), true, ahead, cx) }
            }
            "enter" => {
                let empty = none && self.para_at().is_some_and(|s| !s.list.is_empty()) && self.units(at[0]).is_some_and(|u| u.is_empty());
                if empty { self.shape(json!({ "list": false }), cx) } else { self.insert_text(if ctrl(m) && !self.is_deck() { "\u{c}" } else if m.shift { "\u{b}" } else { "\n" }, cx) }
            }
            "tab" => match self.para_at().map(|s| (s.cell, !s.list.is_empty())) {
                Some((cell, _)) if cell > 0 => self.next_cell(cell, !m.shift, cx),
                Some((_, true)) if self.at_start(at) || !none => self.shape(json!({ "indent": if m.shift { -1 } else { 1 } }), cx),
                _ if m.shift => self.shape(json!({ "indent": -1 }), cx),
                _ => self.insert_text("\t", cx),
            },
            "top" | "bottom" => if let Some(to) = self.edge(k == "bottom") { self.go(to, false, m.shift, cx) },
            "home" | "end" => self.line_edge(k == "end", m.shift, cx),
            "up" | "down" => self.climb(k == "down", None, m.shift, cx),
            _ => { let page = (self.room()[1] - 60.0).max(40.0); self.climb(k == "pagedown", Some(page), m.shift, cx) }
        }
        true
    }
    pub(super) fn hold(&mut self, h: Held, cx: &mut Context<Self>) {
        // 그 사이에 적은 글이 차례를 지키게 먼저 넣는다.
        if self.edit.caret.as_ref().is_some_and(|c| c.typed.is_none()) {
            let t = self.edit.pen.update(cx, |p, _| p.take());
            if !t.is_empty() { self.edit.held.push_back(Held::Text(t)) }
        } else { self.stop_pen(cx) }
        self.edit.held.push_back(h);
        if !self.edit.stale { cx.notify() }
    }
    /// 쪽을 다시 놓았으니 미뤄 둔 일을 하나씩 한다. 명령은 `defer`로 돌므로 다음 일도 그 뒤에 세운다.
    pub(super) fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit.loose = false;
        if self.edit.held.is_empty() { return self.typed(cx) }
        if !self.edit.stale || matches!(self.edit.held.front(), Some(Held::Text(_))) {
            // 빼고 나서 하므로 다시 미루면 맨 앞으로 돌려놓는다.
            let mut rest = std::mem::take(&mut self.edit.held);
            let Some(h) = rest.pop_front() else { return };
            match h { Held::Do(f) => f(self, cx), Held::Key(e) => if !self.word_key(&e, window, cx) && !self.writing() { if let Some(d) = self.pages.clone() { self.page_key(&d, &e, cx) } } Held::Down(e) => { self.down(&e, window, cx); (self.drag, self.edit.pull) = (Drag::None, None) } Held::Text(t) => self.add(t, false, cx), Held::Esc => { let _ = self.leave_caret(cx) || self.drop_picks(cx); } Held::Cell(n) => self.pick_cell(n, cx), Held::Link => self.ask_link(window, cx) }
            self.edit.held.append(&mut rest);
            self.loosen(window, cx);
        }
    }

    fn loosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.edit.loose, true) { cx.defer_in(window, |s, w, cx| s.release(w, cx)) }
    }

    fn at_start(&self, [p, o]: Pos) -> bool { self.units(p).is_some_and(|u| u.first().is_none_or(|u| u.0.start >= o)) }
    /// 문서의 처음이나 끝
    pub(super) fn edge(&self, end: bool) -> Option<Pos> {
        let d = self.pages.as_ref()?;
        let on = self.home();
        let inside = |p: u32| (on[0]..=on[1]).contains(&p);
        if !end { return d.seats.iter().map(|s| s.at).filter(|a| inside(a[0])).min() }
        let p = d.spots.iter().map(|s| s.para).filter(|p| inside(*p)).max()?;
        d.units(p).last().map(|u| [p, u.0.end]).or_else(|| d.seats.iter().filter(|s| s.at[0] == p).map(|s| s.at).min())
    }
    pub(super) fn line_edge(&mut self, end: bool, more: bool, cx: &mut Context<Self>) {
        let (Some(d), Some(c)) = (self.pages.clone(), &self.edit.caret) else { return };
        let Some(r) = d.row_text(self.text[1], c.tail) else { return };
        let hard = d.text[r.start as usize..r.end as usize].ends_with('\n');
        let at = if !end { r.start } else { r.end - hard as u32 };
        if let Some(to) = d.pos(at) { self.go(to, end && !hard, more, cx) }
    }
    /// 위아래 줄로, `far`이면 그만큼 떨어진 줄로 간다.
    fn climb(&mut self, down: bool, far: Option<f64>, more: bool, cx: &mut Context<Self>) {
        let (Some(d), Some(c)) = (self.pages.clone(), &self.edit.caret) else { return };
        let s = Sight { scroll: self.goal, ..self.sight() };
        let Some([x, a, b]) = d.caret(s, self.text[1], c.tail) else { return };
        let keep = c.x.unwrap_or((x + s.scroll[0]) / s.zoom);
        let (x, row, by) = (keep * s.zoom - s.scroll[0], d.row_text(self.text[1], c.tail), if down { 1.0 } else { -1.0 });
        let from = (if down { b } else { a }) + by * far.map_or(1.0, |f| f - (b - a));
        let on = self.home_text();
        // 문단 사이와 쪽 사이의 빈 곳을 건너뛴다.
        let to = (0..600).map(|i| from + by * i as f64 * 4.0 * s.zoom).find_map(|y| {
            let (at, tail) = d.aim_in(s, [x, y], &on)?;
            let [_, a2, b2] = d.caret(s, at, tail)?;
            (d.row_text(at, tail) != row && if down { b2 > b + 1.0 } else { a2 < a - 1.0 }).then_some((at, tail))
        });
        let Some((to, tail)) = to.and_then(|(at, tail)| Some((d.pos(at)?, tail))) else { return self.line_edge(down, more, cx) };
        self.go(to, tail, more, cx);
        if let Some(c) = &mut self.edit.caret { c.x = Some(keep) }
        if let Some(f) = far { self.scroll_to([self.goal[0], self.goal[1] + by * f]) }
    }
    fn next_cell(&mut self, cell: u32, ahead: bool, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        // 칸 안의 표에서는 바깥 칸으로 나가지 않는다.
        let on = self.home();
        let l: Vec<&Spot> = d.spots.iter().filter(|s| (on[0]..=on[1]).contains(&s.para)).collect();
        let Some(i) = l.iter().position(|s| Some(s.para) == self.caret().map(|c| c[0])) else { return };
        let to = if ahead { l[i..].iter().find(|s| s.cell != cell) } else { l[..i].iter().rev().find(|s| s.cell != cell) }.filter(|s| s.cell > 0);
        match to {
            Some(s) => self.pick_cell(s.cell, cx),
            // 마지막 칸이면 행을 늘려 그 첫 칸으로 간다.
            None if ahead => { let n = self.edit.turn; self.table(json!({ "do": "row-below" }), cx); if self.edit.turn != n { self.edit.held.push_front(Held::Cell(cell + 1)) } }
            None => {}
        }
    }

    /// 칸의 글을 고른다.
    fn pick_cell(&mut self, cell: u32, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let l: Vec<u32> = d.spots.iter().filter(|s| s.cell == cell).map(|s| s.para).collect();
        let (Some(p), Some(q)) = (l.first(), l.last()) else { return };
        let first = |p: u32| d.seats.iter().filter(|k| k.at[0] == p).map(|k| k.at).min();
        let (Some(a), Some(b)) = (first(*p), d.units(*q).last().map(|u| [*q, u.0.end]).or(first(*q))) else { return };
        self.set_caret([a, b], false, cx);
        self.show_pick();
        self.follow_caret();
    }

    // ── 고치기 ──

    /// 엔진에게 고치게 한다. 고치지 못했으면 까닭을 알리고 거짓을 준다.
    pub(super) fn write(&mut self, path: &str, mut body: Value, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.pages.as_ref().map(|d| d.id).filter(|_| self.can_write()) else { return false };
        body["id"] = json!(id);
        let boxed = self.boxed(&mut body);
        let kept = (boxed || self.edit.caret.is_none()) && (body["look"].is_object() || body["para"].is_object()) || (self.edit.caret.is_none() || self.read.way.band.is_some()) && ["paper", "first", "number", "track", "settle", "memo"].iter().any(|k| !body[*k].is_null()) || matches!(body["table"]["do"].as_str(), Some("fill" | "edge"));
        let v: Value = match sheet::ask(path, body).and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())) { Ok(v) => v, Err(e) => { cx.emit(note(e)); return false } };
        self.pin_tab(cx);
        self.edit.real = v["dirty"] == true;
        self.edit.steps = [&v["undo"], &v["redo"]].map(|n| n.as_u64().unwrap_or(0));
        self.edit.turn += 1;
        if let Some(c) = &mut self.edit.caret { c.units = None }
        if let Ok(p) = serde_json::from_value::<[Pos; 2]>(v["at"].clone()) {
            // 고른 방향은 그대로 둔다.
            let back = self.edit.caret.as_ref().is_some_and(|c| c.pick[0] > c.pick[1]);
            // 도형을 골라 그 글을 모두 고쳤으면 도형을 고른 채로 둔다.
            if !kept { self.set_caret(if back { [p[1], p[0]] } else { p }, false, cx) }
        } else if v["at"].is_object() { self.landed_shapes(&v["at"], cx) }
        self.edit.follow = true;
        self.relay(cx);
        self.watch_over(cx);
        true
    }
    /// 표의 여러 칸을 골랐으면 그 칸들만 고치게 한다. 글의 차례로는 고르지 않은 칸도 사이에 든다.
    pub(super) fn boxed(&self, body: &mut Value) -> bool {
        let (Some(d), Some(c)) = (&self.pages, &self.edit.caret) else { return false };
        if body["table"].is_object() || body["at"] != json!(sorted(c.pick)) { return false }
        let [Some(a), Some(b)] = sorted(c.pick).map(|p| d.byte(p)) else { return false };
        let Some(l) = d.block([a.min(b), a.max(b)]) else { return false };
        let own = |at: u32| l.iter().any(|i| { let t = &d.cells[*i as usize].text; t.start <= at && at <= t.end });
        let (from, to) = (l.iter().map(|i| d.cells[*i as usize].text.start).min().unwrap_or(a), l.iter().map(|i| d.cells[*i as usize].text.end).max().unwrap_or(b));
        let [Some(from), Some(to)] = [d.pos(from), d.pos(to)] else { return false };
        body["at"] = json!([from, to]);
        body["only"] = json!(d.seats.iter().filter(|s| own(s.text.start)).map(|s| s.at[0]).collect::<std::collections::BTreeSet<_>>());
        true
    }
    /// 고른 것을 `text`로 바꾼다.
    fn replace(&mut self, at: [Pos; 2], text: &str, join: bool, ahead: bool, cx: &mut Context<Self>) -> bool {
        if self.is_text() { return self.pad_replace(at, text, join, cx) }
        // 문단 안의 일은 쪽을 다시 놓기 전에도 이어서 할 수 있게 글을 따라 고쳐 둔다.
        // 기록할 때는 지운 글이 남으므로 다시 놓을 때까지 기다린다.
        let units = (!self.tracking() && at[0][0] == at[1][0] && !text.contains(['\u{b}', '\u{c}'])).then(|| self.units(at[0][0])).flatten().and_then(|mut u| {
            let (a, b) = (at[0][1], at[1][1]);
            let (i, k) = (u.partition_point(|u| u.0.start < a), u.partition_point(|u| u.0.start < b));
            if u[i..k].iter().map(|u| u.0.len() as u32).sum::<u32>() != b - a { return None }
            u.drain(i..k);
            Some((u, i, b))
        });
        let wear = self.edit.caret.as_ref().map_or(Value::Null, |c| c.wear.clone());
        if !self.write("/api/edit", json!({ "at": at, "text": text, "as": wear, "join": join, "ahead": ahead }), cx) { return false }
        let Some(c) = &mut self.edit.caret else { return true };
        c.units = units.and_then(|(mut u, i, b)| {
            let [p, end] = c.pick[1];
            let last: Vec<char> = text.rsplit('\n').next().unwrap_or("").chars().collect();
            let from = end.checked_sub(last.len() as u32)?;
            let tail: Units = u.drain(i..).map(|(r, k)| (r.start + end - b..r.end + end - b, k)).collect();
            if text.contains('\n') { u.clear() }
            u.extend(last.into_iter().enumerate().map(|(k, ch)| (from + k as u32..from + k as u32 + 1, ch)));
            u.extend(tail);
            Some((p, u))
        });
        true
    }
    fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(at) = self.edit.caret.as_ref().map(|c| sorted(c.pick)) else { return };
        self.replace(at, text, false, false, cx);
    }
    pub(super) fn erase(&mut self, at: [Pos; 2], more: bool, ahead: bool, cx: &mut Context<Self>) {
        let join = more && self.edit.caret.as_ref().is_some_and(|c| c.last == Some((Did::Erase, c.pick[1])));
        if self.replace(at, "", join, ahead, cx) && more { if let Some(c) = &mut self.edit.caret { c.last = Some((Did::Erase, c.pick[1])) } }
    }
    /// 입력기가 적은 글을 문서에 옮긴다. 조합하는 동안에는 넣은 글을 계속 바꾼다.
    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        if !self.edit.held.is_empty() { return }
        let (text, open) = { let p = self.edit.pen.read(cx); (p.text.clone(), p.composing()) };
        let Some(c) = self.edit.caret.as_ref().filter(|_| self.can_write()) else { if !text.is_empty() { self.edit.pen.update(cx, |p, _| p.clear()) } return };
        if text.is_empty() && c.typed.is_none() { return }
        self.add(text, open, cx);
        if !open { self.edit.pen.update(cx, |p, _| p.clear()) }
    }
    /// 친 글을 넣는다. `open`이면 아직 조합하는 글이다.
    fn add(&mut self, text: String, open: bool, cx: &mut Context<Self>) {
        let Some(c) = &self.edit.caret else { return };
        let (was, wear, typed) = (sorted(c.pick), c.wear.clone(), c.typed);
        let at = typed.unwrap_or(was);
        let join = typed.is_some() || at[0] == at[1] && c.last == Some((Did::Type, at[0])) && !text.starts_with(char::is_whitespace);
        // 조합을 끝낸 글이 이미 넣은 것과 같으면 다시 넣지 않는다.
        let same = typed.is_some_and(|_| self.edit.sent == text);
        if !same && !self.replace(at, &text, join, false, cx) { self.edit.pen.update(cx, |p, cx| { p.take(); cx.notify() }); return }
        self.edit.sent = text.clone();
        let n = if self.is_text() { text.len() } else { text.chars().count() } as u32;
        let Some(c) = &mut self.edit.caret else { return };
        let end = c.pick[1];
        c.last = Some((Did::Type, end));
        c.typed = open.then(|| [[end[0], end[1].saturating_sub(n)], end]);
        if open { c.wear = wear }
    }
    pub(super) fn copy_text(&mut self, cx: &mut Context<Self>) {
        if self.edit.caret.is_none() && !self.edit.picked.l.is_empty() { return self.copy_shapes(cx) }
        if self.copy_still(cx) { return }
        let ([a, b], Some(d)) = (self.picked_text(), &self.pages) else { return };
        if a >= b { return }
        let (html, mark) = self.fragment(a, b).unzip();
        crate::os::copy(d.copy(a, b), html, mark, cx);
    }
    pub(super) fn cut_text(&mut self, cx: &mut Context<Self>) {
        if self.edit.caret.is_none() && !self.edit.picked.l.is_empty() { self.copy_shapes(cx); self.shapes(json!({ "do": "del" }), cx); return }
        let Some(at) = self.edit.caret.as_ref().map(|c| sorted(c.pick)).filter(|p| p[0] < p[1]) else { return };
        self.copy_text(cx);
        self.erase(at, false, false, cx);
    }
    pub(super) fn paste_text(&mut self, plain: bool, cx: &mut Context<Self>) {
        if self.is_deck() && !plain && self.paste_shapes(cx) { return }
        let c = cx.read_from_clipboard();
        if !self.writing() { return cx.emit(note("붙여 넣을 곳을 먼저 눌러 주세요")) }
        if !plain && self.paste_rich(c.as_ref(), cx) { return }
        // 표나 글을 복사하면 글과 함께 그 모습의 그림도 담는 프로그램이 있다.
        let Some(t) = c.as_ref().and_then(|c| c.text()).filter(|t| !t.is_empty()) else {
            if !c.is_some_and(|c| !plain && !self.is_deck() && !self.is_text() && self.paste_photos(&c, cx)) { cx.emit(note("붙여 넣을 것이 없습니다")) }
            return;
        };
        self.insert_text(&t.replace("\r\n", "\n").replace('\r', "\n"), cx);
    }
    pub(super) fn undo_word(&mut self, again: bool, cx: &mut Context<Self>) {
        self.stop_pen(cx);
        if self.is_text() { return self.pad_turn(again, cx) }
        self.write("/api/undo", json!({ "again": again }), cx);
    }

    // ── 서식 ──

    /// 고른 글이나, 고른 것이 없으면 다음에 적을 글의 서식. 섞여 있으면 켜진 것으로 치지 않는다.
    pub(super) fn wears(&self) -> Wear {
        let [a, b] = if self.writing() || !self.is_deck() { self.picked_text() } else { self.shape_text().map_or([0; 2], |r| [r.start, r.end]) };
        let l = self.pages.as_ref().map_or(vec![], |d| d.worn(a, b));
        let Some(first) = l.first() else { return Wear { font: String::new(), size: 10.0, bold: false, italic: false, under: false, strike: false, color: 0xff, back: 0, up: 0 } };
        let mut w = Wear { bold: l.iter().all(|w| w.bold), italic: l.iter().all(|w| w.italic), under: l.iter().all(|w| w.under), strike: l.iter().all(|w| w.strike), ..(*first).clone() };
        let Some(v) = self.edit.caret.as_ref().map(|c| &c.wear).filter(|v| v.is_object()) else { return w };
        for (k, on) in [("b", &mut w.bold), ("i", &mut w.italic), ("u", &mut w.under), ("strike", &mut w.strike)] { if let Some(v) = v[k].as_bool() { *on = v } }
        if let Some(n) = v["size"].as_f64() { w.size = n as f32 }
        if let Some(f) = v["font"].as_str() { w.font = f.into() }
        if let Some(c) = v["color"].as_str() { w.color = u32::from_str_radix(c, 16).map_or(0xff, |c| c << 8 | 0xff) }
        if let Some(c) = v["mark"].as_str() { w.back = tools::MARKS.iter().find(|m| m.0 == c).map_or(0, |m| m.1 << 8 | 0xff) }
        if let Some(u) = v["up"].as_str() { w.up = match u { "super" => 1, "sub" => -1, _ => 0 } }
        w
    }
    pub(super) fn dress_text(&mut self, look: Value, cx: &mut Context<Self>) {
        self.stop_pen(cx);
        if self.edit.caret.is_none() && self.each_shape("look", &look, cx) { return }
        let Some(c) = &mut self.edit.caret else { return cx.emit(note("서식을 바꿀 글을 먼저 골라 주세요")) };
        let at = sorted(c.pick);
        if at[0] < at[1] { self.write("/api/edit", json!({ "at": at, "look": look }), cx); return }
        if !c.wear.is_object() { c.wear = json!({}) }
        if look["clear"] == true { c.wear = look } else if let (Some(w), Some(l)) = (c.wear.as_object_mut(), look.as_object()) { w.extend(l.clone()) }
        cx.notify();
    }
    pub(super) fn shape(&mut self, para: Value, cx: &mut Context<Self>) {
        self.stop_pen(cx);
        if self.edit.caret.is_none() && self.each_shape("para", &para, cx) { return }
        let Some(at) = self.edit.caret.as_ref().map(|c| sorted(c.pick)) else { return cx.emit(note("모양을 바꿀 문단을 먼저 눌러 주세요")) };
        self.write("/api/edit", json!({ "at": at, "para": para }), cx);
    }
    pub(super) fn table(&mut self, ask: Value, cx: &mut Context<Self>) {
        if self.is_deck() && ask["do"] == "new" { return self.add_table(ask, cx) }
        self.stop_pen(cx);
        let Some(at) = self.edit.caret.as_ref().map(|c| sorted(c.pick)) else { return cx.emit(note("표를 넣을 곳을 먼저 눌러 주세요")) };
        self.write("/api/edit", json!({ "at": at, "table": ask }), cx);
    }
    /// 커서 자리에 그림을 글자처럼 넣는다.
    pub(super) fn put_photo(&mut self, path: &std::path::Path, size: [f64; 2], cx: &mut Context<Self>) -> bool {
        self.stop_pen(cx);
        let Some(at) = self.edit.caret.as_ref().map(|c| sorted(c.pick)) else { cx.emit(note("그림을 넣을 곳을 먼저 눌러 주세요")); return false };
        self.write("/api/edit", json!({ "at": at, "pic": path.to_string_lossy(), "size": size }), cx)
    }
    /// 커서가 놓인 문단
    pub(super) fn shaped(&self) -> Spot { self.para_at().or_else(|| self.first_para()).cloned().unwrap_or(Spot { para: 0, style: String::new(), list: String::new(), align: "left".into(), cell: 0 }) }

    pub(super) fn word_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        if !self.is_word() { return vec![] }
        let deck = self.is_deck();
        let (w, p, held) = (self.wears(), self.shaped(), !self.writing() && !self.edit.picked.l.is_empty());
        let on = self.writing() || held && self.shape_text().is_some();
        let redo = if MAC { "Ctrl+Shift+Z Ctrl+Y" } else { "Ctrl+Y Ctrl+Shift+Z" };
        let look = |name: &'static str, key: &'static str, v: Value| Cmd::new(name, key, act(me, move |s, _, cx| s.dress_text(v.clone(), cx))).of("서식").off(!on);
        let para = |name: &str, key: &'static str, v: Value| Cmd::new(name.to_string(), key, act(me, move |s, _, cx| s.shape(v.clone(), cx))).of("문단").off(!on);
        let some = held || self.writing() && self.text[0] != self.text[1];
        let mut l = vec![
            Cmd::new("되돌리기", "Ctrl+Z", act(me, |s, _, cx| s.undo_word(false, cx))).of("고치기").off(self.edit.steps[0] == 0),
            Cmd::new("다시 하기", redo, act(me, |s, _, cx| s.undo_word(true, cx))).of("고치기").off(self.edit.steps[1] == 0),
            Cmd::new("잘라내기", "Ctrl+X", act(me, |s, _, cx| s.cut_text(cx))).of("고치기").off(!some),
            Cmd::new("붙여넣기", "Ctrl+V", act(me, |s, _, cx| s.paste_text(false, cx))).of("고치기").off(!on && !deck),
            Cmd::new("글만 붙여넣기", "Ctrl+Shift+V", act(me, |s, _, cx| s.paste_text(true, cx))).of("고치기").off(!on),
            Cmd::new("그림 넣기", "", act(me, |s, w, cx| s.ask_photo(w, cx))).of("고치기").off(!on),
            Cmd::new("쪽 나누기", "", act(me, |s, _, cx| s.insert_text("\u{c}", cx))).of("고치기").off(!on),
            look("굵게", "Ctrl+B", json!({ "b": !w.bold })).on(w.bold), look("기울임꼴", "Ctrl+I", json!({ "i": !w.italic })).on(w.italic), look("밑줄", "Ctrl+U", json!({ "u": !w.under })).on(w.under), look("취소선", "", json!({ "strike": !w.strike })).on(w.strike),
            look("위 첨자", "", json!({ "up": if w.up == 1 { "" } else { "super" } })).on(w.up == 1), look("아래 첨자", "", json!({ "up": if w.up == -1 { "" } else { "sub" } })).on(w.up == -1),
            look("글자 크게", "Ctrl+]", json!({ "size": w.size + 1.0 })), look("글자 작게", "Ctrl+[", json!({ "size": (w.size - 1.0).max(1.0) })),
            look("서식 지우기", "Ctrl+Space", json!({ "clear": true })),
            para("왼쪽 맞춤", "Ctrl+L", json!({ "align": "left" })).on(p.align == "left"), para("가운데 맞춤", "Ctrl+E", json!({ "align": "center" })).on(p.align == "center"), para("오른쪽 맞춤", "Ctrl+Shift+R", json!({ "align": "right" })).on(p.align == "right"), para("양쪽 맞춤", "Ctrl+J", json!({ "align": "both" })).on(p.align == "justify"),
            para("글머리 기호", "Ctrl+Shift+L", if p.list == "bullet" { json!({ "list": false }) } else { json!({ "list": "bullet" }) }).on(p.list == "bullet"), para("번호 매기기", "", if p.list == "number" { json!({ "list": false }) } else { json!({ "list": "number" }) }).on(p.list == "number"),
            para("들여쓰기", "", json!({ "indent": 1 })), para("내어쓰기", "", json!({ "indent": -1 })),
        ];
        if deck { l.retain(|c| !["쪽 나누기", "그림 넣기"].contains(&&*c.name)); l.extend(self.slide_commands(me)) } else { l.extend(self.styles(me)); l.extend(self.page_commands(me)); l.extend(self.track_commands(me)) }
        if p.cell > 0 && self.writing() { l.extend(self.table_commands(me)); if !deck { l.extend(self.cell_commands(me)) } }
        l.push(Cmd::new("서식 도구 줄", "", Rc::new(|_, cx| crate::prefs::change(cx, |p| p.tools = !p.tools))).of("서식").on(self.tools));
        l.extend(self.link_commands(me).map(|c| { let off = c.off || !on; c.off(off) }));
        if !deck { l.extend(self.memo_commands(me)) }
        for c in &mut l { c.own = !c.key.is_empty() }
        l.extend(self.save_commands(me));
        l
    }
    /// 고를 수 있는 문단 스타일
    pub(super) fn styles(&self, me: &Entity<View>) -> Vec<Cmd> {
        let now = self.shaped().style;
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b) || a.is_empty() && b.eq_ignore_ascii_case("normal");
        let mut l: Vec<(String, &'static str)> = [("", "Ctrl+Alt+0"), ("Title", ""), ("heading 1", "Ctrl+Alt+1"), ("heading 2", "Ctrl+Alt+2"), ("heading 3", "Ctrl+Alt+3"), ("heading 4", "")].map(|(n, k)| (n.to_string(), k)).into();
        let own = self.pages.as_ref().map_or(&[][..], |d| &d.styles);
        if !own.is_empty() { l = own.iter().enumerate().map(|(i, n)| (n.clone(), match n.as_str() { _ if i == 0 => "Ctrl+Alt+0", "개요 1" => "Ctrl+Alt+1", "개요 2" => "Ctrl+Alt+2", "개요 3" => "Ctrl+Alt+3", _ => "" })).collect() }
        for s in self.pages.iter().flat_map(|d| &d.spots) { if l.len() < 20 && !l.iter().any(|k| same(&k.0, &s.style)) { l.push((s.style.clone(), "")) } }
        l.into_iter().map(|(n, key)| { let v = json!({ "style": n }); Cmd::new(style_name(&n), key, act(me, move |s, _, cx| s.shape(v.clone(), cx))).of("스타일").on(same(&n, &now)).off(!self.writing()) }).collect()
    }
    pub(super) fn table_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        [("위에 행 넣기", "row-above"), ("아래에 행 넣기", "row-below"), ("왼쪽에 열 넣기", "col-left"), ("오른쪽에 열 넣기", "col-right"), ("행 삭제", "row-del"), ("열 삭제", "col-del"), ("표 삭제", "del")].map(|(n, k)| Cmd::new(n, "", act(me, move |s, _, cx| s.table(json!({ "do": k }), cx))).of("표")).into()
    }
    fn cell_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let mid = self.middle_top();
        [
            Cmd::new("칸 합치기", "", act(me, |s, _, cx| s.table(json!({ "do": "merge" }), cx))), Cmd::new("합친 칸 나누기", "", act(me, |s, _, cx| s.table(json!({ "do": "split" }), cx))),
            Cmd::new("칸 배경색", "", act(me, |s, _, cx| s.dye_cells(cx))), Cmd::new("칸 테두리", "", act(me, move |s, _, cx| s.drop_list(mid, s.rim_list(&cx.entity()), cx))),
        ].map(|c| c.of("표")).into()
    }
    /// 오른쪽으로 누르면 뜨는 것
    pub(super) fn word_menu(&mut self, p: [f64; 2], cx: &mut Context<Self>) -> Vec<Cmd> {
        let Some(d) = self.pages.clone() else { return vec![] };
        if self.is_deck() { return self.slide_menu(&d, p, cx) }
        if !self.edit.stale { self.pick_still(&d, p, cx); }
        let [a, b] = self.picked_text();
        // 고르지 않은 곳을 누르면 커서를 그리로 옮긴다.
        if let Some((at, tail)) = d.aim_in(self.sight(), p, &self.home_text()).filter(|(at, _)| !(a..b).contains(at) && !self.edit.stale) { self.text = [at, at]; self.aimed(tail, cx) }
        let me = cx.entity();
        let all = self.word_commands(&me);
        let mut l: Vec<Cmd> = all.iter().filter(|c| ["잘라내기", "붙여넣기", "글만 붙여넣기"].contains(&&*c.name)).cloned().collect();
        l.insert(1, Cmd::new("복사", "Ctrl+C", act(&me, |s, _, cx| s.copy_text(cx))).off(self.text[0] == self.text[1]));
        l.push(Cmd::line());
        l.extend(self.link_menu(&all));
        l.extend(self.memo_menu(&all));
        l.extend(self.track_menu(&d, &all));
        if self.writing() && self.shaped().cell > 0 { l.push(Cmd::line()); l.extend(self.table_commands(&me)); l.push(Cmd::line()); l.extend(self.cell_commands(&me)) }
        if self.read.way.band.is_some() || self.band_zone(&d, p).is_some() { l.push(Cmd::line()); l.extend(self.page_commands(&me)) }
        l
    }

    // ── 다시 놓기 ──

    /// 고친 문서의 쪽을 뒤에서 다시 놓는다. 놓는 동안 또 고치면 이어서 한 번 더 놓는다.
    pub(super) fn relay(&mut self, cx: &mut Context<Self>) {
        self.edit.stale = true;
        if std::mem::replace(&mut self.edit.laying, true) { return }
        self.edit.lay = cx.spawn(async move |me, cx| loop {
            let Ok(Some((open, way, turn, ts, shapes))) = me.update(cx, |s, cx| {
                let open = s.pages.as_ref().and_then(|d| d.open.clone()).filter(|_| s.edit.stale && !s.edit.moving);
                s.edit.laying = open.is_some();
                open.map(|o| (o, s.read.way, s.edit.turn, cx.text_system().clone(), s.edit.shapes.clone()))
            }) else { return };
            let new = cx.background_spawn(async move { if let Ok(mut s) = shapes.lock() { s.turn() } let mut m = Maker::new(ts); (m.way, m.shapes) = (way, Some(shapes)); now(open, m) }).await;
            if me.update(cx, |s, cx| {
                if s.edit.moving { return }
                if (s.edit.turn, s.read.way) == (turn, way) { s.edit.stale = false }
                match new { Ok(d) => s.relaid(d, cx), Err(e) => { s.edit.stale = false; s.edit.held.clear(); cx.emit(note(e)) } }
            }).is_err() { return }
        });
    }
    fn relaid(&mut self, d: Doc, cx: &mut Context<Self>) {
        // 그림은 번호로 찾으므로, 바뀌었으면 그려 둔 것을 버린다.
        if let Some(old) = self.pages.clone().filter(|o| o.pics != d.pics) { self.edit.repic.get_or_insert(old); }
        let n = d.text.len() as u32;
        self.pages = Some(Arc::new(d));
        if self.text.iter().any(|t| *t > n || !self.pages.as_ref().unwrap().text.is_char_boundary(*t as usize)) { self.text = [0; 2] }
        if self.find.as_ref().is_some_and(|f| !f.read(cx).text.is_empty()) { self.hunt.asked = Default::default(); self.still = true; self.look_up(cx) }
        self.scroll_to(self.goal);
        self.landed_again(self.zoom, cx);
        self.show_pick();
        if !self.edit.stale {
            if let Some(c) = &mut self.edit.caret { c.units = None }
            self.laid_shapes(cx);
            self.follow_band(cx);
            if self.drag != Drag::Shape { self.edit.haul = None }
            if std::mem::take(&mut self.edit.follow) { self.follow_caret() }
        }
        cx.notify();
    }

    /// 글 위에 얹는 것: 커서와, 글자를 치면 바로 받을 보이지 않는 입력칸. 입력기의 후보 창도 이 자리에 뜬다.
    pub(super) fn word_box(&mut self, d: &Doc, window: &mut Window, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        if let Some(old) = self.edit.repic.take() { paper::reshoot(&old, d, &self.shots, window); paper::reshoot(&old, d, &self.read.thumbs, window) }
        if !self.edit.held.is_empty() && !self.edit.stale { self.loosen(window, cx) }
        let (s, t, alone) = (self.sight(), self.theme(), self.text[0] == self.text[1]);
        let mut l = self.slide_box(d, window, cx);
        l.extend(self.still_box(d));
        l.extend(self.band_box(d));
        let Some(c) = &mut self.edit.caret else { return l };
        let Some([x, a, b]) = d.caret(s, self.text[1], c.tail) else { l.push(self.edit.pen.clone().into_any_element()); return l };
        let to = [(x + s.scroll[0]) / s.zoom, (a + s.scroll[1]) / s.zoom, (b + s.scroll[1]) / s.zoom];
        if to != c.to { c.to = to; if !c.now[0].is_nan() { window.request_animation_frame() } }
        let left = if c.now[0].is_nan() || (c.now[2] - to[2]).abs() > 2.0 { x } else { c.now[0] * s.zoom - s.scroll[0] };
        let show = c.on && alone && self.focus.is_focused(window) && window.is_window_active();
        let place = |x: f64, w: f64| div().absolute().left(px(x as f32)).top(px(a as f32)).w(px(w as f32)).h(px((b - a).max(4.0) as f32));
        self.edit.pen.update(cx, |p, _| p.quiet = true);
        l.push(place(x, 2.0).child(self.edit.pen.clone()).into_any_element());
        if show { l.push(place(left - 0.75, (1.5 * s.zoom).clamp(1.5, 3.0)).bg(rgba(t.tone.lift(0x000000ff))).into_any_element()) }
        l
    }
}

#[cfg(test)]
pub(in crate::view) mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    /// 견본을 임시 폴더에 베껴 연다.
    pub(in crate::view) fn open<'a>(tag: &str, file: &str, cx: &'a mut TestAppContext) -> (Entity<View>, String, &'a mut VisualTestContext) {
        let dir = std::env::temp_dir().join(format!("betterms-word-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(file).to_string_lossy().into_owned();
        std::fs::copy(format!("{}/../tests/samples/{file}", env!("CARGO_MANIFEST_DIR")), &path).unwrap();
        cx.set_global(Prefs::default());
        let p = path.clone();
        let (v, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| { assert!(v.is_word(), "{:?}", v.fail.as_ref().map(|f| f.text.clone())); v.focus.focus(w, cx) });
        (v, path, cx)
    }
    pub(in crate::view) fn keys(cx: &mut VisualTestContext, k: &str) { cx.simulate_keystrokes(&if MAC { k.replace("ctrl", "cmd") } else { k.into() }); cx.run_until_parked() }
    pub(in crate::view) fn put(v: &Entity<View>, at: Pos, cx: &mut VisualTestContext) { v.update_in(cx, |v, w, cx| { v.set_caret([at, at], false, cx); v.show_pick(); v.focus.focus(w, cx) }); cx.run_until_parked() }
    pub(in crate::view) fn line(v: &Entity<View>, p: u32, cx: &mut VisualTestContext) -> String { v.read_with(cx, |v, _| v.pages.as_ref().unwrap().units(p).iter().map(|u| u.1).collect()) }
    /// 글이 가장 긴, 표 밖의 문단
    pub(in crate::view) fn long(v: &Entity<View>, cx: &mut VisualTestContext) -> u32 { v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); d.spots.iter().filter(|s| s.cell == 0).max_by_key(|s| d.units(s.para).len()).unwrap().para }) }

    #[gpui::test]
    fn places_match(cx: &mut TestAppContext) {
        for f in ["보고서.docx", "검토.docx"] {
            let (v, _, cx) = open("places", f, cx);
            v.read_with(cx, |v, _| {
                let d = v.pages.as_ref().unwrap();
                let mut n = 0;
                for s in &d.spots {
                    for (r, _) in d.units(s.para) { for o in [r.start, r.end] { let b = d.byte([s.para, o]).unwrap(); assert_eq!(d.byte(d.pos(b).unwrap()), Some(b), "{f} {} {o}", s.para); n += 1 } }
                    if d.units(s.para).is_empty() { assert!(d.seats.iter().any(|k| k.at[0] == s.para), "{f} {}", s.para) }
                }
                assert!(n > 200);
            });
        }
    }

    #[gpui::test]
    fn links_are_asked_for(cx: &mut TestAppContext) {
        cx.set_global(Prefs::default());
        for ext in ["docx", "hwpx", "pptx", "xlsx"] {
            let (v, cx) = cx.add_window_view(|w, cx| View::new(format!("새 문서.{ext}"), None, false, w, cx));
            cx.run_until_parked();
            type Asked = Rc<std::cell::RefCell<Option<(String, String, crate::over::Told)>>>;
            let asked: Asked = Rc::default();
            let a = asked.clone();
            cx.update(|_, cx| cx.subscribe(&v, move |_, e, _| if let Say::Ask(n, _, old, go) = e { *a.borrow_mut() = Some((n.to_string(), old.clone(), go.clone())) }).detach());
            let ask = |cx: &mut VisualTestContext| { keys(cx, "ctrl-shift-k"); asked.borrow_mut().take().map(|a| ((a.0, a.1), a.2)) };
            let tell = |cx: &mut VisualTestContext, go: crate::over::Told, t: &str| { cx.update(|w, cx| go(t.into(), w, cx)); cx.run_until_parked() };
            let run = |cx: &mut VisualTestContext, n: &'static str| { v.update_in(cx, |s, w, cx| { let me = cx.entity(); let c = s.link_commands(&me).into_iter().find(|c| c.name == n).unwrap(); assert!(!c.off, "{ext} {n}"); let f = c.run.unwrap(); w.defer(cx, move |w, cx| f(w, cx)) }); cx.run_until_parked() };
            let fresh = || ("링크 넣기".to_string(), String::new());
            let had = |u: &str| ("링크 고치기".to_string(), u.to_string());
            if ext == "xlsx" {
                v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
                let cell = |cx: &mut VisualTestContext| v.read_with(cx, |v, _| (v.sheet.as_ref().unwrap().entry(0, 0), v.link_at(0, 0)));
                let (name, go) = ask(cx).unwrap();
                assert_eq!(name, fresh());
                // 빈 칸에는 주소가 글로도 적히고, 한 번에 되돌려진다.
                tell(cx, go, "a.kr");
                assert_eq!(cell(cx), ("a.kr".into(), Some("https://a.kr".into())));
                assert_eq!(ask(cx).unwrap().0, had("https://a.kr"));
                run(cx, "링크 빼기");
                assert_eq!(cell(cx), ("a.kr".into(), None));
                keys(cx, "ctrl-z ctrl-z");
                assert_eq!(cell(cx), (String::new(), None));
                continue;
            }
            if ext == "pptx" { v.update_in(cx, |v, w, cx| v.focus.focus(w, cx)); put(&v, [0, 0], cx) } else { v.update_in(cx, |v, w, cx| v.focus.focus(w, cx)) }
            cx.simulate_input("가나다라");
            keys(cx, "left shift-left shift-left");
            let (name, go) = ask(cx).unwrap();
            assert_eq!(name, fresh(), "{ext}");
            tell(cx, go, "a.kr");
            // 링크의 일부만 골라도 링크 전체를 고친다.
            let text = |cx: &mut VisualTestContext| line(&v, 0, cx).replace(|c: char| c.is_control() || c == '\u{200b}', "");
            assert_eq!(text(cx), "가나다라", "{ext}");
            keys(cx, "home right right shift-right");
            let (name, go) = ask(cx).unwrap();
            assert_eq!(name, had("https://a.kr"), "{ext}");
            tell(cx, go, "me@b.kr");
            let links = |cx: &mut VisualTestContext| v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); d.pins.iter().filter_map(|(r, p)| match p { crate::page::Pin::Link(crate::page::Goal::Url(u)) => Some((d.text[r.start as usize..r.end as usize].to_string(), u.to_string())), _ => None }).collect::<Vec<_>>() });
            assert_eq!(links(cx), [("나다".to_string(), "mailto:me@b.kr".to_string())], "{ext}");
            // 링크 안에 커서만 두어도 된다.
            keys(cx, "home right right");
            run(cx, "링크 빼기");
            assert_eq!((links(cx), text(cx)), (vec![], "가나다라".into()), "{ext}");
            keys(cx, "ctrl-z");
            assert_eq!(links(cx).len(), 1, "{ext}");
        }
    }

    #[gpui::test]
    fn pictures_are_letters(cx: &mut TestAppContext) {
        cx.set_global(Prefs::default());
        let dir = std::env::temp_dir().join(format!("betterms-still-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("그림.png");
        image::RgbImage::from_pixel(200, 100, image::Rgb([200, 60, 60])).save(&png).unwrap();
        for ext in ["docx", "hwpx"] {
            let (v, cx) = cx.add_window_view(|w, cx| View::new(format!("새 문서.{ext}"), None, false, w, cx));
            cx.run_until_parked();
            v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
            cx.simulate_input("가나");
            keys(cx, "left");
            cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png, std::fs::read(&png).unwrap()))));
            keys(cx, "ctrl-v");
            assert_eq!(line(&v, 0, cx), "가\u{fffc}나", "{ext}");
            let size = |v: &View| v.pages.as_ref().unwrap().stills.iter().map(|f| [f.seat[2].round(), f.seat[3].round()]).collect::<Vec<_>>();
            let spot = |v: &View| { let d = v.pages.as_ref().unwrap(); d.still(v.sight(), &d.stills[0]).unwrap() };
            let point = |v: &View, p: [f64; 2]| v.area.origin + gpui::point(px(p[0] as f32), px(p[1] as f32));
            assert_eq!(v.read_with(cx, |v, _| size(v)), [[200.0, 100.0]], "{ext}");
            // 누르면 고르고, 모서리를 끌면 비율대로 커진다.
            let (mid, edge) = v.read_with(cx, |v, _| { let [x, y, w, h] = spot(v); (point(v, [x + w / 2.0, y + h / 2.0]), point(v, [x + w, y + h])) });
            cx.simulate_click(mid, gpui::Modifiers::default());
            cx.run_until_parked();
            assert_eq!(v.read_with(cx, |v, _| v.edit.caret.as_ref().map(|c| c.pick)), Some([[0, 1], [0, 2]]), "{ext}");
            cx.simulate_mouse_down(edge, MouseButton::Left, gpui::Modifiers::default());
            let to = edge + gpui::point(px(100.0 * v.read_with(cx, |v, _| v.zoom) as f32), px(0.0));
            cx.simulate_mouse_move(to, MouseButton::Left, gpui::Modifiers::default());
            cx.simulate_mouse_up(to, MouseButton::Left, gpui::Modifiers::default());
            cx.run_until_parked();
            assert_eq!(v.read_with(cx, |v, _| (size(v), v.edit.haul.is_none())), (vec![[300.0, 150.0]], true), "{ext}");
            // 잘라서 옮겨도 크기가 그대로다.
            keys(cx, "ctrl-x");
            assert_eq!((line(&v, 0, cx).as_str(), v.read_with(cx, |v, _| size(v).len())), ("가나", 0), "{ext}");
            keys(cx, "end ctrl-v");
            assert_eq!((line(&v, 0, cx).as_str(), v.read_with(cx, |v, _| size(v))), ("가나\u{fffc}", vec![[300.0, 150.0]]), "{ext}");
            keys(cx, "backspace");
            assert_eq!(line(&v, 0, cx), "가나", "{ext}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn new_documents_ask_where_to_go(cx: &mut TestAppContext) {
        cx.set_global(Prefs::default());
        let dir = std::env::temp_dir().join(format!("betterms-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for ext in ["docx", "hwpx", "xlsx", "pptx"] {
            let (v, cx) = cx.add_window_view(|w, cx| View::new(format!("새 문서.{ext}"), None, false, w, cx));
            cx.run_until_parked();
            v.update_in(cx, |v, w, cx| { assert!(v.ready() && v.fresh() && !v.unsaved(cx), "{ext} {:?}", v.fail.as_ref().map(|f| f.text.clone())); v.focus.focus(w, cx) });
            if ext == "pptx" { put(&v, [0, 0], cx) }
            cx.simulate_input("abc");
            if ext == "xlsx" { keys(cx, "enter") }
            cx.run_until_parked();
            assert!(v.read_with(cx, |v, cx| v.unsaved(cx)), "{ext}");
            // 고르지 않고 닫으면 그대로다.
            keys(cx, "x");
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            cx.simulate_new_path_selection(|_| None);
            cx.run_until_parked();
            assert!(v.read_with(cx, |v, cx| v.unsaved(cx) && v.fresh()), "{ext}");
            let to = dir.join(format!("보고.{ext}"));
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            cx.simulate_new_path_selection(|_| Some(to.clone()));
            cx.run_until_parked();
            v.read_with(cx, |v, cx| { assert!(!v.unsaved(cx) && !v.fresh() && to.is_file(), "{ext}"); assert_eq!(v.name, format!("보고.{ext}")) });
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn old_files_are_saved_in_the_new_format(cx: &mut TestAppContext) {
        cx.set_global(Prefs::default());
        let dir = std::env::temp_dir().join(format!("betterms-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, new) in [("옛 매출.xls", "xlsx"), ("옛 보고서.doc", "docx"), ("옛 발표.ppt", "pptx")] {
            let path = dir.join(name);
            std::fs::copy(format!("{}/../tests/samples/{name}", env!("CARGO_MANIFEST_DIR")), &path).unwrap();
            let before = std::fs::read(&path).unwrap();
            let p = path.to_string_lossy().into_owned();
            let (v, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
            cx.run_until_parked();
            v.update_in(cx, |v, w, cx| { assert!(v.ready() && !v.unsaved(cx), "{name} {:?}", v.fail.as_ref().map(|f| f.text.clone())); v.focus.focus(w, cx) });
            if new == "pptx" { put(&v, [0, 0], cx) }
            if new == "docx" { let p = long(&v, cx); put(&v, [p, 0], cx) }
            cx.simulate_input("abc");
            if new == "xlsx" { keys(cx, "enter") }
            cx.run_until_parked();
            assert!(v.read_with(cx, |v, cx| v.unsaved(cx)), "{name}");
            // 저장은 먼저 까닭을 말하고 원래 파일을 건드리지 않는다.
            let said = std::rc::Rc::new(std::cell::RefCell::new(vec![]));
            let _sub = cx.update(|_, cx| { let said = said.clone(); cx.subscribe(&v, move |_, e: &Say, _| if let Say::Sure(_, why, l) = e { said.borrow_mut().push((why.clone(), l[0].run.clone())) }) });
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            let (why, go) = said.borrow_mut().pop().unwrap();
            assert!(why.contains(new) && v.read_with(cx, |v, cx| v.unsaved(cx)), "{why}");
            cx.update(|w, cx| go.unwrap()(w, cx));
            cx.run_until_parked();
            // 옛 확장자를 그대로 적어도 새 확장자로 저장한다.
            cx.simulate_new_path_selection(|_| Some(path.clone()));
            cx.run_until_parked();
            let to = path.with_extension(new);
            v.read_with(cx, |v, cx| assert!(!v.unsaved(cx) && v.dated().is_none() && Path::new(&v.path) == to, "{name} {}", v.path));
            assert!(std::fs::read(&to).unwrap().starts_with(b"PK") && std::fs::read(&path).unwrap() == before, "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn unsaved_text_survives_a_crash(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("betterms-kept-word-{}", std::process::id()));
        cx.set_global(crate::draft::Drafts::at(dir.clone()).unwrap());
        let left = |cx: &mut VisualTestContext| { cx.executor().advance_clock(Duration::from_secs(16)); cx.run_until_parked(); cx.read(|cx| cx.global::<crate::draft::Drafts>().left()) };
        for f in ["보고서.docx", "공문.hwpx", "옛공문.hwp"] {
            let (v, path, cx) = open("crash", f, cx);
            let p = long(&v, cx);
            put(&v, [p, 0], cx);
            cx.simulate_input("가나");
            let l = left(cx);
            assert_eq!((l.len(), &l[0].path), (1, &path), "{f}");
            let d = l[0].clone();
            let (b, cx) = cx.add_window_view(|w, cx| View::with(path.clone(), Some(d), None, false, w, cx));
            cx.run_until_parked();
            assert!(line(&b, p, cx).starts_with("가나"), "{f}");
            assert!(b.read_with(cx, |v, cx| v.unsaved(cx)));
            // 되돌려 원래대로가 되면 적어 둔 것도 없앤다.
            v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
            v.update(cx, |v, cx| v.write("/api/undo", json!({}), cx));
            assert!(left(cx).is_empty(), "{f}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn write_undo_save(cx: &mut TestAppContext) {
        let (v, path, cx) = open("write", "보고서.docx", cx);
        let p = long(&v, cx);
        let was = line(&v, p, cx);
        put(&v, [p, 0], cx);
        cx.simulate_input("가나");
        assert_eq!(line(&v, p, cx), format!("가나{was}"));
        keys(cx, "backspace enter");
        assert_eq!((line(&v, p, cx), line(&v, p + 1, cx)), ("가".into(), was.clone()));
        keys(cx, "backspace");
        assert_eq!(line(&v, p, cx), format!("가{was}"));
        // 이어서 친 글은 한 번에 되돌린다.
        for _ in 0..4 { keys(cx, "ctrl-z") }
        assert_eq!(line(&v, p, cx), was);
        assert!(v.read_with(cx, |v, cx| !v.unsaved(cx)));
        keys(cx, "ctrl-y home");
        keys(cx, "shift-end ctrl-b");
        assert!(v.read_with(cx, |v, _| v.wears().bold));
        keys(cx, "ctrl-e");
        assert_eq!(v.read_with(cx, |v, _| v.shaped().align), "center");
        assert!(v.read_with(cx, |v, cx| v.unsaved(cx)));
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        // 저장하는 동안 친 글은 저장한 것으로 치지 않는다.
        cx.run_until_parked();
        assert!(v.read_with(cx, |v, cx| !v.unsaved(cx)));
        let text = line(&v, p, cx);
        let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        assert_eq!(line(&again, p, cx), text);
        assert!(text.starts_with("가나") && again.read_with(cx, |v, _| v.pages.as_ref().unwrap().spots.iter().find(|s| s.para == p).unwrap().align == "center"));
    }

    /// 찾은 글을 바로 고치고, 치자마자 저장해도 빠지지 않는다. 표시를 켜도 고친 것이 남는다.
    #[gpui::test]
    fn hangul_documents_are_edited(cx: &mut TestAppContext) {
        for (f, styles) in [("공문.hwpx", 1), ("옛공문.hwp", 3)] {
            let (v, path, cx) = open("hangul", f, cx);
            let p = long(&v, cx);
            let was = line(&v, p, cx);
            put(&v, [p, 0], cx);
            cx.simulate_input("가나");
            keys(cx, "enter");
            assert_eq!((line(&v, p, cx), line(&v, p + 1, cx)), ("가나".into(), was.clone()), "{f}");
            keys(cx, "shift-end ctrl-b ctrl-e");
            assert!(v.read_with(cx, |v, _| v.wears().bold && v.shaped().align == "center" && v.pages.as_ref().unwrap().styles.len() == styles), "{f}");
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            assert!(v.read_with(cx, |v, cx| !v.unsaved(cx)), "{f}");
            for _ in 0..4 { keys(cx, "ctrl-z") }
            assert_eq!(line(&v, p, cx), was, "{f}");
            let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
            cx.run_until_parked();
            assert_eq!((line(&again, p, cx), line(&again, p + 1, cx)), ("가나".into(), was.clone()), "{f}");
        }
    }

    /// 옛 한글 문서에 표와 그림, 링크를 넣고 다른 이름으로 저장한 것을 다시 연다.
    #[gpui::test]
    fn old_hangul_takes_tables_and_pictures(cx: &mut TestAppContext) {
        let (v, path, cx) = open("oldhangul", "옛공문.hwp", cx);
        let old = std::fs::read(&path).unwrap();
        let png = std::path::Path::new(&path).with_file_name("그림.png");
        image::RgbImage::from_pixel(200, 100, image::Rgb([200, 60, 60])).save(&png).unwrap();
        let count = |v: &Entity<View>, cx: &mut VisualTestContext| v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); (d.spots.iter().filter(|s| s.cell > 0).count(), d.stills.iter().map(|f| [f.seat[2].round(), f.seat[3].round()]).collect::<Vec<_>>(), d.pins.iter().filter(|p| matches!(p.1, crate::page::Pin::Link(crate::page::Goal::Url(_)))).count()) });
        let was = count(&v, cx);
        let p = long(&v, cx);
        put(&v, [p, 0], cx);
        cx.simulate_input("가나");
        keys(cx, "shift-left");
        v.update_in(cx, |v, _, cx| v.write("/api/edit", json!({ "at": [[p, 0], [p, 2]], "link": "https://a.kr" }), cx));
        cx.run_until_parked();
        put(&v, [p, 5], cx);
        v.update_in(cx, |v, _, cx| v.put_photo(&png, [200.0, 100.0], cx));
        cx.run_until_parked();
        v.update_in(cx, |v, _, cx| v.write("/api/edit", json!({ "at": [[p, 5], [p, 6]], "grow": [300.0, 150.0] }), cx));
        cx.run_until_parked();
        put(&v, [p, 5], cx);
        v.update_in(cx, |v, _, cx| v.table(json!({ "do": "new", "rows": 2, "cols": 2 }), cx));
        cx.run_until_parked();
        let now = count(&v, cx);
        assert_eq!((now.0, now.1.len(), now.2), (was.0 + 4, was.1.len() + 1, was.2 + 1));
        assert!(now.1.contains(&[300.0, 150.0]), "{:?}", now.1);
        let to = std::path::Path::new(&path).with_file_name("사본.hwp");
        v.update_in(cx, |v, w, cx| v.save_as(None, w, cx));
        cx.simulate_new_path_selection(|_| Some(to.clone()));
        cx.run_until_parked();
        assert!(v.read_with(cx, |v, cx| !v.unsaved(cx)) && std::fs::read(&path).unwrap() == old);
        let (again, cx) = cx.add_window_view(|w, cx| View::new(to.to_string_lossy().into_owned(), None, false, w, cx));
        cx.run_until_parked();
        assert_eq!(count(&again, cx), now);
    }

    #[gpui::test]
    fn find_save_marks(cx: &mut TestAppContext) {
        let (v, path, cx) = open("find", "검토.docx", cx);
        let p = long(&v, cx);
        put(&v, [p, 0], cx);
        v.update_in(cx, |v, w, cx| { v.open_find(w, cx); v.find.clone().unwrap().update(cx, |f, cx| { f.text = "시험 운영".into(); cx.notify() }) });
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.close_find(w, cx));
        cx.simulate_input("새 글");
        v.update_in(cx, |v, w, cx| { v.save(None, w, cx) });
        cx.run_until_parked();
        assert!(v.read_with(cx, |v, cx| !v.unsaved(cx) && v.pages.as_ref().unwrap().text.contains("셋째, 새 글")));
        cx.simulate_input("!");
        let f = v.update_in(cx, |v, _, cx| { let me = cx.entity(); v.read_commands(&me).into_iter().find(|c| c.name.contains("변경 내용") || c.name.contains("표시")).and_then(|c| c.run).unwrap() });
        cx.update(|w, cx| f(w, cx));
        cx.run_until_parked();
        v.read_with(cx, |v, cx| { assert!(v.read.way.marks && v.unsaved(cx)); assert!(v.pages.as_ref().unwrap().text.contains("새 글!")) });
        let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        assert!(again.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.contains("셋째, 새 글\n")));
    }

    #[gpui::test]
    fn compose(cx: &mut TestAppContext) {
        let (v, _, cx) = open("compose", "보고서.docx", cx);
        let p = long(&v, cx);
        let was = line(&v, p, cx);
        put(&v, [p, 0], cx);
        let pen = v.read_with(cx, |v, _| v.edit.pen.clone());
        // 한글 입력기가 조합하는 차례
        for (t, open) in [("ㅎ", true), ("하", true), ("한", true), ("한", false), ("ㄱ", true), ("그", true), ("글", true), ("글", false)] {
            pen.update_in(cx, |p, w, cx| { use gpui::EntityInputHandler; if open { p.replace_and_mark_text_in_range(None, t, None, w, cx) } else { p.replace_text_in_range(None, t, w, cx) } });
            cx.run_until_parked();
        }
        assert_eq!(line(&v, p, cx), format!("한글{was}"));
        keys(cx, "ctrl-z");
        assert_eq!(line(&v, p, cx), was);
        // 쪽을 다시 놓기 전에 Esc를 눌러도 친 글은 남는다.
        put(&v, [p, 0], cx);
        for k in ["a", "left", "b", "c", "escape"] { let k = gpui::Keystroke::parse(k).unwrap(); cx.update(|w, cx| w.dispatch_keystroke(k, cx)); }
        cx.run_until_parked();
        assert_eq!((line(&v, p, cx), v.read_with(cx, |v, _| v.writing())), (format!("bca{was}"), false));
        for _ in 0..3 { keys(cx, "ctrl-z") }
        assert_eq!(line(&v, p, cx), was);
        // 조합하다가 화살표를 누르면 거기까지 남는다.
        put(&v, [p, 0], cx);
        pen.update_in(cx, |p, w, cx| { use gpui::EntityInputHandler; p.replace_and_mark_text_in_range(None, "가", None, w, cx) });
        keys(cx, "left");
        cx.simulate_input("나");
        cx.run_until_parked();
        assert_eq!(line(&v, p, cx), format!("나가{was}"));
    }

    /// 쪽을 다시 놓기를 기다리며 친 것과, 기다렸다가 친 것이 같아야 한다.
    #[gpui::test]
    fn quick_hands(cx: &mut TestAppContext) {
        let list = ["left", "right", "backspace", "delete", "enter", "a", "b", "c", "up", "down", "home", "end", "ctrl-left", "ctrl-backspace", "shift-right", "shift-left", "shift-down", "ctrl-z", "tab", "ctrl-b", "shift-enter"];
        let mut seed: u64 = std::env::var("SEED").map_or(7, |s| s.parse().unwrap());
        let mut roll = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as usize % n };
        // 마지막은 머리글 안에서 친다.
        for (round, f) in ["보고서.docx", "검토.docx", "보고서.docx", "보고서.docx"].into_iter().enumerate() {
            let hand: Vec<&str> = (0..100).map(|_| list[roll(list.len())]).collect();
            let gulps: Vec<usize> = (0..30).map(|_| 1 + roll(6)).collect();
            let mut out = vec![];
            for slow in [true, false] {
                let (v, _, cx) = open(&format!("quick{round}{slow}"), f, cx);
                let p = long(&v, cx);
                put(&v, [p, 3], cx);
                if round == 3 { v.update(cx, |v, cx| v.turn_band(Some((1, false)), cx)); cx.run_until_parked() }
                let (mut at, mut trail) = (0, vec![]);
                for g in &gulps {
                    for k in hand.iter().skip(at).take(*g) {
                        let k = if MAC { k.replace("ctrl-z", "cmd-z").replace("ctrl-b", "cmd-b").replace("ctrl-", "alt-") } else { k.to_string() };
                        if slow { cx.simulate_keystrokes(&k); cx.run_until_parked() } else { let k = gpui::Keystroke::parse(k.leak()).unwrap(); cx.update(|w, cx| w.dispatch_keystroke(k, cx)); }
                    }
                    at += g;
                    cx.run_until_parked();
                    trail.push(v.read_with(cx, |v, _| {
                        assert!(!v.edit.stale && v.edit.held.is_empty());
                        let d = v.pages.as_ref().unwrap();
                        (v.edit.caret.as_ref().unwrap().pick, d.text.clone())
                    }));
                }
                out.push(trail);
                // 재어 둔 글을 다시 써서 놓은 쪽은 처음부터 놓은 쪽과 같아야 한다.
                v.read_with(cx, |v, cx| {
                    let (a, s) = (v.pages.as_ref().unwrap(), v.sight());
                    let mut m = Maker::new(cx.text_system().clone());
                    m.way = v.read.way;
                    let b = now(a.open.clone().unwrap(), m).unwrap();
                    for i in (0..a.text.len()).filter(|i| a.text.is_char_boundary(*i)) { assert_eq!(a.caret(s, i as u32, false), b.caret(s, i as u32, false), "{f} {i}") }
                });
            }
            for (i, (a, b)) in out[0].iter().zip(&out[1]).enumerate() { let n: usize = gulps[..=i].iter().sum(); let n0 = a.1.chars().zip(b.1.chars()).take_while(|(a, b)| a == b).count(); let near = |s: &str| s.chars().skip(n0.saturating_sub(20)).take(60).collect::<String>(); assert!(a == b, "{f} {i}: {:?} {:?}\n[{:?}\n[{:?}\n{:?}", a.0, b.0, near(&a.1), near(&b.1), &hand[n.min(100).saturating_sub(gulps[i])..n.min(100)]) }
        }
    }

    /// 글자 하나를 치고 쪽을 다시 놓는 데 걸리는 때: `DOC=파일 cargo test --release lag -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn lag() {
        let ask = |p: &str, b: Value| sheet::ask(p, b).unwrap();
        let v: Value = serde_json::from_slice(&ask("/api/open", json!({ "path": std::env::var("DOC").unwrap(), "seats": true, "pages": true }))).unwrap();
        let (id, ts) = (v["id"].clone(), Arc::new(gpui::TextSystem::new(crate::grid::test_text())));
        let shapes = Arc::new(std::sync::Mutex::new(crate::page::Shapes::default()));
        for i in 0..4 {
            let t = Instant::now();
            ask("/api/edit", json!({ "id": id, "at": [[3 + i, 0], [3 + i, 0]], "text": "가" }));
            let a = t.elapsed();
            let b = ask("/api/pages", json!({ "id": id }));
            let p = t.elapsed();
            shapes.lock().unwrap().turn();
            let mut m = Maker::new(ts.clone());
            m.shapes = Some(shapes.clone());
            let d = m.open(b).unwrap();
            println!("edit {a:?} pages {:?} lay {:?} ({}쪽)", p - a, t.elapsed() - p, d.pages.len());
        }
    }

    #[gpui::test]
    fn cells(cx: &mut TestAppContext) {
        let (v, _, cx) = open("cells", "보고서.docx", cx);
        let p = long(&v, cx);
        put(&v, [p, 0], cx);
        v.update_in(cx, |v, _, cx| v.table(json!({ "do": "new", "rows": 2, "cols": 2 }), cx));
        cx.run_until_parked();
        assert!(v.read_with(cx, |v, _| v.shaped().cell > 0));
        for t in ["가", "나", "다", "라"] { cx.simulate_input(t); keys(cx, "tab") }
        // 마지막 칸에서 탭을 누르면 행이 는다.
        cx.simulate_input("마");
        cx.run_until_parked();
        let text = v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.clone());
        let at = ["가", "나", "다", "라", "마"].map(|t| text.match_indices(t).filter(|(i, _)| text[..*i].ends_with(['\n', '\t']) || *i == 0).count());
        assert!(at.iter().all(|n| *n > 0), "{at:?}");
        keys(cx, "shift-tab");
        v.read_with(cx, |v, _| assert!(v.shaped().cell > 0 && v.picked_text()[0] < v.picked_text()[1], "{:?} {:?} {:?}", v.shaped().cell, v.picked_text(), v.edit.caret.as_ref().map(|c| c.pick)));
        // 끌어 고른 네모 안의 칸만 고르고, 고친다: 나와 라의 열
        v.update_in(cx, |v, _, cx| { let t = &v.pages.as_ref().unwrap().text; let a = t.find("가\t나\n다\t라").unwrap() as u32; v.text = [a + 4, a + 15]; v.aimed(false, cx) });
        v.read_with(cx, |v, _| { let [a, b] = v.picked_text(); assert_eq!(v.pages.as_ref().unwrap().copy(a, b), "나\n라") });
        v.update_in(cx, |v, _, cx| v.dress_text(json!({ "b": true }), cx));
        cx.run_until_parked();
        for (t, on) in [("다\t라", false), ("나\n다", true)] {
            v.update_in(cx, |v, _, cx| { let i = v.pages.as_ref().unwrap().text.find(t).unwrap() as u32; v.text = [i, i + 3]; v.aimed(false, cx) });
            assert_eq!(v.read_with(cx, |v, _| v.wears().bold), on, "{t}");
        }
        // 고른 칸들을 합치고, 색과 테두리를 입힌다.
        let html = |cx: &mut VisualTestContext| v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.clone());
        let was = html(cx);
        let a = was.find("가\t나").expect("두 칸") as u32;
        let b = a + 7;
        v.update_in(cx, |v, _, cx| { v.text = [a, b]; v.aimed(false, cx) });
        v.update_in(cx, |v, _, cx| v.table(json!({ "do": "edge", "kind": "thick" }), cx));
        cx.run_until_parked();
        assert_eq!(v.read_with(cx, |v, _| v.picked_text()), [a, b], "테두리를 바꿔도 고른 칸은 그대로다");
        v.update_in(cx, |v, _, cx| { v.table(json!({ "do": "merge" }), cx); v.table(json!({ "do": "fill", "color": "FFE07A" }), cx) });
        cx.run_until_parked();
        assert!(html(cx).contains("가\n나\n"));
        keys(cx, "escape");
        v.update_in(cx, |v, w, cx| v.escape(w, cx));
        assert!(v.read_with(cx, |v, _| !v.writing()));
    }
}
