//! 서식 도구 줄: 글꼴, 크기, 색, 테두리, 정렬, 합치기, 표시 형식

use super::*;
use crate::icon::line;
use crate::page::{Goal, Pin, Pos};
use gpui::{anchored, deferred};
use serde_json::{json, Value};

/// 색 고르는 판: 글자색(선 색)인지 채우기인지, 무엇의 것인지, 뜬 자리
pub(super) struct Dye(bool, Dip, Point<Pixels>);
#[derive(Clone, Copy, PartialEq)]
enum Dip { Text, Shape, Cell }
/// 새 표의 크기를 고르는 판: 뜬 자리와 가리키는 [행, 열]
pub(super) struct Grid(Point<Pixels>, [u32; 2]);

/// Word의 형광펜 색
pub(super) const MARKS: [(&str, u32); 15] = [
    ("yellow", 0xffff00), ("green", 0x00ff00), ("cyan", 0x00ffff), ("magenta", 0xff00ff), ("blue", 0x0000ff), ("red", 0xff0000), ("lightGray", 0xc0c0c0), ("darkGray", 0x808080),
    ("darkBlue", 0x000080), ("darkCyan", 0x008080), ("darkGreen", 0x008000), ("darkMagenta", 0x800080), ("darkRed", 0x800000), ("darkYellow", 0x808000), ("black", 0x000000),
];
/// 줄 간격과 문단 뒤의 간격(포인트)
const LINES: [f64; 6] = [1.0, 1.15, 1.5, 1.6, 2.0, 3.0];
const AFTER: [u32; 5] = [0, 6, 8, 12, 24];

/// 엑셀의 표준 색을 세로로 옅은 것부터 짙은 것까지
const DYES: [[u32; 9]; 5] = [
    [0xffffff, 0xf8d7da, 0xfde3cf, 0xfff3c4, 0xd9f0dd, 0xcdeef0, 0xd6e6fb, 0xe4dcf7, 0xf9d9e9],
    [0xd9dce1, 0xf1a1a8, 0xf9bf8f, 0xffe07a, 0xa3d9ad, 0x92d8dc, 0xa3c6f5, 0xc3b1ee, 0xf0a9cd],
    [0x9aa1ac, 0xe25563, 0xf08a3c, 0xf5c211, 0x4caf62, 0x2fa8b0, 0x4a8ee8, 0x8d6bdc, 0xdb5a9b],
    [0x5b636f, 0xc00000, 0xc55a11, 0xbf8f00, 0x1e7b3a, 0x0f7480, 0x1f5fd0, 0x5b3bb5, 0xa82a6b],
    [0x000000, 0x7b1113, 0x7f3a0b, 0x7a5c00, 0x0e4d24, 0x0a4a52, 0x133d86, 0x3a2475, 0x6b1a44],
];
const SIZES: [u32; 14] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36, 48, 72];
const FONTS: [&str; 22] = ["맑은 고딕", "Malgun Gothic", "굴림", "굴림체", "돋움", "돋움체", "바탕", "바탕체", "궁서", "함초롬바탕", "함초롬돋움", "나눔고딕", "나눔명조", "본고딕", "Pretendard", "Apple SD Gothic Neo", "Calibri", "Arial", "Times New Roman", "Verdana", "Georgia", "Consolas"];
/// 표시 형식의 이름과 코드
const CODES: [(&str, &str); 11] = [
    ("일반", "General"), ("숫자 1,234", "#,##0"), ("숫자 1,234.00", "#,##0.00"), ("원화 ₩1,234", "\"₩\"#,##0"), ("달러 $1,234.00", "\"$\"#,##0.00"), ("백분율 12%", "0%"),
    ("날짜 2026-12-28", "yyyy\\-mm\\-dd"), ("날짜 2026년 12월 28일", "yyyy\"년\"\\ m\"월\"\\ d\"일\""), ("시각 13:30", "hh:mm"), ("만 단위 구분 1,2345", "[>=100000000]#,####,####;[>=10000]#,####;General"), ("텍스트", "@"),
];
const EDGES: [(&str, &str); 5] = [("모든 테두리", "all"), ("바깥쪽 테두리", "box"), ("아래쪽 테두리", "bottom"), ("위쪽 테두리", "top"), ("테두리 없음", "none")];

fn note(text: &str) -> Say { Say::Note(Note::new("edit", keys(text))) }

