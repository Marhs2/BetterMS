//! 찾기 상자: 결과 세기와 옮겨 다니기, 결과 목록, 스크롤 막대 위의 표시. 시트는 통합 문서의 모든 시트에서 찾는다.

use super::*;
use crate::find::{around, Finder, Need};
use std::ops::Range;
use gpui::{canvas, fill, point, uniform_list, ScrollStrategy, StyledText, UniformListScrollHandle};

#[derive(Default)]
pub struct Hunt {
    pub(super) asked: Need,
    exact: bool,
    word: bool,
    /// 결과 목록을 폈다.
    list: bool,
    /// 상자가 결과를 가려 왼쪽으로 비켰다.
    left: bool,
    /// 찾는 중이라 `got`은 고치기 전의 것일 수 있다. `busy`는 오래 걸려 화면에 알릴 때다.
    seek: bool,
    busy: bool,
    got: Arc<Got>,
    /// 찾느라 읽어 둔 다른 시트. 상자를 닫으면 버린다.
    pub(super) others: HashMap<usize, Arc<Sheet>>,
    /// 옮겨 가야 할 시트
    pub(super) go: Option<usize>,
    /// 불러온 앞서 찾은 말의 차례와, 불러오기 전에 적던 말
    past: Option<usize>,
    draft: String,
    /// 바꿀 말. 바꾸기를 폈을 때만 보인다.
    pub(super) new: Option<Entity<Field>>,
    swap: bool,
    /// 하나를 바꾼 다음이라, 다시 찾으면 그다음 결과로 간다.
    step: bool,
    /// 고친 문서를 다시 읽는 동안 눌러 둔 바꾸기. 참이면 모두 바꾸기
    due: Option<bool>,
    roll: UniformListScrollHandle,
}

/// 찾은 것
#[derive(Default)]
struct Got {
    /// 문서: 글의 처음과 끝. 시트: 보고 있는 시트의 줄과 열
    hits: Vec<(u32, u32)>,
    /// 시트: 모든 시트의 [시트, 줄, 열]
    cells: Vec<[u32; 3]>,
    /// 묶음(쪽이나 시트)의 이름과 첫 결과
    groups: Vec<(SharedString, usize)>,
    /// 스크롤 막대 위의 자리(0~1)
    ticks: Vec<f32>,
    /// 숨어 있어 뺀 칸
    lost: usize,
    read: Vec<(usize, Arc<Sheet>)>,
}

const ROW: f32 = 30.0;
/// 상자의 위 여백과 한 줄의 높이
const TOP: f32 = 34.0;
const HIGH: f32 = 42.0;

/// 목록의 줄이 묶음의 이름인지 결과인지
fn line(groups: &[(SharedString, usize)], i: usize) -> Result<usize, usize> {
    // 묶음 g의 이름은 그 앞의 결과와 이름들 다음에 온다.
    let (mut g, mut b) = (0, groups.len());
    while g < b { let m = (g + b) / 2; if groups[m].1 + m <= i { g = m + 1 } else { b = m } }
    if g > 0 && groups[g - 1].1 + g - 1 == i { Err(g - 1) } else { Ok(i - g) }
}
fn thin(mut l: Vec<f32>) -> Vec<f32> { for x in &mut l { *x = (*x * 1500.0).round() / 1500.0 } l.sort_by(f32::total_cmp); l.dedup(); l }

fn in_doc(d: &Doc, f: &Finder) -> Got {
    let hits = f.all(&d.text);
    if let Some(p) = &d.plain {
        let r = p.rows();
        let all = r.y(r.count()).max(1.0);
        return Got { ticks: thin(hits.iter().map(|h| (r.y(r.row(h.0)) / all) as f32).collect()), hits, ..Got::default() }
    }
    let (at, high) = (d.starts(), d.size()[1] as f32);
    let spot = |h: &(u32, u32)| at[..at.partition_point(|x| x.0 <= h.0)].last().map_or((0, 0.0), |x| (x.1, x.2));
    let mut groups: Vec<(SharedString, usize)> = vec![];
    if !d.roll {
        let mut was = None;
        for (i, h) in hits.iter().enumerate() { let p = spot(h).0; if was != Some(p) { was = Some(p); groups.push((if d.deck { format!("슬라이드 {}", p + 1) } else { format!("{}쪽", p + 1) }.into(), i)) } }
    }
    Got { ticks: thin(hits.iter().map(|h| spot(h).1 / high).collect()), hits, groups, ..Got::default() }
}

