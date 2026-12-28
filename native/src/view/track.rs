//! 변경 내용 추적: 고치는 것을 기록하고, 기록된 것을 하나씩 또는 모두 반영하거나 되돌린다.

use super::edit::note;
use super::*;
use crate::page::Pin;
use serde_json::json;
use std::ops::Range;

impl View {
    pub(super) fn tracking(&self) -> bool { self.pages.as_ref().is_some_and(|d| d.track) }
    /// 기록할 수 있는 문서인지. 지금은 Word만 된다.
    fn can_track(&self) -> bool { self.pages.as_ref().is_some_and(|d| !d.deck && !d.seats.is_empty()) && !self.hangul() }
    fn track(&mut self, cx: &mut Context<Self>) {
        let on = !self.tracking();
        // 기록하는 동안 지운 글이 보여야 무엇이 바뀌었는지 안다.
        if on { self.read.way.marks = true }
        self.set_page(json!({ "track": on }), cx);
        cx.emit(note(if on { "이제 넣고 지운 글을 기록합니다" } else { "변경 내용 기록을 껐습니다" }));
    }
    /// 커서 자리나 F8로 고른 변경의 번호
    fn change_at(&self, d: &Doc) -> Option<u32> {
        let [a, b] = self.picked_text();
        let hit = |r: &Range<u32>| if a == b { r.start <= a && a <= r.end } else { r.start < b && a < r.end };
        let here = || d.pins.iter().filter_map(|(r, p)| match p { Pin::Edit(e) if hit(r) => Some((r.len(), *e)), _ => None }).min().map(|p| p.1);
        self.read.edit.filter(|e| d.pins.iter().any(|(_, p)| matches!(p, Pin::Edit(k) if k == e))).or_else(|| self.writing().then(here)?)
    }
    fn settle_one(&mut self, yes: bool, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone().filter(|_| !self.edit.stale) else { return cx.emit(note("잠시 뒤에 다시 해 주세요")) };
        let (Some(e), Some(v)) = (self.change_at(&d), &d.review) else { return cx.emit(note("바뀐 곳을 누르거나 F8로 고른 뒤에 해 주세요")) };
        let Some((kind, who, date)) = v.changes.get(e as usize) else { return };
        let own = d.pins.iter().filter(|(_, p)| matches!(p, Pin::Edit(k) if *k == e));
        let r = own.fold(u32::MAX..0, |t, (r, _)| t.start.min(r.start)..t.end.max(r.end));
        let (Some(a), Some(b)) = (d.pos(r.start), d.pos(r.end)) else { return cx.emit(note("여기서는 고칠 수 없습니다")) };
        self.read.edit = None;
        self.write("/api/edit", json!({ "at": [a.min(b), a.max(b)], "settle": yes, "only": [kind, v.people.get(*who), date.clone().unwrap_or_default()] }), cx);
    }
    fn settle_all(&mut self, yes: bool, cx: &mut Context<Self>) {
        self.read.edit = None;
        self.set_page(json!({ "settle": yes, "all": true }), cx);
    }
    pub(super) fn track_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        if !self.can_track() { return vec![] }
        let some = self.pages.as_ref().and_then(|d| d.review.as_ref()).is_some_and(|v| !v.changes.is_empty());
        let mut l = vec![Cmd::new("변경 내용 기록", "", act(me, |s, _, cx| s.track(cx))).on(self.tracking())];
        for (name, yes) in [("이 변경 반영", true), ("이 변경 되돌리기", false)] { l.push(Cmd::new(name, "", act(me, move |s, _, cx| s.settle_one(yes, cx))).off(!some || !self.read.way.marks)) }
        for (name, yes) in [("변경 모두 반영", true), ("변경 모두 되돌리기", false)] { l.push(Cmd::new(name, "", act(me, move |s, _, cx| s.settle_all(yes, cx))).off(!some)) }
        l.into_iter().map(|c| c.of("검토")).collect()
    }
    /// 바뀐 곳을 오른쪽 단추로 눌렀을 때
    pub(super) fn track_menu(&self, d: &Doc, all: &[Cmd]) -> Vec<Cmd> {
        if !self.can_track() || !self.read.way.marks || self.change_at(d).is_none() { return vec![] }
        [Cmd::line()].into_iter().chain(all.iter().filter(|c| c.name.starts_with("이 변경")).cloned()).collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::view::word::tests::{keys, line, long, open, put};
    use gpui::TestAppContext;

    #[gpui::test]
    fn edits_are_recorded_and_settled(cx: &mut TestAppContext) {
        let (v, _, cx) = open("track", "보고서.docx", cx);
        let run = |cx: &mut gpui::VisualTestContext, name: &str| {
            let c = v.read_with(cx, |s, _| s.track_commands(&v)).into_iter().find(|c| &*c.name == name).unwrap();
            assert!(!c.off, "{name}");
            cx.update(|w, cx| c.run.unwrap()(w, cx));
            cx.run_until_parked();
        };
        let p = long(&v, cx);
        let old = line(&v, p, cx);
        let n = v.read_with(cx, |v, _| v.pages.as_ref().unwrap().review.as_ref().map_or(0, |r| r.changes.len()));
        run(cx, "변경 내용 기록");
        assert!(v.read_with(cx, |v, _| v.tracking() && v.read.way.marks));
        // 지운 글이 남고, Delete는 그 뒤로 지나간다.
        put(&v, [p, 1], cx);
        keys(cx, "delete");
        keys(cx, "delete");
        assert_eq!(v.read_with(cx, |v, _| v.caret()), Some([p, 3]));
        keys(cx, "x");
        keys(cx, "y");
        let now = line(&v, p, cx);
        assert_eq!(now, old.chars().take(3).chain("xy".chars()).chain(old.chars().skip(3)).collect::<String>());
        assert_eq!(v.read_with(cx, |v, _| v.pages.as_ref().unwrap().review.as_ref().unwrap().changes.len()), n + 2);
        // 넣은 글에 커서를 두고 그것만 되돌린다.
        put(&v, [p, 4], cx);
        run(cx, "이 변경 되돌리기");
        assert_eq!(line(&v, p, cx), old);
        run(cx, "변경 모두 반영");
        assert_eq!(line(&v, p, cx), old.chars().take(1).chain(old.chars().skip(3)).collect::<String>());
        keys(cx, "ctrl-z");
        assert_eq!(line(&v, p, cx), old);
        run(cx, "변경 내용 기록");
        put(&v, [p, 5], cx);
        keys(cx, "z");
        assert_eq!(line(&v, p, cx).chars().nth(5), Some('z'));
    }
}
