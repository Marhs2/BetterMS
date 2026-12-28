//! 피벗 테이블: 만들기, 필드를 놓는 옆 칸, 새로 고침, 지우기

use super::book::Side;
use super::edit::note;
use super::*;
use gpui::{uniform_list, AnyElement};
use serde_json::{json, Value};
use std::ops::Range;

const HOWS: [(&str, &str); 5] = [("합계", "sum"), ("개수", "count"), ("평균", "average"), ("최대", "max"), ("최소", "min")];
/// 필드를 놓는 자리의 이름과 엔진이 부르는 이름
const PARTS: [(&str, &str); 4] = [("필터", "pages"), ("열", "cols"), ("행", "rows"), ("값", "vals")];
const LINE: f32 = 27.0;

/// 옆 칸이 보이는 피벗 테이블
#[derive(Default)]
pub struct Pane {
    /// 고른 칸이 든 피벗 테이블의 시트와 자리
    key: Option<(usize, [u32; 4])>,
    /// 엔진이 알려 준 것. 필드를 바꾸면 답을 기다리지 않고 먼저 고쳐 둔다.
    pub(super) got: Value,
    /// 값을 고르려고 펼친 필드
    open: Option<String>,
    /// 사람이 닫았다. 피벗 테이블을 떠났다가 돌아오면 다시 연다.
    pub shut: bool,
    asked: usize,
}
impl Pane { pub fn here(&self) -> bool { self.key.is_some() } }

/// 끌고 있는 필드와 떠나온 자리
struct Held(String, Option<(usize, usize)>);

fn list(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().filter_map(|x| Some(x.as_str().or(x[0].as_str())?.to_string())).collect() }
fn how(v: &Value) -> &'static str { HOWS.iter().find(|h| v[1] == h.1).map_or("", |h| h.0) }

/// 필드를 자리에서 뺀다. 자리가 없으면 모든 자리에서 뺀다.
fn pull(g: &mut Value, name: &str, from: Option<(usize, usize)>) {
    for (k, p) in PARTS.iter().enumerate() {
        let Some(l) = g[p.1].as_array_mut() else { continue };
        match from { Some((s, i)) => if s == k && i < l.len() { l.remove(i); }, None => l.retain(|x| x != name && x[0] != name) }
    }
}
/// 필드를 자리의 끝에 놓는다. 행, 열, 필터에는 한 번만 놓인다.
pub(super) fn push(g: &mut Value, name: &str, to: usize) {
    if to < 3 { for p in &PARTS[..3] { if let Some(l) = g[p.1].as_array_mut() { l.retain(|x| x != name) } } }
    let num = g["fields"].as_array().is_some_and(|l| l.iter().any(|f| f[0] == name && f[1] == true));
    if let Some(l) = g[PARTS[to].1].as_array_mut() { l.push(if to < 3 { json!(name) } else { json!([name, if num { "sum" } else { "count" }]) }) }
}

