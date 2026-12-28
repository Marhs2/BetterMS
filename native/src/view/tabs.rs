//! 시트를 넣고 빼고 옮기고 이름 바꾸기

use super::*;
use crate::field::Field;
use serde_json::{json, Value};

impl View {
    fn tab_job(&mut self, i: usize, ask: Value, said: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.flush(window, cx);
        let mut b = json!({ "sheet": i, "tab": ask });
        if let Some(t) = said { b["said"] = json!(t) }
        self.put(b, None, false, window, cx);
    }
    pub(super) fn add_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_edit() { self.tab_job(self.tab, json!({ "do": "add", "to": self.tab + 1 }), None, window, cx) }
    }
    fn drop_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(n) = self.meta.as_ref().filter(|_| self.can_edit()).and_then(|m| m.names.get(self.tab).cloned()) else { return };
        self.tab_job(self.tab, json!({ "do": "drop" }), Some(format!("'{n}' 시트를 지웠습니다. 되돌리기로 살릴 수 있습니다")), window, cx);
    }
    /// 보이는 시트를 한 자리 옮긴다. 숨은 시트는 건너뛴다.
    fn neighbor(&self, d: i64) -> Option<usize> {
        let m = self.meta.as_ref()?;
        let mut i = self.tab as i64 + d;
        while i >= 0 && m.hide.get(i as usize) == Some(&true) { i += d }
        (i >= 0 && (i as usize) < m.names.len()).then_some(i as usize)
    }
    fn move_tab(&mut self, d: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.neighbor(d).filter(|_| self.can_edit()) { self.tab_job(self.tab, json!({ "do": "move", "to": to }), None, window, cx) }
    }

    /// 탭에서 바로 이름을 고친다.
    pub(super) fn rename(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((n, k)) = self.meta.as_ref().filter(|_| self.can_edit()).and_then(|m| Some((m.names.get(i)?.clone(), m.keys.get(i)?.clone()))) else { return };
        self.commit(window, cx);
        let f = cx.new(|cx| { let mut f = Field::new(cx); f.fill(n); f.select_all(); f });
        f.read(cx).focus.clone().focus(window, cx);
        self.edit.tag = Some((k, f));
        cx.notify();
    }
    pub(super) fn untag(&mut self, window: &mut Window, cx: &mut Context<Self>) { if self.edit.tag.take().is_some() { self.focus.focus(window, cx); cx.notify() } }
    /// 적은 이름으로 바꾼다. `keep`: 쓸 수 없는 이름이면 고칠 수 있게 입력칸을 남긴다.
    pub(super) fn name_tab(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((k, f)), Some(m)) = (&self.edit.tag, self.meta.clone()) else { return };
        let (t, i) = (f.read(cx).text.trim().to_string(), m.keys.iter().position(|n| n == k));
        let Some(i) = i.filter(|i| m.names[*i] != t) else { return self.untag(window, cx) };
        if !keep { self.untag(window, cx) }
        self.tab_job(i, json!({ "do": "name", "name": t }), None, window, cx);
    }
    pub(super) fn tag_box(&self, i: usize, cx: &mut Context<Self>) -> Option<Div> {
        let (t, (k, f)) = (self.theme(), self.edit.tag.as_ref()?);
        if self.meta.as_ref()?.keys.get(i)? != k { return None }
        f.update(cx, |f, _| f.ink = t.ink);
        let wide = f.read(cx).text.chars().map(|c| if c as u32 > 0x1100 { 14.0 } else { 8.5 }).sum::<f32>() + 28.0;
        Some(div().flex().flex_none().items_center().h(px(28.0)).w(px(wide.clamp(90.0, 320.0))).px(px(9.0)).rounded(px(8.0)).border_2().border_color(rgba(t.mark)).bg(rgba(t.surface)).child(f.clone())
            .on_mouse_down_out(cx.listener(|s, _, w, cx| s.name_tab(false, w, cx))))
    }

    pub(super) fn tab_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let Some(m) = self.meta.as_ref().filter(|_| self.is_sheets()) else { return vec![] };
        let one = m.hide.iter().filter(|h| !**h).count() < 2;
        vec![
            Cmd::new("새 시트", "", act(me, |s, w, cx| s.add_tab(w, cx))),
            Cmd::new("시트 이름 바꾸기", "", act(me, |s, w, cx| s.rename(s.tab, w, cx))),
            Cmd::new("시트를 왼쪽으로", "", act(me, |s, w, cx| s.move_tab(-1, w, cx))).off(self.neighbor(-1).is_none()),
            Cmd::new("시트를 오른쪽으로", "", act(me, |s, w, cx| s.move_tab(1, w, cx))).off(self.neighbor(1).is_none()),
            Cmd::new("시트 삭제", "", act(me, |s, w, cx| s.drop_tab(w, cx))).off(one),
        ]
    }

    /// 시트의 목록을 새로 받는다. 보던 시트와 시트마다 적어 둔 것이 차례와 이름을 따라간다. 목록이 달라졌으면 참
    pub(super) fn relist(&mut self, v: &Value, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(old) = self.meta.clone() else { return false };
        let new = Arc::new(old.relist(v));
        self.meta = Some(new.clone());
        if new.keys == old.keys && new.names == old.names { return false }
        let to = |i: usize| old.keys.get(i).and_then(|k| new.keys.iter().position(|n| n == k));
        let fresh = new.keys.iter().position(|k| !old.keys.contains(k));
        let here = to(self.tab);
        self.recall_names(&|n| old.names.iter().position(|o| o == n).and_then(to).map(|i| new.names[i].clone()));
        self.edit_moved(&to, cx);
        self.untag(window, cx);
        let near = || { let i = self.tab.min(new.names.len() - 1); (i..new.names.len()).chain((0..i).rev()).find(|i| new.hide.get(*i) != Some(&true)).unwrap_or(i) };
        let go = fresh.or(if here.is_none() { Some(near()) } else { None });
        // 지운 시트의 모습은 적어 두지 않는다.
        if here.is_none() { self.forget() }
        self.tab = here.unwrap_or(usize::MAX);
        if let Some(i) = go { self.go_tab(i, window, cx) }
        self.hunt.others.clear();
        self.review(cx);
        true
    }
}