impl View {
    fn total(&self) -> usize { if self.sheet.is_some() { self.hunt.got.cells.len() } else { self.hits.len() } }
    pub(super) fn forget_hits(&mut self) { (self.hits, self.hit, self.hunt.asked, self.hunt.got) = Default::default() }

    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet.is_none() && self.pages.is_none() || self.photo().is_some() { return }
        if self.read.way.band.is_some() { self.leave_caret(cx); }
        if self.find.is_none() {
            let f = cx.new(Field::new);
            cx.observe(&f, |s, _, cx| s.look_up(cx)).detach();
            self.find = Some(f);
        }
        let f = self.find.clone().unwrap();
        let [a, b] = self.picked_text();
        // 고른 글이 있으면 그것을 찾는다.
        let picked = self.pages.as_ref().filter(|_| a < b).map(|d| d.copy(a, b)).filter(|t| !t.trim().is_empty() && !t.contains('\n') && t.chars().count() < 100);
        f.update(cx, |f, cx| { if let Some(t) = picked { f.text = t; cx.notify() } f.select_all() });
        self.hunt.past = None;
        f.read(cx).focus.clone().focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_word(cx);
        self.find = None;
        self.forget_hits();
        self.hunt = Hunt { new: self.hunt.new.take(), exact: self.hunt.exact, word: self.hunt.word, list: self.hunt.list, ..Hunt::default() };
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn keep_word(&self, cx: &mut Context<Self>) {
        let q = self.hunt.asked.q.clone();
        if q.is_empty() || self.total() == 0 || cx.global::<Prefs>().finds.first() == Some(&q) { return }
        crate::prefs::change(cx, |p| { p.finds.retain(|t| *t != q); p.finds.insert(0, q); p.finds.truncate(20) });
    }
    /// ↑ ↓: 앞서 찾은 말을 불러온다. 맨 아래는 적던 말이다.
    pub(super) fn recall(&mut self, up: bool, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(f) = self.find.clone().filter(|f| f.read(cx).focus.is_focused(window)) else { return false };
        let past = cx.global::<Prefs>().finds.clone();
        let to = match (self.hunt.past, up) { (None, true) => Some(0), (Some(i), true) => Some(i + 1), (Some(0) | None, false) => None, (Some(i), false) => Some(i - 1) };
        if to == self.hunt.past || to.is_some_and(|i| i >= past.len()) { return true }
        if self.hunt.past.is_none() { self.hunt.draft = f.read(cx).text.clone() }
        self.hunt.past = to;
        let t = to.map_or_else(|| self.hunt.draft.clone(), |i| past[i].clone());
        f.update(cx, |f, cx| { f.text = t; f.select_all(); cx.notify() });
        true
    }

