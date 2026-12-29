//! 시트 화면이 하는 일: 정렬과 필터, 너비와 고정, 숨기기, 자리로 가기, 메모, 옆 목록

use super::*;
use crate::field::Field;
use crate::recent::Mine;
use crate::sheet::{address, by_text, Kept, Moved, Op, Rule, Said};
use gpui::{anchored, deferred, CursorStyle, Subscription};
use std::collections::{BTreeMap, HashSet};

/// 인코딩 이름과 보일 이름
const ENC: [(&str, &str); 7] = [("UTF-8", "UTF-8"), ("EUC-KR", "CP949 (한국어)"), ("UTF-16LE", "UTF-16"), ("windows-1252", "Windows-1252 (서유럽)"), ("Shift_JIS", "Shift-JIS (일본어)"), ("GBK", "GBK (중국어 간체)"), ("Big5", "Big5 (중국어 번체)")];
const SEP: [(&str, &str); 4] = [(",", "쉼표"), (";", "세미콜론"), ("\t", "탭"), ("|", "세로줄")];
/// 필터 상자에 한 번에 보이는 값의 수
const SHOWN: usize = 500;

/// 열 하나의 필터 상자
struct Pop {
    t: usize,
    c: u32,
    at: Point<Pixels>,
    name: String,
    /// 값과 그 수
    all: Vec<(String, usize)>,
    on: HashSet<String>,
    op: Option<Op>,
    /// 값 찾기, 조건의 값 둘
    q: Entity<Field>,
    a: Entity<Field>,
    b: Entity<Field>,
    /// 정렬 단추의 이름: 오름차순, 내림차순
    ways: [&'static str; 2],
    /// 조건 칸에 흐리게 보이는 보기
    hint: String,
    /// 파일에 저장된 필터가 걸려 있다.
    saved: bool,
    _watch: [Subscription; 3],
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side { Row, Notes, Pivot }

/// 보는 모습 가운데 파일에 적힌 것과 다른 것
fn sight_of(s: &Sheet, filed: &serde_json::Value) -> Option<serde_json::Value> {
    let mut v = s.sight();
    v.as_object_mut()?.retain(|k, v| filed.get(k) != Some(v));
    v.as_object().is_some_and(|v| !v.is_empty() && filed.is_object()).then_some(v)
}

#[derive(Default)]
pub struct Book {
    /// 지금 보이는 시트의 이름과 파일에서 읽은 그대로의 모습
    name: String,
    first: Option<Kept>,
    /// 파일에 적힌 보는 모습
    filed: serde_json::Value,
    /// 다른 시트를 보는 동안 지키는 것: 정렬과 필터, 밀린 자리, 고른 칸
    left: HashMap<String, (Kept, [f64; 2], [u32; 4])>,
    /// 떠난 시트의 보는 모습 가운데 아직 파일에 적지 않은 것
    due: HashMap<String, serde_json::Value>,
    /// 파일마다 기억하는 것
    pub mine: BTreeMap<String, Mine>,
    /// CSV를 읽는 인코딩과 구분자
    pub read: [String; 2],
    pop: Option<Pop>,
    /// 바깥을 눌러 방금 닫은 필터 상자. 같은 단추를 누른 것이면 다시 열지 않는다.
    was: Option<(usize, u32)>,
    pub(super) side: Option<Side>,
    pub(super) pivot: super::pivot::Pane,
    /// 행을 목록으로 볼 때의 [이름, 값]과 빈 칸, 그 표의 자리
    row: (Vec<(String, String, u32)>, Vec<String>, Option<[u32; 4]>),
    /// 가리키고 있는 메모와 마우스 모양
    over: Option<[u32; 2]>,
    pub cursor: Option<CursorStyle>,
    pub cross: bool,
    tall: bool,
    /// 누른 자리. 움직이지 않고 떼면 링크를 연다.
    pub press: Option<[f64; 2]>,
    /// 시트를 바꾼 뒤 갈 칸
    pub(super) goto: Option<(u32, u32)>,
    /// 아래에 보이는 알림: 말과 눌렀을 때 하는 일
    chips: Vec<(String, crate::cmd::Act)>,
}

impl Book { pub fn with(p: &Place) -> Book { Book { mine: p.sheets.clone(), read: p.read.clone(), ..Book::default() } } }

fn at(r: u32, c: u32) -> String { format!("{}{}", col_name(c), r + 1) }
fn note(key: &str, text: impl Into<String>) -> Say { Say::Note(Note::new(key, text)) }

impl View {
    // ── 시트를 보이고 떠나기 ──

    /// 떠나는 시트의 모습을 적어 둔다.
    pub(super) fn leave(&mut self) {
        self.stash();
        let b = &mut self.book;
        (b.pop, b.over, b.cursor) = (None, None, None);
        // 찾는 동안에는 떠난 시트의 결과도 목록에 남는다.
        if let Some(s) = self.sheet.clone().filter(|_| self.find.is_some() && !self.edit.stale) { self.hunt.others.insert(self.tab, s); }
    }
    /// 시트마다 적어 둔 것의 이름을 바꾼다. 사라진 시트의 것은 버린다.
    pub(super) fn recall_names(&mut self, to: &dyn Fn(&String) -> Option<String>) {
        let b = &mut self.book;
        b.left = std::mem::take(&mut b.left).into_iter().filter_map(|(n, x)| Some((to(&n)?, x))).collect();
        b.due = std::mem::take(&mut b.due).into_iter().filter_map(|(n, x)| Some((to(&n)?, x))).collect();
        b.mine = std::mem::take(&mut b.mine).into_iter().filter_map(|(n, x)| Some((to(&n)?, x))).collect();
        b.name = to(&b.name).unwrap_or_default();
    }
    pub(super) fn forget(&mut self) { self.book.first = None; self.edit.moved.clear() }
    pub(super) fn stash(&mut self) {
        let b = &mut self.book;
        if let (Some(s), Some(f)) = (&self.sheet, &b.first) {
            let mut k = s.keep(f);
            // shortcut: 행을 넣고 셈이 끝나기 전에 시트를 옮기면 그 시트의 필터는 다시 볼 때까지 파일에 적히지 않는다.
            match sight_of(s, &b.filed).filter(|_| self.edit.moved.is_empty()) { Some(v) => { b.due.insert(b.name.clone(), v); } None => { b.due.remove(&b.name); } }
            for m in std::mem::take(&mut self.edit.moved) { k.moved(&m) }
            b.left.insert(b.name.clone(), (k, self.goal, self.sel));
        }
    }
    /// 행이나 열을 넣거나 뺀 시트의 정렬과 필터, 고정한 자리도 함께 옮긴다.
    pub(super) fn shift(&mut self, tab: usize, m: Moved) {
        let Some(n) = self.meta.as_ref().and_then(|t| t.names.get(tab).cloned()) else { return };
        if let Some(b) = self.book.mine.get_mut(&n) {
            if let Some(f) = b.fz.as_mut() { f[m.0] = m.edge(f[m.0]) }
            // CSV의 너비와 높이는 파일에 적지 않으므로 여기서 옮긴다.
            let l = if m.0 == 0 { &mut b.h } else { &mut b.w };
            *l = std::mem::take(l).into_iter().filter_map(|(i, n)| Some((m.one(i)?, n))).collect();
        }
        // 보이는 시트의 것은 다시 읽은 시트로 바꿀 때 옮긴다.
        if tab == self.tab && !self.edit.moving { self.edit.moved.push(m) } else if let Some(l) = self.book.left.get_mut(&n) { l.0.moved(&m); self.book.due.remove(&n); }
    }
    /// 떠나온 시트의 정렬과 필터
    pub(super) fn kept(&self, name: &str) -> Option<sheet::Kept> { self.book.left.get(name).map(|l| l.0.clone()) }
    /// 숨긴 것과 거른 것을 모두 보이고 다시 찾는다.
    pub(super) fn bare(&mut self, cx: &mut Context<Self>) { self.clear(cx); self.show_all(true, true, cx) }
    /// 읽은 시트에 정렬, 필터, 너비, 고정을 다시 입힌다. 있던 자리를 돌려준다.
    pub(super) fn dress(&mut self, s: &mut Sheet) -> Option<([f64; 2], [u32; 4])> {
        let b = &mut self.book;
        b.name = self.meta.as_ref().and_then(|m| m.names.get(self.tab).cloned()).unwrap_or_default();
        (b.first, b.filed) = (Some(s.first()), s.sight());
        let old = b.left.get(&b.name);
        if let Some(o) = old { s.back(&o.0) }
        if let Some(m) = b.mine.get(&b.name) {
            for (c, w) in &m.w { if let Some(o) = s.cols_off.get_mut(c) { *o = *w } else { s.size_col([(*c, *w)]) } }
            s.size_row(m.h.iter().map(|h| (*h.0, *h.1)));
            if let Some(f) = m.fz { s.fixed = f }
            s.arrange();
        }
        let spot = old.map(|o| (o.1, o.2.map(|n| n)));
        s.freeze = self.held(s);
        spot.map(|(g, k)| (g, [0, 1, 2, 3].map(|i| k[i].min(s.count[i % 2] - 1))))
    }
    /// 시트를 보인 다음에 할 일
    pub(super) fn landed(&mut self, cx: &mut Context<Self>) {
        self.review(cx);
        if let Some((r, c)) = self.book.goto.take() { self.go_cell(r, c, cx) }
    }

    pub(super) fn held(&self, s: &Sheet) -> [u32; 2] { if self.area.size.width > px(0.0) { s.held(self.room().map(|n| n / self.zoom)) } else { s.freeze } }
    /// 창이나 배율이 바뀌면 고정할 수 있는 만큼을 다시 정한다.
    pub(super) fn pin(&mut self) {
        let Some(s) = &self.sheet else { return };
        let f = self.held(s);
        if f != s.freeze { let mut n = (**s).clone(); n.freeze = f; self.sheet = Some(Arc::new(n)) }
    }

    /// 시트의 모습을 바꾼다. 고른 칸은 같은 행을 따라가고, 찾은 자리는 다시 센다. 못 하면 까닭을 알리고 그대로 둔다.
    fn change<T>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Sheet) -> Result<T, String>) -> Option<T> {
        let old = self.sheet.clone()?;
        let mut s = (*old).clone();
        let done = match f(&mut s) { Ok(t) => t, Err(e) => { cx.emit(note("sheet", e)); return None } };
        let whole = [0, 1].map(|i| self.sel[i] == 0 && self.sel[i + 2] + 1 == old.count[i]);
        s.freeze = self.held(&s);
        for i in [0, 2] { if !whole[0] { self.sel[i] = s.near(old.file(self.sel[i])) } }
        for i in 0..4 { self.sel[i] = if i > 1 && whole[i % 2] { s.count[i % 2] - 1 } else { self.sel[i].min(s.count[i % 2] - 1) } }
        self.sheet = Some(Arc::new(s));
        if self.find.as_ref().is_some_and(|f| !f.read(cx).text.is_empty()) { self.hunt.asked = Default::default(); self.still = true; self.look_up(cx) }
        self.scroll_to(self.goal);
        self.review(cx);
        self.picked(false, cx);
        Some(done)
    }

