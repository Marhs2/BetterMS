//! 텍스트와 Markdown 원문 고치기. 커서와 입력기는 Word와 함께 쓴다. 고친 것은 엔진과 화면의 글에 똑같이 바로 바꾼다.

use super::edit::note;
use super::*;
use crate::cmd::combo;
use crate::page::Pos;
use serde_json::{json, Value};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// 바꿀 곳: 처음, 끝, 새 글. 앞에서부터 차례로 놓는다.
type Swap = (u32, u32, String);

/// `l`대로 바꾼 뒤 `at`이 있을 자리. `before`면 바로 그 자리에 넣은 글의 앞에 남는다.
fn after(at: u32, l: &[Swap], before: bool) -> u32 {
    let mut by = 0i64;
    for (a, b, new) in l {
        if at < *a || before && at == *a { break }
        if at < *b { return (*a as i64 + by) as u32 + new.len() as u32 }
        by += new.len() as i64 - (b - a) as i64;
    }
    (at as i64 + by) as u32
}

/// 줄의 들여쓰기와 목록 기호: (들여쓰기의 끝, 기호의 끝, 다음 줄에 이을 기호)
fn bullet(line: &str) -> Option<(usize, usize, String)> {
    let from = line.len() - line.trim_start_matches([' ', '\t']).len();
    let s = &line[from..];
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let (n, next) = if s.starts_with("> ") { (2, "> ".into()) } else if s.starts_with(['-', '*', '+']) && s[1..].starts_with(' ') {
        let task = ["[ ] ", "[x] ", "[X] "].iter().any(|t| s[2..].starts_with(t));
        (if task { 6 } else { 2 }, format!("{} {}", &s[..1], if task { "[ ] " } else { "" }))
    } else if (1..10).contains(&digits) && (s[digits..].starts_with(". ") || s[digits..].starts_with(") ")) {
        (digits + 2, format!("{}{} ", s[..digits].parse::<u64>().ok()? + 1, &s[digits..digits + 1]))
    } else { return None };
    Some((from, from + n, next))
}

/// 들여 쓰는 단위. 글에서 처음 들여 쓴 줄을 따른다.
fn unit(text: &str, tab: bool) -> String {
    let own = text.lines().take(2000).filter(|l| !l.trim().is_empty()).find_map(|l| if l.starts_with('\t') { Some("\t".into()) } else { let n = l.len() - l.trim_start_matches(' ').len(); (2..=8).contains(&n).then(|| " ".repeat(n)) });
    own.unwrap_or_else(|| if tab { "\t".into() } else { "    ".into() })
}

impl View {
    /// 텍스트 파일. Markdown을 읽기 모양으로 볼 때도 참이다.
    pub(super) fn is_text(&self) -> bool { self.pages.as_ref().is_some_and(|d| d.open.is_some() && (d.plain.is_some() || d.html.is_some())) }
    /// 지금 모습에서 글을 고칠 수 있다.
    pub(super) fn is_pad(&self) -> bool { self.is_text() && !self.ask.pretty && self.plain().is_some_and(|p| p.facts.cut.is_none()) }
    pub(super) fn is_md(&self) -> bool { self.is_text() && self.plain().is_none_or(|p| p.md) }

    // ── 고치기 ──