    pub(super) fn look_up(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.find else { self.still = false; return };
        let need = Need { q: f.read(cx).text.clone(), exact: self.hunt.exact, word: self.hunt.word };
        if need == self.hunt.asked { return }
        self.hunt.asked = need.clone();
        self.hunt.seek = true;
        let (sheet, pages, meta, tab, csv) = (self.sheet.clone(), self.pages.clone(), self.meta.clone(), self.tab, self.book.read.clone());
        // 숨은 시트는 보고 있을 때만 찾는다.
        let tabs: Vec<_> = meta.iter().flat_map(|m| m.names.iter().enumerate().filter(|(i, _)| *i == tab || m.hide.get(*i) != Some(&true))).map(|(i, n)| (i, n.clone(), self.hunt.others.get(&i).cloned(), self.kept(n))).collect();
        let work = cx.background_spawn(async move {
            let Some(f) = Finder::new(&need) else { return Got::default() };
            if let Some(d) = pages { return in_doc(&d, &f) }
            let (Some(now), Some(meta)) = (sheet, meta) else { return Got::default() };
            let mut g = Got::default();
            for (i, name, had, kept) in tabs {
                let s = if i == tab { now.clone() } else if let Some(s) = had { s } else {
                    let Ok(mut s) = Sheet::load(&meta, i, &csv) else { continue };
                    if let Some(k) = kept { s.back(&k) }
                    let s = Arc::new(s);
                    g.read.push((i, s.clone()));
                    s
                };
                let (l, lost) = s.find(&f);
                g.lost += lost;
                if !l.is_empty() { g.groups.push((name.into(), g.cells.len())) }
                g.cells.extend(l.iter().map(|h| [i as u32, h.0, h.1]));
                if i == tab { let all = s.lines.pos(s.count[0]).max(1.0); g.ticks = thin(l.iter().map(|h| (s.lines.pos(h.0) / all) as f32).collect()); g.hits = l }
            }
            g
        });
        self.search = cx.spawn(async move |me, cx| {
            // 금방 끝나면 "찾는 중"을 보이지 않는다.
            let slow = cx.spawn({ let me = me.clone(); async move |cx| { cx.background_executor().timer(Duration::from_millis(150)).await; let _ = me.update(cx, |s, cx| { s.hunt.busy = true; cx.notify() }); } });
            let mut got = work.await;
            drop(slow);
            let _ = me.update(cx, |s, cx| {
                (s.hunt.busy, s.hunt.seek) = (false, false);
                s.hunt.others.extend(got.read.drain(..));
                s.hits = Arc::new(std::mem::take(&mut got.hits));
                // 지금 보는 곳 다음부터 찾는다.
                s.hit = if s.pages.is_some() { let here = (s.text[0].min(s.text[1]), 0); s.hits.partition_point(|h| *h < here) } else { let here = [s.tab as u32, s.sel[0], s.sel[1]]; got.cells.partition_point(|h| *h < here || s.hunt.step && *h == here) };
                let lost = got.lost;
                s.hunt.got = Arc::new(got);
                let n = s.total();
                if s.hit >= n { s.hit = 0 }
                if n == 0 && lost > 0 { cx.emit(Say::Note(Note::new("lost", format!("숨거나 걸러진 칸에만 {}개 있습니다", number(lost as f64))).act("모두 보이고 찾기", act(&cx.entity(), |s, _, cx| s.bare(cx))))) }
                let (step, still) = (std::mem::take(&mut s.hunt.step), std::mem::take(&mut s.still));
                if still && !step { s.follow_list(); cx.notify() } else { s.go_hit(0, cx) }
                if s.hunt.due.is_some() { cx.notify() }
            });
        });
    }

    /// 다음이나 이전 결과로. 끝에 이르면 반대쪽 끝으로 넘어간다.
    pub(super) fn go_hit(&mut self, d: i64, cx: &mut Context<Self>) {
        let n = self.total() as i64;
        if n == 0 { return cx.notify() }
        let to = self.hit as i64 + d;
        if d != 0 {
            self.keep_word(cx);
            if !(0..n).contains(&to) { cx.emit(Say::Note(Note::new("find", if d > 0 { "처음부터 다시 찾습니다" } else { "끝에서부터 다시 찾습니다" }))) }
        }
        self.goto_hit(to.rem_euclid(n) as usize, cx);
    }
    fn goto_hit(&mut self, i: usize, cx: &mut Context<Self>) {
        self.hit = i;
        self.follow_list();
        if let Some(d) = self.pages.clone() {
            let (a, e) = self.hits[i];
            self.text = [a, a];
            // 글을 고치는 중이면 찾은 글을 골라, 찾기를 닫고 바로 고치게 한다.
            if self.writing() && !self.edit.stale { self.text = [a, e]; self.aimed(false, cx) }
            let (z, room) = (self.zoom, self.room());
            if let Some(p) = &d.plain {
                let x = p.across(&d.text, a) as f64 * z;
                if self.limit()[0] > 0.0 && (x < self.goal[0] + 40.0 || x > self.goal[0] + room[0] - 80.0) { self.scroll_to([x - room[0] / 2.0, self.goal[1]]) }
            }
            if let Some((y, h)) = d.spot(a) {
                let (top, h) = (y as f64 * z, h as f64 * z);
                // 이미 보이면 움직이지 않는다.
                if top < self.goal[1] + 60.0 || top + h > self.goal[1] + room[1] - 40.0 { self.scroll_to([self.goal[0], top - room[1] * 0.35]) }
                let at = self.goal;
                let x = d.along(Sight { scroll: at, ..self.sight() }, a, e);
                self.dodge(move |g| [x[0] - (g[0] - at[0]), top - g[1], x[1] - (g[0] - at[0]), top + h - g[1]]);
            }
            return cx.notify();
        }
        let (Some(s), [t, r, c]) = (self.sheet.clone(), self.hunt.got.cells[i]) else { return };
        if t as usize != self.tab {
            // 시트를 옮긴 다음 그 칸을 고르고, 결과는 그 자리에서 다시 센다.
            let Some(o) = self.hunt.others.get(&(t as usize)) else { return };
            (self.book.goto, self.hunt.go) = (Some((o.file(r), c)), Some(t as usize));
            return cx.notify();
        }
        self.select(r, c, false, cx);
        let (z, head, held) = (self.zoom, self.head(), s.freeze);
        self.dodge(move |g| {
            let x = s.cols.pos(c) * z - if c < held[1] { 0.0 } else { g[0] } + head[0];
            let y = s.lines.pos(r) * z - if r < held[0] { 0.0 } else { g[1] } + head[1];
            [x, y, x + s.cols.size(c) * z, y + s.lines.size(r) * z]
        });
        cx.notify();
    }