    /// 아래에 보일 알림을 다시 만든다.
    pub(super) fn review(&mut self, cx: &mut Context<Self>) {
        let (Some(s), Some(m), me) = (self.sheet.clone(), self.meta.clone(), cx.entity()) else { return };
        let mut l: Vec<(String, crate::cmd::Act)> = vec![];
        let n = |n: usize| number(n as f64);
        for (i, t) in s.tables.iter().enumerate() {
            if !t.rules.is_empty() || !t.on.is_empty() {
                l.push((format!("{}개 중 {}개 행 · 필터 지우기", n((t.at[2] - t.at[0]) as usize), n(s.left(i))), act(&me, move |v, _, cx| { v.change(cx, |s| { s.tables[i].rules.clear(); s.unhide(i); s.arrange(); Ok(()) }); })));
            }
            if let Some((c, down)) = t.sort { l.push((format!("{} {} · 풀기", s.name(i, c), if down { "내림차순" } else { "오름차순" }), act(&me, move |v, _, cx| { v.change(cx, |s| { s.tables[i].sort = None; s.arrange(); Ok(()) }); }))) }
        }
        let own = s.rows_off.iter().filter(|r| !s.tables.iter().any(|t| !t.on.is_empty() && **r > t.at[0] && **r <= t.at[2])).count();
        if own > 0 { l.push((format!("숨은 행 {}개", n(own)), act(&me, |v, _, cx| v.show_all(true, false, cx)))) }
        if !s.cols_off.is_empty() { l.push((format!("숨은 열 {}개", n(s.cols_off.len())), act(&me, |v, _, cx| v.show_all(false, true, cx)))) }
        let hid = m.hide.iter().filter(|h| **h).count();
        if hid > 0 { l.push((format!("숨은 시트 {}개", n(hid)), act(&me, |v, _, cx| v.sheet_list(cx)))) }
        if let Some([e, p]) = &s.csv {
            let name = |l: &[(&str, &str)], k: &str| l.iter().find(|x| x.0 == k).map_or(k.to_string(), |x| x.1.split(" (").next().unwrap_or("").to_string());
            l.push((format!("{}, {}", name(&ENC, e), name(&SEP, p)), act(&me, |v, _, cx| v.csv_menu(cx))));
        }
        self.book.chips = l;
    }

    // ── 표 ──

    /// 고른 자리의 (파일의 행, 열, 한 줄만 여러 칸 골랐는지)
    fn spot(&self) -> Option<(u32, u32, bool)> { let (s, n) = (self.sheet.as_ref()?, self.norm()); Some((s.file(self.sel[0]), self.sel[1], n[0] == n[2] && n[3] > n[1] && !s.single(n))) }
    /// 고른 자리의 표에 하는 일. 돌려준 말을 알린다.
    /// `sieve`: 거르는 일이면 아래에 이어지는 자료까지 표에 넣는다.
    fn on_table(&mut self, sieve: bool, cx: &mut Context<Self>, f: impl FnOnce(&mut Sheet, usize, u32) -> Result<String, String>) {
        let (Some((r, c, one)), n) = (self.spot(), self.norm()) else { return };
        let said = self.change(cx, |s| { let i = if sieve { let at = [s.file(n[0]), n[1], s.file(n[2]), n[3]]; s.sieve(r, c, one, if s.single(n) { [r, c, r, c] } else { at })? } else { s.table(r, c, one)? }; let at = s.tables[i].at; f(s, i, c.clamp(at[1], at[3])) });
        if let Some(t) = said.filter(|t| !t.is_empty()) { cx.emit(note("sheet", t)) }
    }
    /// 고른 열로 정렬한다. 고칠 수 있는 시트는 행을 실제로 옮겨 파일에도 남고, 아니면 보이는 차례만 바꾼다.
    fn sort(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit() { return self.on_table(false, cx, |s, i, c| s.sort(i, c, down)) }
        let (Some(s), Some((r, c, one))) = (self.sheet.as_ref(), self.spot()) else { return };
        let mut s = (**s).clone();
        match s.table(r, c, one) { Ok(i) => { let at = s.tables[i].at; self.sort_rows(s, i, c.clamp(at[1], at[3]), down, window, cx) } Err(e) => cx.emit(note("sheet", e)) }
    }
    fn sort_rows(&mut self, s: Sheet, t: usize, c: u32, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        // 방금 고친 값까지 보고 차례를 정한다.
        if !self.settled() { return self.later(cx, move |s, w, cx| if let Some(n) = s.sheet.as_ref().map(|s| (**s).clone()) { if n.tables.len() > t { s.sort_rows(n, t, c, down, w, cx) } else { s.sort(down, w, cx) } }) }
        let said = format!("{} {}으로 정렬했습니다", s.name(t, c), if down { "내림차순" } else { "오름차순" });
        let rows = match s.order(t, c, down) { Ok(r) => r, Err(e) => return cx.emit(note("sheet", e)) };
        if rows.is_sorted() { self.unsort(s.tables[t].at, cx); return cx.emit(note("sheet", said)) }
        let at = s.tables[t].at;
        self.flush(window, cx);
        self.put(serde_json::json!({ "sheet": self.tab, "sort": { "at": [at[0] + 1, at[1], at[2], at[3]], "rows": rows }, "said": said, "by": [c, down] }), None, false, window, cx);
    }
    /// 행을 실제로 옮겼으니 보이는 차례만 바꾼 것은 푼다.
    pub(super) fn unsort(&mut self, at: [u32; 4], cx: &mut Context<Self>) {
        let hit = |t: &sheet::Table| t.sort.is_some() && t.at[0] < at[2] && t.at[2] > at[0];
        if self.sheet.as_ref().is_some_and(|s| s.tables.iter().any(hit)) { self.change(cx, |s| { for t in &mut s.tables { if hit(t) { t.sort = None } } s.arrange(); Ok(()) }); }
    }
    /// 파일에서는 옮길 수 없는 표라 보이는 차례만 바꾼다.
    pub(super) fn sort_shown(&mut self, r: u32, c: u32, down: bool, why: String, cx: &mut Context<Self>) {
        if let Some(m) = self.change(cx, |s| { let i = s.table(r, c, false)?; if s.tables[i].sort == Some((c, down)) { return Ok(String::new()) } s.sort(i, c, down) }) { cx.emit(note("sheet", format!("{m}. 보이는 차례만 바꿨습니다: {why}").trim_start_matches(". ").to_string())) }
    }
    fn switch(&mut self, cx: &mut Context<Self>) {
        let n = self.sheet.as_ref().map_or(0, |s| s.tables.len());
        self.on_table(true, cx, |s, i, _| {
            if s.tables.len() > n { return Ok(if s.more(i) { format!("필터를 {}행까지 켰습니다. 더 아래까지 거르려면 모두 고른 뒤 켜 주세요", s.tables[i].at[2] + 1) } else { "필터를 켰습니다".into() }) }
            s.wipe(i);
            s.tables.remove(i);
            s.arrange();
            Ok("필터를 껐습니다".into())
        });
    }
    fn only(&mut self, cx: &mut Context<Self>) {
        let Some((r, _, _)) = self.spot() else { return };
        self.on_table(true, cx, |s, i, c| {
            if r <= s.tables[i].at[0] || r > s.tables[i].at[2] { return Err("머리글 아래의 값을 고른 뒤 다시 해 주세요".into()) }
            let v = s.val(r, c).map_or(String::new(), |v| v.text.into());
            s.tables[i].rules.insert(c, Rule { set: Some([v].into()), ..Rule::default() });
            s.arrange();
            Ok(String::new())
        });
    }
    fn clear(&mut self, cx: &mut Context<Self>) { self.change(cx, |s| { for i in 0..s.tables.len() { s.wipe(i) } s.arrange(); Ok(()) }); }

