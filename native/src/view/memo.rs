//! Word와 한글의 메모 쓰기: 넣기, 고치기, 답글, 해결, 지우기

use super::edit::note;
use super::*;
use crate::page::{Memo, Pin, Pos, Way};
use serde_json::{json, Value};

const HINT: &str = "메모 (줄을 바꾸려면 Shift+Enter)";
/// 오른쪽 단추 메뉴에도 두는 것
const NAMES: [&str; 6] = ["메모 넣기", "메모 고치기", "메모에 답글 달기", "메모 해결", "메모 다시 열기", "메모 지우기"];

impl View {
    /// 메모를 붙일 글: 고른 글이나 커서가 닿은 낱말
    fn memo_spot(&self) -> Option<[Pos; 2]> {
        let c = self.edit.caret.as_ref()?;
        let [a, b] = [c.pick[0].min(c.pick[1]), c.pick[0].max(c.pick[1])];
        if a != b { return Some([a, b]) }
        let u = self.units(a[0])?;
        let i = u.partition_point(|u| u.0.end <= a[1]);
        let word = |k: &&(std::ops::Range<u32>, char)| k.1.is_alphanumeric();
        let (from, to) = (u[..i].iter().rev().take_while(word).last(), u[i..].iter().take_while(word).last());
        Some([[a[0], from.or(u.get(i))?.0.start], [a[0], to.or(u[..i].last())?.0.end]]).filter(|_| from.or(to).is_some())
    }
    /// 고른 글이나 커서에 붙은 메모. 겹쳤으면 가장 짧은 것
    fn memo_here(&self) -> Option<u32> {
        let (d, [a, b]) = (self.pages.as_ref().filter(|_| self.writing())?, self.picked_text());
        d.pins.iter().filter_map(|(r, p)| match p { Pin::Memo(m) if r.start <= b && a <= r.end => Some((r.len(), *m)), _ => None }).min().map(|m| m.1)
    }
    fn memo_of(&self, i: u32) -> Option<&Memo> { self.pages.as_ref()?.review.as_ref()?.memos.get(i as usize) }

