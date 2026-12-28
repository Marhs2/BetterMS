//! 용지와 여백, 머리글과 바닥글, 쪽 번호. 머리글은 그 쪽에서 바로 고친다.

use super::edit::note;
use super::*;
use crate::page::Pos;
use serde_json::{json, Value};

/// mm를 px로
fn mm(v: f64) -> f64 { v * 96.0 / 25.4 }
/// 글에 적힌 수들. `20, 15.5`처럼 무엇으로 나눠도 된다.
fn numbers(t: &str) -> Vec<f64> { t.split(|c: char| !c.is_ascii_digit() && c != '.').filter_map(|n| n.parse().ok()).collect() }
/// (이름, 짧은 변, 긴 변). mm
const PAPERS: [(&str, f64, f64); 6] = [("A4", 210.0, 297.0), ("A3", 297.0, 420.0), ("A5", 148.0, 210.0), ("B4", 257.0, 364.0), ("B5", 182.0, 257.0), ("레터", 215.9, 279.4)];

impl View {
    pub(super) fn hangul(&self) -> bool { std::path::Path::new(&*self.path).extension().is_some_and(|e| e.to_string_lossy().to_lowercase().starts_with("hwp")) }
    /// 머리글과 바닥글을 부르는 이름
    fn band_name(&self, foot: bool) -> &'static str { match (self.hangul(), foot) { (true, false) => "머리말", (true, _) => "꼬리말", (_, false) => "머리글", _ => "바닥글" } }
    fn page_now(&self) -> usize { self.pages.as_ref().map_or(0, |d| d.at(Sight { scroll: self.goal, ..self.sight() }).min(d.pages.len().saturating_sub(1))) }
    /// 그 쪽의 본문에서 가장 가까운 자리. 구역을 가리킬 때 쓴다.
    fn body_near(&self, page: usize) -> Option<Pos> {
        let d = self.pages.as_ref()?;
        let on = |i: usize| d.pages[i].slices.iter().filter(|s| s.body).flat_map(|s| d.lines(s)).map(|l| l.text.start).filter(|t| d.band.as_ref().is_none_or(|b| !b.1.contains(t))).min();
        (0..=page.min(d.pages.len() - 1)).rev().chain(page + 1..d.pages.len()).find_map(|i| d.pos(on(i)?))
    }
    fn body_at(&self) -> Option<[Pos; 2]> {
        let own = self.edit.caret.as_ref().filter(|_| self.read.way.band.is_none()).map(|c| [c.pick[0].min(c.pick[1]), c.pick[0].max(c.pick[1])]);
        own.or_else(|| self.body_near(self.page_now()).map(|p| [p; 2]))
    }
    /// 문서의 구역을 고친다. 커서는 그대로 둔다.
    pub(super) fn set_page(&mut self, mut body: Value, cx: &mut Context<Self>) {
        if self.edit.stale { return cx.emit(note("잠시 뒤에 다시 해 주세요")) }
        let Some(at) = self.body_at() else { return };
        body["at"] = json!(at);
        self.write("/api/edit", body, cx);
    }

    // ── 머리글 ──