impl View {
    pub(super) fn pivot_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let here = self.book.pivot.here();
        [
            Cmd::new("피벗 테이블 만들기", "", act(me, |s, w, cx| s.add_pivot(w, cx))).off(here),
            Cmd::new("피벗 테이블 필드", "", act(me, |s, _, cx| s.pivot_open(cx))).off(!here),
            Cmd::new("피벗 테이블 새로 고침", "", act(me, |s, w, cx| s.pivot_do("refresh", w, cx))).off(!here),
            Cmd::new("피벗 테이블 지우기", "", act(me, |s, w, cx| s.pivot_do("drop", w, cx))).off(!here),
        ].into_iter().map(|c| c.of("고치기")).collect()
    }
    pub(super) fn add_pivot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let Some(s) = self.sheet.clone().filter(|_| self.can_edit()) else { return };
        let mut n = self.norm();
        if !s.straight(n[0], n[2]) { return cx.emit(note("정렬한 자리로는 피벗 테이블을 만들 수 없습니다. 정렬을 지우거나 저장한 뒤에 해 주세요")) }
        [n[0], n[2]] = [s.file(n[0]), s.file(n[2])];
        // 한 칸만 골랐으면 그 칸이 든 자료 전체로 만든다.
        if s.single(self.norm()) {
            let Some(a) = s.region(n[0], n[1]) else { return cx.emit(note("자료가 있는 칸을 골라 주세요")) };
            n = a;
        }
        self.put(json!({ "sheet": self.tab, "pivot": { "do": "new", "at": n } }), None, false, window, cx);
        self.focus.focus(window, cx);
    }
    pub(super) fn pivot_open(&mut self, cx: &mut Context<Self>) {
        self.book.pivot.shut = false;
        self.book.side = Some(Side::Pivot);
        self.pivot_near(true, cx);
        cx.notify();
    }
    fn pivot_do(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let Some((tab, z)) = self.book.pivot.key.filter(|_| self.can_edit()) else { return };
        let at = Some(self.book.pivot.got["name"].clone()).filter(Value::is_string).unwrap_or(json!([z[0], z[1]]));
        self.put(json!({ "sheet": tab, "pivot": { "do": what, "at": at } }), None, false, window, cx);
        self.focus.focus(window, cx);
    }

    /// 고른 칸이 피벗 테이블 안이면 옆 칸을 열고, 벗어나면 닫는다. `again`이면 내용도 새로 받는다.
    pub(super) fn pivot_near(&mut self, again: bool, cx: &mut Context<Self>) {
        let zone = self.sheet.as_ref().filter(|s| !s.pivots.is_empty()).and_then(|s| {
            let (r, c) = s.base(self.sel[0], self.sel[1]);
            s.pivots.iter().find(|g| (g[0]..=g[2]).contains(&r) && (g[1]..=g[3]).contains(&c)).copied()
        });
        let key = zone.map(|z| (self.tab, z));
        let same = self.book.pivot.key == key;
        let Some((tab, z)) = key else {
            if !same { self.book.pivot = Pane { asked: self.book.pivot.asked + 1, ..Pane::default() } }
            if self.book.side == Some(Side::Pivot) { self.book.side = None; cx.notify() }
            return;
        };
        self.book.pivot.key = key;
        if self.book.side.is_none() && !self.book.pivot.shut { self.book.side = Some(Side::Pivot) }
        let Some(m) = self.meta.clone().filter(|_| self.book.side == Some(Side::Pivot) && (!same || again || self.book.pivot.got.is_null())) else { return };
        self.book.pivot.asked += 1;
        let turn = self.book.pivot.asked;
        let mut ask = json!({ "id": m.id, "sheet": tab, "take": { "pivot": [z[0], z[1]], "now": super::edit::now() } });
        if let Some(k) = m.keys.get(tab) { ask["key"] = json!(k) }
        let work = cx.background_spawn(async move { sheet::ask("/api/edit", ask).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())) });
        cx.spawn(async move |me, cx| {
            let got = work.await;
            let _ = me.update(cx, |v, cx| {
                // 그사이 필드를 더 바꿨으면 그 답을 기다린다.
                if v.book.pivot.asked != turn || v.edit.left > 0 { return }
                v.book.pivot.got = got.unwrap_or_else(|e| json!({ "why": e }));
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn pivot_set(&mut self, window: &mut Window, cx: &mut Context<Self>, f: impl FnOnce(&mut Value)) {
        self.commit(window, cx);
        let Some((tab, _)) = self.book.pivot.key.filter(|_| self.can_edit()) else { return };
        let mut g = self.book.pivot.got.clone();
        if !g["fields"].is_array() { return }
        f(&mut g);
        if g == self.book.pivot.got { return }
        // 표가 줄어도 고른 칸이 표를 벗어나지 않게 표의 첫 칸으로 옮긴다.
        let n = |k: usize| g["top"][k].as_u64().unwrap_or(0) as u32;
        if let Some(r) = self.sheet.as_ref().and_then(|s| s.shown(n(0))) { if self.sel != [r, n(1), r, n(1)] { self.select(r, n(1), false, cx) } }
        let ask = json!({ "do": "set", "at": g["name"], "rows": g["rows"], "cols": g["cols"], "pages": g["pages"], "vals": g["vals"], "off": g["off"] });
        self.book.pivot.got = g;
        self.put(json!({ "sheet": tab, "pivot": ask }), None, false, window, cx);
        self.focus.focus(window, cx);
    }
    /// 필드의 값을 보이거나 감춘다. `only`면 그 값만 남긴다.
    pub(super) fn pivot_sift(&mut self, name: &str, item: &str, only: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (all, mut off) = (list(&self.book.pivot.got["items"][name]), list(&self.book.pivot.got["off"][name]));
        if only { off = all.iter().filter(|x| *x != item).cloned().collect() } else if off.iter().any(|x| x == item) { off.retain(|x| x != item) } else { off.push(item.into()) }
        if all.iter().all(|x| off.contains(x)) { return cx.emit(note("값을 하나는 남겨 주세요")) }
        self.pivot_set(window, cx, |g| g["off"][name] = json!(off));
    }

    // ── 옆 칸 ──

    /// 놓인 필드를 누르면 뜨는 것
    pub(super) fn pivot_menu(&self, part: usize, i: usize, name: &str, me: &Entity<View>) -> Vec<Cmd> {
        let go = |f: fn(&mut Value, &str, usize, usize, usize), to: usize| { let name = name.to_string(); act(me, move |s, w, cx| s.pivot_set(w, cx, |g| f(g, &name, part, i, to))) };
        let l = &self.book.pivot.got[PARTS[part].1];
        let mut o = vec![];
        if part == 3 {
            o.extend(HOWS.iter().enumerate().map(|(k, h)| Cmd::new(h.0, "", go(|g, _, _, i, k| g["vals"][i][1] = json!(HOWS[k].1), k)).on(l[i][1] == h.1)));
            o.push(Cmd::line());
        }
        let swap = |g: &mut Value, _: &str, part: usize, i: usize, to: usize| if let Some(l) = g[PARTS[part].1].as_array_mut() { if i < l.len() && to < l.len() { l.swap(i, to) } };
        if i > 0 { o.push(Cmd::new("위로", "", go(swap, i - 1))) }
        if i + 1 < l.as_array().map_or(0, Vec::len) { o.push(Cmd::new("아래로", "", go(swap, i + 1))) }
        o.extend([(2, "행으로 옮기기"), (1, "열로 옮기기"), (3, "값으로 옮기기"), (0, "필터로 옮기기")].iter().filter(|t| t.0 != part).map(|t| Cmd::new(t.1, "", go(|g, n, part, i, to| { pull(g, n, Some((part, i))); push(g, n, to) }, t.0))));
        o.extend([Cmd::line(), Cmd::new("빼기", "", go(|g, n, part, i, _| pull(g, n, Some((part, i))), 0))]);
        o
    }
    pub(super) fn pivot_pane(&self, cx: &mut Context<Self>) -> Div {
        let (t, p, me) = (self.theme(), &self.book.pivot, cx.entity());
        let g = &p.got;
        let soft = t.ink & !0xff | 0x0f;
        let small = |s: String| div().flex_none().px(px(8.0)).py(px(4.0)).text_size(px(12.5)).text_color(rgba(t.ink2)).child(s);
        let head = |s: &'static str| div().flex_none().px(px(8.0)).pt(px(12.0)).pb(px(3.0)).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgba(t.ink2)).child(s);
        let tick = move |on: bool| div().flex().flex_none().items_center().justify_center().size(px(16.0)).rounded(px(4.0)).border_1().border_color(rgba(if on { t.accent } else { t.line })).when(on, |d| d.bg(rgba(t.accent)).child(crate::icon::line("check", 0xffffffff, 12.0)));
        let row = move |id: gpui::ElementId, on: bool, name: String| div().id(id).group("row").flex().flex_none().items_center().gap(px(8.0)).h(px(LINE)).px(px(8.0)).rounded(px(6.0)).hover(move |s| s.bg(rgba(soft)))
            .role(gpui::Role::CheckBox).aria_label(name.clone()).child(tick(on)).child(div().flex_1().min_w_0().truncate().child(name));
        let mut body: Vec<AnyElement> = vec![];
        let ok = g["fields"].is_array();
        if let Some(w) = g["why"].as_str() { body.push(small(w.into()).into_any_element()) }
        if ok {
            body.push(small(format!("원본: {}", g["src"].as_str().unwrap_or(""))).truncate().into_any_element());
            let used: Vec<String> = PARTS.iter().flat_map(|p| list(&g[p.1])).collect();
            body.push(head("필드").into_any_element());
            let names = list(&g["fields"]);
            body.push(div().id("fields").flex().flex_none().flex_col().max_h(px(LINE * 9.5)).overflow_y_scroll().children(names.into_iter().enumerate().map(|(i, n)| {
                let (on, a, b) = (used.contains(&n), n.clone(), n.clone());
                row(("field", i).into(), on, n)
                    .on_drag(Held(b.clone(), None), move |h, _, _, cx| { let n = h.0.clone(); cx.new(|_| crate::Tip(n.into(), t)) })
                    // 엑셀처럼 수는 값에, 나머지는 행에 놓는다.
                    .on_click(cx.listener(move |s, _, w, cx| { let num = s.book.pivot.got["fields"][i][1] == true; s.pivot_set(w, cx, |g| if on { pull(g, &a, None) } else { push(g, &a, if num { 3 } else { 2 }) }) }))
            })).into_any_element());
            for (k, (label, key)) in PARTS.iter().enumerate() {
                body.push(head(label).into_any_element());
                let l = g[*key].as_array().cloned().unwrap_or_default();
                let mut hold = div().id(("part", k)).flex().flex_none().flex_col().gap(px(4.0)).p(px(4.0)).min_h(px(36.0)).rounded(px(8.0)).border_1().border_color(rgba(t.line))
                    .drag_over::<Held>(move |s, _, _, _| s.bg(rgba(t.pick)))
                    .on_drop(cx.listener(move |s, h: &Held, w, cx| { let (n, from) = (h.0.clone(), h.1); s.pivot_set(w, cx, |g| { if from.is_some() { pull(g, &n, from) } push(g, &n, k) }) }));
                if l.is_empty() { hold = hold.child(div().px(px(6.0)).py(px(4.0)).text_size(px(12.5)).text_color(rgba(t.ink2)).child("필드를 여기로 끌어다 놓으세요")) }
                for (i, x) in l.iter().enumerate() {
                    let n = x.as_str().or(x[0].as_str()).unwrap_or("").to_string();
                    let said = if k == 3 { format!("{} : {n}", how(x)) } else { n.clone() };
                    let (off, open) = (list(&g["off"][&n]), k < 3 && p.open.as_ref() == Some(&n));
                    let (a, b) = (n.clone(), n.clone());
                    hold = hold.child(div().id(("chip", k * 1000 + i)).flex().flex_none().items_center().h(px(28.0)).pl(px(9.0)).pr(px(3.0)).gap(px(2.0)).rounded(px(6.0)).bg(rgba(soft)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x1c))).cursor_pointer()
                        .role(gpui::Role::Button).aria_label(said.clone())
                        .child(div().flex_1().min_w_0().truncate().child(said.clone()))
                        .children((k < 3 && g["items"][&n].is_array()).then(|| self.button(("sift", k * 1000 + i), "").h(px(22.0)).px(px(5.0)).aria_label("보일 값 고르기").child(crate::icon::line("sift", if off.is_empty() { t.ink2 } else { t.mark }, 13.0)).when(open, |d| d.bg(rgba(t.pick)))
                            .on_click(cx.listener(move |s, _, _, cx| { let o = &mut s.book.pivot.open; *o = if o.as_ref() == Some(&a) { None } else { Some(a.clone()) }; cx.stop_propagation(); cx.notify() }))))
                        .child(div().flex().flex_none().px(px(4.0)).child(crate::icon::line("down", t.ink2, 12.0)))
                        .on_drag(Held(n.clone(), Some((k, i))), move |_, _, _, cx| { let n = said.clone(); cx.new(|_| crate::Tip(n.into(), t)) })
                        .on_click({ let me = me.clone(); cx.listener(move |s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.pivot_menu(k, i, &b, &me), cx)) }));
                    if open {
                        let items = list(&g["items"][&n]);
                        let (count, a, b) = (items.len(), n.clone(), n.clone());
                        hold = hold.child(row("every".into(), off.is_empty(), format!("모두 보이기 ({}개)", number(count as f64))).on_click(cx.listener(move |s, _, w, cx| s.pivot_set(w, cx, |g| g["off"][&a] = json!([])))));
                        let hid: std::collections::HashSet<String> = off.into_iter().collect();
                        hold = hold.child(uniform_list("items", count, cx.processor(move |s, r: Range<usize>, _, cx| r.map(|i| {
                            let (v, n, n2) = (items[i].clone(), b.clone(), b.clone());
                            let v2 = v.clone();
                            row(("item", i).into(), !hid.contains(&v), v.clone()).w_full()
                                .child(s.button(("lone", i), "이것만").h(px(22.0)).px(px(6.0)).text_size(px(12.0)).text_color(rgba(t.mark)).invisible().group_hover("row", |s| s.visible()).on_click(cx.listener(move |s, _, w, cx| { cx.stop_propagation(); s.pivot_sift(&n2, &v2, true, w, cx) })))
                                .on_click(cx.listener(move |s, _, w, cx| s.pivot_sift(&n, &v, false, w, cx))).into_any_element()
                        }).collect::<Vec<_>>())).flex_none().h(px(LINE * count.min(8) as f32)).w_full());
                    }
                }
                body.push(hold.into_any_element());
            }
        }
        let tool = |id: &'static str, name: &'static str, what: &'static str, cx: &mut Context<Self>| self.button(id, "").aria_label(name).child(crate::icon::line(id, t.ink2, 14.0)).tooltip(move |_, cx| cx.new(|_| crate::Tip(name.into(), t)).into()).on_click(cx.listener(move |s, _, w, cx| s.pivot_do(what, w, cx)));
        let more = if g.is_null() { vec![] } else { ok.then(|| tool("again", "새로 고침", "refresh", cx)).into_iter().chain([tool("bin", "피벗 테이블 지우기", "drop", cx)]).collect() };
        self.aside("피벗 테이블".into(), more, body, |s, w, cx| { (s.book.side, s.book.pivot.shut) = (None, true); s.focus.focus(w, cx); cx.notify() }, cx)
    }
}