impl View {
    /// 고른 칸의 지금 서식
    fn worn(&self) -> sheet::Look {
        let Some(s) = &self.sheet else { return Default::default() };
        let (r, c) = s.base(self.sel[0], self.sel[1]);
        let k = s.at(r, c).map(|v| v.s).or_else(|| s.col_look.iter().find(|k| (k.0..=k.1).contains(&c)).map(|k| k.2)).unwrap_or(0);
        s.look(k).clone()
    }
    /// 고른 자리를 파일의 자리로. 걸러지거나 정렬한 행은 이어진 것끼리 나눈다.
    pub(super) fn areas(&self) -> Vec<[u32; 4]> {
        let (Some(s), n) = (&self.sheet, self.norm()) else { return vec![] };
        let to = if n[1] == 0 && n[3] + 1 == s.count[1] { 16_383 } else { n[3] };
        if n[0] == 0 && n[2] + 1 == s.count[0] { return vec![[0, n[1], 1_048_575, to]] }
        let mut l: Vec<[u32; 4]> = vec![];
        for r in (n[0]..=n[2]).map(|i| s.file(i)) {
            match l.last_mut() { Some(a) if a[2] + 1 == r => a[2] = r, _ => l.push([r, n[1], r, to]) }
        }
        l
    }
    pub(super) fn wear(&mut self, look: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        if !self.can_edit() { return }
        let l = self.areas();
        // 머리글을 눌러 모두 골랐으면 있는 칸만 고친다.
        self.put(json!({ "sheet": self.tab, "areas": l, "look": look }), None, false, window, cx);
        self.focus.focus(window, cx);
    }
    fn join(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let (Some(s), n) = (self.sheet.clone().filter(|_| self.can_edit()), self.norm()) else { return };
        if !s.straight(n[0], n[2]) { return cx.emit(note("걸러지거나 정렬한 자리의 칸은 합칠 수 없습니다")) }
        let at = [s.file(n[0]), n[1], s.file(n[2]), n[3]];
        let full = s.filled(n).nth(1).is_some();
        self.put(json!({ "sheet": self.tab, "at": at, "merge": on, "center": true }), None, false, window, cx);
        if on && full { cx.emit(note("합친 칸에는 맨 처음 값만 남습니다. Ctrl+Z로 되돌릴 수 있습니다")) }
    }
    fn joined(&self) -> bool { self.sheet.as_ref().is_some_and(|s| { let (r, c) = s.base(self.sel[0], self.sel[1]); s.joint(r, c).is_some() }) }

    /// 표의 칸에 칠할 색을 고르게 한다.
    pub(super) fn dye_cells(&mut self, cx: &mut Context<Self>) { self.edit.dye = Some(Dye(false, Dip::Cell, self.middle_top())); cx.notify() }
    pub(super) fn rim_list(&self, me: &Entity<View>) -> Vec<Cmd> {
        [("모든 테두리", "all"), ("바깥쪽 테두리", "box"), ("굵은 바깥쪽 테두리", "thick"), ("위쪽 테두리", "top"), ("아래쪽 테두리", "bottom"), ("테두리 없음", "none")]
            .map(|(n, k)| Cmd::new(n, "", act(me, move |s, _, cx| s.table(json!({ "do": "edge", "kind": k }), cx)))).into()
    }

    // ── 링크 ──

