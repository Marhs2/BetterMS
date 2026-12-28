//! PDF의 메모와 표시: 누르고 고르기, 옆 목록, 더하고 고치고 지우기

use super::edit::note;
use super::read::when;
use super::*;
use crate::page::pdf::ink::{self, dye, Do, Kind, Mark, ICON};
use crate::sheet::Said;
use serde_json::{json, Value};
use std::ops::Range;

/// 형광펜의 이름과 색
pub(super) const INKS: [(&str, &str, [u8; 3]); 4] = [
    ("형광펜 노랑", "형광펜 노랑 (Ctrl+Shift+H)", [255, 235, 59]), ("형광펜 초록", "형광펜 초록", [165, 232, 135]), ("형광펜 파랑", "형광펜 파랑", [154, 213, 255]), ("형광펜 분홍", "형광펜 분홍", [255, 179, 209]),
];
const RED: [u8; 3] = [217, 48, 37];
/// 목록에 한 번에 보일 수
// shortcut: 더 많으면 뒤의 것은 쪽에서 눌러 본다. 그런 문서가 흔하면 보이는 줄만 만드는 목록으로 바꾼다.
const SHOWN: usize = 400;

#[derive(Default)]
pub struct Ink {
    /// 고른 것의 차례
    pub(super) pick: Option<usize>,
    /// 옆 목록을 열었다.
    pub(super) list: bool,
    /// 메모를 붙일 자리를 누르기를 기다린다.
    aim: bool,
    /// 서명이 있는 문서라고 알렸다.
    pub(super) warned: bool,
}

fn name(k: Kind) -> &'static str { match k { Kind::Light => "형광펜", Kind::Under => "밑줄", Kind::Strike => "취소선", Kind::Note => "메모", Kind::Text => "적은 글", Kind::Other => "그린 표시" } }