    /// 뒤에서 글을 쓰고 있으면 새로 베껴 고친다.
    fn pad_doc(&mut self) -> Option<&mut Doc> {
        let d = self.pages.as_mut()?;
        if Arc::get_mut(d).is_none() { *d = Arc::new(Doc { id: d.id, text: d.text.clone(), plain: d.plain.as_ref().map(Plain::twin), open: d.open.clone(), ..Doc::default() }) }
        Arc::get_mut(d)
    }
    /// 엔진이 받아들이면 화면의 글도 바꾼다. 받지 않으면 아무것도 바뀌지 않는다.
    fn pad_edit(&mut self, l: Vec<Swap>, pick: [u32; 2], join: bool, cx: &mut Context<Self>) -> bool {
        let Some((id, len)) = self.pages.as_ref().filter(|_| self.is_pad() && self.can_write()).map(|d| (d.id, d.text.len())) else { return false };
        if l.is_empty() { return true }
        let Some(v) = self.pad_ask("/api/edit", json!({ "id": id, "edits": l, "len": len, "join": join }), cx) else { return false };
        self.pad_apply(&l, cx);
        self.pad_did(&v, cx);
        self.set_caret(pick.map(|p| [0, p]), false, cx);
        self.show_pick();
        self.follow_caret();
        true
    }
    fn pad_ask(&mut self, path: &str, body: Value, cx: &mut Context<Self>) -> Option<Value> {
        match sheet::ask(path, body).and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())) { Ok(v) => Some(v), Err(e) => { cx.emit(note(e)); None } }
    }
    fn pad_did(&mut self, v: &Value, cx: &mut Context<Self>) {
        self.pin_tab(cx);
        self.edit.real = v["dirty"] == true;
        self.edit.steps = [&v["undo"], &v["redo"]].map(|n| n.as_u64().unwrap_or(0));
        self.edit.turn += 1;
        self.watch_over(cx);
        cx.notify();
    }
    fn pad_apply(&mut self, l: &[Swap], cx: &mut Context<Self>) {
        let Some(d) = self.pad_doc() else { return };
        if let [(a, b, new)] = l { d.text.replace_range(*a as usize..*b as usize, new) } else {
            let (mut o, mut from) = (String::with_capacity(d.text.len()), 0);
            for (a, b, new) in l { o += &d.text[from..*a as usize]; o += new; from = *b as usize }
            d.text = o + &d.text[from..];
        }
        let look = d.plain.as_ref().map(|p| { p.edited(&d.text, &l.iter().map(|(a, b, s)| [*a as usize, (b - a) as usize, s.len()]).collect::<Vec<_>>()); p.rows().look });
        // 뒤에서 줄을 나누던 글은 옛것이다.
        if look != Some(self.laying.0) { self.laying.0 = Look::default() }
        if self.find.as_ref().is_none_or(|f| f.read(cx).text.is_empty()) { return }
        // 다시 찾는 동안 남은 결과의 자리가 어긋나지 않게 한다.
        let mut k = 0;
        Arc::make_mut(&mut self.hits).retain_mut(|h| {
            while l.get(k).is_some_and(|s| s.1 <= h.0) { k += 1 }
            if l.get(k).is_some_and(|s| s.0 < h.1) { return false }
            // 여러 곳을 바꿨으면 다시 찾을 때까지 비워 둔다.
            if l.len() == 1 { let by = after(h.0, l, false) as i64 - h.0 as i64; *h = ((h.0 as i64 + by) as u32, (h.1 as i64 + by) as u32) }
            l.len() == 1
        });
        if self.hit >= self.hits.len() { self.hit = 0 }
        (self.hunt.asked, self.still) = (Default::default(), true);
        self.look_up(cx);
    }
    /// 고른 것을 `text`로 바꾼다.
    pub(super) fn pad_replace(&mut self, at: [Pos; 2], text: &str, join: bool, cx: &mut Context<Self>) -> bool {
        let text = text.replace('\0', "␀");
        let to = at[0][1] + text.len() as u32;
        self.pad_edit(vec![(at[0][1], at[1][1], text)], [to; 2], join, cx)
    }
    /// 찾은 곳을 바꾼다.
    pub(super) fn pad_swap(&mut self, hits: &[(u32, u32)], new: &str, cx: &mut Context<Self>) -> usize {
        let mut l: Vec<Swap> = vec![];
        for (a, b) in hits { if l.last().is_none_or(|s| s.1 <= *a) { l.push((*a, *b, new.into())) } }
        let (n, goal, one) = (l.len(), self.goal, l.len() == 1);
        let to = if one { l[0].0 + new.len() as u32 } else { after(self.text[1], &l, false) };
        if !self.pad_edit(l, [to; 2], false, cx) { return 0 }
        if !one { self.scroll_to(goal) }
        n
    }
    pub(super) fn pad_turn(&mut self, again: bool, cx: &mut Context<Self>) {
        let Some(id) = self.pages.as_ref().map(|d| d.id).filter(|_| !self.edit.moving) else { return };
        let Some(v) = self.pad_ask("/api/undo", json!({ "id": id, "again": again }), cx) else { return };
        let l: Vec<Swap> = serde_json::from_value(v["edits"].clone()).unwrap_or_default();
        if self.is_pad() {
            self.pad_apply(&l, cx);
            let (a, b) = (l.first().map_or(0, |s| s.0), l.last().map_or(0, |s| after(s.1, &l, false)));
            self.set_caret([[0, if l.len() == 1 { b } else { a }], [0, b]], false, cx);
            self.show_pick();
            self.follow_caret();
        }
        self.pad_did(&v, cx);
        if !self.is_pad() { let a = self.ask.clone(); self.flip(a, None, cx) }
    }
    /// UTF-8로 바꿔 저장했다.
    pub(super) fn pad_utf8(&mut self) {
        self.ask.encoding = None;
        for i in &mut self.about.info { if i.0 == "인코딩" { i.1 = "UTF-8".into() } }
        if let Some(p) = self.pad_doc().and_then(|d| d.plain.as_mut()) { p.facts.encoding = "UTF-8".into() }
    }

    // ── 보는 모양 바꾸기 ──

    /// 고치던 글을 잃지 않게 디스크가 아니라 엔진이 쥔 글로 모양을 바꾼다. 고친 적이 없어 엔진이 읽지 못하면 `window`가 있을 때 파일을 새로 읽는다.
    pub(super) fn flip(&mut self, ask: Ask, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let Some(old) = self.pages.clone() else { return };
        let Some(open) = old.open.clone() else { return };
        if self.is_pad() { self.stop_pen(cx); self.edit.spot = self.edit.caret.as_ref().map(|c| c.pick) }
        self.leave_caret(cx);
        self.edit.moving = true;
        let (at, was) = (self.goal[1] / self.limit()[1].max(1.0), std::mem::replace(&mut self.ask, ask.clone()));
        let (path, ts) = (self.path.clone(), cx.text_system().clone());
        let looks = [true, false].map(|code| form(code, false, self.room()[0] / if self.read.auto { 1.0 } else { self.zoom }, cx));
        let work = cx.background_spawn(async move {
            let body = sheet::ask("/api/pages", json!({ "id": open.0, "pretty": ask.pretty }))?;
            let mut d = Maker::new(ts).text(body, &path, ask.raw)?;
            d.open = Some(open);
            if let Some(p) = &d.plain { p.set(Rows::new(&d.text, looks[!p.code as usize], p.ts())) }
            Ok::<_, String>(d)
        });
        let window = window.map(|w| w.window_handle());
        self.edit.lay = cx.spawn(async move |me, cx| {
            let new = work.await;
            let _ = me.update(cx, |s, cx| {
                s.edit.moving = false;
                let d = match new { Ok(d) => d, Err(e) => {
                    let clean = !s.edit.real && s.edit.steps == [0; 2];
                    match window.filter(|_| clean) { Some(w) => { let me = cx.entity(); cx.defer(move |cx| { let _ = w.update(cx, |_, w, cx| me.update(cx, |s, cx| s.open(w, cx))); }) } None => { s.ask = was; cx.emit(note(e)) } }
                    return;
                } };
                if d.html.is_some() && old.html.is_some() { s.edit.repic.get_or_insert(old); }
                (s.pages, s.text, s.laying.0) = (Some(Arc::new(d)), [0; 2], Look::default());
                if s.read.auto { s.zoom = s.snug().unwrap_or(1.0) }
                s.forget_hits();
                s.scroll_to([0.0, at * s.limit()[1]]);
                s.scroll = s.goal;
                s.still = true;
                s.look_up(cx);
                if s.is_pad() && (s.is_md() || s.edit.spot.is_some()) {
                    let n = s.pages.as_ref().map_or(0, |d| d.text.len() as u32);
                    let top = s.plain().map_or(0, |p| { let r = p.rows(); r.at(r.over((s.goal[1] + 1.0) / s.zoom)) });
                    let to = s.edit.spot.take().unwrap_or([[0, top]; 2]).map(|p| p[1].min(n));
                    s.set_caret(to.map(|p| [0, p]), false, cx);
                    s.show_pick();
                }
                cx.notify();
            });
        });
        cx.notify();
    }
    pub(super) fn set_raw(&mut self, raw: bool, window: &mut Window, cx: &mut Context<Self>) { if raw != self.ask.raw { let a = Ask { raw, ..self.ask.clone() }; self.reask(a, window, cx) } }

    // ── 키 ──

    /// 커서 옆의 글자나 낱말. 글의 끝이면 빈 것이다.
    fn beside_pad(&self, at: u32, ahead: bool, word: bool) -> Range<u32> {
        let Some(d) = &self.pages else { return at..at };
        let (a, b) = d.text.split_at(at as usize);
        let line = if ahead { &b[..b.find('\n').unwrap_or(b.len())] } else { &a[a.rfind('\n').map_or(0, |i| i + 1)..] };
        let n = if word && !line.is_empty() {
            let mut seen = false;
            let mut stop = |c: char| { let w = c.is_alphanumeric() || c == '_'; let end = seen && !w; seen |= w; end };
            if ahead { line.char_indices().find(|c| stop(c.1)).map_or(line.len(), |c| c.0) } else { line.len() - line.char_indices().rev().find(|c| stop(c.1)).map_or(0, |c| c.0 + c.1.len_utf8()) }
        } else if line.is_empty() { !(if ahead { b } else { a }).is_empty() as usize } else {
            // 긴 줄에서도 가까운 글자만 본다.
            let near = if ahead { &line[..line.char_indices().nth(64).map_or(line.len(), |c| c.0)] } else { &line[line.char_indices().rev().nth(64).map_or(0, |c| c.0)..] };
            let mut g = near.graphemes(true);
            (if ahead { g.next() } else { g.next_back() }).map_or(0, str::len)
        } as u32;
        if ahead { at..at + n } else { at - n..at }
    }
    /// 화면의 줄로 `by`만큼 위아래로 간다.
    fn climb_pad(&mut self, by: i64, more: bool, cx: &mut Context<Self>) {
        let (Some(d), Some(c)) = (self.pages.clone(), &self.edit.caret) else { return };
        let Some(p) = &d.plain else { return };
        let (s, r) = (Sight { scroll: self.goal, ..self.sight() }, p.rows());
        let (row, last) = (p.row(self.text[1], c.tail) as i64, r.count() as i64 - 1);
        let keep = c.x.unwrap_or_else(|| (p.caret(&d.text, s, self.text[1], c.tail)[0] + s.scroll[0]) / s.zoom);
        let to = (row + by).clamp(0, last);
        if to == row { return self.line_edge(by > 0, more, cx) }
        let (at, tail) = p.hit_row(&d.text, s, keep * s.zoom - s.scroll[0], to as usize);
        self.go([0, at], tail, more, cx);
        if let Some(c) = &mut self.edit.caret { c.x = Some(keep) }
        if by.abs() > 1 { self.scroll_to([self.goal[0], self.goal[1] + (to - row) as f64 * r.look.high() as f64 * s.zoom]) }
    }
    /// 글을 고치는 동안의 키. 받았으면 참
    pub(super) fn pad_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let press = combo(&e.keystroke);
        let own = self.pad_commands(&cx.entity()).into_iter().find(|c| c.own && c.takes(&press));
        let run = |c: Cmd, window: &mut Window, cx: &mut Context<Self>| { if let Some(f) = c.run.filter(|_| !c.off) { window.defer(cx, move |w, cx| f(w, cx)) } cx.stop_propagation(); true };
        let Some(c) = self.edit.caret.as_ref().filter(|_| self.is_pad()) else {
            return own.filter(|c| ["되돌리기", "다시 하기"].contains(&&*c.name)).is_some_and(|c| run(c, window, cx));
        };
        let (a, b, at) = (c.pick[0][1].min(c.pick[1][1]), c.pick[0][1].max(c.pick[1][1]), c.pick[1][1]);
        let (k, m) = (e.keystroke.key.as_str(), e.keystroke.modifiers);
        let word = if MAC { m.alt } else { m.control };
        let k = match k { "left" if MAC && m.platform => "home", "right" if MAC && m.platform => "end", "up" if MAC && m.platform => "top", "down" if MAC && m.platform => "bottom", "home" if ctrl(m) => "top", "end" if ctrl(m) => "bottom", k => k };
        if let Some(c) = own { return run(c, window, cx) }
        let named = matches!(k, "left" | "right" | "up" | "down" | "home" | "end" | "top" | "bottom" | "pageup" | "pagedown" | "backspace" | "delete" | "enter" | "tab");
        if (matches!(k, "left" | "right") && m.alt && !MAC) || matches!(k, "pageup" | "pagedown") && ctrl(m) || k == "tab" && (ctrl(m) || m.control) { return false }
        // 나머지는 글자라 입력기가 받는다. 다른 단축키는 창이 받는다.
        if !named && !(ctrl(m) && matches!(k, "a" | "c")) { return !ctrl(m) || e.keystroke.key_char.is_some() && m.alt }
        cx.stop_propagation();
        if self.edit.moving { return true }
        self.stop_pen(cx);
        let page = ((self.room()[1] - 60.0) / self.zoom / self.plain().map_or(20.0, |p| p.rows().look.high() as f64)).max(1.0) as i64;
        match k {
            "a" if ctrl(m) => { let n = self.pages.as_ref().map_or(0, |d| d.text.len() as u32); self.set_caret([[0, 0], [0, n]], false, cx); self.show_pick() }
            "c" if ctrl(m) => self.copy_text(cx),
            // 고른 것이 있으면 먼저 그 끝으로 간다.
            "left" | "right" if !m.shift && a < b => self.go([0, if k == "right" { b } else { a }], false, false, cx),
            "left" | "right" => { let r = self.beside_pad(at, k == "right", word); self.go([0, if k == "right" { r.end } else { r.start }], false, m.shift, cx) }
            "backspace" | "delete" if a < b => self.erase([[0, a], [0, b]], false, false, cx),
            "backspace" | "delete" => { let r = self.beside_pad(at, k == "delete", word); if !r.is_empty() { self.erase([[0, r.start], [0, r.end]], true, false, cx) } }
            "enter" => self.enter_pad(a, b, m.shift, cx),
            "tab" => self.tab_pad(a, b, m.shift, cx),
            "top" | "bottom" => { let n = self.pages.as_ref().map_or(0, |d| d.text.len() as u32); self.go([0, if k == "top" { 0 } else { n }], false, m.shift, cx) }
            "home" | "end" => self.line_edge(k == "end", m.shift, cx),
            "up" | "down" => self.climb_pad(if k == "up" { -1 } else { 1 }, m.shift, cx),
            _ => self.climb_pad(if k == "pageup" { -page } else { page }, m.shift, cx),
        }
        true
    }
    /// 앞줄과 같은 만큼 들여 쓴다. Markdown의 목록은 기호까지 잇고, 빈 항목에서는 목록을 끝낸다.
    fn enter_pad(&mut self, a: u32, b: u32, bare: bool, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let [from, end] = d.para(a);
        let line = &d.text[from as usize..end as usize];
        let before = &d.text[from as usize..a as usize];
        if let Some((i, n, next)) = bullet(line).filter(|l| self.is_md() && !bare && before.len() >= l.1) {
            if a == b && line[n..].trim().is_empty() { self.pad_edit(vec![(from + i as u32, end, String::new())], [from + i as u32; 2], false, cx); return }
            self.pad_replace([[0, a], [0, b]], &format!("\n{}{next}", &line[..i]), false, cx);
            return;
        }
        let deep = &before[..before.len() - before.trim_start_matches([' ', '\t']).len()];
        self.pad_replace([[0, a], [0, b]], &format!("\n{deep}"), false, cx);
    }
    fn tab_pad(&mut self, a: u32, b: u32, back: bool, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let unit = unit(&d.text, self.plain().is_some_and(|p| !p.code && !p.md));
        let [from, end] = d.para(a);
        let listed = self.is_md() && bullet(&d.text[from as usize..end as usize]).is_some();
        if !back && b <= end && !listed {
            // 빈칸으로 들여 쓰는 글에서는 다음 칸까지 채운다.
            let n = d.text[from as usize..a as usize].chars().count() % unit.len();
            let t = if unit == "\t" { unit } else { " ".repeat(unit.len() - n) };
            self.pad_replace([[0, a], [0, b]], &t, false, cx);
            return;
        }
        self.each_line(cx, |_, l| {
            if !back { return (!l.trim().is_empty()).then(|| (0..0, unit.clone())) }
            let n = if l.starts_with('\t') { 1 } else { l.bytes().take(unit.len().max(2)).take_while(|c| *c == b' ').count() };
            (n > 0).then(|| (0..n, String::new()))
        });
    }

    // ── Markdown ──

    /// 고른 줄마다 바꿀 것을 묻는다. 자리는 줄의 처음부터 센다.
    fn each_line(&mut self, cx: &mut Context<Self>, mut f: impl FnMut(usize, &str) -> Option<(Range<usize>, String)>) {
        let (Some(d), Some(c)) = (self.pages.clone(), &self.edit.caret) else { return };
        let (pick, [a, b]) = (c.pick.map(|p| p[1]), self.picked_text());
        let mut l: Vec<Swap> = vec![];
        let (mut at, mut i) = (d.para(a)[0], 0);
        // 다음 줄의 처음까지 골랐으면 그 줄은 빼고 본다.
        while at < b || i == 0 {
            let end = d.para(at)[1];
            if let Some((r, new)) = f(i, &d.text[at as usize..end as usize]) { l.push((at + r.start as u32, at + r.end as u32, new)) }
            (at, i) = (end + 1, i + 1);
        }
        let to = pick.map(|p| after(p, &l, a < b && p == a));
        self.pad_edit(l, to, false, cx);
    }
    fn picked_lines(&self) -> Vec<String> {
        let (Some(d), [a, b]) = (&self.pages, self.picked_text()) else { return vec![] };
        let from = d.para(a)[0];
        let end = if b > a && d.text[..b as usize].ends_with('\n') { b - 1 } else { d.para(b)[1] };
        d.text[from as usize..end.max(from) as usize].split('\n').map(String::from).collect()
    }
    /// 고른 줄의 제목 단계를 바꾼다. 이미 그 단계면 본문으로 돌린다.
    fn heading(&mut self, n: usize, cx: &mut Context<Self>) {
        let level = |l: &str| { let n = l.bytes().take_while(|c| *c == b'#').count(); if (1..7).contains(&n) && l[n..].starts_with(' ') { n } else { 0 } };
        let n = if self.picked_lines().iter().filter(|l| !l.trim().is_empty()).all(|l| level(l) == n) && !self.picked_lines().iter().all(|l| l.trim().is_empty()) { 0 } else { n };
        let one = self.picked_lines().len() < 2;
        self.each_line(cx, |_, l| {
            let old = level(l);
            (old != n && (one || !l.trim().is_empty())).then(|| (0..if old > 0 { old + 1 } else { 0 }, if n > 0 { "#".repeat(n) + " " } else { String::new() }))
        });
    }
    /// 고른 줄을 목록으로 바꾼다. 이미 그런 목록이면 푼다.
    fn listing(&mut self, number: bool, cx: &mut Context<Self>) {
        let is = |l: &str| bullet(l).filter(|b| !l[b.0..].starts_with('>')).map(|b| l[b.0..].starts_with(|c: char| c.is_ascii_digit()));
        let l = self.picked_lines();
        let one = l.len() < 2;
        let off = l.iter().any(|l| is(l).is_some()) && l.iter().filter(|l| !l.trim().is_empty()).all(|l| is(l) == Some(number));
        let mut n = 0;
        self.each_line(cx, |_, l| {
            if l.trim().is_empty() && !one { return None }
            n += 1;
            let deep = l.len() - l.trim_start_matches([' ', '\t']).len();
            let end = if is(l).is_some() { bullet(l).map_or(deep, |b| b.1) } else { deep };
            Some((deep..end, if off { String::new() } else if number { format!("{n}. ") } else { "- ".into() }))
        });
    }
    /// 고른 글이나 커서가 있는 낱말을 `mark`로 감싸거나 푼다.
    fn hug(&mut self, mark: &str, cx: &mut Context<Self>) {
        let (Some(d), [a, b]) = (self.pages.clone(), self.picked_text()) else { return };
        let (t, n, none) = (&d.text, mark.len() as u32, a == b);
        // 별 하나와 둘은 겹쳐 쓴다.
        let on = |left: &str, right: &str| if mark.starts_with('*') { let k = left.bytes().rev().take_while(|c| *c == b'*').count().min(right.bytes().take_while(|c| *c == b'*').count()); if n == 1 { k == 1 || k == 3 } else { k >= 2 } } else { left.ends_with(mark) && right.starts_with(mark) };
        let [x, y] = if none { d.word(a) } else { [a, b] };
        let (left, inner, right) = (&t[..x as usize], &t[x as usize..y as usize], &t[y as usize..]);
        let edge = |s: &str, end: bool| { let k = s.bytes().take_while(|c| *c == b'*' || *c == b'`').count(); let e = s.len() - s.bytes().rev().take_while(|c| *c == b'*' || *c == b'`').count(); if end { s[e..].to_string() } else { s[..k].to_string() } };
        let l: Vec<Swap> = if on(left, right) { vec![(x - n, x, String::new()), (y, y + n, String::new())] }
            else if !none && inner.len() > 2 * mark.len() && on(&edge(inner, false), &edge(inner, true)) { vec![(x, x + n, String::new()), (y - n, y, String::new())] }
            else if x == y { vec![(x, y, mark.repeat(2))] } else { vec![(x, x, mark.into()), (y, y, mark.into())] };
        let to = if l.len() == 1 { [a + n; 2] } else if none { [after(a, &l, a == y && a != x); 2] } else { [after(a, &l, false), after(b, &l, true)] };
        self.pad_edit(l, to, false, cx);
    }
    fn code(&mut self, cx: &mut Context<Self>) {
        let (Some(d), [a, b]) = (self.pages.clone(), self.picked_text()) else { return };
        if !d.text[a as usize..b as usize].contains('\n') { return self.hug("`", cx) }
        let from = d.para(a)[0];
        let end = if d.text[..b as usize].ends_with('\n') { b - 1 } else { d.para(b)[1] };
        self.pad_edit(vec![(from, from, "```\n".into()), (end, end, "\n```".into())], [from + 4, end + 4], false, cx);
    }
    fn link_pad(&mut self, cx: &mut Context<Self>) {
        let (Some(d), [a, b]) = (self.pages.clone(), self.picked_text()) else { return };
        let t = &d.text[a as usize..b as usize];
        let url = t.starts_with("http://") || t.starts_with("https://");
        let (new, to) = if url || t.is_empty() { (format!("[]({t})"), a + 1) } else { (format!("[{t}]()"), b + 3) };
        self.pad_edit(vec![(a, b, new)], [to; 2], false, cx);
    }

    // ── 명령 ──

    pub(super) fn pad_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        if !self.is_text() { return vec![] }
        let (on, some) = (self.writing(), self.writing() && self.text[0] != self.text[1]);
        let mut l = vec![
            Cmd::new("되돌리기", "Ctrl+Z", act(me, |s, _, cx| s.undo_word(false, cx))).of("고치기").off(self.edit.steps[0] == 0),
            Cmd::new("다시 하기", if MAC { "Ctrl+Shift+Z Ctrl+Y" } else { "Ctrl+Y Ctrl+Shift+Z" }, act(me, |s, _, cx| s.undo_word(true, cx))).of("고치기").off(self.edit.steps[1] == 0),
        ];
        if self.is_pad() {
            l.push(Cmd::new("잘라내기", "Ctrl+X", act(me, |s, _, cx| s.cut_text(cx))).of("고치기").off(!some));
            l.push(Cmd::new("붙여넣기", "Ctrl+V", act(me, |s, _, cx| s.paste_text(true, cx))).of("고치기").off(!on));
        }
        if self.is_pad() && self.is_md() {
            let md = |name: &'static str, key: &'static str, f: fn(&mut View, &mut Context<View>)| Cmd::new(name, key, act(me, move |s, _, cx| f(s, cx))).of("Markdown").off(!on);
            l.extend([
                md("굵게", "Ctrl+B", |s, cx| s.hug("**", cx)), md("기울임꼴", "Ctrl+I", |s, cx| s.hug("*", cx)), md("코드", "Ctrl+E", |s, cx| s.code(cx)), md("링크 넣기", "Ctrl+Shift+K", |s, cx| s.link_pad(cx)),
                md("글머리 목록", "Ctrl+Shift+L", |s, cx| s.listing(false, cx)), md("번호 목록", "", |s, cx| s.listing(true, cx)),
                md("제목 1", "Ctrl+Alt+1", |s, cx| s.heading(1, cx)), md("제목 2", "Ctrl+Alt+2", |s, cx| s.heading(2, cx)), md("제목 3", "Ctrl+Alt+3", |s, cx| s.heading(3, cx)), md("본문", "Ctrl+Alt+0", |s, cx| s.heading(0, cx)),
            ]);
        }
        if self.is_md() { l.push(Cmd::new("서식 도구 줄", "", Rc::new(|_, cx| crate::prefs::change(cx, |p| p.tools = !p.tools))).of("Markdown").on(self.tools)) }
        for c in &mut l { c.own = !c.key.is_empty() }
        l.extend(self.save_commands(me));
        l
    }
    /// 오른쪽으로 누르면 뜨는 것
    pub(super) fn pad_menu(&mut self, p: [f64; 2], cx: &mut Context<Self>) -> Vec<Cmd> {
        let Some(d) = self.pages.clone() else { return vec![] };
        let [a, b] = self.picked_text();
        // 고르지 않은 곳을 누르면 커서를 그리로 옮긴다.
        if let Some((at, tail)) = d.aim(self.sight(), p).filter(|(at, _)| !(a..b).contains(at)) { self.text = [at, at]; self.aimed(tail, cx) }
        let me = cx.entity();
        let mut l: Vec<Cmd> = self.pad_commands(&me).into_iter().filter(|c| ["잘라내기", "붙여넣기", "링크 넣기"].contains(&&*c.name)).collect();
        l.insert(1, Cmd::new("복사", "Ctrl+C", act(&me, |s, _, cx| s.copy_text(cx))).off(self.text[0] == self.text[1]));
        l
    }
}

