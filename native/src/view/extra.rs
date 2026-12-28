//! 엑셀 칸에 덧붙이는 것: 메모, 드롭다운 목록, 조건부 서식, 차트

use super::edit::{note, One};
use super::*;
use crate::over::Told;
use serde_json::{json, Value};

const CHARTS: [(&str, &str); 8] = [("세로 막대", "col"), ("누적 세로 막대", "stack"), ("가로 막대", "bar"), ("꺾은선", "line"), ("영역", "area"), ("원", "pie"), ("도넛", "doughnut"), ("분산형", "scatter")];
/// 조건부 서식의 이름, 종류, 물어볼 말
const RULES: [(&str, &str, &str); 14] = [
    ("보다 큼…", "gt", "이 값보다 크면 칠합니다. 예: 100"), ("보다 작음…", "lt", "이 값보다 작으면 칠합니다. 예: 0"), ("사이…", "in", "두 값을 ~로 나눠 적습니다. 예: 10 ~ 20"), ("같음…", "eq", "값이 같으면 칠합니다. 예: 완료"), ("글자 포함…", "has", "이 글이 들어 있으면 칠합니다. 예: 지연"), ("", "", ""),
    ("중복된 값", "dup", ""), ("상위 10개", "top", ""), ("하위 10개", "bottom", ""), ("평균보다 큼", "above", ""), ("평균보다 작음", "below", ""), ("", "", ""),
    ("데이터 막대", "bar", ""), ("색조 (빨강–노랑–초록)", "scale", ""),
];