impl View {
    pub(super) fn is_pdf(&self) -> bool { self.pages.as_ref().is_some_and(|d| d.pdf.is_some()) }
    fn picked_mark(&self) -> Option<(usize, &Mark)> { let i = self.read.ink.pick?; Some((i, self.pages.as_ref()?.marks.get(i)?)) }
    /// 화면 자리에 있는 표시. 겹쳤으면 작은 것이다.
    fn mark_at(&self, d: &Doc, p: [f64; 2]) -> Option<usize> {
        let (page, [x, y]) = d.over(self.sight(), p)?;
        let on = |r: &[f32; 4]| x >= r[0] - 1.0 && x <= r[2] + 1.0 && y >= r[1] - 1.0 && y <= r[3] + 1.0;
        let area = |m: &Mark| (m.at[2] - m.at[0]) * (m.at[3] - m.at[1]);
        d.marks.iter().enumerate().filter(|(_, m)| m.page == page && m.quads.iter().any(on)).min_by(|a, b| area(a.1).total_cmp(&area(b.1))).map(|m| m.0)
    }
    /// 쪽을 눌렀다. 자리를 기다리던 메모를 붙이거나 표시를 고른다.
    pub(super) fn tap_ink(&mut self, d: &Doc, p: [f64; 2], cx: &mut Context<Self>) {
        if std::mem::take(&mut self.read.ink.aim) { return self.ink_memo_at(p, cx) }
        self.read.ink.pick = self.mark_at(d, p);
        if self.picked_mark().is_some_and(|(_, m)| !m.said.2.is_empty() || !m.replies.is_empty()) { self.read.ink.list = true }
        cx.notify();
    }
    pub(super) fn aiming(&self) -> bool { self.read.ink.aim }
    pub(super) fn drop_ink(&mut self, cx: &mut Context<Self>) -> bool {
        let had = std::mem::take(&mut self.read.ink.aim) | self.read.ink.pick.take().is_some();
        if had { cx.notify() }
        had
    }
    /// 가리킨 표시에 적힌 말
    pub(super) fn ink_tip(&self, d: &Doc, p: [f64; 2]) -> Option<(Range<u32>, String)> {
        if self.read.ink.list { return None }
        let i = self.mark_at(d, p)?;
        let one = |(who, at, text): &ink::Word| { let head = [who.clone(), at.as_deref().map(when).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "); if head.is_empty() { text.clone() } else { format!("{head}\n{text}") } };
        let m = &d.marks[i];
        let l: Vec<String> = [&m.said].into_iter().chain(&m.replies).filter(|w| !w.2.is_empty()).map(one).collect();
        // 링크와 글자에 붙은 말과 겹치지 않는 번호를 붙인다.
        let n = u32::MAX - 1_000_000_000 + i as u32;
        (!l.is_empty()).then(|| (n..n, l.join("\n\n").chars().take(600).collect()))
    }
    /// 쪽의 그 자리가 보이게 한다.
    fn show_mark(&mut self, d: &Doc, m: &Mark, cx: &mut Context<Self>) {
        let (top, tall, room) = ((d.pages[m.page].y + m.at[1]) as f64 * self.zoom, (m.at[3] - m.at[1]) as f64 * self.zoom, self.room()[1]);
        if top < self.goal[1] + 30.0 || top + tall.min(room / 2.0) > self.goal[1] + room - 30.0 { self.hop([self.goal[0], top - room * 0.35], cx) }
        cx.notify();
    }
    fn pick_mark(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let Some(m) = d.marks.get(i) else { return };
        self.read.ink.pick = Some(i);
        self.show_mark(&d, m, cx);
    }
    /// 읽는 차례
    fn ink_order(d: &Doc) -> Vec<usize> {
        let mut l: Vec<usize> = (0..d.marks.len()).collect();
        l.sort_by(|a, b| { let k = |i: &usize| { let m = &d.marks[*i]; (m.page, m.at[1], m.at[0]) }; k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal) });
        l
    }
    fn step_ink(&mut self, by: i64, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let l = Self::ink_order(&d);
        if l.is_empty() { return cx.emit(note("이 문서에는 메모와 표시가 없습니다")) }
        let (now, n) = (self.read.ink.pick.and_then(|p| l.iter().position(|i| *i == p)), l.len() as i64);
        self.read.ink.list = true;
        self.pick_mark(l[now.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as i64 + by).clamp(0, n - 1)) as usize], cx);
    }

    // ── 고치기 ──

    /// 표시를 고치고 화면을 바꾼다. 못 하면 아무것도 바꾸지 않는다.
    // shortcut: 고칠 때마다 파일의 뼈대를 다시 읽는다. 수천 쪽에서 느리면 바뀐 쪽의 표시만 읽게 한다.
    fn ink(&mut self, what: Do, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.pages.clone().filter(|_| !self.edit.moving) else { return false };
        let (Some(pdf), Some((_, next))) = (&d.pdf, betterms::pdf(d.id)) else { return false };
        match ink::change(pdf, &d.marks, next, &what) { Ok(objs) => self.ink_write("/api/edit", json!({ "id": d.id, "objs": objs }), &d, cx), Err(e) => { cx.emit(note(e)); false } }
    }
    fn ink_write(&mut self, path: &str, body: Value, d: &Arc<Doc>, cx: &mut Context<Self>) -> bool {
        let v: Value = match sheet::ask(path, body).and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string())) { Ok(v) => v, Err(e) => { cx.emit(note(e)); return false } };
        let Some(new) = betterms::pdf(d.id).and_then(|(b, _)| pdf::again(d, b, self.pass.as_deref())) else {
            let _ = sheet::ask("/api/undo", json!({ "id": d.id }));
            cx.emit(note("이 PDF의 구조를 다 알 수 없어 고치지 않았습니다"));
            return false;
        };
        self.pin_tab(cx);
        self.edit.real = v["dirty"] == true;
        self.edit.steps = [&v["undo"], &v["redo"]].map(|n| n.as_u64().unwrap_or(0));
        self.edit.turn += 1;
        for i in (0..new.pages.len()).filter(|i| !d.marks.iter().filter(|m| m.page == *i).eq(new.marks.iter().filter(|m| m.page == *i))) {
            // 다시 그릴 때까지는 그려 둔 것을 보인다.
            for l in [&self.shots, &self.read.thumbs] { for k in [i as u32, i as u32 | paper::SHARP] { if let Some(s) = l.borrow_mut().get_mut(&k) { s.scale = 0.0 } } }
        }
        self.read.tip_off();
        self.pages = Some(Arc::new(new));
        self.watch_over(cx);
        cx.notify();
        true
    }
    fn undo_ink(&mut self, again: bool, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone().filter(|_| !self.edit.moving) else { return };
        if self.edit.steps[again as usize] == 0 || !self.ink_write("/api/undo", json!({ "id": d.id, "again": again }), &d, cx) { return }
        let Some(new) = self.pages.clone() else { return };
        // 바뀐 곳을 보여 준다.
        let at = (0..d.marks.len().max(new.marks.len())).find(|i| d.marks.get(*i) != new.marks.get(*i));
        self.read.ink.pick = at.filter(|i| new.marks.len() >= d.marks.len() && *i < new.marks.len());
        if let Some(m) = at.and_then(|i| if new.marks.len() < d.marks.len() { d.marks.get(i) } else { new.marks.get(i) }) { self.show_mark(&new, m, cx) }
    }
    /// 고른 글이 놓인 자리를 쪽마다 모은다.
    fn picked_quads(&self) -> Vec<(usize, Vec<[f32; 4]>)> {
        let ([a, b], mut l) = (self.picked_text(), Vec::<(usize, Vec<[f32; 4]>)>::new());
        if a == b { return l }
        for (i, r) in self.pages.iter().flat_map(|d| d.bands(a, b)) { match l.iter_mut().find(|k| k.0 == i) { Some(k) => k.1.push(r), None => l.push((i, vec![r])) } }
        l
    }
    /// 고른 글에 긋는다. 고른 글이 없고 형광펜이나 메모를 골랐으면 그 색을 바꾼다.
    fn draw_on(&mut self, kind: Kind, color: [u8; 3], cx: &mut Context<Self>) {
        let quads = self.picked_quads();
        if !quads.is_empty() { if self.ink(Do::Add { kind, color, quads, text: String::new() }, cx) { self.text = [self.text[1]; 2]; self.read.ink.pick = None } return }
        if let Some((i, _)) = self.picked_mark().filter(|(_, m)| kind == Kind::Light && matches!(m.kind, Kind::Light | Kind::Note)) { self.ink(Do::Dye(i, color), cx); return }
        cx.emit(note(if self.pages.as_ref().is_some_and(|d| d.text.trim().is_empty()) { "이 PDF에는 고를 수 있는 글이 없습니다. 메모는 쪽에 붙일 수 있습니다" } else { "표시할 글을 먼저 골라 주세요" }));
    }
    /// 고른 표시의 메모를 고치거나, 고른 글에 메모를 단다. 둘 다 없으면 누르는 자리에 붙인다.
    pub(super) fn ask_ink(&mut self, cx: &mut Context<Self>) {
        let me = cx.entity();
        let ask = |old: String, title, go: Rc<dyn Fn(&mut View, String, &mut Context<View>)>| Say::Ask(title, "메모 (줄을 바꾸려면 Shift+Enter)", old, Rc::new(move |t, _, cx| me.update(cx, |s, cx| go(s, t, cx))));
        let quads = self.picked_quads();
        if !quads.is_empty() {
            return cx.emit(ask(String::new(), "메모 넣기", Rc::new(move |s, t, cx| {
                if t.trim().is_empty() || !s.ink(Do::Add { kind: Kind::Light, color: INKS[0].2, quads: quads.clone(), text: t }, cx) { return }
                s.text = [s.text[1]; 2];
                s.new_memo(quads[0].0, quads[0].1[0], cx);
            })));
        }
        if let Some((i, m)) = self.picked_mark() {
            if m.kind == Kind::Text { return cx.emit(note("쪽에 바로 적은 글은 고칠 수 없습니다. 지울 수는 있습니다")) }
            if m.held { return cx.emit(note("고치지 못하게 잠근 메모입니다")) }
            let (old, was) = (m.said.2.clone(), m.clone());
            return cx.emit(ask(old.clone(), if old.is_empty() { "메모 넣기" } else { "메모 고치기" }, Rc::new(move |s, t, cx| {
                // 묻는 사이에 다른 것이 바뀌었으면 엉뚱한 메모를 고친다.
                if t == old || t.trim().is_empty() && was.kind == Kind::Note || s.pages.as_ref().and_then(|d| d.marks.get(i)) != Some(&was) { return }
                if s.ink(Do::Say(i, t.trim_end().into()), cx) { s.read.ink.list = true }
            })));
        }
        self.read.ink.aim = true;
        cx.emit(note("메모를 붙일 자리를 눌러 주세요"));
        cx.notify();
    }
    fn ink_memo_at(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let Some((i, [x, y])) = d.over(self.sight(), p) else { return cx.emit(note("쪽 안을 눌러 주세요")) };
        let (w, h) = (d.pages[i].w, d.pages[i].h);
        let (x, y) = (x.min(w - ICON).max(0.0), y.min(h - ICON).max(0.0));
        let (me, at) = (cx.entity(), [x, y, x + ICON, y + ICON]);
        cx.emit(Say::Ask("메모 넣기", "메모 (줄을 바꾸려면 Shift+Enter)", String::new(), Rc::new(move |t, _, cx| me.update(cx, |s, cx| {
            if !t.trim().is_empty() && s.ink(Do::Add { kind: Kind::Note, color: INKS[0].2, quads: vec![(i, vec![at])], text: t.trim_end().into() }, cx) { s.new_memo(i, at, cx) }
        }))));
    }
    /// 방금 넣은 것을 골라 목록에 보인다.
    fn new_memo(&mut self, page: usize, at: [f32; 4], cx: &mut Context<Self>) {
        self.read.ink.pick = self.pages.as_ref().and_then(|d| d.marks.iter().rposition(|m| m.page == page && (m.at[1] - at[1]).abs() < 1.0));
        self.read.ink.list = true;
        cx.notify();
    }
    fn drop_mark(&mut self, cx: &mut Context<Self>) {
        let Some(i) = self.read.ink.pick else { return };
        if self.ink(Do::Drop(i), cx) { self.read.ink.pick = None }
    }

    // ── 명령 ──

    pub(super) fn ink_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        if !self.is_pdf() { return vec![] }
        let (m, [a, b]) = (self.picked_mark().map(|m| m.1), self.picked_text());
        let redo = if MAC { "Ctrl+Shift+Z Ctrl+Y" } else { "Ctrl+Y Ctrl+Shift+Z" };
        let none = self.pages.as_ref().is_none_or(|d| d.marks.is_empty());
        let mut l: Vec<Cmd> = INKS.iter().enumerate().map(|(i, (n, _, c))| Cmd::new(*n, if i == 0 { "Ctrl+Shift+H" } else { "" }, act(me, |s, _, cx| s.draw_on(Kind::Light, *c, cx))).on(a == b && m.is_some_and(|m| matches!(m.kind, Kind::Light | Kind::Note) && dye(m) == *c))).collect();
        l.extend([
            Cmd::new("밑줄", "Ctrl+U", act(me, |s, _, cx| s.draw_on(Kind::Under, RED, cx))),
            Cmd::new("취소선", "", act(me, |s, _, cx| s.draw_on(Kind::Strike, RED, cx))),
            Cmd::new(if a == b && m.is_some_and(|m| !m.said.2.is_empty()) { "메모 고치기" } else { "메모 넣기" }, "Shift+F2", act(me, |s, _, cx| s.ask_ink(cx))),
            Cmd::new("메모나 표시 지우기", "Delete Backspace", act(me, |s, _, cx| s.drop_mark(cx))).off(m.is_none()),
            Cmd::new("되돌리기", "Ctrl+Z", act(me, |s, _, cx| s.undo_ink(false, cx))).off(self.edit.steps[0] == 0),
            Cmd::new("다시 하기", redo, act(me, |s, _, cx| s.undo_ink(true, cx))).off(self.edit.steps[1] == 0),
        ]);
        let mut l: Vec<Cmd> = l.into_iter().map(|c| c.of("고치기").own()).collect();
        l.push(Cmd::new("메모와 표시 목록", "Ctrl+Shift+M", act(me, |s, _, cx| { s.read.ink.list = !s.read.ink.list; cx.notify() })).of("이 문서").on(self.read.ink.list));
        for (name, by) in [("다음 메모나 표시", 1), ("이전 메모나 표시", -1)] { l.push(Cmd::new(name, "", act(me, move |s, _, cx| s.step_ink(by, cx))).of("이 문서").off(none)) }
        l.push(Cmd::new("도구 줄", "", Rc::new(|_, cx| crate::prefs::change(cx, |p| p.tools = !p.tools))).of("보기").on(self.tools));
        l.extend(self.save_commands(me));
        l
    }
    pub(super) fn ink_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let k = crate::cmd::combo(&e.keystroke);
        let Some(c) = self.ink_commands(&cx.entity()).into_iter().find(|c| c.own && c.takes(&k)) else { return false };
        if let Some(run) = c.run.filter(|_| !c.off) { window.defer(cx, move |w, cx| run(w, cx)) }
        cx.stop_propagation();
        true
    }
    /// 오른쪽 단추 메뉴에 넣을 것
    pub(super) fn ink_menu(&mut self, me: &Entity<View>, p: [f64; 2]) -> Vec<Cmd> {
        let Some(d) = self.pages.clone().filter(|d| d.pdf.is_some()) else { return vec![] };
        let [a, b] = self.picked_text();
        // 고른 글을 눌렀으면 글에, 아니면 누른 표시에 한다.
        if let Some(i) = self.mark_at(&d, p).filter(|_| !d.under(self.sight(), p).is_some_and(|at| (a..b).contains(&at))) { (self.read.ink.pick, self.text) = (Some(i), [self.text[1]; 2]) }
        let ([a, b], m) = (self.picked_text(), self.picked_mark().map(|m| m.1.kind));
        let take = |want: &[&str]| self.ink_commands(me).into_iter().filter(|c| want.contains(&&*c.name)).collect::<Vec<_>>();
        let inks = INKS.map(|i| i.0);
        if a < b { return take(&[&inks[..], &["밑줄", "취소선", "메모 넣기"]].concat()) }
        if m.is_some() && self.mark_at(&d, p) == self.read.ink.pick {
            let mut l = take(&["메모 넣기", "메모 고치기", "메모나 표시 지우기"]);
            if matches!(m, Some(Kind::Light | Kind::Note)) { l.push(Cmd::line()); l.extend(take(&inks)) }
            return l;
        }
        if d.over(self.sight(), p).is_some() { vec![Cmd::new("여기에 메모 넣기", "", act(me, move |s, _, cx| s.ink_memo_at(p, cx)))] } else { vec![] }
    }

    // ── 화면 ──

    /// 고른 표시의 테두리
    pub(super) fn ink_box(&self, d: &Doc) -> Option<Div> {
        let (_, m) = self.picked_mark()?;
        let (o, z) = (d.place(m.page, self.sight())?, self.zoom);
        let at = |i: usize| (m.at[i] as f64 * z) as f32;
        Some(div().absolute().left(px(o[0] as f32 + at(0) - 3.0)).top(px(o[1] as f32 + at(1) - 3.0)).w(px(at(2) - at(0) + 6.0)).h(px(at(3) - at(1) + 6.0)).rounded(px(3.0)).border_2().border_color(rgba(self.theme().accent)))
    }
    pub(super) fn ink_list(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (d, t) = (self.pages.as_ref().filter(|d| d.pdf.is_some() && self.read.ink.list)?, self.theme());
        let small = |s: String, c: u32| div().text_size(px(12.0)).text_color(rgba(c)).child(s);
        let said = |(who, at, text): &ink::Word| Said(Some(who.clone()), at.as_deref().map(when), text.clone());
        let me = cx.entity();
        let mut l: Vec<_> = Self::ink_order(d).into_iter().take(SHOWN).map(|i| {
            let (m, on) = (&d.marks[i], self.read.ink.pick == Some(i));
            let ([r, g, b], words) = (dye(m), if matches!(m.kind, Kind::Light | Kind::Under | Kind::Strike) { d.covered(m.page, &m.quads) } else { String::new() });
            let acts = on.then(|| div().flex().gap(px(4.0)).mt(px(6.0)).children(self.ink_commands(&me).into_iter().filter(|c| ["메모 넣기", "메모 고치기", "메모나 표시 지우기"].contains(&&*c.name)).filter_map(|c| {
                let run = c.run?;
                let say = if c.name.ends_with("지우기") { "지우기".into() } else { c.name.clone() };
                Some(self.button(c.name.clone(), say).h(px(26.0)).text_size(px(13.0)).text_color(rgba(t.mark)).on_click(move |_, w, cx| { cx.stop_propagation(); run(w, cx) }))
            })));
            div().id(("ink", i)).role(gpui::Role::Button).aria_label(format!("{} {}쪽", name(m.kind), m.page + 1)).flex().flex_col().px(px(10.0)).py(px(8.0)).mb(px(6.0)).rounded(px(9.0)).border_1().border_color(rgba(if on { t.mark } else { t.line })).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f)))
                .child(div().flex().items_center().gap(px(7.0)).child(div().size(px(10.0)).rounded(px(3.0)).border_1().border_color(rgba(t.line)).bg(rgba(u32::from_be_bytes([r, g, b, 255])))).child(small(name(m.kind).into(), t.mark)).child(small(format!("{}쪽", m.page + 1), t.ink2)))
                .children((!words.is_empty()).then(|| div().mt(px(4.0)).text_color(rgba(t.ink2)).line_clamp(2).child(words)))
                .children((!m.said.2.is_empty()).then(|| div().children(self.thread(&[said(&m.said)]))))
                .children((!m.replies.is_empty()).then(|| div().mt(px(6.0)).pl(px(10.0)).border_l_2().border_color(rgba(t.line)).children(self.thread(&m.replies.iter().map(said).collect::<Vec<_>>()))))
                .children(acts)
                .on_click(cx.listener(move |s, _, w, cx| { s.pick_mark(i, cx); s.focus.focus(w, cx) })).into_any_element()
        }).collect();
        if d.marks.is_empty() { l.push(small("글을 골라 형광펜을 긋거나, 쪽을 오른쪽으로 눌러 메모를 붙일 수 있습니다.".into(), t.ink2).px(px(6.0)).into_any_element()) }
        if d.marks.len() > SHOWN { l.push(small(format!("이 뒤로 {}개가 더 있습니다. 쪽에서 눌러 볼 수 있습니다.", number((d.marks.len() - SHOWN) as f64)), t.ink2).px(px(6.0)).into_any_element()) }
        Some(self.aside(format!("메모와 표시 {}개", number(d.marks.len() as f64)), vec![], l, |s, w, cx| { s.read.ink.list = false; s.focus.focus(w, cx); cx.notify() }, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::pdf::ink::tests::build;
    use gpui::{TestAppContext, VisualTestContext};
    use std::cell::RefCell;

    type Said = Rc<RefCell<Vec<Say>>>;
    fn open<'a>(tag: &str, bytes: &[u8], cx: &'a mut TestAppContext) -> (Entity<View>, String, &'a mut VisualTestContext) {
        let dir = std::env::temp_dir().join(format!("betterms-ink-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("문서.pdf").to_string_lossy().into_owned();
        std::fs::write(&path, bytes).unwrap();
        cx.set_global(Prefs::default());
        let p = path.clone();
        let (v, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
        (v, path, cx)
    }
    fn hear(v: &Entity<View>, cx: &mut VisualTestContext) -> Said {
        let said = Said::default();
        let a = said.clone();
        cx.update(|_, cx| cx.subscribe(v, move |_, e, _| a.borrow_mut().push(match e { Say::Ask(a, b, c, d) => Say::Ask(a, b, c.clone(), d.clone()), Say::Sure(a, b, c) => Say::Sure(a.clone(), b.clone(), c.clone()), Say::Note(n) => Say::Note(Note::new("edit", n.text.clone())), _ => return })).detach());
        said
    }
    fn keys(cx: &mut VisualTestContext, k: &str) { cx.simulate_keystrokes(&if MAC { k.replace("ctrl", "cmd") } else { k.into() }); cx.run_until_parked() }
    /// 물은 것에 답하고, 미리 적혀 있던 글을 준다.
    fn tell(said: &Said, cx: &mut VisualTestContext, t: &str) -> String {
        let Some(Say::Ask(_, _, old, go)) = said.borrow_mut().pop() else { panic!() };
        cx.update(|w, cx| go(t.into(), w, cx));
        cx.run_until_parked();
        old
    }
    fn marks(v: &Entity<View>, cx: &mut VisualTestContext) -> Vec<(Kind, String)> { v.read_with(cx, |v, _| v.pages.as_ref().unwrap().marks.iter().map(|m| (m.kind, m.said.2.clone())).collect()) }
    fn saved(v: &Entity<View>, cx: &mut VisualTestContext) { v.update_in(cx, |v, w, cx| v.save(None, w, cx)); cx.run_until_parked(); assert!(v.read_with(cx, |v, cx| !v.unsaved(cx))) }
    const REPORT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/보고서.pdf");

    #[gpui::test]
    fn marks_are_added_undone_and_saved(cx: &mut TestAppContext) {
        let was = std::fs::read(REPORT).unwrap();
        let (v, path, cx) = open("add", &was, cx);
        let said = hear(&v, cx);
        keys(cx, "ctrl-shift-h");
        assert!(matches!(said.borrow_mut().pop(), Some(Say::Note(n)) if n.text.contains("먼저 골라")));
        // 첫 줄 전체를 고른다.
        let pick = |v: &mut View| { let d = v.pages.clone().unwrap(); let r = d.row_text(d.text.find(|c: char| !c.is_whitespace()).unwrap() as u32, false).unwrap(); v.text = [r.start, r.end]; d.copy(r.start, r.end).trim().to_string() };
        let line = v.update(cx, |v, _| pick(v));
        keys(cx, "ctrl-shift-h");
        assert_eq!((marks(&v, cx), v.read_with(cx, |v, cx| (v.unsaved(cx), v.text[0] == v.text[1]))), (vec![(Kind::Light, String::new())], (true, true)));
        assert_eq!(v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); d.covered(0, &d.marks[0].quads) }), line);
        v.update(cx, |v, _| pick(v));
        keys(cx, "shift-f2");
        tell(&said, cx, "확인 필요\n둘째 줄");
        v.update(cx, |v, _| pick(v));
        keys(cx, "ctrl-u");
        assert_eq!(marks(&v, cx), [(Kind::Light, "".into()), (Kind::Light, "확인 필요\n둘째 줄".into()), (Kind::Under, "".into())]);
        keys(cx, "ctrl-z ctrl-z ctrl-z");
        assert_eq!((marks(&v, cx).len(), v.read_with(cx, |v, cx| v.unsaved(cx))), (0, false));
        keys(cx, "ctrl-y ctrl-y");
        // 두 쪽씩 보아도 넣은 것이 남는다.
        v.update_in(cx, |v, w, cx| { let me = cx.entity(); let c = v.read_commands(&me).into_iter().find(|c| c.name == "두 쪽씩 보기").unwrap(); w.defer(cx, move |w, cx| c.run.unwrap()(w, cx)) });
        cx.run_until_parked();
        assert_eq!(marks(&v, cx).len(), 2);
        saved(&v, cx);
        let now = std::fs::read(&path).unwrap();
        assert!(now.starts_with(&was) && now.len() > was.len());
        // 다시 열어 고치고 지운다.
        let (v, cx) = cx.add_window_view(|w, cx| View::new(path.clone(), None, false, w, cx));
        cx.run_until_parked();
        let said = hear(&v, cx);
        v.update_in(cx, |v, w, cx| { v.focus.focus(w, cx); v.pick_mark(1, cx) });
        keys(cx, "shift-f2");
        assert_eq!(tell(&said, cx, "고친 말"), "확인 필요\n둘째 줄");
        keys(cx, "ctrl-z");
        assert_eq!(marks(&v, cx)[1].1, "확인 필요\n둘째 줄");
        v.update(cx, |v, cx| v.pick_mark(0, cx));
        keys(cx, "delete");
        saved(&v, cx);
        assert_eq!(marks(&v, cx), [(Kind::Light, "확인 필요\n둘째 줄".into())]);
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn a_memo_is_put_at_a_point(cx: &mut TestAppContext) {
        let (v, path, cx) = open("point", &std::fs::read(REPORT).unwrap(), cx);
        let said = hear(&v, cx);
        keys(cx, "shift-f2");
        assert!(v.read_with(cx, |v, _| v.aiming()));
        let at = v.read_with(cx, |v, _| v.area.origin + gpui::point(v.area.size.width / 2.0, px(200.0)));
        cx.simulate_click(at, gpui::Modifiers::default());
        cx.run_until_parked();
        tell(&said, cx, "여기");
        assert_eq!((marks(&v, cx), v.read_with(cx, |v, _| (v.read.ink.pick, v.read.ink.list, v.aiming()))), (vec![(Kind::Note, "여기".into())], (Some(0), true, false)));
        // 다른 데를 누르면 풀리고, 메모를 누르면 다시 골라진다.
        let on = |v: &View, by: f64| { let d = v.pages.as_ref().unwrap(); let (o, m) = (d.place(0, v.sight()).unwrap(), &d.marks[0].at); v.area.origin + gpui::point(px((o[0] + (m[0] as f64 + 9.0) * v.zoom) as f32), px((o[1] + (m[1] as f64 + 9.0 + by) * v.zoom) as f32)) };
        for (by, want) in [(80.0, None), (0.0, Some(0))] {
            let at = v.read_with(cx, |v, _| on(v, by));
            cx.simulate_click(at, gpui::Modifiers::default());
            cx.run_until_parked();
            assert_eq!(v.read_with(cx, |v, _| v.read.ink.pick), want);
        }
        // 고른 메모의 색을 바꾼다.
        v.update(cx, |v, cx| v.draw_on(Kind::Light, INKS[1].2, cx));
        assert_eq!(v.read_with(cx, |v, _| v.pages.as_ref().unwrap().marks[0].color), Some(INKS[1].2));
        keys(cx, "backspace");
        assert_eq!(marks(&v, cx).len(), 0);
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn unsaved_memos_survive_a_crash(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("betterms-ink-kept-{}", std::process::id()));
        cx.set_global(Drafts::at(dir.clone()).unwrap());
        let (v, path, cx) = open("crash", &std::fs::read(REPORT).unwrap(), cx);
        let said = hear(&v, cx);
        let p = v.read_with(cx, |v, _| [v.room()[0] / 2.0, 200.0]);
        v.update(cx, |v, cx| v.ink_memo_at(p, cx));
        tell(&said, cx, "남을 말");
        cx.executor().advance_clock(Duration::from_secs(16));
        cx.run_until_parked();
        let d = cx.read(|cx| cx.global::<Drafts>().left()).remove(0);
        let (b, cx) = cx.add_window_view(|w, cx| View::with(d.path.clone(), Some(d), None, false, w, cx));
        cx.run_until_parked();
        assert_eq!((marks(&b, cx), b.read_with(cx, |v, cx| v.unsaved(cx))), (vec![(Kind::Note, "남을 말".into())], true));
        saved(&b, cx);
        assert!(std::fs::read(&path).unwrap().len() > std::fs::read(REPORT).unwrap().len() && cx.read(|cx| cx.global::<Drafts>().left()).is_empty());
        for d in [dir.as_path(), Path::new(&path).parent().unwrap()] { std::fs::remove_dir_all(d).unwrap() }
    }

    #[gpui::test]
    fn locked_files_ask_for_the_password(cx: &mut TestAppContext) {
        // 암호는 user1. 잠글 글이나 그림이 없는 쪽이라 열쇠만 맞으면 된다.
        let lock = "/ID[<cfe029632b0cf469895f0c307905489e><cfe029632b0cf469895f0c307905489e>]/Encrypt<</Filter/Standard/P -4/V 5/R 6/CF<</StdCF<</CFM/AESV3>>>>/StmF/StdCF/StrF/StdCF/O<9264d626ce2ff13d419346b4caa6f49b51c4a541c88e534d99b0070013375ac770a0f1d23a6ff27e4a857a59767641e5>/U<20fd12d2e7da65b18153509e60fba608a3ebfb50af067e08a5341ed8bd7b97b7c0107413eced940e344aa61baf7b40b9>/OE<7a73bc55fa2d927d99779eafbe0001b0e07038a22cf83e1747422ad498affeb9>/UE<90e2248c4cc874946c2a8bb35d681b63db03ccc4e15d64a2daa102181bef039c>/Perms<1ccba7a09a763be5342df03427f68459>>>";
        let f = build(&["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]>>"], lock);
        let (v, path, cx) = open("lock", &f, cx);
        let give = |v: &Entity<View>, cx: &mut VisualTestContext, p: &str| {
            v.update_in(cx, |v, w, cx| { v.fail.as_ref().unwrap().lock.as_ref().unwrap().update(cx, |f, _| f.text = p.into()); v.unlock(w, cx) });
            cx.run_until_parked();
            v.read_with(cx, |v, _| v.fail.as_ref().map(|f| f.text.clone()))
        };
        assert_eq!(v.read_with(cx, |v, _| v.fail.as_ref().unwrap().text.clone()), "암호가 걸린 문서입니다.");
        assert_eq!(give(&v, cx, "틀린").as_deref(), Some("암호가 맞지 않습니다."));
        assert_eq!(give(&v, cx, "user1"), None);
        let said = hear(&v, cx);
        let p = v.read_with(cx, |v, _| [v.room()[0] / 2.0, 100.0]);
        v.update(cx, |v, cx| v.ink_memo_at(p, cx));
        tell(&said, cx, "잠긴 말");
        saved(&v, cx);
        let now = std::fs::read(&path).unwrap();
        // 메모도 잠가서 적는다.
        let bare = "잠긴 말".encode_utf16().map(|u| format!("{u:04X}")).collect::<String>();
        assert!(now.starts_with(&f) && !now.windows(bare.len()).any(|w| w.eq_ignore_ascii_case(bare.as_bytes())));
        let (v, cx) = cx.add_window_view(|w, cx| View::new(path.clone(), None, false, w, cx));
        cx.run_until_parked();
        assert_eq!((give(&v, cx, "boss1"), marks(&v, cx)), (None, vec![(Kind::Note, "잠긴 말".into())]));
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn signed_files_warn_before_the_first_save(cx: &mut TestAppContext) {
        let f = build(&["<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[<</FT/Sig/T(a)/V<</Type/Sig/Contents<00>>>>>]>>>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]>>"], "");
        let (v, path, cx) = open("signed", &f, cx);
        let said = hear(&v, cx);
        let memo = |cx: &mut VisualTestContext| { let p = v.read_with(cx, |v, _| [v.room()[0] / 2.0, 100.0]); v.update(cx, |v, cx| v.ink_memo_at(p, cx)); tell(&said, cx, "말") };
        memo(cx);
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        let Some(Say::Sure(name, _, l)) = said.borrow_mut().pop() else { panic!() };
        assert!(name.contains("서명") && std::fs::read(&path).unwrap() == f);
        cx.update(|w, cx| l[1].run.clone().unwrap()(w, cx));
        cx.run_until_parked();
        assert!(std::fs::read(&path).unwrap().len() > f.len());
        memo(cx);
        saved(&v, cx);
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }
}