    // ── 바꾸기 ──

    pub(super) fn can_swap(&self) -> bool { self.can_edit() || self.can_write() }
    pub(super) fn open_swap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_swap() { return }
        if self.find.is_none() { self.open_find(window, cx) }
        if self.hunt.new.is_none() { self.hunt.new = Some(cx.new(Field::new)) }
        self.hunt.swap = true;
        cx.notify();
    }
    pub(super) fn swap_field(&self, window: &Window, cx: &Context<Self>) -> bool { self.find.is_some() && self.hunt.swap && self.hunt.new.as_ref().is_some_and(|f| f.read(cx).focus.is_focused(window)) }
    /// Tab: 찾을 말과 바꿀 말 사이를 오간다.
    pub(super) fn other_field(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let (Some(a), Some(b)) = (&self.find, self.hunt.new.as_ref().filter(|_| self.hunt.swap)) else { return false };
        let to = if self.swap_field(window, cx) { a } else if a.read(cx).focus.is_focused(window) { b } else { return false };
        to.update(cx, |f, cx| { f.select_all(); cx.notify() });
        to.read(cx).focus.clone().focus(window, cx);
        true
    }
    /// 지금 결과나(`all`이면 모든 결과를) 바꾼다.
    pub(super) fn exchange(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(new), Some(f)) = (self.hunt.new.as_ref().map(|f| f.read(cx).text.clone()), Finder::new(&self.hunt.asked)) else { return };
        if !self.can_swap() { return }
        self.commit(window, cx);
        self.stop_pen(cx);
        // 앞의 고치기를 다시 읽어야 결과의 자리가 맞는다.
        if self.unsure() { self.hunt.due = Some(all); return }
        if self.total() == 0 { return }
        self.keep_word(cx);
        let (n, left) = if self.sheet.is_some() { self.swap_cells(all, &new, &f, window, cx) } else { self.swap_text(all, &new, cx) };
        if !all && n > 0 { self.hunt.step = true }
        if !all && n == 0 && left > 0 { self.go_hit(1, cx) }
        let what = if self.sheet.is_some() { "칸" } else { "곳" };
        let why = if self.sheet.is_some() { "수식이거나 보이는 모양만 같은 칸" } else { "머리말이나 자동으로 적히는 글처럼 여기서 고칠 수 없는 곳" };
        let said = match (n, left) {
            (0, 0) => return,
            (0, _) => format!("바꾸지 않았습니다. {why}입니다"),
            (_, 0) if !all => return,
            (_, 0) => format!("{}{what}을 바꿨습니다", number(n as f64)),
            _ => format!("{}{what}을 바꿨습니다. {why} {}{what}은 그대로 두었습니다", number(n as f64), number(left as f64)),
        };
        cx.emit(Say::Note(Note::new("swap", said)));
    }
    fn unsure(&self) -> bool { self.hunt.seek || if self.sheet.is_some() { !self.settled() } else { self.edit.stale } }
    /// 눌러 둔 바꾸기를 이제 할 수 있으면 한다.
    pub(super) fn exchange_due(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.hunt.due.is_some() && !self.unsure() { if let Some(all) = self.hunt.due.take() { self.exchange(all, window, cx) } }
    }
    /// 바꾼 수와 바꾸지 못한 수를 준다.
    fn swap_text(&mut self, all: bool, new: &str, cx: &mut Context<Self>) -> (usize, usize) {
        if self.is_pad() { let h = self.hits.clone(); return (self.pad_swap(if all { &h } else { &h[self.hit..=self.hit] }, new, cx), 0) }
        let Some(d) = self.pages.clone() else { return (0, 0) };
        let l = d.spans(if all { &self.hits } else { &self.hits[self.hit..=self.hit] });
        let left = l.iter().filter(|s| s.is_none()).count();
        let mut l: Vec<[u32; 3]> = l.into_iter().flatten().collect();
        // 쪽마다 되풀이해 보이는 표의 제목 줄은 문서에 하나뿐이다.
        l.sort_unstable();
        l.dedup();
        let (Some(a), Some(b)) = (l.first(), l.last()) else { return (0, left) };
        let body = if all { serde_json::json!({ "at": [[a[0], a[1]], [b[0], b[2]]], "swap": l, "text": new }) } else { serde_json::json!({ "at": [[a[0], a[1]], [a[0], a[2]]], "text": new }) };
        if self.write("/api/edit", body, cx) { (l.len(), left) } else { (0, 0) }
    }
    fn swap_cells(&mut self, all: bool, new: &str, f: &Finder, window: &mut Window, cx: &mut Context<Self>) -> (usize, usize) {
        let got = self.hunt.got.clone();
        let (mut n, mut left) = (0, 0);
        // 여러 시트를 바꿔도 한 번에 되돌린다.
        let group = self.edit.turn as u64 + 1;
        for l in (if all { &got.cells[..] } else { &got.cells[self.hit..=self.hit] }).chunk_by(|a, b| a[0] == b[0]) {
            let tab = l[0][0] as usize;
            let Some(s) = (if tab == self.tab { self.sheet.clone() } else { self.hunt.others.get(&tab).cloned() }) else { left += l.len(); continue };
            let cells: Vec<_> = l.iter().filter_map(|c| {
                let (r, c) = s.base(c[1], c[2]);
                let v = s.at(r, c)?;
                let was = s.entry(r, c);
                if s.csv.is_none() && v.raw.is_some_and(|x| x.starts_with('=')) { return None }
                let mut t = f.swap(&was, new)?;
                // 글이던 칸이 수식이 되지 않게 한다.
                if s.csv.is_none() && v.num.is_none() && (t.starts_with(['=', '+']) || t.starts_with('-') && t.parse::<f64>().is_err()) { t.insert(0, '\'') }
                Some(serde_json::json!([r, c, t]))
            }).collect();
            left += l.len() - cells.len();
            n += cells.len();
            if !cells.is_empty() { self.put(serde_json::json!({ "sheet": tab, "cells": cells, "group": group }), None, false, window, cx) }
        }
        (n, left)
    }
    fn top_high(&self) -> f32 { if self.hunt.swap { HIGH * 2.0 - 6.0 } else { HIGH } }

    /// 상자의 너비와 목록까지의 높이
    fn box_size(&self) -> [f64; 2] {
        let (w, h) = (f64::from(f32::from(self.area.size.width)), f64::from(f32::from(self.area.size.height)));
        let rows = (self.total() + self.hunt.got.groups.len()) as f64 * ROW as f64;
        [(w - 40.0).clamp(200.0, 540.0), self.top_high() as f64 + if self.hunt.list && rows > 0.0 { rows.min(h * 0.45).min(300.0) + 8.0 } else { 0.0 }]
    }
    /// 결과가 상자에 가리면 상자 아래로 민다. 더 밀 수 없으면 상자가 반대쪽으로 비킨다. `at`: 밀린 만큼에 따른 결과의 자리
    fn dodge(&mut self, at: impl Fn([f64; 2]) -> [f64; 4]) {
        let ([w, h], wide) = (self.box_size(), f64::from(f32::from(self.area.size.width)));
        let (top, end) = (TOP as f64, TOP as f64 + h);
        let under = |s: &View| {
            let r = at(s.goal);
            let x = if s.hunt.left { 26.0 } else { wide - 26.0 - w };
            (r[2] > x && r[0] < x + w && r[3] > top && r[1] < end).then_some(end + 16.0 - r[1])
        };
        let Some(by) = under(self) else { return };
        self.scroll_to([self.goal[0], self.goal[1] - by]);
        if under(self).is_none() { return }
        self.hunt.left ^= true;
        if under(self).is_some() { self.hunt.left ^= true }
    }
    fn follow_list(&self) {
        let g = self.hunt.got.groups.partition_point(|g| g.1 <= self.hit);
        self.hunt.roll.scroll_to_item(self.hit + g, ScrollStrategy::Nearest);
    }

    fn option(&mut self, f: impl FnOnce(&mut Hunt), cx: &mut Context<Self>) { f(&mut self.hunt); self.look_up(cx); cx.notify() }

    pub(super) fn find_box(&self, f: &Entity<Field>, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, n, h) = (self.theme(), self.total(), &self.hunt);
        f.update(cx, |f, _| f.ink = t.ink);
        let empty = f.read(cx).text.is_empty();
        let count = if empty { String::new() } else if h.busy { "찾는 중".into() } else if n == 0 { "없음".into() } else { format!("{} / {}", number(self.hit as f64 + 1.0), number(n as f64)) };
        let [w, high] = self.box_size().map(|n| n as f32);
        let hold = |on: bool| move |d: Stateful<Div>| if on { d.bg(rgba(t.pick)).text_color(rgba(t.mark)) } else { d };
        let icon = |id: &'static str, name: &'static str, say: &'static str| self.button(id, "").aria_label(say).px(px(6.0)).tooltip(move |_, cx| cx.new(|_| crate::Tip(say.into(), t)).into()).child(crate::icon::line(name, t.ink2, 14.0));
        let said = |id: &'static str, text: &'static str, say: &'static str| self.button(id, text).aria_label(say).px(px(6.0)).tooltip(move |_, cx| cx.new(|_| crate::Tip(say.into(), t)).into());
        let top = div().flex().items_center().gap(px(2.0)).h(px(HIGH - 2.0)).px(px(6.0))
            .child(div().relative().flex_1().min_w(px(60.0)).h(px(26.0)).mx(px(6.0)).py(px(2.0)).children(empty.then(|| div().absolute().left(px(3.0)).top(px(3.0)).text_color(rgba(t.ink2)).child("이 문서에서 찾기"))).child(f.clone()))
            .child(div().flex_none().px(px(4.0)).text_size(px(13.0)).text_color(rgba(if n == 0 && !empty && !h.busy { 0xc4302bff } else { t.ink2 })).child(count))
            .child(hold(h.exact)(said("case", "Aa", "대소문자 구분")).on_click(cx.listener(|s, _, _, cx| s.option(|h| h.exact ^= true, cx))))
            .child(hold(h.word)(said("word", "단어", "단어 전체가 같을 때만")).on_click(cx.listener(|s, _, _, cx| s.option(|h| h.word ^= true, cx))))
            .child(icon("prev", "up", "이전 결과 (Shift+Enter)").on_click(cx.listener(|s, _, _, cx| s.go_hit(-1, cx))))
            .child(icon("next", "down", "다음 결과 (Enter)").on_click(cx.listener(|s, _, _, cx| s.go_hit(1, cx))))
            .children(self.can_swap().then(|| hold(h.swap)(icon("swap", "swap", if MAC { "바꾸기 (⌘⇧H)" } else { "바꾸기 (Ctrl+H)" })).on_click(cx.listener(|s, _, w, cx| if s.hunt.swap { s.hunt.swap = false; cx.notify() } else { s.open_swap(w, cx) }))))
            .child(hold(h.list)(icon("all", "list", "결과 목록")).on_click(cx.listener(|s, _, _, cx| { s.hunt.list ^= true; s.follow_list(); if s.total() > 0 { s.goto_hit(s.hit, cx) } cx.notify() })))
            .child(icon("shut", "x", "찾기 닫기 (Esc)").on_click(cx.listener(|s, _, w, cx| s.close_find(w, cx))));
        let new = h.new.as_ref().filter(|_| h.swap).map(|f| {
            f.update(cx, |f, _| f.ink = t.ink);
            let go = |id: &'static str, text: &'static str, say: &'static str| said(id, text, say).when(n == 0, |d| d.opacity(0.45));
            div().flex().items_center().gap(px(2.0)).h(px(HIGH - 8.0)).pb(px(4.0)).px(px(6.0))
                .child(div().relative().flex_1().min_w(px(60.0)).h(px(26.0)).mx(px(6.0)).py(px(2.0)).children(f.read(cx).text.is_empty().then(|| div().absolute().left(px(3.0)).top(px(3.0)).text_color(rgba(t.ink2)).child("바꿀 말"))).child(f.clone()))
                .child(go("swap-one", "바꾸기", "지금 결과를 바꾸고 다음으로 (Enter)").on_click(cx.listener(|s, _, w, cx| s.exchange(false, w, cx))))
                .child(go("swap-all", "모두 바꾸기", "찾은 것을 모두 바꾸기").on_click(cx.listener(|s, _, w, cx| s.exchange(true, w, cx))))
        });
        let d = div().absolute().top(px(TOP)).w(px(w)).h(px(high)).rounded(px(12.0)).bg(rgba(t.surface)).border_1().border_color(rgba(t.line)).shadow_lg().occlude().overflow_hidden();
        (if h.left { d.left(px(26.0)) } else { d.right(px(26.0)) }).child(top).children(new).children((h.list && n > 0).then(|| self.hit_list(high - self.top_high(), t, cx)))
            .with_animation("find-in", gpui::Animation::new(Duration::from_millis(180)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).top(px(TOP - 8.0 * (1.0 - k))))
    }

    fn hit_list(&self, high: f32, t: Theme, cx: &mut Context<Self>) -> Div {
        let (got, n) = (self.hunt.got.clone(), self.total());
        let rows = uniform_list("found", n + got.groups.len(), cx.processor(move |s, r: Range<usize>, _, cx| {
            // 보이는 줄의 글만 만든다. 그사이 결과가 줄었을 수 있다.
            let (finder, n) = (Finder::new(&s.hunt.asked), s.total());
            r.map(|i| {
                let row = div().id(("hit", i)).w_full().h(px(ROW)).flex().items_center().gap(px(8.0)).px(px(12.0)).text_size(px(13.0)).whitespace_nowrap().overflow_hidden();
                let k = match line(&got.groups, i) {
                    Err(g) => { let end = got.groups.get(g + 1).map_or(n, |g| g.1); return row.text_color(rgba(t.ink2)).child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(got.groups[g].0.clone())).child(div().flex_none().text_size(px(12.0)).child(format!("{}개", number(end.saturating_sub(got.groups[g].1) as f64)))) }
                    Ok(k) => k,
                };
                if k >= n { return row }
                let (spot, text, [a, b]) = s.quote(k, finder.as_ref());
                let on = k == s.hit;
                let bold = gpui::HighlightStyle { font_weight: Some(FontWeight::BOLD), color: Some(rgba(t.mark).into()), ..Default::default() };
                row.role(gpui::Role::Button).rounded(px(7.0)).when(on, |d| d.bg(rgba(t.pick))).when(!on, |d| d.hover(|s| s.bg(rgba(t.ink & !0xff | 0x10))))
                    .children((!spot.is_empty()).then(|| div().flex_none().min_w(px(40.0)).text_color(rgba(t.ink2)).child(spot)))
                    .child(div().flex_1().min_w_0().overflow_hidden().child(StyledText::new(text).with_highlights([(a..b, bold)])))
                    .on_click(cx.listener(move |s, _, _, cx| if k < s.total() { s.keep_word(cx); s.goto_hit(k, cx) }))
            }).collect::<Vec<_>>()
        }));
        div().h(px(high)).px(px(4.0)).pb(px(6.0)).border_t_1().border_color(rgba(t.line)).child(rows.track_scroll(&self.hunt.roll).size_full())
    }
    /// 결과 `k`의 자리와 앞뒤 문장, 찾은 글자의 자리
    fn quote(&self, k: usize, f: Option<&Finder>) -> (String, String, [usize; 2]) {
        if let Some(d) = &self.pages {
            let (text, at) = around(&d.text, self.hits[k]);
            return (d.plain.as_ref().filter(|p| !p.tail()).map_or(String::new(), |p| { let r = p.rows(); format!("{}줄", number(r.line(r.row(self.hits[k].0)) as f64 + 1.0)) }), text, at)
        }
        let [t, r, c] = self.hunt.got.cells[k];
        let Some(s) = (if t as usize == self.tab { self.sheet.as_ref() } else { self.hunt.others.get(&(t as usize)) }) else { return Default::default() };
        let (r, c) = s.base(r, c);
        let Some(v) = s.at(r, c) else { return Default::default() };
        let said = s.said(&v);
        let (text, at) = [v.text, &said].into_iter().find_map(|x| Some(around(x, f?.first(x)?))).unwrap_or_default();
        (format!("{}{}", sheet::col_name(c), r + 1), text, at)
    }

    /// 스크롤 막대 위에 결과가 있는 곳
    pub(super) fn ticks(&self) -> Option<impl IntoElement> {
        if self.hunt.got.ticks.is_empty() { return None }
        let (got, color, head) = (self.hunt.got.clone(), self.theme().mark, self.head()[1] as f32);
        Some(canvas(|_, _, _| (), move |b, _, w, _| for y in &got.ticks { w.paint_quad(fill(Bounds { origin: b.origin + point(px(0.0), b.size.height * *y), size: size(b.size.width, px(2.0)) }, rgba(color & !0xff | 0xb0))) }).absolute().right(px(3.0)).top(px(head)).bottom_0().w(px(8.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::word::tests::{keys, open};
    use gpui::{TestAppContext, VisualTestContext};

    fn ask(v: &Entity<View>, q: &str, new: &str, cx: &mut VisualTestContext) {
        v.update_in(cx, |v, w, cx| {
            v.open_swap(w, cx);
            for (f, t) in [(v.find.clone(), q), (v.hunt.new.clone(), new)] { f.unwrap().update(cx, |f, cx| { f.fill(t.into()); cx.notify() }) }
        });
        cx.run_until_parked();
    }
    fn count(v: &Entity<View>, q: &str, cx: &mut VisualTestContext) -> usize { v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.matches(q).count()) }

    #[gpui::test]
    fn words_are_replaced(cx: &mut TestAppContext) {
        for f in ["보고서.docx", "공문.hwpx", "발표연습.pptx"] {
            let (v, path, cx) = open("swap", f, cx);
            let q = if f == "발표연습.pptx" { "항목" } else { "다" };
            let was = v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.clone());
            let n = count(&v, q, cx);
            assert!(n > 1, "{f}");
            // 바꿀 말에 찾는 말이 들어 있어도 같은 자리를 또 바꾸지 않는다. 빨리 눌러도 하나씩 바뀐다.
            ask(&v, q, &format!("{q}{q}"), cx);
            v.update_in(cx, |v, w, cx| { v.exchange(false, w, cx); v.exchange(false, w, cx) });
            cx.run_until_parked();
            assert_eq!(count(&v, &q.repeat(2), cx), 2, "{f}");
            assert_eq!(v.read_with(cx, |v, _| v.hit), if n > 2 { 4 } else { 0 }, "{f}");
            for _ in 0..2 { v.update(cx, |v, cx| v.undo_word(false, cx)); cx.run_until_parked() }
            assert_eq!(v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.clone()), was, "{f}");
            ask(&v, q, "＠", cx);
            v.update_in(cx, |v, w, cx| v.exchange(true, w, cx));
            cx.run_until_parked();
            let left = count(&v, q, cx);
            assert!(count(&v, "＠", cx) == n - left && left * 4 < n, "{f} {left} {n}");
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            v.update(cx, |v, cx| v.undo_word(false, cx));
            cx.run_until_parked();
            assert_eq!(v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.clone()), was, "{f}");
            let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
            cx.run_until_parked();
            assert_eq!(count(&again, "＠", cx), n - left, "{f}");
        }
    }

    #[gpui::test]
    fn cells_are_replaced_in_every_sheet(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("betterms-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("매출.xlsx").to_string_lossy().into_owned();
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/매출.xlsx"), &path).unwrap();
        cx.set_global(Prefs::default());
        let (v, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
        let found = |cx: &mut VisualTestContext| v.read_with(cx, |v, _| (v.total(), v.hunt.got.groups.len()));
        ask(&v, "1", "7", cx);
        let was = found(cx);
        assert!(was.1 > 1, "{was:?}");
        // 하나만 바꾸면 그 칸만 바뀌고 다음 칸으로 간다.
        let at = v.read_with(cx, |v, _| (v.hit, v.hunt.got.cells[v.hit + 1]));
        v.update_in(cx, |v, w, cx| v.exchange(false, w, cx));
        cx.run_until_parked();
        assert!(found(cx).0 < was.0);
        assert_eq!(v.read_with(cx, |v, _| v.hunt.got.cells[v.hit]), at.1);
        v.update_in(cx, |v, w, cx| v.exchange(true, w, cx));
        cx.run_until_parked();
        let left = found(cx);
        assert!(left.0 * 2 < was.0, "{left:?} {was:?}");
        // 여러 시트를 바꾼 것도 한 번에 되돌린다.
        v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
        keys(cx, "ctrl-z ctrl-z");
        assert_eq!((found(cx), v.read_with(cx, |v, cx| v.unsaved(cx))), (was, false));
        keys(cx, "ctrl-y ctrl-y");
        assert_eq!(found(cx), left);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn list_rows_are_names_and_results() {
        let g = [("1쪽".into(), 0), ("3쪽".into(), 2)];
        assert_eq!((0..5).map(|i| line(&g, i)).collect::<Vec<_>>(), [Err(0), Ok(0), Ok(1), Err(1), Ok(2)]);
        assert_eq!(line(&[], 3), Ok(3));
        assert_eq!(thin(vec![0.5, 0.1, 0.50001]).len(), 2);
    }
}
