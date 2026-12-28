//! 서식을 지키는 복사와 붙여넣기. 조각은 엔진이 쥐고, 화면은 그 표시와 다른 앱에 줄 HTML만 옮긴다.

use super::*;
use gpui::ClipboardItem;
use serde_json::{json, Value};

impl View {
    /// 고른 글 `a..b`의 (HTML, 엔진이 쥔 조각의 표시). 떠 낼 수 없는 문서면 없다.
    pub(super) fn fragment(&self, a: u32, b: u32) -> Option<(String, String)> {
        let d = self.pages.as_ref().filter(|_| !self.is_deck() && !self.is_text())?;
        let at = match &self.edit.caret { Some(c) => [c.pick[0].min(c.pick[1]), c.pick[0].max(c.pick[1])], None => [d.pos(a)?, d.pos(b)?] };
        let mut body = json!({ "at": at, "take": {} });
        self.boxed(&mut body);
        body["id"] = json!(d.id);
        let v: Value = serde_json::from_slice(&crate::sheet::ask("/api/edit", body).ok()?).ok()?;
        Some((v["html"].as_str()?.into(), v["mark"].as_str()?.into()))
    }
    /// 엔진의 조각이나 다른 앱의 HTML을 붙인다. 둘 다 없으면 거짓
    pub(super) fn paste_rich(&mut self, c: Option<&ClipboardItem>, cx: &mut Context<Self>) -> bool {
        if self.is_deck() { return false }
        let (mark, html) = (c.and_then(|c| c.metadata().cloned()), crate::os::html());
        if mark.is_none() && html.is_none() { return false }
        self.stop_pen(cx);
        let Some([a, b]) = self.edit.caret.as_ref().map(|c| c.pick) else { return false };
        let text = c.and_then(|c| c.text()).unwrap_or_default().replace("\r\n", "\n").replace('\r', "\n");
        self.write("/api/edit", json!({ "at": [a.min(b), a.max(b)], "paste": { "clip": mark, "html": html, "text": text } }), cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::word::tests::{keys, line};
    use super::*;
    use crate::prefs::Prefs;
    use gpui::TestAppContext;

    #[gpui::test]
    fn pasting_keeps_or_drops_the_looks(cx: &mut TestAppContext) {
        cx.set_global(Prefs::default());
        let bold = |v: &View, p: u32| { let d = v.pages.as_ref().unwrap(); let [a, b] = [d.byte([p, 0]).unwrap(), d.byte([p, 2]).unwrap()]; d.worn(a, b).iter().all(|w| w.bold) };
        let mut last: Option<gpui::Entity<View>> = None;
        for ext in ["docx", "hwpx", "docx"] {
            let (v, cx) = cx.add_window_view(|w, cx| View::new(format!("새 문서.{ext}"), None, false, w, cx));
            cx.run_until_parked();
            v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
            // 앞의 문서에서 복사한 것은 종류가 달라도 굵게 붙는다.
            if last.is_some() {
                keys(cx, "ctrl-v");
                assert_eq!((line(&v, 0, cx), v.read_with(cx, |v, _| bold(v, 0))), ("가나".into(), true), "{ext}");
                keys(cx, "ctrl-z");
                assert_eq!(line(&v, 0, cx), "", "{ext}");
            }
            keys(cx, "ctrl-b");
            cx.simulate_input("가나");
            keys(cx, "shift-home ctrl-c end enter");
            v.update(cx, |v, cx| v.dress_text(json!({ "b": false }), cx));
            cx.simulate_input("다라");
            keys(cx, "ctrl-v");
            assert_eq!(line(&v, 1, cx), "다라가나", "{ext}");
            let worn = |v: &View| { let d = v.pages.as_ref().unwrap(); let at = |o| d.byte([1, o]).unwrap(); [[0, 2], [2, 4]].map(|[a, b]| d.worn(at(a), at(b)).iter().map(|w| w.bold).collect::<Vec<_>>()) };
            assert_eq!(v.read_with(cx, |v, _| worn(v)), [vec![false], vec![true]], "{ext}");
            // 글만 붙이면 그 자리의 서식을 따른다.
            keys(cx, "home ctrl-shift-v");
            assert_eq!((line(&v, 1, cx), v.read_with(cx, |v, _| bold(v, 1))), ("가나다라가나".into(), false), "{ext}");
            crate::os::HTML.set(Some("<ul><li><b>하나</b><li>둘</ul><script>x</script>".into()));
            cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("하나\n둘".into())));
            keys(cx, "end enter ctrl-v");
            assert_eq!((line(&v, 2, cx), line(&v, 3, cx), v.read_with(cx, |v, _| (bold(v, 2), v.pages.as_ref().unwrap().spots.iter().filter(|s| s.list == "bullet").count()))), ("하나".into(), "둘".into(), (true, 2)), "{ext}");
            keys(cx, "ctrl-z");
            assert!(v.read_with(cx, |v, _| v.pages.as_ref().unwrap().spots.iter().all(|s| s.list != "bullet")), "{ext}");
            crate::os::HTML.set(None);
            keys(cx, "ctrl-home shift-end ctrl-c");
            last = Some(v);
        }
    }
}