    pub(super) fn memo_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let m = self.memo_here().and_then(|i| self.memo_of(i)).filter(|m| m.id.is_some());
        let (id, text, done) = (m.and_then(|m| m.id.clone()).unwrap_or_default(), m.map_or(String::new(), |m| m.text.clone()), m.is_some_and(|m| m.done));
        let (one, two, three) = (id.clone(), id.clone(), id.clone());
        let mut l = vec![
            Cmd::new(NAMES[0], "Ctrl+Alt+M", act(me, |s, w, cx| s.ask_memo(w, cx))).off(!self.writing()),
            Cmd::new(NAMES[1], "", act(me, move |s, w, cx| s.ask_said("edit", &one, &text, w, cx))).off(m.is_none()),
        ];
        // 한글의 메모에는 답글과 해결 표시가 없다.
        if self.kind == "docx" {
            l.push(Cmd::new(NAMES[2], "", act(me, move |s, w, cx| s.ask_said("reply", &two, "", w, cx))).off(m.is_none()));
            l.push(Cmd::new(NAMES[3 + done as usize], "", act(me, move |s, _, cx| s.on_memo(json!({ "do": "done", "id": three, "on": !done }), cx))).off(m.is_none()));
        }
        l.push(Cmd::new(NAMES[5], "", act(me, move |s, _, cx| s.on_memo(json!({ "do": "del", "id": id }), cx))).off(m.is_none()));
        l.into_iter().map(|c| c.of("고치기")).collect()
    }
    pub(super) fn memo_menu(&self, all: &[Cmd]) -> Vec<Cmd> {
        let on = self.memo_here().is_some();
        all.iter().filter(|c| !c.off && NAMES.iter().position(|n| *n == &*c.name).is_some_and(|i| i == 0 || on)).cloned().collect()
    }

    pub(super) fn ask_memo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.stop_pen(cx);
        if self.read.way.band.is_some() { return cx.emit(note("머리글과 바닥글에는 메모를 넣을 수 없습니다")) }
        // 다 쓴 다음에 안 된다고 하지 않는다.
        if self.path.to_lowercase().ends_with(".hwp") { return cx.emit(note("옛 형식(.hwp)에는 메모를 넣을 수 없습니다. 한글에서 .hwpx로 저장하면 넣을 수 있습니다.")) }
        let Some(at) = self.memo_spot() else { return cx.emit(note("메모를 붙일 글을 먼저 골라 주세요")) };
        let me = cx.entity();
        cx.emit(Say::Ask("메모 넣기", HINT, String::new(), Rc::new(move |t, w, cx| me.update(cx, |s, cx| {
            if !s.write("/api/edit", json!({ "at": at, "memo": { "do": "add", "text": t } }), cx) { return }
            s.read.show_memos();
            if !s.read.way.marks { s.set_way(Way { marks: true, ..s.read.way }, w, cx) }
        }))));
    }
    fn ask_said(&mut self, what: &'static str, id: &str, old: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.stop_pen(cx);
        let (me, id) = (cx.entity(), id.to_string());
        cx.emit(Say::Ask(if what == "edit" { "메모 고치기" } else { "답글 달기" }, HINT, old.into(), Rc::new(move |t, _, cx| me.update(cx, |s, cx| s.on_memo(json!({ "do": what, "id": id, "text": t }), cx)))));
    }
    /// 있는 메모를 고친다. 커서와 보던 자리는 그대로 둔다.
    fn on_memo(&mut self, memo: Value, cx: &mut Context<Self>) {
        self.stop_pen(cx);
        // 머리글을 고치는 중이면 커서가 다른 파트에 있다.
        let at = self.edit.caret.as_ref().filter(|_| self.read.way.band.is_none()).map_or([[0, 0]; 2], |c| c.pick);
        let gone = memo["do"] == "del";
        if !self.write("/api/edit", json!({ "at": at, "memo": memo }), cx) { return }
        self.edit.follow = false;
        // 지우면 뒤 메모의 차례가 당겨져 다른 메모가 골라진다.
        if gone { self.read.show_memos() }
    }

    /// 옆 목록의 메모에 붙는 단추들. `root`면 맨 위 메모다.
    pub(super) fn memo_tools(&self, m: &Memo, root: bool, cx: &mut Context<Self>) -> Option<Div> {
        let (id, t) = (m.id.clone().filter(|_| self.is_word())?, self.theme());
        let one = |name: &'static str, say: &'static str| div().id(SharedString::from(format!("{say}-{id}"))).role(gpui::Role::Button).aria_label(say).px(px(5.0)).py(px(2.0)).rounded(px(5.0)).text_size(px(12.0)).text_color(rgba(t.ink2)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x17)).text_color(rgba(t.ink))).child(name);
        let ask = |name: &'static str, say: &'static str, what: &'static str, old: String, cx: &mut Context<Self>| { let id = id.clone(); one(name, say).on_click(cx.listener(move |s, _, w, cx| { cx.stop_propagation(); s.ask_said(what, &id, &old, w, cx) })) };
        let run = |name: &'static str, say: &'static str, v: Value, cx: &mut Context<Self>| one(name, say).on_click(cx.listener(move |s, _, _, cx| { cx.stop_propagation(); s.on_memo(v.clone(), cx) }));
        let mut l = vec![ask("고치기", "메모 고치기", "edit", m.text.clone(), cx)];
        if root && self.kind == "docx" {
            l.push(ask("답글", "답글 달기", "reply", String::new(), cx));
            l.push(run(if m.done { "다시 열기" } else { "해결" }, if m.done { "메모 다시 열기" } else { "메모 해결" }, json!({ "do": "done", "id": id, "on": !m.done }), cx));
        }
        l.push(run("지우기", "메모 지우기", json!({ "do": "del", "id": id }), cx));
        Some(div().flex().gap(px(2.0)).ml(px(-5.0)).children(l))
    }
}