    /// 누른 자리가 머리글이나 바닥글의 자리인지: (쪽, 바닥글인지)
    pub(super) fn band_zone(&self, d: &Doc, p: [f64; 2]) -> Option<(u32, bool)> {
        let (i, q) = d.over(self.sight(), p).filter(|_| !d.roll && !d.deck && !d.seats.is_empty())?;
        let [top, end] = d.pages[i].body;
        (q[1] < top || q[1] > end).then_some((i as u32, q[1] > end))
    }
    /// 누른 것이 머리글을 드나드는 일이면 하고 참을 준다.
    pub(super) fn band_down(&mut self, d: &Doc, e: &MouseDownEvent, p: [f64; 2], cx: &mut Context<Self>) -> bool {
        let now = self.read.way.band;
        if now.is_none() && e.click_count != 2 || self.edit.moving { return false }
        let to = self.band_zone(d, p).filter(|z| e.click_count == 2 || d.bands.iter().any(|b| (b.page, b.foot) == *z));
        if to == now { return false }
        self.turn_band(to, cx);
        if self.edit.stale { self.edit.held.push_back(word::Held::Down(e.clone())) }
        true
    }
    /// 그 쪽의 머리글을 고친다. 없으면 만든다. `None`이면 본문으로 돌아간다.
    pub(super) fn turn_band(&mut self, to: Option<(u32, bool)>, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone().filter(|_| !self.edit.stale) else { return cx.emit(note("잠시 뒤에 다시 해 주세요")) };
        self.stop_pen(cx);
        let old = std::mem::replace(&mut self.read.way.band, to);
        if let Some((page, foot)) = to.filter(|t| !d.bands.iter().any(|b| (b.page, b.foot) == *t)) {
            let at = self.body_near(page as usize).map(|p| [p; 2]);
            if !self.write("/api/edit", json!({ "at": at, "band": { "foot": foot, "kind": d.pages[page as usize].kind } }), cx) { self.read.way.band = old }
            return;
        }
        (self.edit.caret, self.text) = (None, [0; 2]);
        self.relay(cx);
    }
    /// 쪽을 다시 놓은 뒤: 커서가 머리글에 있으면 그 쪽의 머리글을 열고, 본문에 있으면 닫는다.
    pub(super) fn follow_band(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone().filter(|d| !d.deck) else { return };
        let band = self.read.way.band;
        let to = match self.caret() {
            Some([p, _]) if d.seats.iter().any(|s| s.at[0] == p) => band.filter(|_| d.band.as_ref().is_some_and(|b| (b.0[0]..=b.0[1]).contains(&p))),
            Some([p, _]) => { let now = self.page_now() as u32; d.bands.iter().filter(|b| (b.paras[0]..=b.paras[1]).contains(&p)).min_by_key(|b| b.page.abs_diff(now)).map(|b| (b.page, b.foot)) }
            None => { if band.is_some() && d.band.is_some() && self.edit.held.is_empty() { if let Some(p) = self.edge(false) { self.set_caret([p; 2], false, cx); self.show_pick(); self.follow_caret() } } band }
        };
        if to != band { self.read.way.band = to; self.relay(cx) }
    }
    /// 고치고 있는 머리글의 경계와 이름표. 본문은 흐리게 덮는다.
    pub(super) fn band_box(&self, d: &Doc) -> Vec<gpui::AnyElement> {
        let Some((page, foot)) = self.read.way.band.filter(|_| d.band.is_some()) else { return vec![] };
        let (s, t, p) = (self.sight(), self.theme(), &d.pages[page as usize]);
        let [x, y] = d.corner(p, s, d.size()[0]);
        let [a, b] = p.body.map(|v| y + v as f64 * s.zoom);
        let (wide, ink) = (px((p.w as f64 * s.zoom) as f32), t.accent);
        let line = |at: f64| div().absolute().left(px(x as f32)).top(px(at as f32)).w(wide).h(px(1.0)).bg(rgba(ink & 0xffffff00 | 0x88)).into_any_element();
        let at = if foot { b } else { a };
        let tag = div().absolute().left(px(x as f32 + 10.0)).top(px(if foot { at as f32 - 20.0 } else { at as f32 + 1.0 })).h(px(19.0)).px(px(7.0)).rounded(px(3.0)).bg(rgba(ink)).text_color(rgba(0xffffffff)).text_size(px(11.0)).flex().items_center().child(self.band_name(foot));
        vec![div().absolute().left(px(x as f32)).top(px(a as f32)).w(wide).h(px((b - a).max(0.0) as f32)).bg(rgba(t.tone.lift(0xffffff99))).into_any_element(), line(at), tag.into_any_element()]
    }

    // ── 명령 ──