    // ── 필터 상자 ──

    pub(super) fn filter_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_choices() && self.can_edit() { return self.choose(window, cx) }
        let mut at = None;
        self.on_table(false, cx, |_, i, c| { at = Some((i, c)); Ok(String::new()) });
        if let Some((i, c)) = at { self.open_filter(i, c, window, cx) }
    }
    pub(super) fn open_filter(&mut self, t: usize, c: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.book.was.take() == Some((t, c)) { return }
        let Some(s) = self.sheet.clone() else { return };
        let mut tb = s.tables[t].clone();
        // 여는 것만으로 파일이 바뀌지 않도록, 넓힌 자리는 거를 때 적는다.
        tb.at[2] = s.reach(&tb);
        // 다른 열의 필터를 지난 행에 있는 값만 보인다.
        let mut all: HashMap<&str, (usize, Option<f64>)> = HashMap::new();
        let (mut nums, mut words, mut dated, mut hint) = (0, 0, false, String::new());
        for r in (tb.at[0] + 1..=tb.at[2]).filter(|r| !s.rows_off.contains(r) && s.passes(&tb, *r, Some(c))) {
            let v = s.val(r, c);
            let text = v.as_ref().map_or("", |v| v.text);
            let e = all.entry(text).or_insert_with(|| {
                let n = v.as_ref().and_then(|v| s.num(v));
                if hint.is_empty() { hint = text.into() }
                if n.is_some() { nums += 1; dated |= v.as_ref().is_some_and(|v| s.dated(v)) } else if !text.is_empty() { words += 1 }
                (0, n)
            });
            e.0 += 1;
        }
        let mut n: Vec<(&str, f64)> = all.iter().filter_map(|(k, v)| Some((*k, v.1?))).collect();
        n.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut w: Vec<&str> = all.iter().filter(|(k, v)| v.1.is_none() && !k.is_empty()).map(|v| *v.0).collect();
        by_text(&mut w);
        let list: Vec<(String, usize)> = n.iter().map(|n| n.0).chain(w).chain(all.contains_key("").then_some("")).map(|k| (k.to_string(), all[k].0)).collect();
        let rule = tb.rules.get(&c).cloned().unwrap_or_default();
        let field = |t: String, cx: &mut Context<Self>| { let f = cx.new(Field::new); f.update(cx, |f, _| f.text = t); f };
        let q = field(String::new(), cx);
        let (a, b) = rule.op.as_ref().map_or_else(Default::default, |o| (o.1.said.clone(), o.2.said.clone()));
        let (a, b) = (field(a, cx), field(b, cx));
        let watch = [cx.observe(&q, |_, _, cx| cx.notify()), cx.observe(&a, |s, _, cx| s.sift(cx)), cx.observe(&b, |s, _, cx| s.sift(cx))];
        let r = s.shown(tb.at[0]).unwrap_or(0);
        let [x, _, _, y] = self.frame().cell(&s, [r, c, r, c]);
        q.read(cx).focus.clone().focus(window, cx);
        self.book.pop = Some(Pop {
            t, c, at: self.area.origin + gpui::point(px((HEAD[0] + x) as f32), px((HEAD[1] + y + 2.0) as f32)), name: s.name(t, c),
            on: list.iter().filter(|v| rule.has(&v.0)).map(|v| v.0.clone()).collect(), all: list, op: rule.op.map(|o| o.0), q, a, b,
            ways: if nums > words { if dated { ["오래된 순", "최근 순"] } else { ["작은 순", "큰 순"] } } else { ["가나다순", "가나다 역순"] },
            hint, saved: tb.on.contains(&c), _watch: watch,
        });
        cx.notify();
    }
    fn shut_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) { if self.book.pop.take().is_some() { self.focus.focus(window, cx); cx.notify() } }
    /// 상자에서 고른 대로 거른다.
    fn sift(&mut self, cx: &mut Context<Self>) {
        let (Some(p), Some(s)) = (&self.book.pop, &self.sheet) else { return };
        let [a, b] = [&p.a, &p.b].map(|f| s.term(&f.read(cx).text, true));
        let off = p.all.len() - p.on.len();
        let set = (off > 0).then(|| if off < p.on.len() { p.all.iter().filter(|v| !p.on.contains(&v.0)).map(|v| v.0.clone()).collect() } else { p.on.clone() });
        let rule = Rule { not: off > 0 && off < p.on.len(), set, op: p.op.filter(|_| !a.said.trim().is_empty() || p.op == Some(Op::In) && !b.said.trim().is_empty()).map(|o| (o, a, b)) };
        let (t, c) = (p.t, p.c);
        if s.tables[t].rules.get(&c).cloned().unwrap_or_default() == rule { return }
        self.change(cx, |s| { if rule == Rule::default() { s.tables[t].rules.remove(&c); } else { s.tables[t].rules.insert(c, rule); s.stretch(t); } s.arrange(); Ok(()) });
    }
    /// 찾는 말에 맞는 값들
    fn sought(&self, p: &Pop, cx: &gpui::App) -> Vec<usize> {
        let q = p.q.read(cx).text.trim().to_lowercase();
        p.all.iter().enumerate().filter(|(_, v)| q.is_empty() || v.0.to_lowercase().contains(&q)).map(|v| v.0).collect()
    }

    fn filter_box(&self, p: &Pop, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        for f in [&p.q, &p.a, &p.b] { f.update(cx, |f, _| f.ink = t.ink) }
        let got = self.sought(p, cx);
        let all = got.iter().all(|i| p.on.contains(&p.all[*i].0));
        let tick = |on: bool| div().flex().flex_none().items_center().justify_center().size(px(16.0)).rounded(px(4.0)).border_1().border_color(rgba(if on { t.accent } else { t.line })).when(on, |d| d.bg(rgba(t.accent)).child(crate::icon::line("check", 0xffffffff, 12.0)));
        let line = || div().h(px(1.0)).my(px(6.0)).bg(rgba(t.line));
        let input = |f: &Entity<Field>, hint: String, cx: &gpui::App| div().relative().flex_1().min_w_0().h(px(30.0)).px(px(9.0)).py(px(4.0)).rounded(px(7.0)).border_1().border_color(rgba(t.line)).children(f.read(cx).text.is_empty().then(|| div().absolute().left(px(9.0)).right(px(4.0)).top(px(4.0)).truncate().text_color(rgba(t.ink2)).child(hint))).child(f.clone());
        let sort = |i: usize, cx: &mut Context<Self>| { let on = self.sheet.as_ref().is_some_and(|s| s.tables[p.t].sort == Some((p.c, i == 1))); self.button(("way", i), p.ways[i]).flex_1().border_1().border_color(rgba(t.line)).when(on, |d| d.bg(rgba(t.pick)).text_color(rgba(t.mark))).on_click(cx.listener(move |s, _, w, cx| { let Some((t, c)) = s.book.pop.as_ref().map(|p| (p.t, p.c)) else { return }; if s.can_edit() { let Some(n) = s.sheet.as_ref().map(|s| (**s).clone()) else { return }; s.shut_filter(w, cx); return s.sort_rows(n, t, c, i == 1, w, cx) } if let Some(m) = s.change(cx, |s| s.sort(t, c, i == 1)) { cx.emit(note("sheet", m)) } })) };
        let ops = std::iter::once((None, "조건 없음")).chain(Op::ALL.iter().map(|o| (Some(o.0), o.1))).enumerate().map(|(i, (o, name))| self.button(("op", i), name).h(px(25.0)).px(px(8.0)).text_size(px(12.5)).when(p.op == o, |d| d.bg(rgba(t.pick)).text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD)).on_click(cx.listener(move |s, _, w, cx| {
            if let Some(p) = &mut s.book.pop { p.op = o; if o.is_some() { p.a.read(cx).focus.clone().focus(w, cx) } }
            s.sift(cx);
            cx.notify();
        }))).collect::<Vec<_>>();
        let rows = got.iter().take(SHOWN).map(|&i| {
            let (v, n) = &p.all[i];
            div().id(("v", i)).group("v").flex().flex_none().items_center().gap(px(8.0)).h(px(27.0)).px(px(7.0)).rounded(px(6.0)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f)))
                .role(gpui::Role::CheckBox).aria_label(v.clone())
                .child(tick(p.on.contains(v))).child(div().flex_1().min_w_0().truncate().child(if v.is_empty() { "(빈 칸)".to_string() } else { v.chars().take(120).map(|c| if c == '\n' { ' ' } else { c }).collect() }))
                .child(self.button(("lone", i), "이것만").h(px(22.0)).px(px(6.0)).text_size(px(12.0)).text_color(rgba(t.mark)).invisible().group_hover("v", |s| s.visible()).on_click(cx.listener(move |s, _, _, cx| { if let Some(p) = &mut s.book.pop { p.on = [p.all[i].0.clone()].into() } s.sift(cx); cx.stop_propagation() })))
                .child(div().flex_none().text_size(px(12.0)).text_color(rgba(t.ink2)).child(number(*n as f64)))
                .on_click(cx.listener(move |s, _, _, cx| { if let Some(p) = &mut s.book.pop { let v = p.all[i].0.clone(); if !p.on.remove(&v) { p.on.insert(v); } } s.sift(cx) }))
        }).collect::<Vec<_>>();
        let label = if got.len() == p.all.len() { format!("모두 선택 ({}개)", number(got.len() as f64)) } else { format!("찾은 값 {}개 모두", number(got.len() as f64)) };
        let hint = p.hint.chars().take(24).collect::<String>();
        let card = div().id("filter").occlude().flex().flex_col().w(px(300.0)).p(px(10.0)).rounded(px(12.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).text_size(px(13.5)).shadow_lg()
            .role(gpui::Role::Dialog).aria_label(format!("{} 정렬과 필터", p.name))
            .on_mouse_down_out(cx.listener(|s, _, w, cx| { s.book.was = s.book.pop.as_ref().map(|p| (p.t, p.c)); s.shut_filter(w, cx) }))
            .child(div().px(px(4.0)).pb(px(8.0)).font_weight(FontWeight::BOLD).truncate().child(p.name.clone()))
            .child(div().flex().gap(px(6.0)).child(sort(0, cx)).child(sort(1, cx)))
            .child(line())
            .children(p.saved.then(|| div().px(px(4.0)).pb(px(6.0)).text_size(px(12.5)).text_color(rgba(t.ink2)).child("파일에 저장된 필터가 걸려 있습니다. 아래에서 지울 수 있습니다.")))
            .child(div().flex().flex_wrap().gap(px(2.0)).children(ops))
            .children(p.op.map(|o| div().flex().items_center().gap(px(6.0)).pt(px(6.0)).child(input(&p.a, format!("예: {hint}"), cx)).children((o == Op::In).then(|| div().text_color(rgba(t.ink2)).child("~"))).children((o == Op::In).then(|| input(&p.b, String::new(), cx)))))
            .child(line())
            .child(div().flex().flex_none().child(input(&p.q, "값 찾기".into(), cx)))
            .child(div().id("every").flex().flex_none().items_center().gap(px(8.0)).h(px(30.0)).mt(px(4.0)).px(px(7.0)).rounded(px(6.0)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f))).role(gpui::Role::CheckBox).aria_label(label.clone()).child(tick(all && !got.is_empty())).child(label)
                .on_click(cx.listener(move |s, _, _, cx| { let Some(p) = &s.book.pop else { return }; let l: Vec<String> = s.sought(p, cx).into_iter().map(|i| p.all[i].0.clone()).collect(); if let Some(p) = &mut s.book.pop { for v in l { if all { p.on.remove(&v); } else { p.on.insert(v); } } } s.sift(cx) })))
            .child(div().id("vals").flex().flex_col().max_h(px(232.0)).overflow_y_scroll().children(rows))
            .children((got.len() > SHOWN).then(|| div().px(px(7.0)).pt(px(4.0)).text_size(px(12.5)).text_color(rgba(t.ink2)).child(format!("앞의 {SHOWN}개만 보입니다. 값을 찾아 좁혀 보세요."))))
            .child(line())
            .child(self.button("wipe", "이 열의 필터 지우기").on_click(cx.listener(|s, _, w, cx| {
                let Some((t, c)) = s.book.pop.as_ref().map(|p| (p.t, p.c)) else { return };
                s.change(cx, |s| { s.tables[t].rules.remove(&c); if s.tables[t].on.contains(&c) { s.unhide(t) } s.arrange(); Ok(()) });
                s.shut_filter(w, cx);
            })));
        deferred(anchored().position(p.at).snap_to_window_with_margin(px(8.0)).child(card)).with_priority(1)
    }

    // ── 너비, 고정, 숨기기 ──

    /// 파일에 적힌 것과 다른 보는 모습이 있는지
    pub(super) fn sighted(&self) -> bool { self.can_edit() && self.is_sheets() && self.sheet.as_ref().is_some_and(|s| sight_of(s, &self.book.filed).is_some()) }
    /// 틀 고정, 필터, 숨긴 행과 열을 꺼낸다. 이제 파일에 적는다.
    pub(super) fn sights(&mut self) -> Vec<serde_json::Value> {
        let names = self.meta.as_ref().map_or(vec![], |m| m.names.clone());
        let mut l = std::mem::take(&mut self.book.due);
        l.remove(&self.book.name);
        if let Some(v) = self.sheet.as_ref().and_then(|s| sight_of(s, &self.book.filed)) {
            for (k, v) in v.as_object().into_iter().flatten() { self.book.filed[k] = v.clone() }
            l.insert(self.book.name.clone(), v);
        }
        // 파일에 적은 것은 따로 기억하지 않는다. 다른 프로그램이 바꾸면 그것을 따른다.
        for (n, _) in l.iter().filter(|v| v.1["freeze"].is_array()) { if let Some(m) = self.book.mine.get_mut(n) { m.fz = None } }
        l.into_iter().filter_map(|(n, v)| Some(serde_json::json!({ "sheet": names.iter().position(|k| *k == n)?, "view": v }))).collect()
    }
    /// 바꾼 열 너비와 행 높이를 꺼낸다. 이제 파일에 적는다.
    pub(super) fn sizes(&mut self) -> Vec<serde_json::Value> {
        let names = self.meta.as_ref().map_or(vec![], |m| m.names.clone());
        self.book.mine.iter_mut().filter(|m| !(m.1.w.is_empty() && m.1.h.is_empty())).filter_map(|(n, m)| {
            let i = names.iter().position(|k| k == n)?;
            let [w, h] = [std::mem::take(&mut m.w), std::mem::take(&mut m.h)].map(|l| l.into_iter().collect::<Vec<_>>());
            Some(serde_json::json!({ "sheet": i, "size": { "w": w, "h": h } }))
        }).collect()
    }
    /// 파일에 적지 못한 크기는 보던 대로 둔다.
    pub(super) fn unsized_(&mut self, i: usize, v: &serde_json::Value) {
        let Some(n) = self.meta.as_ref().and_then(|m| m.names.get(i).cloned()) else { return };
        let get = |k: &str| serde_json::from_value::<Vec<(u32, f64)>>(v[k].clone()).unwrap_or_default();
        let m = self.book.mine.entry(n).or_default();
        for (k, v) in get("w") { m.w.entry(k).or_insert(v); }
        for (k, v) in get("h") { m.h.entry(k).or_insert(v); }
    }
    fn mine(&mut self) -> &mut Mine { let n = self.book.name.clone(); self.book.mine.entry(n).or_default() }
    /// 고른 열들. 머리글로 여럿을 골랐고 `c`가 그 안에 있으면 모두, 아니면 `c`만
    fn wide(&self, c: u32) -> Vec<u32> {
        let (Some(s), n) = (&self.sheet, self.norm()) else { return vec![] };
        if self.sel[0] == 0 && n[2] + 1 == s.count[0] && (n[1]..=n[3]).contains(&c) { (n[1]..=n[3]).filter(|c| s.cols.size(*c) > 0.0).collect() } else { vec![c] }
    }
    #[cfg(test)]
    pub(super) fn set_wide(&mut self, c: u32, w: f64, cx: &mut Context<Self>) { self.set_cols(vec![(c, w)], cx) }
    fn set_cols(&mut self, l: Vec<(u32, f64)>, cx: &mut Context<Self>) {
        self.mine().w.extend(l.iter().copied());
        self.change(cx, |s| { s.size_col(l); Ok(()) });
    }
    /// 끌던 머리글의 선을 놓았다.
    pub(super) fn sized(&mut self, axis: usize, i: u32, p: f64, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone() else { return };
        let from = self.frame().cell(&s, [i, i, i, i])[axis];
        let n = ((p - from) / self.zoom).round().clamp([12.0, 8.0][axis], 2000.0);
        if axis == 0 { let l = self.wide(i).into_iter().map(|c| (c, n)).collect(); return self.set_cols(l, cx) }
        let r = s.file(i);
        self.mine().h.insert(r, n);
        self.change(cx, |s| { s.size_row([(r, n)]); s.arrange(); Ok(()) });
    }
    /// 글이 다 보이는 너비로 맞춘다.
    pub(super) fn fit_cols(&mut self, l: Vec<u32>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone() else { return };
        let done = s.widest(&l).into_iter().map(|(c, all)| {
            let w = all.into_iter().map(|w| { let n = grid::measure(&w.text, s.look(w.look), window) + w.more; if w.wrap { n.min(s.cols.size(c) - 9.0) } else { n } }).fold(0.0, f64::max);
            (c, (w.ceil() + 9.0).clamp(24.0, 480.0))
        }).collect();
        self.set_cols(done, cx);
    }
    pub(super) fn fit_edge(&mut self, axis: usize, i: u32, window: &mut Window, cx: &mut Context<Self>) {
        if axis == 0 { return self.fit_cols(self.wide(i), window, cx) }
        let Some((r, h)) = self.sheet.as_ref().map(|s| (s.file(i), s.tall(s.file(i)))) else { return };
        self.mine().h.insert(r, h);
        self.change(cx, |s| { s.size_row([(r, h)]); s.arrange(); Ok(()) });
    }
    /// 이 자리에 있는 머리글의 선: (가로 0 세로 1, 번호)
    pub(super) fn border(&self, p: [f64; 2]) -> Option<(usize, u32)> {
        let (s, f) = (self.sheet.as_ref()?, self.frame());
        let axis = match (p[0] < 0.0, p[1] < 0.0) { (false, true) => 0, (true, false) => 1, _ => return None };
        let (i, a) = (f.hit(s, axis, p[axis]), if axis == 0 { &s.cols } else { &s.lines });
        let [from, to] = [i, i + 1].map(|i| f.place(s, axis, a.pos(i)));
        if to - p[axis] < 5.0 { return Some((axis, i)) }
        Some(a.step(i, -1, s.count[1 - axis])).filter(|k| p[axis] - from < 4.0 && *k != i).map(|k| (axis, k))
    }

    pub(super) fn freeze(&mut self, to: [u32; 2], cx: &mut Context<Self>) {
        let Some(s) = &self.sheet else { return };
        let mut n = (**s).clone();
        n.fixed = to;
        let want = [n.fixed_rows(), to[1]];
        if self.held(&n) != want { return cx.emit(note("sheet", "고정할 부분이 화면을 다 차지해 고정하지 않았습니다. 위나 왼쪽에 더 가까운 칸을 고르거나 축소한 뒤 다시 해 주세요")) }
        self.mine().fz = Some(to);
        self.change(cx, |s| { s.fixed = to; s.arrange(); Ok(()) });
        let l: Vec<String> = [(want[0] > 0).then(|| format!("위 {}행", number(want[0] as f64))), (want[1] > 0).then(|| format!("왼쪽 {}열", want[1]))].into_iter().flatten().collect();
        cx.emit(note("sheet", if l.is_empty() { "틀 고정을 풀었습니다".into() } else { format!("{}을 고정했습니다", l.join("과 ")) }));
    }
    fn freeze_here(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone() else { return };
        let n = self.norm();
        let to = s.freeze_at(if n[2] + 1 == s.count[0] { 0 } else { self.sel[0] }, if n[3] + 1 == s.count[1] { 0 } else { self.sel[1] });
        if to == [0, 0] { return cx.emit(note("sheet", "고정할 행의 아래 칸이나 열의 오른쪽 칸을 고른 뒤 다시 해 주세요")) }
        self.freeze(to, cx);
        self.picked(true, cx);
    }
    pub(super) fn hide(&mut self, cx: &mut Context<Self>) {
        let n = self.norm();
        self.change(cx, |s| { s.hide_cols(n[1], n[3]); Ok(()) });
        let Some(s) = &self.sheet else { return };
        // 숨은 칸을 고르고 있지 않게 옆으로 옮긴다.
        let c = if s.cols.size(n[1]) > 0.0 { n[1] } else { let a = s.cols.step(n[1], 1, s.count[1]); if a != n[1] { a } else { s.cols.step(n[1], -1, s.count[1]) } };
        self.sel = [n[0], c, n[0], c];
        self.picked(false, cx);
    }
    fn show_all(&mut self, rows: bool, cols: bool, cx: &mut Context<Self>) { self.change(cx, |s| { if rows { s.show_rows() } if cols { s.show_cols() } Ok(()) }); }
    /// 자료가 있는 열이 모두 보이는 배율
    fn fit_all(&mut self, cx: &mut Context<Self>) {
        let Some(s) = &self.sheet else { return };
        let z = self.room()[0] / (s.cols.pos(s.used[1] + 1) + 4.0);
        self.set_zoom(z.clamp(0.1, 1.0), [0.0; 2], cx);
        self.scroll_to([0.0, self.goal[1]]);
    }

    // ── 자리로 가기 ──

    /// 파일의 (행, 열)로 간다. 숨었으면 그렇다고 알린다.
    fn go_cell(&mut self, r: u32, c: u32, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone() else { return };
        let hid = if s.shown(r).is_none() { Some(format!("{}행은", number(r as f64 + 1.0))) } else { (s.cols.size(c) == 0.0).then(|| format!("{}열은", col_name(c))) };
        if let Some(t) = hid { return cx.emit(Say::Note(Note::new("sheet", format!("{t} 지금 숨어 있습니다")).act("모두 보이기", act(&cx.entity(), move |v, _, cx| { v.clear(cx); v.show_all(true, true, cx); v.go_cell(r, c, cx) })))) }
        let i = s.shown(r).unwrap_or(r);
        // 자료 밖의 빈 칸으로도 갈 수 있게 늘린다.
        if i >= s.count[0] || c >= s.count[1] { let mut n = (*s).clone(); n.count = [n.count[0].max(i + 11), n.count[1].max(c + 11)]; self.sheet = Some(Arc::new(n)) }
        self.select(i, c, false, cx);
    }
    pub fn is_book(&self) -> bool { self.sheet.is_some() }
    /// `B12`나 `시트이름!C3`으로 간다.
    pub fn go_text(&mut self, t: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(m), Some((name, r, c))) = (self.meta.clone(), address(t)) else { return cx.emit(note("sheet", format!("'{}' 자리를 찾지 못했습니다", t.trim()))) };
        let to = name.map(|n| m.names.iter().position(|x| x.to_lowercase() == n.to_lowercase()));
        match to {
            Some(None) => cx.emit(note("sheet", format!("'{}' 자리를 찾지 못했습니다", t.trim()))),
            Some(Some(i)) if i != self.tab => { self.book.goto = Some((r, c)); self.go_tab(i, window, cx) }
            _ => self.go_cell(r, c, cx),
        }
    }
    pub(super) fn link_at(&self, i: u32, c: u32) -> Option<String> { let s = self.sheet.as_ref()?; s.links.get(&s.base(i, c)).cloned() }
    fn follow(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = url.strip_prefix('#') { self.go_text(t, window, cx) } else if !crate::os::browse(url, cx) { cx.emit(note("sheet", format!("이 링크는 열 수 없습니다: {}", url.chars().take(120).collect::<String>()))) }
    }
    /// 누른 자리에서 그대로 뗐으면 그 칸의 링크를 연다.
    pub(super) fn click(&mut self, p: [f64; 2], window: &mut Window, cx: &mut Context<Self>) {
        self.book.was = None;
        let Some(q) = self.book.press.take() else { return };
        if (p[0] - q[0]).abs() + (p[1] - q[1]).abs() > 4.0 { return }
        if self.pages.is_some() { return self.tap(p, cx) }
        if let Some(l) = self.link_at(self.sel[0], self.sel[1]) { self.follow(&l, window, cx) }
    }

    /// 가리키는 것에 맞춰 마우스 모양과 메모를 바꾼다.
    pub(super) fn hover(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone() else { return self.hover_page(p, cx) };
        let (f, room) = (self.frame(), self.room());
        let inside = p[0] >= -HEAD[0] && p[1] >= -HEAD[1] && p[0] < room[0] && p[1] < room[1];
        let (mut over, mut cursor) = (None, None);
        if inside {
            if let Some((axis, _)) = self.border(p) { cursor = Some(if axis == 0 { CursorStyle::ResizeColumn } else { CursorStyle::ResizeRow }) }
            let held = if p[0] >= 0.0 && p[1] >= 0.0 { self.fig_cursor(&s, p) } else { None };
            if held.is_some() { cursor = held } else if p[0] >= 0.0 && p[1] >= 0.0 {
                let (c, r) = (f.hit(&s, 0, p[0]), f.hit(&s, 1, p[1]));
                if f.button(&s, p).is_some() || self.link_at(r, c).is_some() { cursor = Some(CursorStyle::PointingHand) }
                let (r, c) = s.base(r, c);
                over = s.notes.contains_key(&(r, c)).then_some([r, c]);
            }
        }
        if (over, cursor) != (self.book.over, self.book.cursor) { (self.book.over, self.book.cursor) = (over, cursor); cx.notify() }
    }

    // ── 목록과 창 ──

    pub(super) fn middle_top(&self) -> Point<Pixels> { self.area.origin + gpui::point(self.area.size.width / 2.0 - px(120.0), px(40.0)) }
    fn sheet_list(&mut self, cx: &mut Context<Self>) {
        let (Some(m), me) = (&self.meta, cx.entity()) else { return };
        let l = m.names.iter().enumerate().map(|(i, n)| Cmd::new(if m.hide.get(i) == Some(&true) { format!("{n} (숨은 시트)") } else { n.clone() }, "", act(&me, move |s, w, cx| s.go_tab(i, w, cx))).on(i == self.tab)).collect();
        cx.emit(Say::List(self.middle_top(), l));
    }
    fn csv_menu(&mut self, cx: &mut Context<Self>) {
        let (Some([e, p]), me) = (self.sheet.as_ref().and_then(|s| s.csv.clone()), cx.entity()) else { return };
        if self.unsaved(cx) { return cx.emit(note("sheet", "고친 것을 저장한 뒤에 바꿀 수 있습니다")) }
        let pick = |name: &'static str, k: [String; 2], on: bool| Cmd::new(name, "", act(&me, move |s, w, cx| { s.book.read = k.clone(); s.read_again(w, cx) })).on(on);
        let mut l = vec![Cmd::head("칸을 나누는 글자")];
        l.extend(SEP.iter().map(|(k, n)| pick(n, [e.clone(), k.to_string()], p == *k)));
        l.push(Cmd::head("글자가 깨져 보일 때 고르는 인코딩"));
        l.extend(ENC.iter().map(|(k, n)| pick(n, [k.to_string(), p.clone()], e == *k)));
        l.push(Cmd::line());
        l.push(pick("자동으로 알아내기", Default::default(), self.book.read.iter().all(String::is_empty)));
        cx.emit(Say::List(self.middle_top(), l));
    }
    /// CSV를 고른 방법으로 다시 읽는다. 칸이 달라지므로 정렬과 너비는 잊는다.
    fn read_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.book.first, self.sel) = (None, [0; 4]);
        self.book.left.clear();
        self.book.due.clear();
        self.book.mine.clear();
        self.open(window, cx);
    }

    /// 고른 행을 목록으로 옮겨 적는다. 열이 많은 표를 읽을 때 쓴다.
    pub(super) fn list_row(&mut self) {
        let (Some(s), Some((r, c, _))) = (self.sheet.clone().filter(|_| self.book.side == Some(Side::Row)), self.spot()) else { return };
        let has = |t: &[u32; 4]| (t[0]..=t[2]).contains(&r) && (t[1]..=t[3]).contains(&c);
        let at = s.table_at(r, c).map(|t| s.tables[t].at).or(self.book.row.2.filter(has)).or_else(|| s.region(r, c)).filter(has);
        let (mut full, mut blank) = (vec![], vec![]);
        for c in at.map_or(0..=s.ends[1], |t| t[1]..=t[3]).filter(|c| s.cols.size(*c) > 0.0) {
            let text = s.val(r, c).map_or(String::new(), |v| v.text.to_string());
            if text.is_empty() && at.is_none() { continue }
            let name = at.filter(|t| t[0] != r).map_or_else(|| format!("{}열", col_name(c)), |t| s.head_of(t[0], c));
            if text.is_empty() { blank.push(name) } else { full.push((name, text, c)) }
        }
        self.book.row = (full, blank, at);
    }
    fn toggle_side(&mut self, k: Side, cx: &mut Context<Self>) {
        self.book.side = if self.book.side == Some(k) { None } else { Some(k) };
        self.list_row();
        cx.notify();
    }

    /// 옆에 붙는 목록의 틀
    pub(super) fn aside(&self, title: String, more: Vec<Stateful<Div>>, body: Vec<gpui::AnyElement>, shut: impl Fn(&mut View, &mut Window, &mut Context<View>) + 'static, cx: &mut Context<Self>) -> Div {
        let t = self.theme();
        div().flex().flex_none().flex_col().w(px(300.0)).h_full().bg(rgba(t.surface)).border_l_1().border_color(rgba(t.line))
            .child(div().flex().flex_none().items_center().h(px(42.0)).pl(px(16.0)).pr(px(6.0)).child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::BOLD).child(title)).children(more)
                .child(self.button("aside-shut", "").aria_label("닫기").child(crate::icon::line("x", t.ink2, 14.0)).on_click(cx.listener(move |s, _, w, cx| shut(s, w, cx)))))
            .child(div().id("aside").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().px(px(10.0)).pb(px(14.0)).children(body))
    }
    /// 메모 하나에 주고받은 말
    pub(super) fn thread(&self, l: &[Said]) -> Vec<Div> {
        let t = self.theme();
        l.iter().map(|Said(who, when, text)| div().flex().flex_col().pt(px(4.0))
            .child(div().flex().items_baseline().gap(px(7.0)).children(who.clone().filter(|w| !w.is_empty()).map(|w| div().font_weight(FontWeight::SEMIBOLD).child(w))).children(when.clone().map(|w| div().text_size(px(12.0)).text_color(rgba(t.ink2)).child(w))))
            .child(div().child(text.clone()))).collect()
    }
    pub(super) fn beside(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (s, t) = (self.sheet.as_ref()?, self.theme());
        let shut = |s: &mut View, w: &mut Window, cx: &mut Context<View>| { s.book.side = None; s.focus.focus(w, cx); cx.notify() };
        match self.book.side? {
            Side::Pivot => Some(self.pivot_pane(cx)),
            Side::Row => {
                let (full, blank, _) = &self.book.row;
                let mut l: Vec<gpui::AnyElement> = full.iter().take(SHOWN).map(|(name, text, c)| {
                    let (c, on) = (*c, *c == self.sel[1]);
                    div().id(("cell", c as usize)).flex().flex_col().px(px(8.0)).py(px(6.0)).rounded(px(7.0)).when(on, |d| d.bg(rgba(t.pick))).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f)))
                        .child(div().text_size(px(12.0)).text_color(rgba(if on { t.mark } else { t.ink2 })).child(name.clone())).child(div().child(text.chars().take(2000).collect::<String>()))
                        .on_click(cx.listener(move |s, _, _, cx| s.select(s.sel[0], c, false, cx))).into_any_element()
                }).collect();
                let small = |s: String| div().px(px(8.0)).pt(px(8.0)).text_size(px(12.5)).text_color(rgba(t.ink2)).child(s).into_any_element();
                if full.is_empty() { l.push(small("빈 행입니다.".into())) }
                else if !blank.is_empty() { l.push(small(format!("빈 칸 {}개: {}{}", blank.len(), blank.iter().take(30).cloned().collect::<Vec<_>>().join(", "), if blank.len() > 30 { " 등" } else { "" }))) }
                if full.len() > SHOWN { l.push(small(format!("앞의 {SHOWN}칸만 보입니다."))) }
                let step = |id: &'static str, name: &'static str, d: i64, cx: &mut Context<Self>| self.button(id, "").aria_label(name).child(crate::icon::line(id, t.ink2, 14.0)).on_click(cx.listener(move |s, _, _, cx| { let Some(b) = s.sheet.clone() else { return }; let r = b.lines.step(s.sel[0], d, b.count[0]); s.select(r, s.sel[1], false, cx) }));
                let more = vec![step("up", "이전 행", -1, cx), step("down", "다음 행", 1, cx)];
                Some(self.aside(format!("{}행", number(s.file(self.sel[0]) as f64 + 1.0)), more, l, shut, cx))
            }
            Side::Notes => {
                let m = self.meta.clone()?;
                let l = m.notes.iter().take(SHOWN).enumerate().map(|(k, (i, r, c, said))| {
                    let (i, r, c) = (*i, *r, *c);
                    div().id(("note", k)).flex().flex_col().px(px(8.0)).py(px(7.0)).rounded(px(7.0)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f)))
                        .child(div().text_size(px(12.0)).text_color(rgba(t.mark)).child(if m.names.len() > 1 { format!("{} {}", m.names[i], at(r, c)) } else { at(r, c) })).children(self.thread(said))
                        .on_click(cx.listener(move |s, _, w, cx| if i == s.tab { s.go_cell(r, c, cx) } else { s.book.goto = Some((r, c)); s.go_tab(i, w, cx) })).into_any_element()
                }).collect();
                Some(self.aside(format!("메모 {}개", number(m.notes.len() as f64)), vec![], l, shut, cx))
            }
        }
    }
    /// 가리키거나 고른 칸의 메모. 칸을 가리지 않게 옆에 띄운다.
    pub(super) fn note_card(&self) -> Option<gpui::AnyElement> {
        let s = self.sheet.as_ref()?;
        if self.book.side == Some(Side::Notes) || self.book.pop.is_some() { return None }
        let (r, c) = self.book.over.map(|o| (o[0], o[1])).or_else(|| s.single(self.norm()).then(|| s.base(self.sel[0], self.sel[1])))?;
        let (said, i, t) = (s.notes.get(&(r, c))?, s.shown(r)?, self.theme());
        let ([_, y, x, b], room) = (self.frame().cell(s, [i, c, i, c]), self.room());
        // 고른 칸이 밀려 나갔으면 띄우지 않는다.
        if self.book.over.is_none() && (y < 0.0 || b > room[1] || x > room[0] || x <= 0.0) { return None }
        let card = div().flex().flex_col().w(px(270.0)).max_h(px(300.0)).overflow_hidden().px(px(13.0)).pt(px(6.0)).pb(px(10.0)).rounded(px(10.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).text_size(px(13.5)).shadow_lg().children(self.thread(said));
        Some(deferred(anchored().position(self.area.origin + gpui::point(px((HEAD[0] + x + 7.0) as f32), px((HEAD[1] + y) as f32))).snap_to_window_with_margin(px(8.0)).child(card)).into_any_element())
    }
    pub(super) fn popped(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> { self.book.pop.as_ref().map(|p| self.filter_box(p, cx).into_any_element()) }

    fn summary(&mut self, cx: &mut Context<Self>) {
        match self.sheet.clone().zip(self.spot()).and_then(|(s, (r, c, _))| s.summary(r, c)) {
            Some((name, l, top)) => cx.emit(Say::Facts(format!("{name} 통계"), vec![("이 열", l), ("많이 나온 값", top)])),
            None => cx.emit(note("sheet", "자료가 있는 열을 골라 주세요")),
        }
    }
    /// 고른 칸들의 셈. 표시 형식이 모두 같으면 그 형식으로 적는다.
    pub(super) fn count_up(&self) -> Vec<(&'static str, String)> {
        let (Some(s), at) = (&self.sheet, self.norm()) else { return vec![] };
        if s.single(at) { return vec![] }
        // shortcut: 수백만 칸을 모두 고르면 한순간 멈춘다. 느리면 뒤에서 세게 한다.
        let t = s.tally(at);
        let all = ("개수", number(t.all as f64));
        if t.n == 0 { return vec![all] }
        let nums = [t.sum / t.n as f64, t.lo, t.hi, t.sum];
        let styled = t.kind.filter(|k| k.1 != 0).zip(self.meta.as_ref()).and_then(|((k, _), m)| serde_json::from_slice::<Vec<String>>(&sheet::ask("/api/sheet", serde_json::json!({ "id": m.id, "sheet": self.tab, "style": k, "nums": nums })).ok()?).ok()).filter(|l| l.len() == 4);
        let [a, lo, hi, sum] = styled.and_then(|l| l.try_into().ok()).unwrap_or_else(|| nums.map(number));
        let mut l = vec![("평균", a), all];
        if t.n > 1 { l.extend([("최소", lo), ("최대", hi)]) }
        // 날짜를 더한 값은 뜻이 없다.
        if t.kind.is_none_or(|k| k.1 >= 0) { l.push(("합계", sum)) }
        l
    }

    // ── 복사 ──

    pub(super) fn copy_cells(&mut self, head: bool, cx: &mut Context<Self>) {
        let (Some(s), at) = (self.sheet.clone(), self.norm()) else { return };
        let r = s.file(at[0]);
        let top = head.then(|| s.table_at(r, at[1]).map(|t| s.tables[t].at).or_else(|| s.region(r, at[1])).map(|t| t[0])).flatten().filter(|h| s.shown(*h).is_some_and(|i| i < at[0]));
        let text = s.copy(at, top);
        self.clip(&text, head);
        crate::os::copy(text, s.html(at, top), None, cx);
        let rows = at[2].min(s.used[0].max(at[0])) - at[0] + 1 + top.is_some() as u32;
        let cols = (at[1]..=at[3].min(s.used[1].max(at[1]))).filter(|c| s.cols.size(*c) > 0.0).count();
        let said = if s.single(at) && top.is_none() { "복사했습니다".into() } else { format!("{}행 {}열을 복사했습니다", number(rows as f64), number(cols as f64)) };
        cx.emit(note("copy", if head && top.is_none() { "머리글을 찾지 못해 값만 복사합니다".into() } else { said }));
    }

    // ── 화면 조각과 기능 목록 ──

    /// 고른 칸의 이름과 값
    pub(super) fn formula(&self, s: &Sheet, cx: &mut Context<Self>) -> Div {
        let (t, [r0, c0, r1, c1], pen) = (self.theme(), self.norm(), self.pen_bar(s, cx));
        let name = if let Some((n, _)) = &pen { n.clone() } else if s.single([r0, c0, r1, c1]) { at(s.file(r0), c0) } else { format!("{}:{}", at(s.file(r0), c0), at(s.file(r1), c1)) };
        let (tall, value) = (self.book.tall, Some(s.base(self.sel[0], self.sel[1])).and_then(|(r, c)| s.at(r, c)).map_or(String::new(), |v| v.raw.unwrap_or(v.text).chars().take(20_000).collect::<String>()));
        let text = if tall { value } else { value.chars().take(500).map(|c| if c == '\n' { ' ' } else { c }).collect() };
        div().flex().flex_none().min_h(px(36.0)).bg(rgba(t.surface)).border_b_1().border_color(rgba(t.line))
            .child(div().id("where").flex().flex_none().items_center().justify_center().min_w(px(92.0)).px(px(10.0)).h(px(35.0)).border_r_1().border_color(rgba(t.line)).font_weight(FontWeight::SEMIBOLD).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f))).cursor_pointer().role(gpui::Role::Button).aria_label("칸으로 이동").child(name).on_click(cx.listener(|_, _, _, cx| cx.emit(Say::Where))))
            .child(div().id("value").flex_1().min_w_0().px(px(14.0)).py(px(7.0)).when(self.can_edit(), |d| d.cursor_text()).on_mouse_down(MouseButton::Left, cx.listener(|s, _, w, cx| { s.focus.focus(w, cx); s.bar_click(cx) }))
                .map(|d| if tall { d.min_h(px(70.0)).max_h(px(170.0)).overflow_y_scroll() } else { d.truncate() }).map(|d| match pen { Some((_, body)) => d.child(body), None => d.child(text) }))
            .child(self.button("tall", "").h(px(35.0)).aria_label("셀 내용 펼치기").child(crate::icon::line(if tall { "up" } else { "down" }, t.ink2, 13.0)).on_click(cx.listener(|s, _, _, cx| { s.book.tall = !s.book.tall; cx.notify() })))
    }
    pub(super) fn chips(&self) -> Vec<Stateful<Div>> {
        let t = self.theme();
        self.book.chips.iter().enumerate().map(|(i, (name, run))| { let run = run.clone(); self.button(("chip", i), name.clone()).h(px(25.0)).text_size(px(12.5)).text_color(rgba(t.mark)).on_click(move |_, w, cx| run(w, cx)) }).collect()
    }
    pub(super) fn sums(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        self.tally.iter().enumerate().map(|(i, (name, n))| { let (name, n2) = (*name, n.clone()); self.button(("sum", i), format!("{name} {n}")).h(px(25.0)).px(px(7.0)).text_size(px(13.0)).on_click(cx.listener(move |_, _, _, cx| { cx.write_to_clipboard(ClipboardItem::new_string(n2.clone())); cx.emit(note("copy", format!("{name} 값을 복사했습니다"))) })) }).collect()
    }

    pub(super) fn book_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let (Some(s), Some(m)) = (&self.sheet, &self.meta) else { return vec![] };
        let link = self.link_at(self.sel[0], self.sel[1]);
        let mut l = vec![
            Cmd::new("링크 열기", "", act(me, move |s, w, cx| if let Some(l) = &link { s.follow(l, w, cx) })).off(self.link_at(self.sel[0], self.sel[1]).is_none()),
            Cmd::new("머리글과 함께 복사", "Ctrl+Shift+C", act(me, |s, _, cx| s.copy_cells(true, cx))),
            Cmd::new("오름차순 정렬", "", act(me, |s, w, cx| s.sort(false, w, cx))),
            Cmd::new("내림차순 정렬", "", act(me, |s, w, cx| s.sort(true, w, cx))),
            Cmd::new("머리글에 필터 단추", "Ctrl+Shift+L", act(me, |s, _, cx| s.switch(cx))).on(self.spot().is_some_and(|(r, c, _)| s.table_at(r, c).is_some())),
            Cmd::new("이 열 정렬과 필터", "Alt+Down", act(me, |s, w, cx| s.filter_here(w, cx))),
            Cmd::new("이 값만 보기", "", act(me, |s, _, cx| s.only(cx))),
            Cmd::new("필터와 정렬 모두 지우기", "", act(me, |s, _, cx| s.clear(cx))).off(!s.dirty()),
            Cmd::new("열 너비 맞춤", "", act(me, |s, w, cx| { let n = s.norm(); let l = (n[1]..=n[3]).filter(|c| s.sheet.as_ref().is_some_and(|s| s.cols.size(*c) > 0.0 && *c <= s.ends[1])).collect(); s.fit_cols(l, w, cx) })),
            Cmd::new("모든 열 너비 맞춤", "", act(me, |s, w, cx| { let l = s.sheet.as_ref().map_or(vec![], |s| (0..=s.ends[1]).filter(|c| s.cols.size(*c) > 0.0).collect()); s.fit_cols(l, w, cx) })),
            Cmd::new("모든 열이 보이게", "", act(me, |s, _, cx| s.fit_all(cx))),
            Cmd::new("열 숨기기", "", act(me, |s, _, cx| s.hide(cx))),
            Cmd::new("숨은 행과 열 모두 보이기", "", act(me, |s, _, cx| s.show_all(true, true, cx))).off(s.rows_off.is_empty() && s.cols_off.is_empty()),
            Cmd::new("여기서 틀 고정", "", act(me, |s, _, cx| s.freeze_here(cx))),
            Cmd::new("첫 행 고정", "", act(me, |s, _, cx| { let to = s.sheet.as_ref().map_or([1, 0], |s| s.freeze_at(1, 0)); s.freeze(to, cx) })),
            Cmd::new("틀 고정 해제", "", act(me, |s, _, cx| s.freeze([0, 0], cx))).off(s.fixed == [0, 0]),
            Cmd::new("행을 목록으로 보기", "", act(me, |s, _, cx| s.toggle_side(Side::Row, cx))).on(self.book.side == Some(Side::Row)),
            Cmd::new("열 통계", "", act(me, |s, _, cx| s.summary(cx))),
            Cmd::new("고른 칸의 행과 열 강조", "", act(me, |s, _, cx| { s.book.cross = !s.book.cross; cx.notify() })).on(self.book.cross),
            Cmd::new("셀 내용 펼치기", "Ctrl+Shift+U", act(me, |s, _, cx| { s.book.tall = !s.book.tall; cx.notify() })).on(self.book.tall),
        ];
        if !m.notes.is_empty() { l.push(Cmd::new("메모 목록", "", act(me, |s, _, cx| s.toggle_side(Side::Notes, cx))).on(self.book.side == Some(Side::Notes))) }
        if m.names.len() > 1 { l.push(Cmd::new("시트 목록", "", act(me, |s, _, cx| s.sheet_list(cx)))) }
        if s.csv.is_some() { l.push(Cmd::new("CSV 구분자와 인코딩 바꾸기", "", act(me, |s, _, cx| s.csv_menu(cx)))) }
        self.edit_commands(me).into_iter().chain(l.into_iter().map(|c| c.of("시트"))).collect()
    }
    /// 칸을 오른쪽으로 누르면 뜨는 것
    pub(super) fn cell_menu(&self, me: &Entity<View>) -> Vec<Cmd> {
        let all = self.book_commands(me);
        let mut l = vec![Cmd::new("복사", "Ctrl+C", act(me, |s, _, cx| s.copy_cells(false, cx)))];
        for n in ["잘라내기", "붙여넣기", "내용 지우기", "칸 고치기", "", "위에 행 넣기", "왼쪽에 열 넣기", "행 삭제", "열 삭제", "", "링크 열기", "링크 넣기", "링크 고치기", "링크 빼기", "메모 넣기", "메모 고치기", "메모 지우기", "드롭다운 목록", "조건부 서식", "차트 넣기", "피벗 테이블 필드", "피벗 테이블 새로 고침", "피벗 테이블 지우기", "머리글과 함께 복사", "", "오름차순 정렬", "내림차순 정렬", "이 열 정렬과 필터", "이 값만 보기", "필터와 정렬 모두 지우기", "", "열 너비 맞춤", "열 숨기기", "열 통계", "행을 목록으로 보기", "", "여기서 틀 고정", "첫 행 고정", "틀 고정 해제"] {
            if n.is_empty() { l.push(Cmd::line()) } else { l.extend(all.iter().find(|c| *c.name == *n && !c.off).cloned().map(|c| Cmd { on: None, key: if n == "행을 목록으로 보기" { "Space" } else { c.key }, ..c })) }
        }
        l
    }
    /// 시트에서만 쓰는 키. 썼으면 참
    pub(super) fn book_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let (Some(s), k) = (self.sheet.clone(), &e.keystroke) else { return false };
        let (m, n) = (k.modifiers, self.norm());
        match k.key.as_str() {
            "space" if ctrl(m) => self.sel = [0, n[1], s.count[0] - 1, n[3]],
            "space" if m.shift => self.sel = [n[0], 0, n[2], s.count[1] - 1],
            "space" => { self.toggle_side(Side::Row, cx); return true }
            _ => return false,
        }
        self.picked(false, cx);
        true
    }
    pub(super) fn popped_up(&self) -> bool { self.book.pop.is_some() || self.edit.dye.is_some() || self.edit.grid.is_some() }
    /// Esc로 맨 위의 것부터 닫는다. 닫았으면 참
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.edit.dye.take().is_some() || self.edit.grid.take().is_some() { cx.notify(); return true }
        if self.book.pop.is_some() { self.shut_filter(window, cx); return true }
        let had = self.book.side.take().is_some();
        self.book.pivot.shut |= had;
        if had { self.focus.focus(window, cx); cx.notify() }
        // 쪽을 다시 놓기를 기다리는 글이 있으면 그것부터 적고 그만둔다.
        if !had && self.edit.stale && (self.writing() || self.is_deck()) { self.hold(word::Held::Esc, cx); return true }
        had || self.leave_fig(cx) || self.leave_caret(cx) || self.drop_picks(cx) || self.drop_ink(cx)
    }
    /// 필터 상자에서 Enter: 찾은 값만 남기고 닫는다.
    pub(super) fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(p) = &self.book.pop else { return false };
        if !p.q.read(cx).text.trim().is_empty() {
            let on: HashSet<String> = self.sought(p, cx).into_iter().map(|i| p.all[i].0.clone()).collect();
            if !on.is_empty() { if let Some(p) = &mut self.book.pop { p.on = on } self.sift(cx) }
        }
        self.shut_filter(window, cx);
        true
    }
}