impl View {
    pub(super) fn extra_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let on = self.remarked().is_some();
        let mid = self.middle_top();
        [
            Cmd::new(if on { "메모 고치기" } else { "메모 넣기" }, "Shift+F2", act(me, |s, w, cx| s.ask_remark(w, cx))).own(),
            Cmd::new("메모 지우기", "", act(me, |s, w, cx| s.remark(Value::Null, w, cx))).off(!on),
            Cmd::new("드롭다운 목록", "", act(me, |s, w, cx| s.ask_choices(w, cx))),
            Cmd::new("드롭다운 목록 빼기", "", act(me, |s, w, cx| s.on_areas("pick", Value::Null, w, cx))).off(!self.has_choices()),
            Cmd::new("조건부 서식", "", act(me, move |s, _, cx| s.drop_list(mid, s.rule_list(mid, &cx.entity()), cx))),
            Cmd::new("조건부 서식 지우기", "", act(me, |s, w, cx| s.on_areas("rule", Value::Null, w, cx))),
            Cmd::new("차트 넣기", "", act(me, move |s, _, cx| s.drop_list(mid, s.chart_list(&cx.entity()), cx))),
        ].into_iter().map(|c| c.of("고치기")).collect()
    }
    fn on_areas(&mut self, key: &str, v: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        if !self.can_edit() { return }
        let mut ask = json!({ "sheet": self.tab, "areas": self.areas() });
        ask[key] = v;
        self.put(ask, None, false, window, cx);
        self.focus.focus(window, cx);
    }

    // ── 메모 ──

    /// 고른 칸의 메모
    fn remarked(&self) -> Option<String> {
        let s = self.sheet.as_ref()?;
        Some(s.notes.get(&s.base(self.sel[0], self.sel[1]))?.iter().map(|n| n.2.as_str()).collect::<Vec<_>>().join("\n"))
    }
    pub(super) fn ask_remark(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        if !self.can_edit() { return }
        let (me, old) = (cx.entity(), self.remarked());
        cx.emit(Say::Ask(if old.is_some() { "메모 고치기" } else { "메모 넣기" }, "메모 (줄을 바꾸려면 Shift+Enter)", old.unwrap_or_default(), Rc::new(move |t, w, cx| me.update(cx, |s, cx| s.remark(json!(t), w, cx)))));
    }
    fn remark(&mut self, text: Value, window: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone().filter(|_| self.can_edit()) else { return };
        let (r, c) = s.base(self.sel[0], self.sel[1]);
        self.put(json!({ "sheet": self.tab, "note": { "at": [r, c], "text": text } }), None, false, window, cx);
        self.focus.focus(window, cx);
    }

    // ── 드롭다운 목록 ──

    pub(super) fn has_choices(&self) -> bool {
        self.sheet.as_ref().is_some_and(|s| { let (r, c) = s.base(self.sel[0], self.sel[1]); s.picks.iter().any(|g| (g[0]..=g[2]).contains(&r) && (g[1]..=g[3]).contains(&c)) })
    }
    fn ask_choices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        if !self.can_edit() { return }
        let me = cx.entity();
        cx.emit(Say::Ask("드롭다운 목록", "예: 대기, 진행, 완료 또는 =A1:A10", String::new(), Rc::new(move |t, w, cx| me.update(cx, |s, cx| s.on_areas("pick", json!(t), w, cx)))));
    }
    /// 고른 칸의 목록을 펼친다.
    // shortcut: 날짜를 담은 자리를 가리키는 목록은 날짜가 수로 보인다. 엔진이 칸의 표시 형식까지 입혀 주면 고쳐진다.
    pub(super) fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let (Some(s), Some(m)) = (self.sheet.clone().filter(|_| self.can_edit()), self.meta.clone()) else { return };
        let ((r, c), tab) = (s.base(self.sel[0], self.sel[1]), self.tab);
        let mut ask = json!({ "id": m.id, "sheet": tab, "take": { "pick": [r, c], "now": super::edit::now() } });
        if let Some(k) = m.keys.get(tab) { ask["key"] = json!(k) }
        let Some([x, _, _, y]) = s.shown(r).map(|i| self.frame().cell(&s, [i, c, i, c])) else { return };
        let at = self.area.origin + gpui::point(px((HEAD[0] + x) as f32), px((HEAD[1] + y + 1.0) as f32));
        let work = cx.background_spawn(async move { sheet::ask("/api/edit", ask).and_then(|b| serde_json::from_slice::<Vec<String>>(&b).map_err(|e| e.to_string())) });
        cx.spawn_in(window, async move |me, cx| {
            let got = work.await;
            let _ = me.update_in(cx, |v, _, cx| match got {
                Err(e) => cx.emit(note(e)),
                Ok(l) if l.is_empty() => cx.emit(note("목록이 비어 있습니다")),
                Ok(l) => {
                    let (me, now) = (cx.entity(), s.entry(r, c));
                    let l = l.into_iter().map(|t| { let k = t.clone(); Cmd::new(t.clone(), "", act(&me, move |s, w, cx| {
                        if s.tab != tab || !s.can_edit() { return }
                        s.put(json!({ "sheet": tab, "cells": [[r, c, k]] }), Some(One(tab, r, c, k.clone())), false, w, cx);
                        s.focus.focus(w, cx);
                    })).on(t == now) }).collect();
                    v.drop_list(at, l, cx);
                }
            });
        }).detach();
    }

    // ── 조건부 서식 ──

    pub(super) fn rule_list(&self, at: gpui::Point<gpui::Pixels>, me: &Entity<View>) -> Vec<Cmd> {
        let mut l: Vec<Cmd> = RULES.iter().map(|&(name, kind, hint)| match kind {
            "" => Cmd::line(),
            "bar" | "scale" => Cmd::new(name, "", act(me, move |s, w, cx| s.on_areas("rule", json!({ "kind": kind }), w, cx))),
            _ => Cmd::new(name, "", act(me, move |s, _, cx| {
                let me = cx.entity();
                let l = [("빨강으로 칠하기", "red"), ("노랑으로 칠하기", "yellow"), ("초록으로 칠하기", "green")].map(|(n, look)| Cmd::new(n, "", act(&me, move |s, w, cx| s.ask_rule(name, kind, hint, look, w, cx))));
                s.drop_list(at, l.into(), cx)
            })),
        }).collect();
        l.extend([Cmd::line(), Cmd::new("고른 칸의 조건부 서식 지우기", "", act(me, |s, w, cx| s.on_areas("rule", Value::Null, w, cx)))]);
        l
    }
    fn ask_rule(&mut self, name: &'static str, kind: &'static str, hint: &'static str, look: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if hint.is_empty() { return self.on_areas("rule", json!({ "kind": kind, "look": look }), window, cx) }
        let me = cx.entity();
        let go: Told = Rc::new(move |t, w, cx| me.update(cx, |s, cx| {
            let (a, b) = if kind == "in" { t.split_once('~').or(t.split_once(',')).unwrap_or((&t, "")) } else { (t.as_str(), "") };
            s.on_areas("rule", json!({ "kind": kind, "a": a.trim(), "b": b.trim(), "look": look }), w, cx)
        }));
        cx.emit(Say::Ask(name.trim_end_matches('…'), hint, String::new(), go));
    }

    // ── 차트 ──

    pub(super) fn chart_list(&self, me: &Entity<View>) -> Vec<Cmd> { CHARTS.iter().map(|&(n, k)| Cmd::new(n, "", act(me, move |s, w, cx| s.add_chart(k, w, cx)))).collect() }
    fn add_chart(&mut self, kind: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let Some(s) = self.sheet.clone().filter(|_| self.can_edit()) else { return };
        let mut n = self.norm();
        if !s.straight(n[0], n[2]) { return cx.emit(note("정렬한 자리로는 차트를 만들 수 없습니다. 정렬을 지우거나 저장한 뒤에 해 주세요")) }
        [n[0], n[2]] = [s.file(n[0]), s.file(n[2])];
        // 한 칸만 골랐으면 그 칸이 든 자료 전체로 만든다.
        if s.single(self.norm()) { if let Some(a) = s.region(n[0], n[1]) { n = a } }
        let (w, h) = (480.0, 288.0);
        // 자료의 오른쪽에 놓되, 화면 밖이면 보이는 데로 당긴다.
        let room = self.room();
        let seen = |i: usize, want: f64, size: f64| { let a = self.scroll[i] / self.zoom; want.min(a + room[i] / self.zoom - size - 16.0).max(a + 8.0) };
        let to = [seen(0, s.cols.pos(n[3].min(s.count[1]) + 1) + 16.0, w), seen(1, s.lines.pos(s.shown(n[0]).unwrap_or(0)), h), w, h];
        self.fig_put(&s, to, to, json!({ "chart": { "kind": kind, "at": n } }), window, cx);
        self.focus.focus(window, cx);
    }
}