    pub(super) fn page_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let Some(d) = self.pages.as_ref().filter(|d| !d.deck && !d.seats.is_empty()) else { return vec![] };
        let (at, now) = (self.middle_top(), self.page_now());
        let title = d.pages.get(now).is_some_and(|p| p.title);
        let mut l: Vec<Cmd> = [false, true].map(|foot| Cmd::new(format!("{} 고치기", self.band_name(foot)), "", act(me, move |s, _, cx| { let to = Some((s.page_now() as u32, foot)); s.turn_band(to, cx) })).off(d.roll)).into();
        l.push(Cmd::new("쪽 번호", "", act(me, move |s, _, cx| s.drop_list(at, s.number_list(&cx.entity()), cx))));
        l.push(Cmd::new("첫 쪽 다르게", "", act(me, move |s, _, cx| s.set_page(json!({ "first": !title }), cx))).on(title));
        l.push(Cmd::new("용지와 여백", "", act(me, move |s, _, cx| s.drop_list(at, s.paper_list(&cx.entity()), cx))));
        l.into_iter().map(|c| c.of("쪽")).collect()
    }
    fn number_list(&self, me: &Entity<View>) -> Vec<Cmd> {
        let mut l: Vec<Cmd> = [("아래 가운데", "bottom-center"), ("아래 오른쪽", "bottom-right"), ("아래 왼쪽", "bottom-left"), ("위 가운데", "top-center"), ("위 오른쪽", "top-right"), ("위 왼쪽", "top-left"), ("쪽 번호 빼기", "")]
            .map(|(n, k)| Cmd::new(n, "", act(me, move |s, _, cx| s.set_page(json!({ "number": k }), cx)))).into();
        if self.read.way.band.is_some() && self.writing() {
            l.insert(0, Cmd::line());
            for (n, k) in [("커서 자리에 전체 쪽 수", "NUMPAGES"), ("커서 자리에 쪽 번호", "PAGE")] {
                l.insert(0, Cmd::new(n, "", act(me, move |s, _, cx| if let Some(c) = &s.edit.caret { let at = [c.pick[0].min(c.pick[1]), c.pick[0].max(c.pick[1])]; s.write("/api/edit", json!({ "at": at, "field": k }), cx); })));
            }
        }
        l
    }
    fn paper_list(&self, me: &Entity<View>) -> Vec<Cmd> {
        let Some((d, i)) = self.pages.as_ref().and_then(|d| { let (i, _) = d.pages.iter().enumerate().nth(self.page_now())?; Some((d, i)) }) else { return vec![] };
        let p = &d.pages[i];
        let set = |name: String, v: Value| Cmd::new(name, "", act(me, move |s, _, cx| s.set_page(json!({ "paper": v }), cx)));
        let near = |a: f64, b: f64| (a - b).abs() < 2.0;
        let (w, h) = ((p.w.min(p.h)) as f64, (p.w.max(p.h)) as f64);
        let mut l = vec![set("세로 방향".into(), json!({ "wide": false })).on(p.w <= p.h), set("가로 방향".into(), json!({ "wide": true })).on(p.w > p.h), Cmd::line()];
        l.extend(PAPERS.map(|(n, a, b)| set(format!("{n} ({a} × {b} mm)"), json!({ "size": [mm(a), mm(b)] })).on(near(w, mm(a)) && near(h, mm(b)))));
        let me2 = me.clone();
        let ask = |name: &'static str, hint: &'static str, old: String, make: fn(&[f64]) -> Option<Value>| {
            let me = me2.clone();
            Cmd::new(format!("{name}…"), "", act(&me2, move |_, _, cx| {
                let me = me.clone();
                cx.emit(Say::Ask(name, hint, old.clone(), Rc::new(move |t, _, cx| me.update(cx, |s, cx| match make(&numbers(&t)) { Some(v) => s.set_page(json!({ "paper": v }), cx), None => cx.emit(note("수를 빠짐없이 적어 주세요")) }))));
            }))
        };
        let say = |v: f32| { let n = (v as f64 * 25.4 / 96.0 * 10.0).round() / 10.0; n.to_string() };
        l.push(ask("용지 크기", "가로와 세로 (mm)", format!("{}, {}", say(p.w), say(p.h)), |n| { let [w, h] = n else { return None }; Some(json!({ "size": [mm(*w), mm(*h)], "wide": w > h })) }));
        l.push(Cmd::line());
        // 한글은 머리말이 차지하는 높이를 여백과 따로 센다.
        let sets = if self.hangul() { [("보통 여백", [20.0, 15.0, 30.0, 30.0]), ("좁은 여백", [10.0, 10.0, 15.0, 15.0]), ("넓은 여백", [30.0, 25.0, 40.0, 40.0])] } else { [("보통 여백", [30.0, 25.4, 25.4, 25.4]), ("좁은 여백", [12.7, 12.7, 12.7, 12.7]), ("넓은 여백", [25.4, 25.4, 50.8, 50.8])] };
        let edge = |v: &[f64]| json!({ "mt": mm(v[0]), "mb": mm(v[1]), "ml": mm(v[2]), "mr": mm(v[3]) });
        l.extend(sets.map(|(n, v)| set(n.into(), edge(&v)).on((0..4).all(|i| near(p.edge[i] as f64, mm(v[i]))))));
        l.push(ask("여백", "위, 아래, 왼쪽, 오른쪽 (mm)", p.edge.map(say).join(", "), |n| (n.len() == 4).then(|| json!({ "mt": mm(n[0]), "mb": mm(n[1]), "ml": mm(n[2]), "mr": mm(n[3]) }))));
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::word::tests::{keys, line, open, put};
    use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext};

    fn click(v: &Entity<View>, page: usize, y: f32, n: usize, cx: &mut VisualTestContext) {
        let at = v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); let p = &d.pages[page]; let o = d.corner(p, v.sight(), d.size()[0]); v.area.origin + gpui::point(px((o[0] + (p.edge[2] as f64 + 30.0) * v.zoom) as f32), px((o[1] + y as f64 * v.zoom) as f32)) });
        for i in 1..=n {
            cx.simulate_event(MouseDownEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: i, first_mouse: false });
            cx.simulate_event(gpui::MouseUpEvent { position: at, modifiers: Modifiers::default(), button: MouseButton::Left, click_count: i });
            cx.run_until_parked();
        }
    }
    fn state(v: &Entity<View>, cx: &mut VisualTestContext) -> (Option<(u32, bool)>, Option<Pos>, String) {
        v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); (v.read.way.band, v.caret(), d.band.as_ref().map_or(String::new(), |b| d.text[b.1.start as usize..b.1.end as usize].trim_end().into())) })
    }

    #[gpui::test]
    fn headers_are_edited_on_the_page(cx: &mut TestAppContext) {
        for f in ["보고서.docx", "공문.hwpx"] {
            let (v, path, cx) = open("band", f, cx);
            let body = v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.clone());
            // 두 번 누르면 바닥글을 만들거나 연다.
            let h = v.read_with(cx, |v, _| v.pages.as_ref().unwrap().pages.last().unwrap().h);
            v.update_in(cx, |v, _, cx| { v.goal = [0.0, 1e9]; v.scroll_to(v.goal); v.scroll = v.goal; cx.notify() });
            cx.run_until_parked();
            let last = v.read_with(cx, |v, _| v.pages.as_ref().unwrap().pages.len() - 1);
            click(&v, last, h - 20.0, 2, cx);
            let (band, at, _) = state(&v, cx);
            assert_eq!(band, Some((last as u32, true)), "{f}");
            let at = at.unwrap();
            // 쓴 글은 그 안에만 들어가고, 모두 고르기도 그 안만 고른다.
            v.update_in(cx, |v, _, cx| { let p = v.edge(true).unwrap(); v.set_caret([p; 2], false, cx); v.show_pick() });
            keys(cx, "enter x y z");
            assert!(state(&v, cx).2.ends_with("xyz"), "{f} {:?}", state(&v, cx));
            keys(cx, "ctrl-a");
            v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); assert!(v.text[0] >= d.band.as_ref().unwrap().1.start, "{f}") });
            keys(cx, "ctrl-b");
            assert!(v.read_with(cx, |v, _| v.wears().bold), "{f}");
            // 본문을 누르면 돌아가고, 되돌리면 다시 머리글로 온다.
            click(&v, last, h / 2.0, 1, cx);
            let (band, now, _) = state(&v, cx);
            assert!(band.is_none() && now.is_some_and(|n| n != at), "{f}");
            assert_eq!(v.read_with(cx, |v, _| v.pages.as_ref().unwrap().text.clone()), body, "{f}");
            keys(cx, "ctrl-z");
            assert!(state(&v, cx).0.is_some_and(|b| b.1), "{f}");
            keys(cx, "escape");
            assert_eq!(state(&v, cx).0, None, "{f}");
            // 쪽 번호와 용지는 커서를 옮기지 않는다.
            let p = v.read_with(cx, |v, _| v.body_near(0).unwrap());
            put(&v, p, cx);
            let was = (state(&v, cx).1, line(&v, p[0], cx));
            v.update_in(cx, |v, _, cx| v.set_page(json!({ "paper": { "wide": true, "ml": 50.0 } }), cx));
            cx.run_until_parked();
            v.update_in(cx, |v, _, cx| v.set_page(json!({ "number": "top-right" }), cx));
            cx.run_until_parked();
            let now = state(&v, cx).1.unwrap();
            assert_eq!(line(&v, now[0], cx), was.1, "{f}");
            v.read_with(cx, |v, _| { let p = &v.pages.as_ref().unwrap().pages[0]; assert!(p.w > p.h && (p.edge[2] - 50.0).abs() < 1.0, "{f} {:?}", p.edge) });
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            let _ = path;
        }
        assert_eq!(numbers("20, 15.5mm / 30"), [20.0, 15.5, 30.0]);
    }

    /// 옛 한글 문서는 있던 머리말과 용지를 고칠 수 있다. 새 꼬리말은 만들지 못하고 본문에 남는다.
    #[gpui::test]
    fn old_hangul_headers(cx: &mut TestAppContext) {
        let (v, _, cx) = open("oldband", "옛공문.hwp", cx);
        click(&v, 0, 20.0, 2, cx);
        assert_eq!(state(&v, cx).0, Some((0, false)));
        cx.simulate_input("새");
        assert!(state(&v, cx).2.contains('새'), "{:?}", state(&v, cx));
        keys(cx, "escape");
        v.update_in(cx, |v, _, cx| v.set_page(json!({ "paper": { "wide": true, "ml": 50.0 } }), cx));
        cx.run_until_parked();
        let h = v.read_with(cx, |v, _| { let p = &v.pages.as_ref().unwrap().pages[0]; assert!(p.w > p.h && (p.edge[2] - 50.0).abs() < 1.0, "{:?}", p.edge); p.h });
        click(&v, 0, h - 20.0, 2, cx);
        assert_eq!(state(&v, cx).0, None);
    }
}