#[cfg(test)]
mod tests {
    use super::super::word::tests::{keys, long, open, put};
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    /// 메모를 넣고 고치고 지우고, 저장한 뒤 다시 열어도 남는다.
    #[gpui::test]
    fn memos_are_written(cx: &mut TestAppContext) {
        for file in ["보고서.docx", "공문.hwpx"] {
            let (v, path, cx) = open("memo", file, cx);
            let asked: Rc<std::cell::RefCell<Option<(&'static str, String, crate::over::Told)>>> = Rc::default();
            let a = asked.clone();
            cx.update(|_, cx| cx.subscribe(&v, move |_, e, _| if let Say::Ask(n, _, old, go) = e { *a.borrow_mut() = Some((n, old.clone(), go.clone())) }).detach());
            let tell = |cx: &mut VisualTestContext, t: &str| { let (n, old, go) = asked.borrow_mut().take().unwrap(); cx.update(|w, cx| go(t.into(), w, cx)); cx.run_until_parked(); (n, old) };
            let list = |v: &Entity<View>, cx: &mut VisualTestContext| v.read_with(cx, |v, _| v.pages.as_ref().unwrap().review.as_ref().map_or(vec![], |r| r.memos.iter().map(|m| (m.text.clone(), m.done, m.replies.len())).collect::<Vec<_>>()));
            let names = |cx: &mut VisualTestContext| v.update_in(cx, |s, _, cx| { let me = cx.entity(); s.memo_menu(&s.memo_commands(&me)).iter().map(|c| c.name.to_string()).collect::<Vec<_>>() });
            let run = |cx: &mut VisualTestContext, n: &'static str| { v.update_in(cx, |s, w, cx| { let me = cx.entity(); let c = s.memo_commands(&me).into_iter().find(|c| c.name == n).unwrap(); assert!(!c.off, "{file} {n}"); let f = c.run.unwrap(); w.defer(cx, move |w, cx| f(w, cx)) }); cx.run_until_parked() };
            let p = long(&v, cx);
            // 고르지 않으면 커서가 닿은 낱말에 붙는다.
            put(&v, [p, 1], cx);
            assert_eq!(names(cx), ["메모 넣기"]);
            keys(cx, "ctrl-alt-m");
            assert_eq!(tell(cx, "첫 줄\n둘째"), ("메모 넣기", String::new()));
            assert_eq!(list(&v, cx), [("첫 줄\n둘째".into(), false, 0)], "{file}");
            let word = v.read_with(cx, |v, _| { let d = v.pages.as_ref().unwrap(); let r = d.pins.iter().find(|p| matches!(p.1, Pin::Memo(0))).unwrap().0.clone(); assert!(v.read.way.marks); d.text[r.start as usize..r.end as usize].to_string() });
            assert!(!word.is_empty() && word.chars().all(char::is_alphanumeric), "{file} {word:?}");
            run(cx, "메모 고치기");
            assert_eq!(tell(cx, "고친 글"), ("메모 고치기", "첫 줄\n둘째".into()));
            if file.ends_with("docx") {
                run(cx, "메모에 답글 달기");
                tell(cx, "답");
                run(cx, "메모 해결");
                assert_eq!(names(cx), ["메모 넣기", "메모 고치기", "메모에 답글 달기", "메모 다시 열기", "메모 지우기"]);
            } else { assert_eq!(names(cx), ["메모 넣기", "메모 고치기", "메모 지우기"]) }
            let docx = file.ends_with("docx");
            assert_eq!(list(&v, cx), [("고친 글".into(), docx, docx as usize)]);
            v.update_in(cx, |v, w, cx| v.save(None, w, cx));
            cx.run_until_parked();
            {
                let (again, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
                cx.run_until_parked();
                assert_eq!(list(&again, cx), [("고친 글".into(), docx, docx as usize)]);
            }
            run(cx, "메모 지우기");
            assert!(list(&v, cx).is_empty());
            keys(cx, "ctrl-z");
            assert_eq!(list(&v, cx).len(), 1);
        }
    }
}