#[cfg(test)]
mod tests {
    use super::super::word::tests::keys;
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn open<'a>(name: &str, bytes: &[u8], cx: &'a mut TestAppContext) -> (Entity<View>, String, &'a mut VisualTestContext) {
        let dir = std::env::temp_dir().join(format!("betterms-pad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name).to_string_lossy().into_owned();
        std::fs::write(&path, bytes).unwrap();
        if !cx.has_global::<Prefs>() { cx.set_global(Prefs::default()) }
        let p = path.clone();
        let (v, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| { assert!(v.is_text(), "{:?}", v.fail.as_ref().map(|f| f.text.clone())); v.focus.focus(w, cx) });
        (v, path, cx)
    }
    fn at(v: &Entity<View>, a: u32, b: u32, cx: &mut VisualTestContext) { v.update_in(cx, |v, w, cx| { v.set_caret([[0, a], [0, b]], false, cx); v.show_pick(); v.focus.focus(w, cx) }); cx.run_until_parked() }
    /// 화면의 글과 고른 자리. 엔진의 글, 새로 나눈 줄과 같은지도 본다.
    fn now(v: &Entity<View>, cx: &mut VisualTestContext) -> (String, [u32; 2]) {
        cx.run_until_parked();
        v.read_with(cx, |v, _| {
            let d = v.pages.as_ref().unwrap();
            let e: Value = serde_json::from_slice(&sheet::ask("/api/pages", json!({ "id": d.id })).unwrap()).unwrap();
            assert_eq!(e["text"].as_str(), Some(&*d.text));
            if let Some(p) = &d.plain { let (r, n) = (p.rows(), Rows::new(&d.text, p.rows().look, p.ts())); assert_eq!((r.count(), r.lines, (0..r.count()).map(|i| r.at(i)).collect::<Vec<_>>()), (n.count(), n.lines, (0..n.count()).map(|i| n.at(i)).collect())) }
            (d.text.clone(), v.text)
        })
    }
    fn flip(v: &Entity<View>, cx: &mut VisualTestContext) { v.update_in(cx, |v, w, cx| { let raw = !v.ask.raw; v.set_raw(raw, w, cx) }); cx.run_until_parked() }
    fn save(v: &Entity<View>, cx: &mut VisualTestContext) { v.update_in(cx, |v, w, cx| v.save(None, w, cx)); cx.run_until_parked() }

    #[gpui::test]
    fn types_moves_and_saves(cx: &mut TestAppContext) {
        let wide = |s: &str| format!("\u{feff}{s}").encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let (v, path, cx) = open("글.txt", &wide("첫 줄\r\n  둘째 줄\r\n셋째\r\n"), cx);
        // 누르기 전에는 읽는 화면이라 글자를 쳐도 들어가지 않는다.
        cx.simulate_input("가");
        assert_eq!(now(&v, cx).0, "첫 줄\n  둘째 줄\n셋째\n");
        at(&v, 17, 17, cx);
        cx.simulate_input("가나");
        keys(cx, "enter");
        cx.simulate_input("다");
        assert_eq!(now(&v, cx).0, "첫 줄\n  둘째 가나\n  다줄\n셋째\n");
        keys(cx, "ctrl-z ctrl-z ctrl-z");
        assert_eq!((now(&v, cx).0.as_str(), v.read_with(cx, |v, cx| v.unsaved(cx))), ("첫 줄\n  둘째 줄\n셋째\n", false));
        keys(cx, "ctrl-y ctrl-y ctrl-y");
        save(&v, cx);
        assert_eq!(std::fs::read(&path).unwrap(), wide("첫 줄\r\n  둘째 가나\r\n  다줄\r\n셋째\r\n"));
        assert!(!v.read_with(cx, |v, cx| v.unsaved(cx)));
        // 움직이기와 고르기
        keys(cx, "ctrl-home");
        assert_eq!(now(&v, cx).1, [0, 0]);
        keys(cx, "end shift-home");
        assert_eq!(now(&v, cx).1, [7, 0]);
        keys(cx, "ctrl-right ctrl-left ctrl-left ctrl-right ctrl-right");
        assert_eq!(now(&v, cx).1, [7, 7]);
        keys(cx, "right down shift-ctrl-end");
        assert_eq!(now(&v, cx).1[1], now(&v, cx).0.len() as u32);
        keys(cx, "ctrl-x");
        assert_eq!(now(&v, cx).0, "첫 줄\n  둘째 가나\n");
        keys(cx, "ctrl-v ctrl-a ctrl-c right ctrl-v");
        assert_eq!(now(&v, cx).0, "첫 줄\n  둘째 가나\n  다줄\n셋째\n".repeat(2));
        keys(cx, "ctrl-a delete");
        assert_eq!(now(&v, cx).0, "");
        cx.simulate_input("새 글");
        keys(cx, "ctrl-backspace backspace");
        assert_eq!(now(&v, cx).0, "새");
        // 여러 줄을 들이고 내어 쓴다. 한 번에 되돌려진다.
        keys(cx, "ctrl-a backspace");
        cx.simulate_input("a");
        keys(cx, "enter"); cx.simulate_input("b"); keys(cx, "enter"); cx.simulate_input("c");
        keys(cx, "shift-up shift-up tab");
        assert_eq!(now(&v, cx), ("\ta\n\tb\n\tc".into(), [8, 2]));
        keys(cx, "shift-tab ctrl-z ctrl-z");
        assert_eq!(now(&v, cx).0, "a\nb\nc");
    }

    #[gpui::test]
    fn hangul_and_letters_outside_the_encoding(cx: &mut TestAppContext) {
        let (v, path, cx) = open("조합.txt", b"\xb0\xa1\xb3\xaa", cx);
        at(&v, 3, 3, cx);
        let pen = v.read_with(cx, |v, _| v.edit.pen.clone());
        let say = |t: &str, open: bool, cx: &mut VisualTestContext| { pen.update_in(cx, |p, w, cx| { use gpui::EntityInputHandler; if open { p.replace_and_mark_text_in_range(None, t, None, w, cx) } else { p.replace_text_in_range(None, t, w, cx) } }); cx.run_until_parked() };
        for (t, open) in [("ㅎ", true), ("하", true), ("한", true), ("한", false), ("ㄱ", true), ("글", true)] { say(t, open, cx) }
        assert_eq!(now(&v, cx).0, "가한글나");
        // 조합하던 글자는 움직이면 그대로 끝난다.
        keys(cx, "right");
        say("😀", false, cx);
        assert_eq!(now(&v, cx).0, "가한글나😀");
        let asked: Rc<RefCell<Vec<Cmd>>> = Rc::default();
        let a = asked.clone();
        cx.update(|_, cx| cx.subscribe(&v, move |_, e, _| if let Say::Sure(_, _, l) = e { *a.borrow_mut() = l.clone() }).detach());
        save(&v, cx);
        assert_eq!(std::fs::read(&path).unwrap(), b"\xb0\xa1\xb3\xaa");
        let run = asked.borrow_mut().pop().unwrap().run.unwrap();
        cx.update(|w, cx| run(w, cx));
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "가한글나😀");
        assert_eq!(v.read_with(cx, |v, cx| (v.unsaved(cx), v.plain().unwrap().facts.encoding.clone())), (false, "UTF-8".into()));
        keys(cx, "ctrl-z ctrl-z");
        assert_eq!(now(&v, cx).0, "가나");
    }

    #[gpui::test]
    fn finds_and_replaces(cx: &mut TestAppContext) {
        let (v, _, cx) = open("찾기.log", "다 가다 나다\n다\n".as_bytes(), cx);
        v.update_in(cx, |v, w, cx| {
            v.open_swap(w, cx);
            for (f, t) in [(v.find.clone(), "다"), (v.hunt.new.clone(), "다다")] { f.unwrap().update(cx, |f, cx| { f.fill(t.into()); cx.notify() }) }
        });
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| { v.exchange(false, w, cx); v.exchange(false, w, cx) });
        assert_eq!(now(&v, cx).0, "다다 가다다 나다\n다\n");
        v.update_in(cx, |v, w, cx| v.exchange(true, w, cx));
        assert_eq!(now(&v, cx).0, "다다다다 가다다다다 나다다\n다다\n");
        assert_eq!(v.read_with(cx, |v, _| v.hits.len()), 12);
        for _ in 0..3 { v.update(cx, |v, cx| v.undo_word(false, cx)) }
        assert_eq!((now(&v, cx).0.as_str(), v.read_with(cx, |v, _| v.hits.len())), ("다 가다 나다\n다\n", 4));
    }

    #[gpui::test]
    fn markdown_goes_back_and_forth(cx: &mut TestAppContext) {
        let (v, path, cx) = open("글.md", "# 제목\n\n본문 글\n".as_bytes(), cx);
        assert!(v.read_with(cx, |v, _| !v.is_pad() && v.is_md()));
        flip(&v, cx);
        assert!(v.read_with(cx, |v, _| v.is_pad() && v.writing()));
        let t = "# 제목\n\n본문 글\n";
        let end = t.len() as u32 - 1;
        at(&v, end, end, cx);
        keys(cx, "ctrl-b");
        assert_eq!(now(&v, cx).0, "# 제목\n\n본문 **글**\n");
        keys(cx, "ctrl-i");
        assert_eq!(now(&v, cx).0, "# 제목\n\n본문 ***글***\n");
        keys(cx, "ctrl-b ctrl-i");
        assert_eq!(now(&v, cx), (t.into(), [end; 2]));
        // 목록은 이어지고, 빈 항목에서 끝난다.
        keys(cx, "ctrl-shift-l enter");
        cx.simulate_input("둘");
        keys(cx, "enter enter");
        cx.simulate_input("끝");
        assert_eq!(now(&v, cx).0, "# 제목\n\n- 본문 글\n- 둘\n끝\n");
        keys(cx, "ctrl-alt-2");
        assert_eq!(now(&v, cx).0, "# 제목\n\n- 본문 글\n- 둘\n## 끝\n");
        keys(cx, "ctrl-alt-2 shift-home ctrl-shift-k");
        cx.simulate_input("https://a.kr");
        assert_eq!(now(&v, cx).0, "# 제목\n\n- 본문 글\n- 둘\n[끝](https://a.kr)\n");
        // 읽기 모양에도 저장하지 않은 글이 보이고, 되돌리기와 저장이 된다.
        flip(&v, cx);
        assert!(v.read_with(cx, |v, _| v.plain().is_none() && v.pages.as_ref().unwrap().text.contains("둘") && !v.pages.as_ref().unwrap().text.contains("a.kr")));
        keys(cx, "ctrl-z");
        assert!(v.read_with(cx, |v, _| v.plain().is_none() && v.pages.as_ref().unwrap().text.contains("끝")));
        save(&v, cx);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# 제목\n\n- 본문 글\n- 둘\n[끝]()\n");
        flip(&v, cx);
        assert!(now(&v, cx).0.ends_with("[끝]()\n") && v.read_with(cx, |v, _| v.writing()));
        // 여러 줄: 번호, 코드
        at(&v, 0, now(&v, cx).0.len() as u32, cx);
        v.update(cx, |v, cx| v.listing(true, cx));
        assert_eq!(now(&v, cx).0, "1. # 제목\n\n2. 본문 글\n3. 둘\n4. [끝]()\n");
        v.update(cx, |v, cx| v.listing(true, cx));
        assert_eq!(now(&v, cx).0, "# 제목\n\n본문 글\n둘\n[끝]()\n");
        v.update(cx, |v, cx| v.code(cx));
        assert_eq!(now(&v, cx).0, "```\n# 제목\n\n본문 글\n둘\n[끝]()\n```\n");
    }

    #[gpui::test]
    fn new_files_drafts_and_changes_outside(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("betterms-pad-kept-{}", std::process::id()));
        cx.set_global(crate::draft::Drafts::at(dir.clone()).unwrap());
        cx.set_global(Prefs::default());
        for ext in ["txt", "md"] {
            let (v, cx) = cx.add_window_view(|w, cx| View::new(format!("새 문서.{ext}"), None, false, w, cx));
            cx.run_until_parked();
            v.update_in(cx, |v, w, cx| { assert!(v.is_pad() && v.writing() && v.tells(cx).is_empty()); v.focus.focus(w, cx) });
            cx.simulate_input("글");
            assert_eq!(now(&v, cx).0, "글");
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            // 텍스트끼리는 확장자를 바꿔 저장할 수 있다.
            let to = dir.join(format!("{ext}에서.{}", if ext == "txt" { "md" } else { "txt" }));
            let p = to.clone();
            cx.simulate_new_path_selection(move |_| Some(p));
            cx.run_until_parked();
            assert_eq!(std::fs::read_to_string(&to).unwrap(), "글");
            assert_eq!(v.read_with(cx, |v, cx| (v.is_pad(), v.plain().unwrap().md, v.unsaved(cx))), (true, ext == "txt", false));
            keys(cx, "ctrl-z");
            assert_eq!(now(&v, cx).0, "");
            v.update(cx, |v, cx| v.forsake(cx));
        }
        let (v, path, cx) = open("초안.xml", b"<a>\r\n</a>\r\n", cx);
        at(&v, 4, 4, cx);
        cx.simulate_input("<b/>");
        cx.executor().advance_clock(Duration::from_secs(16));
        cx.run_until_parked();
        let l = cx.read(|cx| cx.global::<crate::draft::Drafts>().left());
        assert_eq!((l.len(), &l[0].path), (1, &path));
        let d = l[0].clone();
        let (b, cx) = cx.add_window_view(|w, cx| View::with(d.path.clone(), Some(d), None, false, w, cx));
        assert_eq!(now(&b, cx).0, "<a>\n<b/></a>\n");
        assert!(b.read_with(cx, |v, cx| v.unsaved(cx) && v.is_pad()));
        save(&b, cx);
        assert_eq!(std::fs::read(&path).unwrap(), b"<a>\r\n<b/></a>\r\n");
        // 밖에서 덧붙은 글은 고친 적이 있어도 읽어 온다.
        std::fs::write(&path, "<a>\r\n<b/></a>\r\n<!-- 끝 -->").unwrap();
        b.update_in(cx, |v, w, cx| assert!(v.grow(w, cx)));
        assert_eq!(now(&b, cx).0, "<a>\n<b/></a>\n<!-- 끝 -->");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