    /// 고른 글에 닿은 링크까지 넓힌 자리와, 닿은 링크의 주소. 링크가 없으면 둘째가 없다.
    fn linked_text(&self) -> Option<([Pos; 2], Option<String>)> {
        let d = self.pages.as_ref()?;
        let held = self.shape_text().filter(|_| !self.writing());
        let [mut a, mut b] = held.map_or(self.picked_text(), |r| [r.start, r.end]);
        let mut to: Option<&Goal> = None;
        let links = || d.pins.iter().filter_map(|(r, k)| match k { Pin::Link(g) if r.end > r.start => Some((r, g)), _ => None });
        // 서식이 다른 글로 나뉜 링크는 같은 곳을 가리키며 붙어 있다.
        while let Some((r, g)) = links().find(|(r, g)| (r.start < a || r.end > b) && if a == b { r.start <= a && b <= r.end } else { r.start < b && a < r.end || to.is_some_and(|t| t == *g) && (r.start == b || r.end == a) }) { (a, b, to) = (a.min(r.start), b.max(r.end), to.or(Some(g))) }
        let to = to.or_else(|| links().find(|(r, _)| r.start < b && a < r.end).map(|l| l.1));
        let at = if a == b { self.edit.caret.as_ref().map(|c| [c.pick[1]; 2])? } else { [d.pos(a)?, d.pos(b)?] };
        Some((at, to.map(|g| if let Goal::Url(u) = g { u.to_string() } else { String::new() })))
    }
    pub(super) fn has_link(&self) -> bool { if self.is_word() { self.linked_text().is_some_and(|l| l.1.is_some()) } else { self.link_at(self.sel[0], self.sel[1]).is_some() } }
    pub(super) fn link_commands(&self, me: &Entity<View>) -> [Cmd; 2] {
        let on = self.has_link();
        [Cmd::new(if on { "링크 고치기" } else { "링크 넣기" }, "Ctrl+Shift+K", act(me, |s, w, cx| s.ask_link(w, cx))).own(), Cmd::new("링크 빼기", "", act(me, |s, w, cx| s.drop_link(w, cx))).off(!on)].map(|c| c.of("고치기"))
    }
    /// 오른쪽 단추 메뉴에 넣을 것
    pub(super) fn link_menu(&self, all: &[Cmd]) -> Vec<Cmd> { all.iter().filter(|c| ["링크 넣기", "링크 고치기", "링크 빼기"].contains(&&*c.name) && !c.off).cloned().collect() }
    /// 링크를 걸 주소를 묻는다. 이미 걸려 있으면 그 주소를 보여 준다.
    pub(super) fn ask_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.stop_pen(cx);
        let me = cx.entity();
        let (old, go): (Option<String>, crate::over::Told) = if self.is_word() {
            // 쪽을 다시 놓는 중이면 링크가 어디까지인지 알 수 없다.
            if self.edit.stale { return self.edit.held.push_back(word::Held::Link) }
            let Some((at, old)) = self.linked_text() else { return cx.emit(note("링크를 걸 글을 먼저 골라 주세요")) };
            (old, Rc::new(move |t, _, cx| me.update(cx, |s, cx| { s.write("/api/edit", json!({ "at": at, "link": t }), cx); })))
        } else {
            if !self.can_edit() || !self.is_sheets() { return }
            (self.link_at(self.sel[0], self.sel[1]), Rc::new(move |t, w, cx| me.update(cx, |s, cx| s.link_cells(json!(t), w, cx))))
        };
        cx.emit(Say::Ask(if old.is_some() { "링크 고치기" } else { "링크 넣기" }, if self.is_word() { "웹 주소나 메일 주소" } else { "웹 주소, 메일 주소, #시트이름!A1" }, old.unwrap_or_default(), go));
    }
    pub(super) fn drop_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_word() { return self.link_cells(Value::Null, window, cx) }
        if let Some((at, Some(_))) = self.linked_text().filter(|_| !self.edit.stale) { self.write("/api/edit", json!({ "at": at, "link": null }), cx); }
    }
    fn link_cells(&mut self, to: Value, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), l) = (self.sheet.clone().filter(|_| self.can_edit()), self.areas()) else { return };
        let (r, c) = s.base(self.sel[0], self.sel[1]);
        // 빈 칸에는 링크를 건 뒤에 주소를 글로 적는다.
        let bare = (to.is_string() && s.filled(self.norm()).next().is_none()).then(|| json!([[r, c, to]]));
        self.put(json!({ "sheet": self.tab, "areas": l, "link": to, "bare": bare, "group": self.edit.turn as u64 + 1 }), None, false, window, cx);
        self.focus.focus(window, cx);
    }

    pub(super) fn look_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let l = self.worn();
        let font = |name: &'static str, key: &'static str, k: &'static str, on: bool| Cmd::new(name, key, act(me, move |s, w, cx| s.wear(json!({ "font": { k: if on { "" } else { "1" } } }), w, cx))).on(on);
        let to = |name: &'static str, v: Value| Cmd::new(name, "", act(me, move |s, w, cx| s.wear(v.clone(), w, cx)));
        let side = |name: &'static str, v: &'static str, on: bool| to(name, json!({ "align": { "horizontal": if on { "general" } else { v } } })).on(on);
        let mut o = vec![
            font("굵게", "Ctrl+B", "b", l.bold), font("기울임꼴", "Ctrl+I", "i", l.italic), font("밑줄", "Ctrl+U", "u", l.under), font("취소선", "", "strike", l.strike),
            side("왼쪽 맞춤", "left", l.h == sheet::Side::Start), side("가운데 맞춤", "center", l.h == sheet::Side::Mid), side("오른쪽 맞춤", "right", l.h == sheet::Side::End),
            to("셀 안에서 줄 바꿈", json!({ "align": { "wrapText": if l.wrap { "0" } else { "1" } } })).on(l.wrap),
            Cmd::new("칸 합치고 가운데 맞춤", "", act(me, |s, w, cx| { let on = !s.joined(); s.join(on, w, cx) })).on(self.joined()),
            to("소수 자릿수 늘리기", json!({ "places": 1 })), to("소수 자릿수 줄이기", json!({ "places": -1 })),
            to("서식 지우기", json!({ "clear": true })),
        ];
        o.extend(EDGES.iter().map(|(n, k)| to(n, json!({ "border": k }))));
        o.push(Cmd::new("서식 도구 줄", "", Rc::new(|_, cx| crate::prefs::change(cx, |p| p.tools = !p.tools))).on(self.tools));
        o.into_iter().map(|c| if c.key.is_empty() { c } else { c.own() }).map(|c| c.of("서식")).collect()
    }

    pub(super) fn drop_list(&self, at: Point<Pixels>, l: Vec<Cmd>, cx: &mut Context<Self>) { cx.emit(Say::List(at, l)) }

    fn pick_size(&self, at: Point<Pixels>, now: f32, cx: &mut Context<Self>) {
        let me = cx.entity();
        self.drop_list(at, SIZES.iter().map(|n| Cmd::new(n.to_string(), "", act(&me, move |s, w, cx| s.style_text(json!({ "font": { "sz": n.to_string() } }), json!({ "size": n }), w, cx))).on(*n as f32 == now)).collect(), cx)
    }
    /// 칸에는 `cell`, Word의 글에는 `text`를 입힌다.
    fn style_text(&mut self, cell: Value, text: Value, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_word() { self.dress_text(text, cx); self.focus.focus(window, cx) } else { self.wear(cell, window, cx) }
    }

    pub(super) fn tool_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let word = self.is_word();
        if self.is_pdf() && self.tools { return Some(self.ink_bar(window, cx)) }
        if !self.tools || !word && !self.is_sheets() && !self.is_md() { return None }
        let me = cx.entity();
        // 펼친 목록을 설명이 가리지 않게 한다.
        let calm = self.edit.dye.is_none() && self.edit.grid.is_none() && self.focus.is_focused(window);
        let b = Bar { v: self, t: self.theme(), calm, cmds: if word { self.word_commands(&me) } else if self.is_md() { self.pad_commands(&me) } else { self.edit_commands(&me) } };
        let root = div().id("tools").flex().flex_none().items_center().gap(px(1.0)).h(px(38.0)).px(px(8.0)).bg(rgba(b.t.surface)).border_b_1().border_color(rgba(b.t.line)).overflow_x_scroll();
        Some(if word { self.word_bar(root, b, cx) } else if self.is_md() { self.md_bar(root, b, cx) } else { self.cell_bar(root, b, cx) })
    }
    /// 읽기 모양과 원문을 오가는 단추와, 원문에서 자주 쓰는 기호
    fn md_bar(&self, root: Stateful<Div>, b: Bar, cx: &mut Context<Self>) -> Stateful<Div> {
        let raw = self.ask.raw;
        let way = |id: &'static str, say: &'static str, to: bool, cx: &mut Context<Self>| b.tip(self.button(id, id).when(raw == to, |d| d.bg(rgba(b.t.pick)).text_color(rgba(b.t.mark)).font_weight(FontWeight::SEMIBOLD)), say)
            .on_click(cx.listener(move |s, _, w, cx| { s.set_raw(to, w, cx); s.focus.focus(w, cx) }));
        root.child(way("읽기", "읽기 모양으로 보기 (Ctrl+U)", false, cx)).child(way("원문", "원문 고치기 (Ctrl+U)", true, cx)).when(raw, |r| r.child(b.bar())
            .child(b.one("head", "제목").child(b.pic("heading")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| { let l = s.pad_commands(&cx.entity()).into_iter().filter(|c| c.name.starts_with("제목") || *c.name == *"본문").collect(); s.drop_list(e.position(), l, cx) })))
            .child(b.tool("굵게", "굵게 (Ctrl+B)", b.word(false).font_weight(FontWeight::BOLD).child("가").into_any_element()))
            .child(b.tool("기울임꼴", "기울임꼴 (Ctrl+I)", b.word(false).italic().child("가").into_any_element()))
            .child(b.tool("코드", "코드 (Ctrl+E)", b.pic("code"))).child(b.tool("링크 넣기", "링크 (Ctrl+Shift+K)", b.pic("link")))
            .child(b.tool("글머리 목록", "글머리 목록 (Ctrl+Shift+L)", b.pic("bullets"))).child(b.tool("번호 목록", "번호 목록", b.pic("numbers"))))
    }
    fn ink_bar(&self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let b = Bar { v: self, t: self.theme(), calm: self.focus.is_focused(window), cmds: self.ink_commands(&cx.entity()) };
        let n = self.pages.as_ref().map_or(0, |d| d.marks.len());
        let on = self.read.ink.list;
        div().id("tools").flex().flex_none().items_center().gap(px(1.0)).h(px(38.0)).px(px(8.0)).bg(rgba(b.t.surface)).border_b_1().border_color(rgba(b.t.line)).overflow_x_scroll()
            .children(ink::INKS.map(|(name, say, c)| b.tool(name, say, div().size(px(17.0)).rounded(px(4.0)).border_1().border_color(rgba(b.t.ink & !0xff | 0x30)).bg(rgba(u32::from_be_bytes([c[0], c[1], c[2], 255]))).into_any_element())))
            .child(b.tool("밑줄", "밑줄 (Ctrl+U)", b.word(false).underline().child("가").into_any_element())).child(b.tool("취소선", "취소선", b.word(false).line_through().child("가").into_any_element()))
            .child(b.bar())
            .child(b.one("note", "메모 (Shift+F2)").child(b.pic("note")).on_click(cx.listener(|s, _, _, cx| s.ask_ink(cx)))).child(b.tool("메모나 표시 지우기", "고른 메모나 표시 지우기 (Delete)", b.pic("rub")))
            .child(b.bar())
            .child(b.tip(self.button("inks", format!("메모와 표시 {}", number(n as f64))), "메모와 표시 목록 (Ctrl+Shift+M)").when(on, |d| d.bg(rgba(b.t.pick)).text_color(rgba(b.t.mark))).on_click(cx.listener(|s, _, _, cx| { s.read.ink.list = !s.read.ink.list; cx.notify() })))
    }
    fn cell_bar(&self, root: Stateful<Div>, b: Bar, cx: &mut Context<Self>) -> Stateful<Div> {
        let l = self.worn();
        let (font, size) = (l.font.clone().unwrap_or_else(|| "기본 글꼴".into()), (l.size * 0.75 * 2.0).round() / 2.0);
        b.faces(root, font, size, [l.bold, l.italic, l.under, l.strike], cx)
            .child(b.dye("ink", "글자색", b.ink(), Some(l.fg.unwrap_or(0x000000ff)), true, cx))
            .child(b.dye("fill", "채우기 색", div().h(px(17.0)).child(b.pic("pour")).into_any_element(), l.bg, false, cx))
            .child(b.one("edges", "테두리").child(b.pic("edges")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| { let l = s.look_commands(&cx.entity()).into_iter().filter(|c| EDGES.iter().any(|e| *c.name == *e.0)).collect(); s.drop_list(e.position(), l, cx) })))
            .child(b.bar())
            .child(b.tool("왼쪽 맞춤", "왼쪽 맞춤", b.pic("lefts"))).child(b.tool("가운데 맞춤", "가운데 맞춤", b.pic("mids"))).child(b.tool("오른쪽 맞춤", "오른쪽 맞춤", b.pic("rights")))
            .child(b.tool("셀 안에서 줄 바꿈", "셀 안에서 줄 바꿈", b.pic("wrap"))).child(b.tool("칸 합치고 가운데 맞춤", "칸 합치고 가운데 맞춤", b.pic("merge")))
            .child(b.bar())
            .child(b.drop("code", "표시 형식", "표시 형식".into(), 98.0).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| {
                let me = cx.entity();
                s.drop_list(e.position(), CODES.iter().map(|(n, k)| Cmd::new(*n, "", act(&me, move |s, w, cx| s.wear(json!({ "code": k }), w, cx)))).collect(), cx)
            })))
            .child(b.tool("소수 자릿수 늘리기", "소수 자릿수 늘리기", b.word(false).text_size(px(12.0)).child("+.0").into_any_element()))
            .child(b.tool("소수 자릿수 줄이기", "소수 자릿수 줄이기", b.word(false).text_size(px(12.0)).child("−.0").into_any_element()))
            .child(b.bar())
            .child(b.tool("그림 넣기", "그림 넣기", b.pic("photo"))).child(b.link(cx))
            .child(b.one("chart", "차트 넣기").child(b.pic("chart")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.chart_list(&cx.entity()), cx))))
            .child(b.one("pivot", "피벗 테이블").child(b.pic("pivot")).on_click(cx.listener(|s, _, w, cx| if s.book.pivot.here() { s.pivot_open(cx) } else { s.add_pivot(w, cx) })))
            .child(b.one("rule", "조건부 서식").child(b.pic("rule")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.rule_list(e.position(), &cx.entity()), cx))))
            .child(b.tool("드롭다운 목록", "드롭다운 목록", b.pic("choice"))).child(b.one("note", "메모 (Shift+F2)").child(b.pic("note")).on_click(cx.listener(|s, _, w, cx| s.ask_remark(w, cx))))
            .child(b.tool("서식 지우기", "서식 지우기", b.pic("rub")))
    }
    fn word_bar(&self, root: Stateful<Div>, b: Bar, cx: &mut Context<Self>) -> Stateful<Div> {
        let (l, p) = (self.wears(), self.shaped());
        let deck = self.is_deck();
        let root = if deck {
            root.child(b.drop("new", "새 슬라이드 (Ctrl+M)", "새 슬라이드".into(), 104.0).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.layout_list(&cx.entity()), cx))))
                .child(b.tool("글상자 넣기", "글상자 넣기", b.pic("textbox")))
                .child(b.one("shapes", "도형 넣기").child(b.pic("shapes")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.shape_list(&cx.entity()), cx))))
                .child(b.tool("그림 넣기", "그림 넣기", b.pic("photo"))).child(b.grid(cx)).child(b.bar())
        } else { root.child(b.drop("style", "문단 스타일", word::style_name(&p.style), 104.0).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.styles(&cx.entity()), cx)))) };
        let small = |up: bool| b.word(l.up == if up { 1 } else { -1 }).flex().items_center().child("가").child(div().text_size(px(9.5)).when(up, |d| d.mb(px(7.0))).when(!up, |d| d.mt(px(7.0))).child("2")).into_any_element();
        b.faces(root, l.font.clone(), l.size, [l.bold, l.italic, l.under, l.strike], cx)
            .child(b.tool("위 첨자", "위 첨자", small(true))).child(b.tool("아래 첨자", "아래 첨자", small(false)))
            .child(b.dye("ink", "글자색", b.ink(), Some(l.color), true, cx))
            .child(b.dye("fill", "형광펜", div().h(px(17.0)).child(b.pic("pen")).into_any_element(), Some(l.back).filter(|c| c & 255 > 0), false, cx))
            .child(b.bar())
            .child(b.tool("왼쪽 맞춤", "왼쪽 맞춤 (Ctrl+L)", b.pic("lefts"))).child(b.tool("가운데 맞춤", "가운데 맞춤 (Ctrl+E)", b.pic("mids"))).child(b.tool("오른쪽 맞춤", "오른쪽 맞춤 (Ctrl+Shift+R)", b.pic("rights"))).child(b.tool("양쪽 맞춤", "양쪽 맞춤 (Ctrl+J)", b.pic("fulls")))
            .child(b.bar())
            .child(b.tool("글머리 기호", "글머리 기호 (Ctrl+Shift+L)", b.pic("bullets"))).child(b.tool("번호 매기기", "번호 매기기", b.pic("numbers")))
            .child(b.tool("내어쓰기", "내어쓰기", b.pic("less"))).child(b.tool("들여쓰기", "들여쓰기", b.pic("deeper")))
            .child(b.one("space", "줄과 문단 간격").child(b.pic("space")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| {
                let me = cx.entity();
                let to = |name: String, v: Value| Cmd::new(name, "", act(&me, move |s, _, cx| s.shape(v.clone(), cx)));
                let l = LINES.iter().map(|n| to(format!("줄 간격 {n}"), json!({ "line": n }))).chain([Cmd::line()]).chain(AFTER.iter().map(|n| to(if *n == 0 { "문단 뒤 간격 없음".into() } else { format!("문단 뒤 간격 {n}pt") }, json!({ "after": n })))).collect();
                s.drop_list(e.position(), l, cx)
            })))
            .child(b.bar())
            .map(|r| if deck {
                r.child(b.dye("pour", "도형 채우기", div().h(px(17.0)).child(b.pic("pour")).into_any_element(), None, false, cx)).child(b.dye("edge", "도형 선 색", div().h(px(17.0)).child(b.pic("pen")).into_any_element(), None, true, cx))
                    .child(b.one("wide", "도형 선 굵기").child(b.pic("wide")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.wide_list(&cx.entity()), cx))))
                    .child(b.one("align", "도형 정렬: 앞뒤, 줄 맞추기, 돌리기, 묶기").child(b.pic("align")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.arrange_list(&cx.entity()), cx))))
                    .child(b.one("motion", "화면 전환과 애니메이션").child(b.pic("motion")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.motion_list(&cx.entity()), cx))))
            } else {
                r.child(b.tool("그림 넣기", "그림 넣기", b.pic("photo"))).child(b.grid(cx)).when(p.cell > 0 && self.writing(), |r| r
                    .child(b.tool("칸 합치기", "칸 합치기", b.pic("merge")))
                    .child(b.dye("cell", "칸 배경색", div().h(px(17.0)).child(b.pic("pour")).into_any_element(), None, false, cx))
                    .child(b.one("rims", "칸 테두리").child(b.pic("rims")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.drop_list(e.position(), s.rim_list(&cx.entity()), cx)))))
            })
            .child(b.link(cx))
            .child(b.tool("서식 지우기", "서식 지우기 (Ctrl+Space)", b.pic("rub")))
    }

    /// 표의 크기를 고르는 판
    pub(super) fn grid_box(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (Grid(at, on), t) = (self.edit.grid.as_ref()?, self.theme());
        let on = *on;
        let rows: Vec<_> = (1..=8u32).map(|r| div().flex().children((1..=8u32).map(|c| {
            let lit = r <= on[0] && c <= on[1];
            div().id(("size", (r * 10 + c) as usize)).p(px(1.5)).role(gpui::Role::Button).aria_label(format!("{r}행 {c}열")).cursor_pointer()
                .child(div().size(px(20.0)).rounded(px(3.0)).border_1().border_color(rgba(if lit { t.mark } else { t.line })).when(lit, |d| d.bg(rgba(t.pick))))
                .on_hover(cx.listener(move |s, over: &bool, _, cx| if let Some(g) = s.edit.grid.as_mut().filter(|_| *over) { g.1 = [r, c]; cx.notify() }))
                .on_click(cx.listener(move |s, _, w, cx| { s.edit.grid = None; s.table(json!({ "do": "new", "rows": r, "cols": c }), cx); s.focus.focus(w, cx) }))
        }).collect::<Vec<_>>())).collect();
        let card = div().id("grid-box").occlude().flex().flex_col().p(px(11.0)).rounded(px(12.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).text_size(px(13.0)).shadow_lg().role(gpui::Role::Dialog).aria_label("표 넣기")
            .on_mouse_down_out(cx.listener(|s, _, _, cx| { s.edit.grid = None; cx.notify() }))
            .child(div().pb(px(6.0)).child(if on[0] > 0 { format!("{}행 {}열 표", on[0], on[1]) } else { "표 크기를 고르세요".into() })).children(rows);
        Some(self.pop(*at, "grid-in", card))
    }
    fn pop(&self, at: Point<Pixels>, id: &'static str, card: Stateful<Div>) -> gpui::AnyElement {
        deferred(anchored().position(at + gpui::point(px(-14.0), px(14.0))).snap_to_window_with_margin(px(8.0)).child(card.with_animation(id, gpui::Animation::new(Duration::from_millis(150)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).mt(px(-6.0 * (1.0 - k)))))).with_priority(1).into_any_element()
    }

    /// 자주 쓰는 글꼴 가운데 이 컴퓨터에 있는 것과 이 문서가 쓰는 것
    fn fonts(&self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (me, now) = (cx.entity(), if self.is_word() { Some(self.wears().font) } else { self.worn().font });
        // shortcut: 컴퓨터의 모든 글꼴을 늘어놓지는 않는다. 바라는 사람이 있으면 찾기 칸이 있는 목록으로 바꾼다.
        let here = cx.text_system().all_font_names();
        let mut l: Vec<String> = self.sheet.as_ref().map_or(vec![], |s| s.fonts());
        for w in self.pages.iter().flat_map(|d| &d.wears) { if l.len() < 8 && !l.contains(&w.font) { l.push(w.font.clone()) } }
        let own = l.len();
        l.extend(FONTS.iter().filter(|f| here.iter().any(|h| h == *f)).map(|f| f.to_string()).filter(|f| !l.contains(f)).collect::<Vec<_>>());
        let mut o: Vec<Cmd> = l.into_iter().map(|f| { let on = now.as_ref() == Some(&f); Cmd::new(f.clone(), "", act(&me, move |s, w, cx| s.style_text(json!({ "font": { "name": f } }), json!({ "font": f }), w, cx))).on(on) }).collect();
        if own > 0 && own < o.len() { o.insert(own, Cmd::line()) }
        self.drop_list(at, o, cx);
    }

    /// 색 고르는 판
    pub(super) fn dye_box(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (Dye(ink, shape, at), t) = (self.edit.dye.as_ref()?, self.theme());
        let (ink, cell, shape) = (*ink, *shape == Dip::Cell, *shape == Dip::Shape);
        let word = self.is_word() && !shape && !cell;
        let now = if shape || cell { None } else if word { let w = self.wears(); Some(if ink { w.color } else { w.back }) } else { let l = self.worn(); if ink { l.fg } else { l.bg } };
        let wear = move |s: &mut View, c: Option<u32>, w: &mut Window, cx: &mut Context<View>| {
            let hex = c.map_or(String::new(), |c| format!("{c:06X}"));
            s.edit.dye = None;
            if cell { s.table(json!({ "do": "fill", "color": hex }), cx); return s.focus.focus(w, cx) }
            if shape { s.dye_shapes(ink, hex, cx); return s.focus.focus(w, cx) }
            let mark = c.and_then(|c| MARKS.iter().find(|m| m.1 == c)).map_or("", |m| m.0);
            s.style_text(if ink { json!({ "font": { "color": hex } }) } else { json!({ "fill": hex }) }, if ink { json!({ "color": hex }) } else { json!({ "mark": mark }) }, w, cx)
        };
        let dot = |id: (&'static str, usize), c: u32, cx: &mut Context<Self>| div().id(id).size(px(24.0)).rounded(px(6.0)).bg(rgba(c << 8 | 0xff)).border_1().border_color(rgba(t.ink & !0xff | 0x26)).cursor_pointer()
            .hover(|s| s.border_color(rgba(t.ink))).role(gpui::Role::Button).aria_label(format!("#{c:06X}")).flex().items_center().justify_center()
            .when(now == Some(c << 8 | 0xff), |d| d.child(line("check", if c >> 8 & 255 > 0x90 { 0x000000ff } else { 0xffffffff }, 13.0)))
            .on_click(cx.listener(move |s, _, w, cx| wear(s, Some(c), w, cx)));
        let mut used = self.sheet.as_ref().map_or(vec![], |s| s.dyes(ink));
        for w in self.pages.iter().filter(|_| ink).flat_map(|d| &d.wears) { if used.len() < 9 && !used.contains(&(w.color >> 8)) { used.push(w.color >> 8) } }
        // Word의 형광펜은 정해진 색뿐이다.
        let marks: Vec<Vec<u32>> = MARKS.chunks(5).map(|r| r.iter().map(|m| m.1).collect()).collect();
        let all: Vec<Vec<u32>> = if word && !ink { marks } else { DYES.iter().map(|r| r.to_vec()).collect() };
        let rows: Vec<_> = all.iter().enumerate().map(|(i, r)| div().flex().gap(px(4.0)).children(r.iter().enumerate().map(|(k, c)| dot(("dye", i * 9 + k), *c, cx)).collect::<Vec<_>>())).collect();
        let own: Vec<_> = used.iter().take(9).enumerate().map(|(i, c)| dot(("own", i), *c, cx)).collect();
        let card = div().id("dyes").occlude().flex().flex_col().gap(px(4.0)).p(px(11.0)).rounded(px(12.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).text_size(px(13.0)).shadow_lg()
            .role(gpui::Role::Dialog).aria_label(if shape && ink { "선 색" } else if ink { "글자색" } else if word { "형광펜" } else { "채우기 색" })
            .on_mouse_down_out(cx.listener(|s, _, _, cx| { s.edit.dye = None; cx.notify() }))
            .child(self.button("bare", if shape && ink { "선 없음" } else if ink { "자동 (검정)" } else if word { "형광펜 없음" } else { "채우기 없음" }).justify_start().on_click(cx.listener(move |s, _, w, cx| wear(s, None, w, cx))))
            .children(rows)
            .when(!own.is_empty(), |d| d.child(div().pt(px(5.0)).text_size(px(12.0)).text_color(rgba(t.ink2)).child("이 문서의 색")).child(div().flex().gap(px(4.0)).children(own)));
        Some(self.pop(*at, "dyes-in", card))
    }
}

/// 도구 줄의 단추를 만드는 것
struct Bar<'a> { v: &'a View, t: Theme, calm: bool, cmds: Vec<Cmd> }

impl Bar<'_> {
    fn tip(&self, d: Stateful<Div>, say: &'static str) -> Stateful<Div> { let t = self.t; d.aria_label(say).when(self.calm, |d| d.tooltip(move |_, cx| cx.new(|_| crate::Tip(keys(say).into(), t)).into())) }
    fn one(&self, id: &'static str, say: &'static str) -> Stateful<Div> { self.tip(self.v.button(id, "").w(px(30.0)).px(px(0.0)), say) }
    /// 이름으로 명령을 찾아 같은 일을 시킨다.
    fn tool(&self, name: &'static str, say: &'static str, face: gpui::AnyElement) -> Stateful<Div> {
        let (on, run) = self.cmds.iter().find(|c| *c.name == *name).cloned().map_or((false, None), |c| (c.on == Some(true), c.run));
        self.one(name, say).when(on, |d| d.bg(rgba(self.t.pick))).child(face).on_click(move |_, w, cx| if let Some(f) = &run { f(w, cx) })
    }
    fn pic(&self, n: &'static str) -> gpui::AnyElement { line(n, self.t.ink, 16.0).into_any_element() }
    fn word(&self, on: bool) -> Div { div().text_size(px(14.5)).text_color(rgba(if on { self.t.mark } else { self.t.ink })) }
    fn ink(&self) -> gpui::AnyElement { div().h(px(17.0)).line_height(px(17.0)).text_size(px(13.5)).text_color(rgba(self.t.ink)).child("가").into_any_element() }
    fn bar(&self) -> Div { div().flex_none().w(px(1.0)).h(px(18.0)).mx(px(5.0)).bg(rgba(self.t.line)) }
    fn drop(&self, id: &'static str, say: &'static str, text: String, w: f32) -> Stateful<Div> {
        self.tip(self.v.button(id, "").w(px(w)).px(px(8.0)), say).child(div().flex().items_center().justify_between().w_full().min_w_0().gap(px(4.0)).child(div().min_w_0().truncate().text_color(rgba(self.t.ink)).child(text)).child(line("down", self.t.ink2, 11.0)))
    }
    fn link(&self, cx: &mut Context<View>) -> Stateful<Div> { self.one("link", "링크 (Ctrl+Shift+K)").child(self.pic("link")).on_click(cx.listener(|s, _, w, cx| s.ask_link(w, cx))) }
    fn grid(&self, cx: &mut Context<View>) -> Stateful<Div> { self.one("grid", "표 넣기").child(self.pic("edges")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| { s.edit.grid = Some(Grid(e.position(), [0, 0])); cx.notify() })) }
    /// 색 단추는 지금 색을 밑에 깔아 보인다.
    fn dye(&self, id: &'static str, say: &'static str, face: gpui::AnyElement, now: Option<u32>, ink: bool, cx: &mut Context<View>) -> Stateful<Div> {
        self.one(id, say).child(div().flex().flex_col().items_center().gap(px(1.0)).child(face).child(div().w(px(16.0)).h(px(3.5)).rounded(px(1.0)).map(|d| match now { Some(c) => d.bg(rgba(c)), None => d.border_1().border_color(rgba(self.t.ink2)) })))
            .on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| { s.edit.dye = Some(Dye(ink, match id { "pour" | "edge" => Dip::Shape, "cell" => Dip::Cell, _ => Dip::Text }, e.position())); cx.notify() }))
    }
    /// 글꼴, 크기, 굵게·기울임꼴·밑줄·취소선
    fn faces(&self, root: Stateful<Div>, font: String, size: f32, on: [bool; 4], cx: &mut Context<View>) -> Stateful<Div> {
        root.child(self.drop("font", "글꼴", font, 132.0).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.fonts(e.position(), cx))))
            .child(self.drop("size", "글자 크기", format!("{size}"), 66.0).on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| s.pick_size(e.position(), size, cx))))
            .child(self.bar())
            .child(self.tool("굵게", "굵게 (Ctrl+B)", self.word(on[0]).font_weight(FontWeight::BOLD).child("가").into_any_element()))
            .child(self.tool("기울임꼴", "기울임꼴 (Ctrl+I)", self.word(on[1]).italic().child("가").into_any_element()))
            .child(self.tool("밑줄", "밑줄 (Ctrl+U)", self.word(on[2]).underline().child("가").into_any_element()))
            .child(self.tool("취소선", "취소선", self.word(on[3]).line_through().child("가").into_any_element()))
    }
}
