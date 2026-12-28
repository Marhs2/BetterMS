//! 서식 도구 줄: 글꼴, 크기, 색, 테두리, 정렬, 합치기, 표시 형식

use super::*;
use crate::icon::line;
use gpui::{anchored, deferred};
use serde_json::{json, Value};

/// 색 고르는 판: 글자색인지 채우기인지와 뜬 자리
pub(super) struct Dye(bool, Point<Pixels>);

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

    fn drop_list(&self, at: Point<Pixels>, l: Vec<Cmd>, cx: &mut Context<Self>) { cx.emit(Say::List(at, l)) }

    pub(super) fn tool_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.tools || !self.is_sheets() { return None }
        let (t, l, me) = (self.theme(), self.worn(), cx.entity());
        let cmds = self.look_commands(&me);
        // 펼친 목록을 설명이 가리지 않게 한다.
        let calm = self.edit.dye.is_none() && self.focus.is_focused(window);
        let tip = move |d: Stateful<Div>, say: &'static str| d.aria_label(say).when(calm, |d| d.tooltip(move |_, cx| cx.new(|_| crate::Tip(keys(say).into(), t)).into()));
        let one = |id: &'static str, say: &'static str| tip(self.button(id, "").w(px(30.0)).px(px(0.0)), say);
        // 이름으로 명령을 찾아 같은 일을 시킨다.
        let tool = |name: &'static str, say: &'static str, face: gpui::AnyElement| {
            let c = cmds.iter().find(|c| *c.name == *name).cloned();
            let (on, run) = c.map_or((false, None), |c| (c.on == Some(true), c.run));
            one(name, say).when(on, |d| d.bg(rgba(t.pick))).child(face).on_click(move |_, w, cx| if let Some(f) = &run { f(w, cx) })
        };
        let pic = |n: &'static str| line(n, t.ink, 16.0).into_any_element();
        let word = |on: bool| div().text_size(px(14.5)).text_color(rgba(if on { t.mark } else { t.ink }));
        let bar = || div().flex_none().w(px(1.0)).h(px(18.0)).mx(px(5.0)).bg(rgba(t.line));
        let drop = |id: &'static str, say: &'static str, text: String, w: f32| tip(self.button(id, "").w(px(w)).px(px(8.0)), say).child(div().flex().items_center().justify_between().w_full().min_w_0().gap(px(4.0)).child(div().min_w_0().truncate().text_color(rgba(t.ink)).child(text)).child(line("down", t.ink2, 11.0)));
        // 색 단추는 지금 색을 밑에 깔아 보인다.
        let dye = |id: &'static str, say: &'static str, face: gpui::AnyElement, now: Option<u32>, ink: bool, cx: &mut Context<Self>| one(id, say).child(div().flex().flex_col().items_center().gap(px(1.0)).child(face).child(div().w(px(16.0)).h(px(3.5)).rounded(px(1.0)).map(|d| match now { Some(c) => d.bg(rgba(c)), None => d.border_1().border_color(rgba(t.ink2)) })))
            .on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| { s.edit.dye = Some(Dye(ink, e.position())); cx.notify() }));
        let (font, size) = (l.font.clone().unwrap_or_else(|| "기본 글꼴".into()), (l.size * 0.75 * 2.0).round() / 2.0);
        Some(div().id("tools").flex().flex_none().items_center().gap(px(1.0)).h(px(38.0)).px(px(8.0)).bg(rgba(t.surface)).border_b_1().border_color(rgba(t.line)).overflow_x_scroll()
            .child(drop("font", "글꼴", font, 132.0).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| s.fonts(e.position(), cx))))
            .child(drop("size", "글자 크기", format!("{size}"), 58.0).on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| {
                let me = cx.entity();
                s.drop_list(e.position(), SIZES.iter().map(|n| Cmd::new(n.to_string(), "", act(&me, move |s, w, cx| s.wear(json!({ "font": { "sz": n.to_string() } }), w, cx))).on(*n as f32 == size)).collect(), cx)
            })))
            .child(bar())
            .child(tool("굵게", "굵게 (Ctrl+B)", word(l.bold).font_weight(FontWeight::BOLD).child("가").into_any_element()))
            .child(tool("기울임꼴", "기울임꼴 (Ctrl+I)", word(l.italic).italic().child("가").into_any_element()))
            .child(tool("밑줄", "밑줄 (Ctrl+U)", word(l.under).underline().child("가").into_any_element()))
            .child(tool("취소선", "취소선", word(l.strike).line_through().child("가").into_any_element()))
            .child(dye("ink", "글자색", div().h(px(17.0)).line_height(px(17.0)).text_size(px(13.5)).text_color(rgba(t.ink)).child("가").into_any_element(), Some(l.fg.unwrap_or(0x000000ff)), true, cx))
            .child(dye("fill", "채우기 색", div().h(px(17.0)).child(pic("pour")).into_any_element(), l.bg, false, cx))
            .child(one("edges", "테두리").child(pic("edges")).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| { let l = s.look_commands(&cx.entity()).into_iter().filter(|c| EDGES.iter().any(|e| *c.name == *e.0)).collect(); s.drop_list(e.position(), l, cx) })))
            .child(bar())
            .child(tool("왼쪽 맞춤", "왼쪽 맞춤", pic("lefts"))).child(tool("가운데 맞춤", "가운데 맞춤", pic("mids"))).child(tool("오른쪽 맞춤", "오른쪽 맞춤", pic("rights")))
            .child(tool("셀 안에서 줄 바꿈", "셀 안에서 줄 바꿈", pic("wrap"))).child(tool("칸 합치고 가운데 맞춤", "칸 합치고 가운데 맞춤", pic("merge")))
            .child(bar())
            .child(drop("code", "표시 형식", "표시 형식".into(), 98.0).on_click(cx.listener(|s, e: &gpui::ClickEvent, _, cx| {
                let me = cx.entity();
                s.drop_list(e.position(), CODES.iter().map(|(n, k)| Cmd::new(*n, "", act(&me, move |s, w, cx| s.wear(json!({ "code": k }), w, cx)))).collect(), cx)
            })))
            .child(tool("소수 자릿수 늘리기", "소수 자릿수 늘리기", word(false).text_size(px(12.0)).child("+.0").into_any_element()))
            .child(tool("소수 자릿수 줄이기", "소수 자릿수 줄이기", word(false).text_size(px(12.0)).child("−.0").into_any_element()))
            .child(bar())
            .child(tool("서식 지우기", "서식 지우기", pic("rub"))))
    }

    /// 자주 쓰는 글꼴 가운데 이 컴퓨터에 있는 것과 이 문서가 쓰는 것
    fn fonts(&self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(s), me, now) = (&self.sheet, cx.entity(), self.worn().font) else { return };
        // shortcut: 컴퓨터의 모든 글꼴을 늘어놓지는 않는다. 바라는 사람이 있으면 찾기 칸이 있는 목록으로 바꾼다.
        let here = cx.text_system().all_font_names();
        let mut l: Vec<String> = s.fonts();
        let own = l.len();
        l.extend(FONTS.iter().filter(|f| here.iter().any(|h| h == *f)).map(|f| f.to_string()).filter(|f| !l.contains(f)).collect::<Vec<_>>());
        let mut o: Vec<Cmd> = l.into_iter().map(|f| { let on = now.as_ref() == Some(&f); Cmd::new(f.clone(), "", act(&me, move |s, w, cx| s.wear(json!({ "font": { "name": f } }), w, cx))).on(on) }).collect();
        if own > 0 && own < o.len() { o.insert(own, Cmd::line()) }
        self.drop_list(at, o, cx);
    }

    /// 색 고르는 판
    pub(super) fn dye_box(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (Dye(ink, at), t) = (self.edit.dye.as_ref()?, self.theme());
        let (ink, l) = (*ink, self.worn());
        let now = if ink { l.fg } else { l.bg };
        let wear = move |s: &mut View, c: Option<u32>, w: &mut Window, cx: &mut Context<View>| {
            let hex = c.map_or(String::new(), |c| format!("{c:06X}"));
            s.edit.dye = None;
            s.wear(if ink { json!({ "font": { "color": hex } }) } else { json!({ "fill": hex }) }, w, cx)
        };
        let dot = |id: (&'static str, usize), c: u32, cx: &mut Context<Self>| div().id(id).size(px(24.0)).rounded(px(6.0)).bg(rgba(c << 8 | 0xff)).border_1().border_color(rgba(t.ink & !0xff | 0x26)).cursor_pointer()
            .hover(|s| s.border_color(rgba(t.ink))).role(gpui::Role::Button).aria_label(format!("#{c:06X}")).flex().items_center().justify_center()
            .when(now == Some(c << 8 | 0xff), |d| d.child(line("check", if c >> 8 & 255 > 0x90 { 0x000000ff } else { 0xffffffff }, 13.0)))
            .on_click(cx.listener(move |s, _, w, cx| wear(s, Some(c), w, cx)));
        let used = self.sheet.as_ref().map_or(vec![], |s| s.dyes(ink));
        let rows: Vec<_> = DYES.iter().enumerate().map(|(i, r)| div().flex().gap(px(4.0)).children(r.iter().enumerate().map(|(k, c)| dot(("dye", i * 9 + k), *c, cx)).collect::<Vec<_>>())).collect();
        let own: Vec<_> = used.iter().take(9).enumerate().map(|(i, c)| dot(("own", i), *c, cx)).collect();
        let card = div().id("dyes").occlude().flex().flex_col().gap(px(4.0)).p(px(11.0)).rounded(px(12.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).text_size(px(13.0)).shadow_lg()
            .role(gpui::Role::Dialog).aria_label(if ink { "글자색" } else { "채우기 색" })
            .on_mouse_down_out(cx.listener(|s, _, _, cx| { s.edit.dye = None; cx.notify() }))
            .child(self.button("bare", if ink { "자동 (검정)" } else { "채우기 없음" }).justify_start().on_click(cx.listener(move |s, _, w, cx| wear(s, None, w, cx))))
            .children(rows)
            .when(!own.is_empty(), |d| d.child(div().pt(px(5.0)).text_size(px(12.0)).text_color(rgba(t.ink2)).child("이 문서의 색")).child(div().flex().gap(px(4.0)).children(own)));
        Some(deferred(anchored().position(*at + gpui::point(px(-14.0), px(14.0))).snap_to_window_with_margin(px(8.0)).child(card.with_animation("dyes-in", gpui::Animation::new(Duration::from_millis(150)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).mt(px(-6.0 * (1.0 - k)))))).with_priority(1).into_any_element())
    }
}
