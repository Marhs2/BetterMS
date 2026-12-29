//! 칸 고치기: 적기, 지우기, 잘라 붙이기, 채우기, 되돌리기, 저장. 셈과 파일은 엔진이 맡고, 여기서는 차례대로 시키고 바뀐 시트를 다시 읽는다.

use super::*;
use crate::cmd::combo;
use crate::field::Field;
use crate::sheet::Moved;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::ops::Range;
use std::path::Path;

/// 고치고 있는 칸. 행은 파일의 행이다.
struct At {
    tab: usize,
    r: u32,
    c: u32,
    /// 고치기 전의 글
    was: String,
    /// 바로 적기 시작해 화살표로 끝낼 수 있다.
    quick: bool,
    /// 위의 수식 줄에서 고친다.
    bar: bool,
    /// 칸을 눌러 수식에 넣은 이름: 글 속의 자리, 누르기 시작한 칸과 끝낸 칸
    aim: Option<(Range<usize>, [u32; 2], [u32; 2])>,
}

/// 한 칸에 적은 글: 시트, 파일의 행, 열
#[derive(Clone, PartialEq)]
pub(super) struct One(pub(super) usize, pub(super) u32, pub(super) u32, pub(super) String);

/// 엔진에 차례로 시킬 일
enum Job {
    /// 고칠 것과, 한 칸에 적은 글이면 그 칸. `land`면 고친 자리를 고른다.
    Put { body: Value, one: Option<One>, land: bool },
    /// 되돌리기. 참이면 다시 하기
    Turn(bool),
    /// `utf8`: CSV의 인코딩을 UTF-8로 바꿔 저장한다.
    Save { path: String, force: bool, utf8: bool, then: Option<Act> },
}
type Act = crate::cmd::Act;

/// 복사한 자리. 클립보드의 글이 그대로면 서식과 수식까지 옮긴다.
struct Clip { mark: u64, tab: usize, at: [u32; 4], cut: bool }

pub struct Edit {
    pub pen: Entity<Field>,
    _watch: gpui::Subscription,
    at: Option<At>,
    jobs: VecDeque<Job>,
    task: Task<()>,
    busy: bool,
    /// 아직 끝나지 않은 고치기의 수와, 엔진이 알려 준 저장할 것이 있는지
    pub(super) left: usize,
    pub(super) real: bool,
    /// 되돌릴 수 있는 수와 다시 할 수 있는 수
    pub(super) steps: [u64; 2],
    clip: Option<Clip>,
    /// 답이 오기 전에 미리 보일 글과, 엔진이 셈을 마쳤는지
    pub(super) early: Vec<(One, bool)>,
    /// 화면의 시트가 엔진의 것보다 낡았다. `turn`은 엔진의 것이 바뀐 횟수다.
    pub(super) stale: bool,
    pub(super) turn: usize,
    /// 다른 시트나 파일을 읽는 중이라 화면의 칸과 번호가 맞지 않는다.
    pub(super) moving: bool,
    /// 보이는 시트에 넣거나 뺀 행과 열. 다시 읽은 시트로 바꿀 때 쓴다.
    pub(super) moved: Vec<Moved>,
    /// 다시 읽으면 고를 자리
    pub(super) land: Option<[u32; 4]>,
    /// 한 번만 알리는 말: 계산하지 못한 수식
    warned: bool,
    /// 저장하지 않은 동안 다른 프로그램이 파일을 바꾼 때
    pub clash: Option<(u64, u64)>,
    /// 밀린 일과 셈이 다 끝나면 할 일
    later: Option<Act>,
    /// 이름을 고치고 있는 시트의 `key`와 입력칸
    pub(super) tag: Option<(String, Entity<Field>)>,
    /// 색 고르는 판
    pub(super) dye: Option<tools::Dye>,
    /// 마지막으로 저장을 시킨 때의 `turn`
    kept: usize,
    /// Word: 커서, 쪽을 다시 놓은 뒤에 할 일, 다시 놓기, 놓은 뒤 커서를 따라가고 그림을 새로 그릴지, 조합하며 넣은 글, 표의 크기를 고르는 판
    pub(super) caret: Option<word::Caret>,
    pub(super) held: VecDeque<word::Held>,
    pub(super) lay: Task<()>,
    /// 다시 놓을 때 쓰려고 재어 둔 글
    pub(super) shapes: std::sync::Arc<std::sync::Mutex<crate::page::Shapes>>,
    pub(super) laying: bool,
    pub(super) loose: bool,
    pub(super) follow: bool,
    /// 화면의 그림들을 그린 문서. 지금 문서와 그림이 다를 때만 있다.
    pub(super) repic: Option<std::sync::Arc<crate::page::Doc>>,
    pub(super) sent: String,
    pub(super) grid: Option<tools::Grid>,
    /// 텍스트: 읽기 모양에서 돌아오면 놓을 커서
    pub(super) spot: Option<[crate::page::Pos; 2]>,
    /// 슬라이드: 고른 도형, 끌고 있는 도형, 복사한 도형, 쪽을 다시 놓으면 넣은 글상자에 커서를 놓을지, 화살표로 옮기던 중인지, Shift를 눌렀는지
    pub(super) picked: slide::Picked,
    pub(super) pull: Option<slide::Pull>,
    pub(super) clip_at: Option<slide::Clip>,
    pub(super) enter: bool,
    pub(super) near: bool,
    pub(super) shift: bool,
    /// 시트: 고른 그림(시트, 차례, 번호)과, 끌고 있거나 옮긴 뒤 아직 다시 읽지 않은 그림
    pub(super) fig: Option<(usize, usize, Option<String>)>,
    pub(super) haul: Option<figure::Haul>,
    /// Word와 한글: 복사한 그림과 그 크기
    pub(super) photo: Option<(u64, [f64; 2])>,
}

impl Edit {
    pub(super) fn new(focus: &FocusHandle, cx: &mut Context<View>) -> Edit {
        let pen = cx.new(|cx| { let mut f = Field::new(cx); (f.focus, f.guest, f.quiet) = (focus.clone(), true, true); f });
        let watch = cx.observe(&pen, |s: &mut View, _, cx| s.penned(cx));
        Edit { photo: None, pen, _watch: watch, at: None, jobs: VecDeque::new(), task: Task::ready(()), busy: false, left: 0, real: false, steps: [0; 2], clip: None, early: vec![], stale: false, turn: 0, moving: false, moved: vec![], land: None, warned: false, clash: None, later: None, tag: None, dye: None, kept: 0, caret: None, held: VecDeque::new(), lay: Task::ready(()), shapes: Default::default(), laying: false, loose: false, follow: false, repic: None, sent: String::new(), grid: None, spot: None, picked: Default::default(), pull: None, clip_at: None, enter: false, near: false, shift: false, fig: None, haul: None }
    }
}

pub(super) fn note(text: impl Into<String>) -> Say { Say::Note(Note::new("edit", text)) }
fn mark(text: &str) -> u64 { BuildHasherDefault::<DefaultHasher>::default().hash_one(text.trim_end_matches('\n')) }

/// 오늘을 엑셀이 세는 날수로
pub(super) fn now() -> f64 {
    let z = jiff::Zoned::now();
    let days = z.date().since(jiff::civil::date(1899, 12, 30)).map_or(0, |s| s.get_days());
    days as f64 + (z.hour() as f64 * 3600.0 + z.minute() as f64 * 60.0 + z.second() as f64) / 86400.0
}

/// 다른 표에서 복사한 글을 칸으로 나눈다. 따옴표로 감싼 칸에는 줄 바꿈과 탭이 들 수 있다.
fn split(text: &str) -> Vec<Vec<String>> {
    let mut rows = vec![vec![]];
    let mut rest = text.strip_suffix('\n').unwrap_or(text);
    loop {
        let (mut cell, mut end) = (String::new(), None);
        // 따옴표가 짝이 맞고 바로 뒤에서 칸이 끝날 때만 감싼 것으로 본다.
        if let Some(q) = rest.strip_prefix('"') {
            let mut i = 0;
            while let Some(k) = q[i..].find('"') {
                cell += &q[i..i + k];
                i += k + 1;
                if q[i..].starts_with('"') { cell.push('"'); i += 1 } else { if q[i..].is_empty() || q[i..].starts_with(['\t', '\n']) { end = Some(i + 1) } break }
            }
        }
        let end = end.unwrap_or_else(|| { let n = rest.find(['\t', '\n']).unwrap_or(rest.len()); cell = rest[..n].into(); n });
        rows.last_mut().unwrap().push(cell);
        let Some(by) = rest[end..].chars().next() else { return rows };
        if by == '\n' { rows.push(vec![]) }
        rest = &rest[end + 1..];
    }
}

/// 수식 끝에 빠뜨린 닫는 괄호를 채운다.
fn close(mut t: String) -> String {
    if !t.starts_with('=') { return t }
    let (mut n, mut quote) = (0i32, None);
    for c in t.chars() {
        match (quote, c) { (Some(q), _) => if c == q { quote = None }, (_, '"' | '\'') => quote = Some(c), (_, '(') => n += 1, (_, ')') => n -= 1, _ => {} }
    }
    if quote.is_none() { (0..n).for_each(|_| t.push(')')) }
    t
}

fn name(a: [u32; 2], b: [u32; 2]) -> String {
    let one = |r: u32, c: u32| format!("{}{}", col_name(c), r + 1);
    let (p, q) = (one(a[0].min(b[0]), a[1].min(b[1])), one(a[0].max(b[0]), a[1].max(b[1])));
    if a == b { p } else { format!("{p}:{q}") }
}

/// 새 문서를 처음 저장할 때 보일 폴더
fn papers() -> std::path::PathBuf {
    let home = std::path::PathBuf::from(std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default());
    Some(home.join("Documents")).filter(|d| d.is_dir()).unwrap_or(home)
}

impl View {
    fn penned(&mut self, cx: &mut Context<Self>) {
        if self.is_word() || self.is_text() { return self.typed(cx) }
        if self.edit.at.is_none() && !self.edit.pen.read(cx).text.is_empty() { self.start(true, false, cx) }
        cx.notify();
    }
    pub fn editing(&self) -> bool { self.edit.at.is_some() }
    /// 이 시트의 칸을 고칠 수 있는지
    pub fn can_edit(&self) -> bool { self.sheet.is_some() && !self.edit.moving }
    /// 서식과 시트까지 고칠 수 있는 통합 문서인지. CSV는 글만 고친다. 다른 시트를 읽어 오는 동안에도 참이라 탭의 단추와 메뉴가 깜빡이지 않는다.
    pub fn is_sheets(&self) -> bool { self.sheet.as_ref().is_some_and(|s| s.csv.is_none()) }
    /// 저장하지 않은 것이 있는지
    pub fn unsaved(&self, cx: &gpui::App) -> bool { self.edit.real || self.edit.left > 0 || self.edit.at.as_ref().is_some_and(|a| a.was != self.edit.pen.read(cx).text) }
    pub fn edit_clash(&self) -> Option<(u64, u64)> { self.edit.clash }
    pub fn set_clash(&mut self, at: Option<(u64, u64)>) { self.edit.clash = at }
    /// 고친 것을 버리기로 했다. 파일을 새로 읽었을 때도 부른다.
    pub fn forsake(&mut self, cx: &mut Context<Self>) {
        self.edit = Edit { turn: self.edit.turn + 1, ..Edit::new(&self.focus, cx) };
        self.unguard();
    }

    // ── 따로 적어 두기 ──

    /// 저장했거나 버려서 따로 적어 둔 것이 필요 없다.
    fn unguard(&mut self) {
        (self.guard, self.from) = (None, None);
        if let Some(s) = self.slot.take() { s.end() }
    }
    /// 저장하지 않은 것이 있으면 조금 뒤에 따로 적는다. 오래 걸리는 문서는 그만큼 드물게 적는다.
    pub(super) fn watch_over(&mut self, cx: &mut Context<Self>) {
        if !self.edit.real { return self.unguard() }
        if self.guard.is_some() || self.slot.is_none() && cx.try_global::<Drafts>().is_none() { return }
        let wait = (self.slow * 20).max(Duration::from_secs(15));
        self.guard = Some(cx.spawn(async move |me, cx| {
            cx.background_executor().timer(wait).await;
            let Ok(Some((turn, work))) = me.update(cx, |s, cx| Some((s.edit.turn, s.keep_draft(cx)?))) else { return };
            let t = std::time::Instant::now();
            cx.background_spawn(async move { work() }).await;
            let _ = me.update(cx, |s, cx| { (s.guard, s.slow) = (None, t.elapsed()); if s.edit.turn != turn { s.watch_over(cx) } });
        }));
    }
    /// 지금 모습을 적을 일
    pub fn keep_draft(&mut self, cx: &gpui::App) -> Option<impl FnOnce() + Send + 'static> {
        let id = self.meta.as_ref().map(|m| m.id).or(self.pages.as_ref().map(|d| d.id)).filter(|_| self.edit.real)?;
        if self.slot.is_none() { self.slot = Some(cx.try_global::<Drafts>()?.slot(&self.path)) }
        let (slot, path, stamp) = (self.slot.clone()?, self.path.clone(), self.about.stamp);
        Some(move || slot.write(id, &path, stamp))
    }

    // ── 적기 ──

    /// 이 칸에 있는 글. 엔진이 셈하는 중이면 방금 적은 글이다.
    fn entry(&self, s: &Sheet, r: u32, c: u32) -> String {
        self.edit.early.iter().rev().find(|(o, _)| (o.0, o.1, o.2) == (self.tab, r, c)).map_or_else(|| s.entry(r, c), |(o, _)| o.3.clone())
    }
    /// 고른 칸을 고치기 시작한다. `quick`이면 이미 적은 글이 새 글이다.
    fn start(&mut self, quick: bool, bar: bool, cx: &mut Context<Self>) {
        let Some(s) = self.sheet.clone() else { return };
        if self.edit.moving { return }
        self.leave_fig(cx);
        if let Some(a) = &mut self.edit.at { a.bar = bar; return cx.notify() }
        let (r, c) = s.base(self.sel[0], self.sel[1]);
        let was = self.entry(&s, r, c);
        if !quick { let t = was.clone(); self.edit.pen.update(cx, |p, cx| { p.fill(t); cx.notify() }) }
        self.edit.at = Some(At { tab: self.tab, r, c, was, quick, bar, aim: None });
        self.pin_tab(cx);
        let i = s.shown(r).unwrap_or(self.sel[0]);
        self.sel = [i, c, i, c];
        self.picked(true, cx);
    }
    /// 고치는 문서는 미리 보기 탭으로 두지 않는다.
    pub(super) fn pin_tab(&mut self, cx: &mut Context<Self>) { if std::mem::take(&mut self.peek) { cx.emit(Say::Ready) } }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.edit.at = None;
        self.edit.pen.update(cx, |p, cx| { p.take(); cx.notify() });
        cx.notify();
    }
    /// 적던 것을 칸에 넣는다.
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.edit.at.take() else { return };
        let text = self.edit.pen.update(cx, |p, cx| { cx.notify(); close(p.take()) });
        if text != a.was { self.put(json!({ "sheet": a.tab, "cells": [[a.r, a.c, text]] }), Some(One(a.tab, a.r, a.c, text)), false, window, cx) }
        cx.notify();
    }

    /// 고치는 동안의 키. 받았으면 참
    pub(super) fn pen_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(a) = &mut self.edit.at else { return false };
        let (k, pen) = (&e.keystroke, self.edit.pen.clone());
        let (m, tab, r, c) = (k.modifiers, a.tab, a.r, a.c);
        // 수식을 적을 때 화살표는 글 안에서 움직인다.
        let quick = a.quick && !pen.read(cx).text.starts_with('=');
        let step = match k.key.as_str() {
            "escape" => { self.cancel(cx); None }
            "enter" if m.alt => { pen.update(cx, |p, cx| { p.insert("\n"); cx.notify() }); None }
            "enter" => Some((if m.shift { -1 } else { 1 }, 0)),
            "tab" if !ctrl(m) => Some((0, if m.shift { -1 } else { 1 })),
            "up" if quick => Some((-1, 0)),
            "down" if quick => Some((1, 0)),
            "left" if quick => Some((0, -1)),
            "right" if quick => Some((0, 1)),
            "up" | "down" => None,
            "f2" => { a.quick = !a.quick; None }
            _ => { pen.update(cx, |p, cx| p.key(e, window, cx)); return true }
        };
        cx.stop_propagation();
        let Some((dr, dc)) = step else { return true };
        self.commit(window, cx);
        if tab != self.tab {
            // 다른 시트의 칸을 수식에 넣고 왔다.
            self.book.goto = Some(((r as i64 + dr).max(0) as u32, (c as i64 + dc).max(0) as u32));
            self.go_tab(tab, window, cx);
        } else if let Some(s) = self.sheet.clone() {
            let i = s.shown(r).unwrap_or(self.sel[0]);
            let n = s.joint(r, c).filter(|_| dr > 0 || dc > 0).map_or([i, c], |m| [s.shown(m[2]).unwrap_or(i), m[3]]);
            self.select(if dr != 0 { s.lines.step(n[0], dr, s.count[0]) } else { i }, if dc != 0 { s.cols.step(n[1], dc, s.count[1]) } else { c }, false, cx);
        }
        true
    }

    /// 수식에 칸의 이름을 넣을 차례면 넣는다. `r`은 파일의 행이고, `more`면 앞에서 누른 칸부터 여기까지다.
    pub(super) fn aim(&mut self, r: u32, c: u32, more: bool, cx: &mut Context<Self>) -> bool {
        let there = self.edit.at.as_ref().filter(|a| a.tab != self.tab).and_then(|_| self.meta.as_ref()?.names.get(self.tab).map(|n| format!("'{}'!", n.replace('\'', "''")))).unwrap_or_default();
        let Some(a) = &mut self.edit.at else { return false };
        let done = self.edit.pen.update(cx, |p, cx| {
            let i = p.caret();
            let old = a.aim.take().filter(|x| x.0.end == i);
            if !p.text.starts_with('=') || old.is_none() && !p.text[..i].trim_end().ends_with(['=', '(', ',', '+', '-', '*', '/', '^', '&', '<', '>', ':', ';']) { return None }
            let (at, from) = match old { Some((at, from, _)) => (at, if more { from } else { [r, c] }), None => (i..i, [r, c]) };
            cx.notify();
            Some((p.swap(at, &(there + &name(from, [r, c]))), from, [r, c]))
        });
        a.aim = done;
        cx.notify();
        a.aim.is_some()
    }

    pub(super) fn edit_aimed(&self) -> Option<[u32; 2]> { self.edit.at.as_ref()?.aim.as_ref().map(|a| a.2) }

    /// 시트의 차례가 바뀌었다. `to`: 옛 차례 → 새 차례
    pub(super) fn edit_moved(&mut self, to: &dyn Fn(usize) -> Option<usize>, cx: &mut Context<Self>) {
        self.edit.early.retain_mut(|(o, _)| to(o.0).map(|i| o.0 = i).is_some());
        self.edit.clip = self.edit.clip.take().and_then(|c| Some(Clip { tab: to(c.tab)?, ..c }));
        if let Some(a) = &mut self.edit.at { match to(a.tab) { Some(i) => a.tab = i, None => self.cancel(cx) } }
    }

    // ── 여러 칸 ──

    pub(super) fn put(&mut self, mut body: Value, one: Option<One>, land: bool, window: &mut Window, cx: &mut Context<Self>) {
        body["now"] = json!(now());
        if let Some(c) = self.sheet.as_ref().and_then(|s| s.csv.as_ref()) { body["csv"] = json!(c) }
        // 앞의 일이 시트의 차례를 바꿔도 제 시트에 하게 한다.
        let keys = self.meta.as_ref().map_or(&[][..], |m| &m.keys);
        for b in [None, Some("copy")] { let b = if let Some(k) = b { let c = &mut body[k]; if !c.is_object() { continue } c } else { &mut body }; if let Some(k) = b["sheet"].as_u64().and_then(|i| keys.get(i as usize)) { b["key"] = json!(k) } }
        self.edit.left += 1;
        self.pin_tab(cx);
        if !body["copy"].is_object() { self.edit.clip = None }
        self.edit.early.extend(one.clone().map(|o| (o, false)));
        self.edit.jobs.push_back(Job::Put { body, one, land });
        self.work(window, cx);
        cx.notify();
    }
    /// 화면의 시트가 엔진의 것과 같은지
    pub(super) fn settled(&self) -> bool { self.edit.left == 0 && !self.edit.stale && self.edit.jobs.is_empty() && !self.edit.busy }
    pub(super) fn later(&mut self, cx: &mut Context<Self>, f: impl Fn(&mut View, &mut Window, &mut Context<View>) + 'static) { self.edit.later = Some(act(&cx.entity(), f)) }
    fn wipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), n) = (self.sheet.clone().filter(|_| self.can_edit()), self.norm()) else { return };
        if self.edit.left == 0 && s.filled(n).next().is_none() { return }
        let body = if s.straight(n[0], n[2]) { json!({ "clear": [s.file(n[0]), n[1], s.file(n[2]), n[3]] }) } else { json!({ "cells": s.filled(n).map(|(r, c)| json!([r, c, ""])).collect::<Vec<_>>() }) };
        self.put(with(body, self.tab), None, false, window, cx);
    }
    /// 복사한 자리를 적어 둔다. 머리글까지 복사했으면 글로만 붙인다.
    pub(super) fn clip(&mut self, text: &str, head: bool) {
        self.edit.clip = None;
        let Some(s) = self.sheet.as_ref().filter(|_| !head) else { return };
        let n = self.norm();
        let end = [n[2].min(s.used[0].max(n[0])), n[3].min(s.used[1].max(n[1]))];
        let whole = s.straight(n[0], end[0]) && (n[1]..=end[1]).all(|c| s.cols.size(c) > 0.0);
        self.edit.clip = whole.then(|| Clip { mark: mark(text), tab: self.tab, at: [s.file(n[0]), n[1], s.file(end[0]), end[1]], cut: false });
    }
    fn cut(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit() { return }
        self.copy_cells(false, cx);
        match &mut self.edit.clip {
            Some(c) => { c.cut = true; cx.emit(note("잘라냈습니다. 붙여 넣으면 옮겨집니다")) }
            None => cx.emit(note("걸러지거나 숨은 칸이 섞여 있어 잘라낼 수 없습니다. 복사만 했습니다")),
        }
    }
    pub(super) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_edit() && self.paste_fig(window, cx) { return }
        let (Some(s), mut n) = (self.sheet.clone().filter(|_| self.can_edit()), self.norm()) else { return };
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()).map(|t| t.replace("\r\n", "\n")).filter(|t| !t.is_empty()) else { return cx.emit(note("붙여 넣을 글이 없습니다")) };
        // 열이나 행 전체를 골랐으면 복사한 크기만큼만 넣는다.
        for i in [0, 1] { if n[i] == 0 && n[i + 2] + 1 == s.count[i] { n[i + 2] = n[i] } }
        let m = mark(&text);
        if let Some(c) = self.edit.clip.take().filter(|c| c.mark == m) {
            let (tab, at, cut, end) = (c.tab, c.at, c.cut, n[2].max(n[0] + c.at[2] - c.at[0]));
            if !cut { self.edit.clip = Some(c) }
            if s.straight(n[0], end) {
                self.put(json!({ "sheet": self.tab, "copy": { "sheet": tab, "at": at, "to": [s.file(n[0]), n[1], s.file(n[2]), n[3]] }, "cut": cut }), None, true, window, cx);
                if cut && tab != self.tab { self.put(json!({ "sheet": tab, "clear": at }), None, false, window, cx) }
                return;
            }
        }
        let l = split(&text);
        let (h, w) = (l.len() as u32, l.iter().map(Vec::len).max().unwrap_or(1) as u32);
        let times = |n: u32, k: u32| if n % k == 0 { n } else { k };
        let (rows, cols) = (times(n[2] - n[0] + 1, h), times(n[3] - n[1] + 1, w));
        if rows as u64 * cols as u64 > 1 << 20 { return cx.emit(note("한 번에 붙여 넣기에는 칸이 너무 많습니다")) }
        // 걸러진 행은 건너뛰고 보이는 줄에만 넣는다.
        let cells: Vec<Value> = (0..rows).flat_map(|i| { let (r, l) = (s.file(n[0] + i), &l[(i % h) as usize]); (0..cols).filter_map(move |c| Some(json!([r, n[1] + c, l.get((c % w) as usize)?]))) }).collect();
        self.put(json!({ "sheet": self.tab, "cells": cells }), None, true, window, cx);
    }
    /// 고른 자리의 첫 줄을 나머지에 채운다. 한 줄만 골랐으면 바로 앞줄을 가져온다.
    fn fill(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(s), mut n) = (self.sheet.clone().filter(|_| self.can_edit()), self.norm()) else { return };
        n[2] = n[2].min(s.used[0].max(n[0]));
        if n[i] == n[i + 2] { if n[i] == 0 { return } n[i] -= 1 }
        if !s.straight(n[0], n[2]) { return cx.emit(note("걸러지거나 숨은 행이 섞인 자리는 채울 수 없습니다")) }
        let (mut at, mut to) = ([s.file(n[0]), n[1], s.file(n[2]), n[3]], [s.file(n[0]), n[1], s.file(n[2]), n[3]]);
        at[i + 2] = at[i];
        to[i] += 1;
        self.put(json!({ "sheet": self.tab, "copy": { "sheet": self.tab, "at": at, "to": to } }), None, false, window, cx);
    }
    /// 고른 행이나 열만큼 넣는다. `after`면 뒤에 넣는다.
    fn insert(&mut self, axis: usize, after: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        let (Some(s), n) = (self.sheet.clone().filter(|_| self.can_edit()), self.norm()) else { return };
        let at = |i| if axis == 0 { s.file(i) } else { i };
        self.lines(json!({ "axis": axis, "runs": [[if after { at(n[axis + 2]) + 1 } else { at(n[axis]) }, n[axis + 2] - n[axis] + 1]] }), window, cx);
    }
    /// 고른 행이나 열을 뺀다. 걸러서 보이지 않는 행은 남긴다.
    fn remove(&mut self, axis: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        if !self.can_edit() { return }
        let mut l: Vec<[u32; 2]> = self.areas().iter().map(|a| [a[axis], a[axis + 2] - a[axis] + 1]).collect();
        if axis == 1 { l.truncate(1) }
        self.lines(json!({ "axis": axis, "del": true, "runs": l }), window, cx);
    }
    fn lines(&mut self, body: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.flush(window, cx);
        self.put(json!({ "sheet": self.tab, "lines": body }), None, true, window, cx);
    }
    fn turn(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.edit.left += 1;
        self.edit.jobs.push_back(Job::Turn(again));
        self.work(window, cx);
    }

    // ── 저장 ──

    /// 보면서 바꾼 열 너비와 행 높이를 파일에 적을 것에 넣는다.
    pub(super) fn flush(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // CSV에는 너비를 적을 데가 없다.
        if self.can_edit() && self.is_sheets() { for b in self.sizes().into_iter().chain(self.sights()) { self.put(b, None, false, window, cx) } }
    }
    /// `then`: 저장이 끝나면 할 일
    pub fn save(&mut self, then: Option<Act>, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.stop_pen(cx);
        // 셈이 끝나야 어느 행이 숨었는지 안다.
        if self.sighted() && !self.settled() { let then = std::cell::Cell::new(then); return self.later(cx, move |s, w, cx| s.save(then.take(), w, cx)) }
        self.flush(window, cx);
        if self.fresh() { return self.save_as(then, window, cx) }
        if !self.unsaved(cx) { return match then { Some(f) => window.defer(cx, move |w, cx| f(w, cx)), None => cx.emit(note("바뀐 것이 없습니다")) } }
        if let Some((old, new)) = self.dated() {
            let go = act(&cx.entity(), move |s, w, cx| s.save_as(then.clone(), w, cx));
            return cx.emit(Say::Sure("새 형식으로 저장합니다".into(), format!("옛 형식(.{old})으로는 저장하지 않습니다. 새 형식(.{new}) 파일을 따로 만들고 원래 파일은 그대로 둡니다."), vec![Cmd::new("저장할 곳 고르기", "", go)]));
        }
        self.store(self.path.clone(), false, false, then, window, cx);
    }
    fn store(&mut self, path: String, force: bool, utf8: bool, then: Option<Act>, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.real && !self.read.ink.warned && self.pages.as_ref().is_some_and(|d| d.signed) {
            let (me, a, b) = (cx.entity(), then.clone(), then);
            return cx.emit(Say::Sure("전자 서명이 있는 PDF입니다".into(), "메모와 표시를 넣어 저장하면, 서명한 뒤에 바뀐 문서라고 나오거나 서명이 맞지 않는다고 나올 수 있습니다. 서명한 원본은 따로 남겨 두는 것이 좋습니다.".into(), vec![
                Cmd::new("다른 이름으로 저장", "", act(&me, move |s, w, cx| { s.read.ink.warned = true; s.save_as(a.clone(), w, cx) })),
                Cmd::new("그대로 저장", "", act(&me, move |s, w, cx| { s.read.ink.warned = true; s.store(path.clone(), force, utf8, b.clone(), w, cx) })),
            ]));
        }
        self.edit.jobs.push_back(Job::Save { path, force, utf8, then });
        self.work(window, cx);
    }
    pub fn save_as(&mut self, then: Option<Act>, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        self.stop_pen(cx);
        if self.sighted() && !self.settled() { let then = std::cell::Cell::new(then); return self.later(cx, move |s, w, cx| s.save_as(then.take(), w, cx)) }
        self.flush(window, cx);
        let mut old = Path::new(&self.path).to_path_buf();
        // 옛 형식은 이름만 새것으로 바꿔 권한다.
        if let Some((_, new)) = self.dated() { old.set_extension(new); }
        let dir = if self.fresh() { papers() } else { old.parent().unwrap_or(Path::new("")).into() };
        let ask = cx.prompt_for_new_path(&dir, old.file_name().and_then(|n| n.to_str()));
        cx.spawn_in(window, async move |me, cx| {
            let Ok(Ok(Some(mut p))) = ask.await else { return };
            let _ = me.update_in(cx, |s, w, cx| {
                // 형식은 바꾸지 않으므로 확장자도 그대로여야 엑셀이 연다.
                let ext = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_lowercase());
                let own = s.is_text() && ext(&p).is_some_and(|e| betterms::EXTENSIONS.contains(&e.as_str()) && betterms::kind(&e) == "text");
                if ext(&p) != ext(&old) && !own {
                    if s.dated().is_some_and(|d| Some(d.0) == ext(&p)) { p.set_extension(""); }
                    p = format!("{}.{}", p.to_string_lossy(), ext(&old).unwrap_or_default()).into();
                    if p.exists() { return cx.emit(note(format!("같은 이름의 파일이 있어 저장하지 않았습니다: {}", p.file_name().unwrap_or_default().to_string_lossy()))) }
                }
                s.store(p.to_string_lossy().into_owned(), true, false, then, w, cx);
            });
        }).detach();
    }

    // ── 엔진에 시키기 ──

    /// 밀린 일을 뒤에서 차례로 하고, 다 하면 시트를 다시 읽는다.
    pub(super) fn work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.busy || self.meta.is_none() && !self.is_word() && !self.is_text() && !self.is_pdf() { return }
        self.edit.busy = true;
        self.edit.task = cx.spawn_in(window, async move |me, cx| {
            loop {
                // 저장은 혼자 한다. 앞의 저장이 남긴 때를 알아야 한다.
                let Ok(jobs) = me.update(cx, |s, _| {
                    s.edit.kept = s.edit.turn;
                    let j = &mut s.edit.jobs;
                    let n = j.iter().take_while(|j| !matches!(j, Job::Save { .. })).count().max(1).min(j.len());
                    j.drain(..n).collect::<Vec<_>>()
                }) else { return };
                if !jobs.is_empty() {
                    let Ok((stamp, m, Some(id))) = me.read_with(cx, |s, _| (s.about.stamp, s.meta.clone(), s.meta.as_ref().map(|m| m.id).or(s.pages.as_ref().map(|d| d.id)))) else { return };
                    let asks: Vec<_> = jobs.iter().map(|j| match j {
                        Job::Put { body, .. } => { let mut b = body.clone(); b["id"] = json!(id); ("/api/edit", b) }
                        Job::Turn(again) => ("/api/undo", json!({ "id": id, "again": again })),
                        Job::Save { path, force, utf8, .. } => ("/api/save", json!({ "id": id, "path": path, "stamp": stamp, "force": force, "utf8": utf8 })),
                    }).collect();
                    let done = cx.background_spawn(async move {
                        asks.into_iter().map(|(to, b)| {
                            let r = sheet::ask(to, b).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()));
                            if let (Ok(v), Some(m)) = (&r, &m) { m.restyle(v) }
                            r
                        }).collect::<Vec<_>>()
                    }).await;
                    if me.update_in(cx, |s, w, cx| for (j, r) in jobs.into_iter().zip(done) { s.did(j, r, w, cx) }).is_err() { return }
                    continue;
                }
                let Ok(want) = me.update(cx, |s, cx| {
                    let go = s.edit.stale && !s.edit.moving && s.sheet.is_some();
                    s.edit.busy = go;
                    s.meta.clone().filter(|_| go).map(|m| (m, s.tab, s.edit.turn, s.book.read.clone(), Maker::new(cx.text_system().clone())))
                }) else { return };
                let Some((m, tab, turn, csv, maker)) = want else {
                    let _ = me.update_in(cx, |s, w, cx| if let Some(f) = s.edit.later.take() { w.defer(cx, move |w, cx| f(w, cx)) });
                    return;
                };
                let new = cx.background_spawn(async move { let mut s = Sheet::load(&m, tab, &csv)?; s.draw(maker); Ok::<_, String>(s) }).await;
                let _ = me.update_in(cx, |s, w, cx| {
                    if s.tab != tab || s.edit.moving { return }
                    if s.edit.turn == turn { s.edit.stale = false }
                    match new { Ok(n) => s.renew(n, w, cx), Err(e) => { s.edit.stale = false; cx.emit(note(e)) } }
                });
            }
        });
    }

    fn did(&mut self, j: Job, r: Result<Value, String>, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        let mut other = false;
        let pivot = match &j { Job::Put { body, .. } => body["pivot"]["do"].as_str().map(String::from), _ => None };
        let bad = r.is_err();
        if !matches!(j, Job::Save { .. }) { self.edit.left = self.edit.left.saturating_sub(1) }
        if let (Ok(v), false) = (&r, matches!(j, Job::Save { .. })) {
            self.edit.real = v["dirty"] == true;
            self.edit.steps = [&v["undo"], &v["redo"]].map(|n| n.as_u64().unwrap_or(0));
            self.edit.turn += 1;
            self.edit.stale = true;
            // 떠나 있는 시트의 셈도 바뀌었을 수 있다.
            self.hunt.others.clear();
            if let Ok(m) = serde_json::from_value(v["moved"].clone()) { self.shift(v["sheet"].as_u64().unwrap_or(0) as usize, m) }
            if v["book"].is_object() { other = self.relist(&v["book"], window, cx) }
        }
        if let Job::Put { one: Some(o), .. } = &j {
            let i = self.edit.early.iter().position(|(e, done)| !done && e == o);
            match (i, r.is_ok()) { (Some(i), true) => self.edit.early[i].1 = true, (Some(i), false) => { self.edit.early.remove(i); } _ => {} }
        }
        match (j, r) {
            (Job::Put { land, body, .. }, Ok(v)) => {
                if body["sort"].is_object() { if let Ok(at) = serde_json::from_value(body["sort"]["at"].clone()) { self.unsort(at, cx) } }
                if v["fig"].is_array() { self.fig_placed(&v) }
                if body["bare"].is_array() { self.put(json!({ "sheet": v["sheet"], "cells": body["bare"], "group": body["group"] }), None, false, window, cx) }
                if let Some(t) = body["said"].as_str() { cx.emit(note(t)) }
                if land && v["sheet"] == self.tab { self.edit.land = serde_json::from_value(v["at"].clone()).ok() }
                if let Some(n) = v["loop"].as_str() { cx.emit(note(format!("수식이 자기 자신을 가리켜 계산할 수 없습니다: {n}"))) }
                else if let Some(n) = v["left"][0].as_u64().filter(|_| !std::mem::replace(&mut self.edit.warned, true)) { cx.emit(note(format!("수식 {n}개는 계산하지 못해 저장된 값을 그대로 둡니다: {}", v["left"][1].as_str().unwrap_or("")))) }
            }
            (Job::Turn(_), Ok(v)) => {
                self.edit.clip = None;
                let (tab, at) = (v["sheet"].as_u64().unwrap_or(0) as usize, serde_json::from_value::<[u32; 4]>(v["at"].clone()).unwrap_or_default());
                if other { return cx.notify() }
                if tab != self.tab && self.edit.at.is_none() { self.book.goto = Some((at[0], at[1])); self.go_tab(tab, window, cx) } else if tab == self.tab { self.edit.land = Some(at) }
            }
            (Job::Save { path, force, then, .. }, Ok(v)) if v["bad"].is_string() => {
                let acts = vec![Cmd::new("UTF-8로 저장", "", act(&me, move |s, w, cx| s.store(path.clone(), force, true, then.clone(), w, cx)))];
                let enc = v["enc"].as_str().unwrap_or("");
                cx.emit(Say::Sure(format!("'{}'은(는) 이 파일에 적을 수 없는 글자입니다", v["bad"].as_str().unwrap_or("")).into(), format!("지금 인코딩({enc})에 없는 글자입니다. UTF-8로 바꿔 저장하면 모든 글자가 남습니다. 옛 프로그램에서는 한글이 깨져 보일 수 있습니다."), acts));
            }
            (Job::Save { path, utf8, then, .. }, Ok(v)) if v["changed"] == true => {
                let [a, b] = [then.clone(), then];
                let acts = vec![
                    Cmd::new("다른 이름으로 저장", "", act(&me, move |s, w, cx| s.save_as(a.clone(), w, cx))),
                    Cmd::new("덮어쓰기", "", act(&me, move |s, w, cx| s.store(path.clone(), true, utf8, b.clone(), w, cx))),
                ];
                cx.emit(Say::Sure("파일이 그사이에 바뀌었습니다".into(), format!("{}을(를) 연 뒤에 다른 프로그램이 저장했습니다. 덮어쓰면 그 내용이 사라집니다.", self.name), acts));
            }
            (Job::Save { path, utf8, then, .. }, Ok(v)) => {
                // 고른 인코딩으로 다시 읽으면 글자가 깨진다.
                if utf8 && self.is_text() { self.pad_utf8() } else if utf8 { self.book.read[0].clear(); self.edit.stale = true }
                // Word는 저장하는 동안에도 고칠 수 있다.
                (self.edit.real, self.edit.clash, self.lost) = (self.edit.turn != self.edit.kept, None, false);
                self.about.stamp = serde_json::from_value(v["stamp"].clone()).unwrap_or(None);
                let kind = |p: &str| Path::new(p).extension().map(|e| e.to_ascii_lowercase());
                let other = kind(&path) != kind(&self.path);
                if path != self.path { (self.name, self.kind) = name_of(&path); self.path = path; cx.emit(Say::Ready) }
                // 텍스트는 확장자에 따라 보는 모양이 다르다.
                if other && self.is_text() { let a = Ask { raw: true, ..self.ask.clone() }; self.flip(a, None, cx) }
                cx.emit(Say::Note(Note::new("edit", format!("저장했습니다: {}", self.name))));
                if let Some(f) = then { window.defer(cx, move |w, cx| f(w, cx)) }
            }
            (Job::Save { then, .. }, Err(e)) => cx.emit(Say::Note(Note::new("edit", e).act("다른 이름으로 저장", act(&me, move |s, w, cx| s.save_as(then.clone(), w, cx))))),
            (Job::Put { body, .. }, Err(_)) if body["size"].is_object() => self.unsized_(body["sheet"].as_u64().unwrap_or(0) as usize, &body["size"]),
            (Job::Put { body, .. }, Err(e)) if body["sort"].is_object() => {
                let n = |v: &Value| v.as_u64().unwrap_or(0) as u32;
                if body["key"].as_str() == self.meta.as_ref().and_then(|m| m.keys.get(self.tab)).map(String::as_str) { self.sort_shown(n(&body["sort"]["at"][0]), n(&body["by"][0]), body["by"][1] == true, e, cx) }
            }
            (Job::Put { one, .. }, Err(e)) => {
                if self.drag != Drag::Shape { self.edit.haul = None }
                // 넣지 못한 것이 있으면 저장하고 닫는 일도 멈춘다.
                self.edit.jobs.retain(|j| !matches!(j, Job::Save { .. }));
                let mut say = Note::new("edit", e);
                if let Some(One(tab, r, c, text)) = one {
                    // 적은 글을 잃지 않게 그 칸을 다시 연다.
                    let again = move |s: &mut View, w: &mut Window, cx: &mut Context<View>| s.reopen(tab, r, c, &text, w, cx);
                    if self.edit.at.is_none() && tab == self.tab { again(self, window, cx) } else { say = say.act("다시 고치기", act(&me, again)) }
                }
                cx.emit(Say::Note(say));
            }
            (Job::Turn(_), Err(e)) => cx.emit(note(e)),
        }
        match pivot.as_deref() { Some("new") if !bad => self.book.goto = Some((2, 0)), Some(_) if bad => self.pivot_near(true, cx), _ => {} }
        self.watch_over(cx);
        cx.notify();
    }
    /// 넣지 못한 글을 들고 그 칸으로 돌아간다.
    fn reopen(&mut self, tab: usize, r: u32, c: u32, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.commit(window, cx);
        if tab != self.tab { self.book.goto = Some((r, c)); return self.go_tab(tab, window, cx) }
        let Some(i) = self.sheet.as_ref().and_then(|s| s.shown(r)) else { return };
        self.select(i, c, false, cx);
        self.start(false, false, cx);
        self.edit.pen.update(cx, |p, cx| { p.fill(text.into()); cx.notify() });
    }

    /// 고친 뒤 다시 읽은 시트로 바꾼다. 보던 자리와 고른 칸, 정렬과 필터는 그대로다.
    fn renew(&mut self, mut s: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.sheet.clone() else { return };
        let moved = self.edit.moved.clone();
        self.stash();
        self.dress(&mut s);
        if !s.follow(&old, &moved) {
            // 그림 하나를 바꿨다고 나머지까지 깜빡이지 않게 그려 둔 것을 이어 쓴다.
            if let (Some(a), Some(b)) = (&old.art, &s.art) { crate::paper::reshoot(a, b, &self.shots, window) } else { self.clear_shots(|_| false, window) }
        }
        if self.edit.left == 0 && self.drag != Drag::Shape { self.edit.haul = None }
        s.freeze = self.held(&s);
        self.edit.early.retain(|e| !e.1);
        let land = self.edit.land.take().and_then(|a| Some([s.shown(a[0])?, a[1], s.shown(a[2])?, a[3]].map(|n| n))).map(|a| [0, 1, 2, 3].map(|i| a[i].min(s.count[i % 2] - 1)));
        self.sheet = Some(Arc::new(s));
        if self.find.as_ref().is_some_and(|f| !f.read(cx).text.is_empty()) { self.hunt.asked = Default::default(); self.still = true; self.look_up(cx) }
        self.scroll_to(self.goal);
        self.review(cx);
        let to = land.filter(|_| self.edit.at.is_none());
        if let Some(a) = to { self.sel = a }
        self.picked(to.is_some_and(|a| a[2] - a[0] < 30), cx);
        self.pivot_near(true, cx);
    }

    // ── 화면 ──

    /// 고치는 칸이 놓인 화면 자리. 보이지 않으면 없다.
    fn pen_at(&self, s: &Sheet) -> Option<[f64; 4]> {
        let a = self.edit.at.as_ref().filter(|a| !a.bar && a.tab == self.tab)?;
        let m = s.joint(a.r, a.c).copied().unwrap_or([a.r, a.c, a.r, a.c]);
        let [x, y, x2, y2] = self.frame().cell(s, [s.shown(a.r)?, m[1], s.shown(m[2]).or(s.shown(a.r))?, m[3]]);
        let room = self.room();
        (x >= -1.0 && y >= -1.0 && x < room[0] - 20.0 && y < room[1] - 12.0).then_some([x, y, x2, y2])
    }
    /// 시트 위에 얹는 것: 셈하는 동안 미리 보일 글, 수식이 가리키는 자리, 입력칸
    pub(super) fn pen_box(&self, s: &Sheet, window: &Window, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        if !self.can_edit() { return vec![] }
        let (t, f, room, mut out) = (self.theme(), self.frame(), self.room(), vec![]);
        let place = |[x, y, x2, y2]: [f64; 4]| div().absolute().left(px((HEAD[0] + x) as f32)).top(px((HEAD[1] + y) as f32)).w(px((x2 - x) as f32)).h(px((y2 - y) as f32));
        let cell = |r: u32, c: u32| { let i = s.shown(r)?; let b = f.cell(s, [i, c, i, c]); (b[0] >= -1.0 && b[1] >= -1.0 && b[0] < room[0] && b[1] < room[1]).then_some(b) };
        let paper = t.tone.paper();
        for (One(tab, r, c, text), _) in &self.edit.early {
            // 수식은 답이 나올 때까지 그대로 둔다.
            if *tab != self.tab || text.starts_with('=') { continue }
            if let Some(b) = cell(*r, *c) { out.push(place([b[0] + 1.0, b[1] + 1.0, b[2] - 1.0, b[3] - 1.0]).flex().items_center().overflow_hidden().whitespace_nowrap().px(px(3.0)).bg(rgba(paper)).text_color(rgba(t.tone.lift(0x1a1f28ff))).text_size(px(s.at(*r, *c).map_or(14.67, |v| s.look(v.s).size) * self.zoom as f32)).line_height(gpui::relative(1.25)).child(text.clone()).into_any_element()) }
        }
        if let Some((_, a, to)) = self.edit.at.as_ref().and_then(|a| a.aim.as_ref()) {
            if let (Some(p), Some(q)) = (cell(a[0].min(to[0]), a[1].min(to[1])), cell(a[0].max(to[0]), a[1].max(to[1]))) { out.push(place([p[0], p[1], q[2], q[3]]).border_2().border_dashed().border_color(rgba(t.mark)).bg(rgba(t.mark & !0xff | 0x1a)).into_any_element()) }
        }
        let pen = &self.edit.pen;
        if self.editing() {
            if let Some([x, y, x2, y2]) = self.pen_at(s) {
                let a = self.edit.at.as_ref().unwrap();
                let size = s.at(a.r, a.c).map_or(14.67, |v| s.look(v.s).size) as f64 * self.zoom;
                let wide = grid::measure(&pen.read(cx).text, &sheet::Look { size: size as f32, ..Default::default() }, window) + 14.0;
                pen.update(cx, |p, _| (p.quiet, p.size, p.ink) = (false, size as f32, t.tone.lift(0x1a1f28ff)));
                let (w, h) = ((x2 - x).max(wide.min(room[0] - x - 4.0)), (y2 - y).max(size * 1.5));
                out.push(place([x - 1.0, y - 1.0, x + w, y + h]).occlude().flex().items_center().px(px(3.0)).bg(rgba(paper)).border_2().border_color(rgba(t.mark)).shadow_md().child(div().w_full().h(px((size * 1.4) as f32)).child(pen.clone())).into_any_element());
            }
        } else {
            // 글자를 치면 바로 받을 수 있게 고른 칸에 놓아 둔다. 입력기의 후보 창도 이 자리에 뜬다.
            pen.update(cx, |p, _| p.quiet = true);
            let [x, y, x2, y2] = cell(s.file(self.sel[0]), self.sel[1]).unwrap_or([0.0, 0.0, 1.0, 1.0]);
            out.push(place([x, y, x2.max(x + 1.0), y2.max(y + 1.0)]).child(pen.clone()).into_any_element());
            // 고른 칸에 드롭다운 목록이 있으면 오른쪽에 화살표를 둔다.
            if y2 > y && self.has_choices() {
                let (r, c) = s.base(self.sel[0], self.sel[1]);
                let m = s.joint(r, c).copied().unwrap_or([r, c, r, c]);
                let n = (20.0 * self.zoom).clamp(14.0, 30.0);
                if let Some([_, _, x, y]) = s.shown(m[2]).map(|i| f.cell(s, [i, m[1], i, m[3]])).filter(|b| b[2] < room[0]) {
                    let x = (x + 1.0).min(room[0] - n);
                    out.push(place([x, y - n, x + n, y]).id("choices").occlude().cursor_pointer().flex().items_center().justify_center().bg(rgba(t.surface)).border_1().border_color(rgba(t.line)).rounded(px(3.0)).role(gpui::Role::Button).aria_label("목록에서 고르기")
                        .child(crate::icon::line("down", t.ink, (n * 0.6) as f32)).on_click(cx.listener(|s, _, w, cx| s.choose(w, cx))).into_any_element());
                }
            }
        }
        out
    }
    /// 수식 줄에 보일 것: 고치는 글이나 입력칸. 고치지 않으면 없다.
    pub(super) fn pen_bar(&self, s: &Sheet, cx: &mut Context<Self>) -> Option<(String, gpui::AnyElement)> {
        let a = self.edit.at.as_ref()?;
        let (t, pen) = (self.theme(), &self.edit.pen);
        let body = if self.pen_at(s).is_some() { div().truncate().child(pen.read(cx).text.replace('\n', " ")).into_any_element() } else {
            pen.update(cx, |p, _| (p.quiet, p.size, p.ink) = (false, 14.0, t.ink));
            div().h(px(22.65)).child(pen.clone()).into_any_element()
        };
        Some((name([a.r, a.c], [a.r, a.c]), body))
    }
    pub(super) fn bar_click(&mut self, cx: &mut Context<Self>) { if self.can_edit() { self.start(false, true, cx) } }
    pub(super) fn cell_click(&mut self, cx: &mut Context<Self>) { self.start(false, false, cx) }

    pub(super) fn edit_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        if self.sheet.is_none() { return vec![] }
        let redo = if crate::cmd::MAC { "Ctrl+Shift+Z Ctrl+Y" } else { "Ctrl+Y Ctrl+Shift+Z" };
        let wait = self.edit.left > 0;
        // 머리글로 열을 골랐으면 행이 모두 골라진 것이라 행을 넣거나 뺄 수 없다.
        let (n, c) = (self.norm(), self.sheet.as_ref().map_or([0; 2], |s| s.count));
        let all = [0, 1].map(|i| n[i] == 0 && n[i + 2] + 1 == c[i]);
        let mut l: Vec<Cmd> = vec![
            Cmd::new("되돌리기", "Ctrl+Z", act(me, |s, w, cx| s.turn(false, w, cx))).off(self.edit.steps[0] == 0 && !wait),
            Cmd::new("다시 하기", redo, act(me, |s, w, cx| s.turn(true, w, cx))).off(self.edit.steps[1] == 0 && !wait),
            Cmd::new("칸 고치기", "F2", act(me, |s, _, cx| s.cell_click(cx))),
            Cmd::new("잘라내기", "Ctrl+X", act(me, |s, _, cx| s.cut(cx))),
            Cmd::new("붙여넣기", "Ctrl+V", act(me, |s, w, cx| s.paste(w, cx))),
            Cmd::new("내용 지우기", "Delete Backspace", act(me, |s, w, cx| s.wipe(w, cx))),
            Cmd::new("아래로 채우기", "Ctrl+D", act(me, |s, w, cx| s.fill(0, w, cx))),
            Cmd::new("오른쪽으로 채우기", "", act(me, |s, w, cx| s.fill(1, w, cx))),
            Cmd::new("위에 행 넣기", "", act(me, |s, w, cx| s.insert(0, false, w, cx))).off(all[0]),
            Cmd::new("아래에 행 넣기", "", act(me, |s, w, cx| s.insert(0, true, w, cx))).off(all[0]),
            Cmd::new("왼쪽에 열 넣기", "", act(me, |s, w, cx| s.insert(1, false, w, cx))).off(all[1]),
            Cmd::new("오른쪽에 열 넣기", "", act(me, |s, w, cx| s.insert(1, true, w, cx))).off(all[1]),
            Cmd::new("행 삭제", "", act(me, |s, w, cx| s.remove(0, w, cx))).off(all[0]),
            Cmd::new("열 삭제", "", act(me, |s, w, cx| s.remove(1, w, cx))).off(all[1]),
        ].into_iter().chain(self.tab_commands(me)).map(|c| c.of("고치기").own()).collect();
        if self.is_sheets() { l.extend(self.look_commands(me)); l.push(Cmd::new("그림 넣기", "", act(me, |s, w, cx| s.ask_fig(w, cx))).of("고치기")); l.extend(self.link_commands(me)); l.extend(self.extra_commands(me)); l.extend(self.pivot_commands(me)) }
        l.extend(self.save_commands(me));
        l
    }
    pub(super) fn save_commands(&self, me: &Entity<View>) -> [Cmd; 2] {
        [Cmd::new("저장", "Ctrl+S", act(me, |s, w, cx| s.save(None, w, cx))).of("파일"), Cmd::new("다른 이름으로 저장", "Ctrl+Shift+S", act(me, |s, w, cx| s.save_as(None, w, cx))).of("파일")]
    }
    /// 고른 칸에 하는 일의 키. 받았으면 참
    pub(super) fn edit_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let k = combo(&e.keystroke);
        let Some(c) = self.edit_commands(&cx.entity()).into_iter().find(|c| c.own && c.takes(&k)) else { return false };
        if let Some(run) = c.run.filter(|_| !c.off) { window.defer(cx, move |w, cx| run(w, cx)) }
        cx.stop_propagation();
        true
    }
}

fn with(mut body: Value, tab: usize) -> Value { body["sheet"] = json!(tab); body }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;
    use gpui::{TestAppContext, VisualTestContext};

    /// 견본을 임시 폴더에 베껴 연다.
    fn open<'a>(tag: &str, cx: &'a mut TestAppContext) -> (Entity<View>, String, &'a mut VisualTestContext) {
        let dir = std::env::temp_dir().join(format!("betterms-edit-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("매출.xlsx");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/매출.xlsx"), &path).unwrap();
        let path = path.to_string_lossy().into_owned();
        cx.set_global(Prefs::default());
        let p = path.clone();
        let (v, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| { assert!(v.sheet.is_some(), "{:?}", v.fail.as_ref().map(|f| f.text.clone())); v.focus.focus(w, cx); v.go_tab(1, w, cx) });
        cx.run_until_parked();
        (v, path, cx)
    }
    fn keys(cx: &mut VisualTestContext, k: &str) { cx.simulate_keystrokes(&if crate::cmd::MAC { k.replace("ctrl", "cmd") } else { k.into() }) }
    fn at(v: &Entity<View>, cx: &mut VisualTestContext, r: u32, c: u32) { v.update(cx, |v, cx| v.select(r, c, false, cx)); cx.run_until_parked() }
    fn text(v: &Entity<View>, cx: &mut VisualTestContext, r: u32, c: u32) -> String { cx.run_until_parked(); v.read_with(cx, |v, _| v.sheet.as_ref().unwrap().entry(r, c)) }

    #[gpui::test]
    fn pivot_tables_are_made_changed_refreshed_and_deleted(cx: &mut TestAppContext) {
        use crate::view::{book::Side, pivot::push};
        let (v, path, cx) = open("pivot", cx);
        v.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        let got = |cx: &mut VisualTestContext, k: &str| { cx.run_until_parked(); v.read_with(cx, |v, _| v.book.pivot.got[k].clone()) };
        let shown = |cx: &mut VisualTestContext| { cx.run_until_parked(); v.read_with(cx, |v, _| v.book.side == Some(Side::Pivot)) };
        // 칸 하나만 골라도 그 칸이 든 자료로 새 시트에 만들고 옆 칸을 연다.
        at(&v, cx, 4, 1);
        run(&v, cx, "피벗 테이블 만들기");
        let (l, tab) = names(&v, cx);
        assert_eq!((l.len(), tab), (3, 0));
        assert!(shown(cx));
        assert_eq!(got(cx, "fields").as_array().unwrap().len(), 6);
        // 잇달아 놓아도 모두 들어간다.
        v.update_in(cx, |v, w, cx| { v.pivot_set(w, cx, |g| push(g, "지점", 2)); v.pivot_set(w, cx, |g| push(g, "금액", 3)) });
        assert_eq!([text(&v, cx, 2, 0), text(&v, cx, 2, 1)], ["행 레이블", "합계 : 금액"]);
        let last = v.read_with(cx, |v, _| v.sheet.as_ref().unwrap().pivots[0][2]);
        let sum = text(&v, cx, last, 1);
        assert_eq!(text(&v, cx, last, 0), "총합계");
        // 값 하나를 감추고, 셈을 바꾼다.
        let one = text(&v, cx, 3, 0);
        v.update_in(cx, |v, w, cx| v.pivot_sift("지점", &one, false, w, cx));
        assert_ne!(text(&v, cx, 3, 0), one);
        assert_eq!(text(&v, cx, last, 0), "");
        let menu = v.update(cx, |v, cx| v.pivot_menu(3, 0, "금액", &cx.entity()));
        let f = menu.iter().find(|c| *c.name == *"개수").unwrap().run.clone().unwrap();
        cx.update(|w, cx| f(w, cx));
        assert_eq!(text(&v, cx, 2, 1), "개수 : 금액");
        for _ in 0..2 { keys(cx, "ctrl-z"); cx.run_until_parked(); }
        assert_eq!((text(&v, cx, last, 1), got(cx, "vals")), (sum.clone(), json!([["금액", "sum"]])));
        // 표를 벗어나면 닫히고 돌아오면 다시 열린다. 표 안에는 적지 못한다.
        at(&v, cx, 0, 8);
        assert!(!shown(cx));
        at(&v, cx, 4, 1);
        assert!(shown(cx));
        keys(cx, "delete");
        assert_ne!(text(&v, cx, 4, 1), "");
        // 원본을 고치고 새로 고친다.
        v.update_in(cx, |v, w, cx| v.go_tab(1, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.put(json!({ "sheet": 1, "cells": [[2, 4, "0"]] }), None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        assert_eq!(text(&v, cx, last, 1), sum);
        at(&v, cx, 4, 1);
        run(&v, cx, "피벗 테이블 새로 고침");
        assert_ne!(text(&v, cx, last, 1), sum);
        run(&v, cx, "저장");
        assert!(!v.read_with(cx, |v, cx| v.unsaved(cx)));
        run(&v, cx, "피벗 테이블 지우기");
        assert_eq!((shown(cx), text(&v, cx, 2, 0)), (false, String::new()));
        let (v, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        assert_eq!(v.read_with(cx, |v, _| v.sheet.as_ref().unwrap().pivots.len()), 1);
    }

    #[gpui::test]
    fn cells_get_notes_lists_rules_and_charts(cx: &mut TestAppContext) {
        let (v, path, cx) = open("extra", cx);
        v.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        type Said = Rc<std::cell::RefCell<(Option<crate::over::Told>, Vec<Cmd>)>>;
        let said: Said = Rc::default();
        let a = said.clone();
        cx.update(|_, cx| cx.subscribe(&v, move |_, e, _| match e { Say::Ask(.., go) => a.borrow_mut().0 = Some(go.clone()), Say::List(_, l) => a.borrow_mut().1 = l.clone(), Say::Note(n) if !n.text.starts_with("저장") => panic!("{}", n.text), _ => {} }).detach());
        let tell = |cx: &mut VisualTestContext, t: &str| { let go = said.borrow_mut().0.take().unwrap(); cx.update(|w, cx| go(t.into(), w, cx)); cx.run_until_parked() };
        let pick = |cx: &mut VisualTestContext, n: &str| { let f = said.borrow().1.iter().find(|c| *c.name == *n).unwrap().run.clone().unwrap(); cx.update(|w, cx| f(w, cx)); cx.run_until_parked() };
        let sheet = |cx: &mut VisualTestContext| v.read_with(cx, |v, _| v.sheet.clone().unwrap());
        let free = sheet(cx).used[1] + 2;
        at(&v, cx, 4, free);
        keys(cx, "shift-f2");
        tell(cx, "첫 줄\n둘째");
        assert_eq!(sheet(cx).notes[&(4, free)][0].2, "첫 줄\n둘째");
        run(&v, cx, "드롭다운 목록");
        tell(cx, "대기, 진행, 42");
        v.update_in(cx, |v, w, cx| v.filter_here(w, cx));
        cx.run_until_parked();
        assert_eq!(said.borrow().1.iter().map(|c| c.name.to_string()).collect::<Vec<_>>(), ["대기", "진행", "42"]);
        pick(cx, "진행");
        assert_eq!(text(&v, cx, 4, free), "진행");
        run(&v, cx, "조건부 서식");
        pick(cx, "같음…");
        pick(cx, "초록으로 칠하기");
        tell(cx, "진행");
        assert_eq!(v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); s.look(s.at(4, free).unwrap().s).bg }), Some(0xc6efceff));
        at(&v, cx, 3, 1);
        let old = sheet(cx).figs.len();
        run(&v, cx, "차트 넣기");
        pick(cx, "세로 막대");
        assert_eq!(sheet(cx).figs.len(), old + 1);
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        assert!(v.read_with(cx, |v, cx| !v.unsaved(cx)));
        let (v, cx) = cx.add_window_view(|w, cx| View::new(path, None, false, w, cx));
        cx.run_until_parked();
        let s = v.read_with(cx, |v, _| v.sheet.clone().unwrap());
        assert!(s.notes.contains_key(&(4, free)) && s.figs.len() == old + 1 && *s.picks == [[4, free, 4, free]]);
    }

    #[gpui::test]
    fn unsaved_work_survives_a_crash(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("betterms-kept-{}", std::process::id()));
        cx.set_global(Drafts::at(dir.clone()).unwrap());
        let (v, path, cx) = open("crash", cx);
        let left = |cx: &mut VisualTestContext| { cx.run_until_parked(); cx.read(|cx| cx.global::<Drafts>().left()) };
        let wait = |cx: &mut VisualTestContext| { cx.executor().advance_clock(Duration::from_secs(16)); cx.run_until_parked() };
        let write = |v: &Entity<View>, cx: &mut VisualTestContext, r, t: &str| { at(v, cx, r, 1); cx.simulate_input(t); cx.simulate_keystrokes("enter"); cx.run_until_parked() };
        write(&v, cx, 1, "999");
        assert!(left(cx).is_empty());
        wait(cx);
        write(&v, cx, 2, "888");
        wait(cx);
        let l = left(cx);
        assert_eq!((l.len(), &l[0].path), (1, &path));
        // 꺼졌다가 되살린다. 다 되돌려도 저장할 것이 있고, 파일이 그사이에 바뀌었으면 덮어쓰기 전에 묻는다.
        let d = l[0].clone();
        let (b, cx) = cx.add_window_view(|w, cx| View::with(d.path.clone(), Some(d), None, false, w, cx));
        cx.run_until_parked();
        b.update_in(cx, |v, w, cx| { v.focus.focus(w, cx); v.go_tab(1, w, cx) });
        assert_eq!((text(&b, cx, 1, 1), text(&b, cx, 2, 1)), ("999".into(), "888".into()));
        assert!(b.read_with(cx, |v, cx| v.unsaved(cx)));
        write(&b, cx, 3, "777");
        keys(cx, "ctrl-z");
        cx.run_until_parked();
        assert!(b.read_with(cx, |v, cx| v.unsaved(cx)));
        b.update_in(cx, |v, w, cx| v.save(None, w, cx));
        assert!(left(cx).is_empty());
        assert!(b.read_with(cx, |v, cx| !v.unsaved(cx) && v.path == path));
        // 버리면 적어 둔 것도 없앤다.
        write(&b, cx, 1, "1");
        wait(cx);
        assert_eq!(left(cx).len(), 1);
        b.update(cx, |v, cx| v.forsake(cx));
        assert!(left(cx).is_empty());
        let (c, cx) = cx.add_window_view(|w, cx| View::new(path.clone(), None, false, w, cx));
        cx.run_until_parked();
        c.update_in(cx, |v, w, cx| v.go_tab(1, w, cx));
        assert_eq!(text(&c, cx, 1, 1), "999");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn types_undoes_and_saves(cx: &mut TestAppContext) {
        let (v, path, cx) = open("type", cx);
        assert_eq!(text(&v, cx, 1, 1), "420");
        at(&v, cx, 1, 1);
        // 바로 적으면 새 글이 되고 Enter는 아래로 간다.
        cx.simulate_input("999");
        v.read_with(cx, |v, cx| assert!(v.editing() && v.unsaved(cx)));
        cx.simulate_keystrokes("enter");
        assert_eq!(text(&v, cx, 1, 1), "999");
        v.read_with(cx, |v, cx| assert_eq!((v.sel, v.editing(), v.unsaved(cx)), ([2, 1, 2, 1], false, true)));
        // F2는 있던 글에 이어 적고, Esc는 버린다.
        cx.simulate_keystrokes("f2");
        cx.simulate_input("7");
        cx.simulate_keystrokes("escape");
        assert_eq!(text(&v, cx, 2, 1), "515");
        // 수식은 앞의 고친 값으로 셈한다.
        at(&v, cx, 7, 5);
        cx.simulate_input("=SUM(B2:B3");
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); assert_eq!((s.at(7, 5).unwrap().text, v.sel[1]), ("1514", 6)) });
        // 되돌리고 다시 하기
        keys(cx, "ctrl-z");
        assert_eq!(text(&v, cx, 7, 5), "");
        keys(cx, "ctrl-y");
        assert_eq!(text(&v, cx, 7, 5), "=SUM(B2:B3)");
        // 지우고 아래로 채운다.
        v.update(cx, |v, _| v.sel = [1, 2, 2, 2]);
        keys(cx, "ctrl-d");
        assert_eq!(text(&v, cx, 2, 2), "310");
        cx.simulate_keystrokes("delete");
        assert_eq!([text(&v, cx, 1, 2), text(&v, cx, 2, 2)], ["", ""]);
        // 저장한 파일을 새로 읽어도 그대로다.
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        v.read_with(cx, |v, cx| assert!(!v.unsaved(cx)));
        v.update_in(cx, |v, w, cx| v.open(w, cx));
        assert_eq!([text(&v, cx, 1, 1), text(&v, cx, 7, 5), text(&v, cx, 1, 2)], ["999", "=SUM(B2:B3)", ""]);
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn inserts_and_removes_lines(cx: &mut TestAppContext) {
        let (v, path, cx) = open("lines", cx);
        let run = |v: &Entity<View>, cx: &mut VisualTestContext, n: &'static str| {
            v.update_in(cx, |s, w, cx| { let me = cx.entity(); let c = s.cell_menu(&me).into_iter().chain(s.book_commands(&me)).find(|c| c.name == n).unwrap(); assert!(!c.off, "{n}"); let f = c.run.unwrap(); w.defer(cx, move |w, cx| f(w, cx)) });
            cx.run_until_parked();
        };
        v.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        let [a, b, c] = [5, 6, 7].map(|r| text(&v, cx, r, 1));
        // 넓힌 열은 넣기 전에 파일에 적혀 함께 옮겨진다.
        v.update(cx, |v, cx| { v.set_wide(1, 211.0, cx); v.sel = [5, 1, 6, 1] });
        run(&v, cx, "위에 행 넣기");
        assert_eq!([5, 6, 7, 8].map(|r| text(&v, cx, r, 1)), ["".into(), "".into(), a.clone(), b.clone()]);
        v.read_with(cx, |v, _| assert_eq!((v.norm()[0], v.norm()[2]), (5, 6)));
        at(&v, cx, 7, 1);
        run(&v, cx, "왼쪽에 열 넣기");
        assert_eq!((text(&v, cx, 7, 2), v.read_with(cx, |v, _| v.sheet.as_ref().unwrap().cols.size(2))), (a.clone(), 211.0));
        for _ in 0..2 { keys(cx, "ctrl-z") }
        assert_eq!(text(&v, cx, 5, 1), a);
        // 걸러서 보이는 행만 지운다.
        at(&v, cx, 6, 1);
        run(&v, cx, "이 값만 보기");
        let (lines, all) = v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); (s.shown(6).unwrap(), s.ends[0]) });
        let same: Vec<u32> = v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); (lines..=s.used[0]).map(|i| s.file(i)).filter(|r| s.at(*r, 1).is_some_and(|x| x.text == b)).collect() });
        assert!(same.len() > 1 && same.len() < 300, "{}", same.len());
        v.update(cx, |v, _| v.sel = [lines, 1, lines + same.len() as u32 - 1, 1]);
        run(&v, cx, "행 삭제");
        v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); assert_eq!(s.ends[0], all - same.len() as u32); assert!((0..=s.ends[0]).all(|r| r < 3 || s.at(r, 1).is_none_or(|x| x.text != b))) });
        run(&v, cx, "필터와 정렬 모두 지우기");
        assert_eq!([5, 6].map(|r| text(&v, cx, r, 1)), [a.clone(), c.clone()]);
        keys(cx, "ctrl-z");
        assert_eq!([5, 6, 7].map(|r| text(&v, cx, r, 1)), [a, b, c]);
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }
    fn run(v: &Entity<View>, cx: &mut VisualTestContext, n: &'static str) {
        cx.run_until_parked();
        v.update_in(cx, |s, w, cx| { let me = cx.entity(); let c = s.book_commands(&me).into_iter().find(|c| c.name == n).unwrap(); assert!(!c.off, "{n}"); let f = c.run.unwrap(); w.defer(cx, move |w, cx| f(w, cx)) });
        cx.run_until_parked();
    }
    fn names(v: &Entity<View>, cx: &mut VisualTestContext) -> (Vec<String>, usize) { cx.run_until_parked(); v.read_with(cx, |v, _| (v.meta.as_ref().unwrap().names.clone(), v.tab)) }

    #[gpui::test]
    fn sorts_the_file_itself(cx: &mut TestAppContext) {
        let (v, path, cx) = open("sort", cx);
        let col = |v: &Entity<View>, cx: &mut VisualTestContext, c: u32| (1..5).map(|r| text(v, cx, r, c)).collect::<Vec<_>>();
        let was = [0, 1].map(|c| col(&v, cx, c));
        at(&v, cx, 2, 1);
        // 방금 적은 값까지 보고 정렬한다.
        cx.simulate_input("1");
        run(&v, cx, "오름차순 정렬");
        let now = [0, 1].map(|c| col(&v, cx, c));
        assert_eq!((now[1][0].as_str(), &now[0][0]), ("1", &was[0][1]));
        v.read_with(cx, |v, cx| { let s = v.sheet.as_ref().unwrap(); assert!(v.unsaved(cx) && s.tables.iter().all(|t| t.sort.is_none()) && (0..5).all(|r| s.file(r) == r)) });
        for _ in 0..2 { keys(cx, "ctrl-z") }
        assert_eq!([0, 1].map(|c| col(&v, cx, c)), was);
        v.read_with(cx, |v, _| assert_eq!(v.edit.steps, [0, 2]));
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn frozen_and_filtered_sheets_are_saved(cx: &mut TestAppContext) {
        let (v, path, cx) = open("sight", cx);
        v.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        at(&v, cx, 2, 1);
        run(&v, cx, "이 값만 보기");
        v.update(cx, |v, cx| v.freeze([3, 1], cx));
        // 다른 시트의 모습도 함께 적는다.
        v.update_in(cx, |v, w, cx| v.go_tab(1, w, cx));
        cx.run_until_parked();
        v.update(cx, |v, cx| { v.freeze([1, 0], cx); v.sel = [0, 2, 0, 2]; v.hide(cx) });
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        v.read_with(cx, |v, cx| assert!(!v.unsaved(cx) && !v.sighted()));
        cx.set_global(Prefs::default());
        let p = path.clone();
        let (w, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
        cx.run_until_parked();
        w.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        let look = |w: &Entity<View>, cx: &mut VisualTestContext| w.read_with(cx, |v, _| {
            let s = v.sheet.as_ref().unwrap();
            let l: std::collections::BTreeSet<String> = (3..s.count[0]).filter_map(|i| s.at(s.file(i), 1)).map(|x| x.text.to_string()).collect();
            (s.fixed, s.tables.first().map(|t| (t.at, t.rules.len(), t.on.len())), l.len(), s.cols_off.len())
        });
        assert_eq!(look(&w, cx), ([3, 1], Some(([1, 0, 401, 5], 1, 0)), 1, 0));
        w.read_with(cx, |v, _| assert!(!v.sighted()));
        w.update_in(cx, |v, w, cx| v.go_tab(1, w, cx));
        cx.run_until_parked();
        let l = look(&w, cx);
        assert_eq!((l.0, l.3), ([1, 0], 1));
        // 필터를 지우고 저장하면 파일의 행도 다시 보인다.
        w.update_in(cx, |v, w, cx| v.go_tab(0, w, cx));
        cx.run_until_parked();
        run(&w, cx, "필터와 정렬 모두 지우기");
        w.update_in(cx, |v, w, cx| { v.focus.focus(w, cx); v.save(None, w, cx) });
        cx.run_until_parked();
        assert!(look(&w, cx).2 > 1);
        w.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); assert!(s.rows_off.is_empty() && s.sight()["rows"] == json!([])) });
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn adds_names_moves_and_removes_sheets(cx: &mut TestAppContext) {
        let (v, path, cx) = open("tabs", cx);
        let (first, _) = names(&v, cx);
        let n = first.len();
        let kept = text(&v, cx, 1, 1);
        v.update(cx, |v, cx| v.select(3, 2, false, cx));
        run(&v, cx, "새 시트");
        assert_eq!(names(&v, cx).1, 2);
        // 새 시트에 적고, 이름을 바꾸고, 앞으로 옮긴다.
        at(&v, cx, 0, 0);
        cx.simulate_input("=1+2");
        cx.simulate_keystrokes("enter");
        run(&v, cx, "시트 이름 바꾸기");
        cx.simulate_input("합계");
        cx.simulate_keystrokes("enter");
        assert_eq!(names(&v, cx).0[2], "합계");
        run(&v, cx, "시트를 왼쪽으로");
        let (l, i) = names(&v, cx);
        assert_eq!((l[1].as_str(), l[2] == first[1], i), ("합계", true, 1));
        v.read_with(cx, |v, _| assert_eq!(v.sheet.as_ref().unwrap().at(0, 0).unwrap().text, "3"));
        // 쓸 수 없는 이름이면 입력칸이 남는다.
        run(&v, cx, "시트 이름 바꾸기");
        cx.simulate_input("a/b");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        v.read_with(cx, |v, _| assert!(v.edit.tag.is_some()));
        cx.simulate_keystrokes("escape");
        // 옆 시트에는 고른 자리가 그대로 있다.
        v.update_in(cx, |v, w, cx| v.go_tab(2, w, cx));
        assert_eq!(text(&v, cx, 1, 1), kept);
        v.read_with(cx, |v, _| assert_eq!(v.sel, [3, 2, 3, 2]));
        run(&v, cx, "시트 삭제");
        assert_eq!(names(&v, cx).0.len(), n);
        v.read_with(cx, |v, _| assert!(v.sheet.is_some() && v.tab < n));
        keys(cx, "ctrl-z");
        assert_eq!((names(&v, cx).0.len(), names(&v, cx).1, text(&v, cx, 1, 1)), (n + 1, 2, kept));
        for _ in 0..4 { keys(cx, "ctrl-z"); cx.run_until_parked() }
        assert_eq!(names(&v, cx).0, first);
        v.read_with(cx, |v, cx| assert!(!v.unsaved(cx)));
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn edits_and_saves_csv(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("betterms-edit-{}-csv", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("값.csv");
        // CP949로 적은 `이름,수`, `가,2`, `나,"1"`
        let was = b"\xc0\xcc\xb8\xa7,\xbc\xf6\r\n\xb0\xa1,2\r\n\xb3\xaa,\"1\"\r\n";
        std::fs::write(&path, was).unwrap();
        cx.set_global(Prefs::default());
        let p = path.to_string_lossy().into_owned();
        let (v, cx) = cx.add_window_view(|w, cx| View::new(p, None, false, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| v.focus.focus(w, cx));
        at(&v, cx, 1, 1);
        cx.simulate_input("007");
        cx.simulate_keystrokes("enter");
        assert_eq!(text(&v, cx, 1, 1), "007");
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        assert_eq!(std::fs::read(&path).unwrap(), b"\xc0\xcc\xb8\xa7,\xbc\xf6\r\n\xb0\xa1,007\r\n\xb3\xaa,\"1\"\r\n");
        at(&v, cx, 0, 1);
        run(&v, cx, "내림차순 정렬");
        run(&v, cx, "왼쪽에 열 넣기");
        assert_eq!((text(&v, cx, 1, 0), text(&v, cx, 1, 2), text(&v, cx, 0, 1)), ("가".into(), "007".into(), "".into()));
        for _ in 0..3 { keys(cx, "ctrl-z"); cx.run_until_parked() }
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        assert_eq!(std::fs::read(&path).unwrap(), was);
        // 인코딩에 없는 글자는 물어본 뒤 UTF-8로 저장한다.
        at(&v, cx, 2, 0);
        cx.simulate_input("😀");
        cx.simulate_keystrokes("enter");
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        assert_eq!(std::fs::read(&path).unwrap(), was);
        v.update_in(cx, |v, w, cx| v.store(v.path.clone(), false, true, None, w, cx));
        cx.run_until_parked();
        assert_eq!(std::fs::read(&path).unwrap(), "\u{feff}이름,수\r\n가,2\r\n😀,\"1\"\r\n".as_bytes());
        v.read_with(cx, |v, cx| assert!(!v.unsaved(cx) && v.sheet.as_ref().unwrap().csv.as_ref().unwrap()[0] == "UTF-8"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[gpui::test]
    fn dresses_and_keeps_sizes(cx: &mut TestAppContext) {
        let (v, path, cx) = open("look", cx);
        let look = |v: &Entity<View>, cx: &mut VisualTestContext, r: u32, c: u32| { cx.run_until_parked(); v.read_with(cx, |v, _| { let s = v.sheet.as_ref().unwrap(); s.at(r, c).map(|x| s.look(x.s).clone()).unwrap_or_default() }) };
        v.update(cx, |v, _| v.sel = [1, 1, 2, 2]);
        let was = look(&v, cx, 1, 1);
        keys(cx, "ctrl-b");
        assert!(!was.bold && look(&v, cx, 1, 1).bold && look(&v, cx, 2, 2).bold && !look(&v, cx, 3, 1).bold);
        v.update_in(cx, |v, w, cx| v.wear(json!({ "fill": "FFE07A", "font": { "sz": "18" } }), w, cx));
        let l = look(&v, cx, 2, 1);
        assert_eq!((l.bg, l.size.round(), l.bold), (Some(0xffe07aff), 24.0, true));
        // 열 전체는 비어 있던 칸까지 그 서식이 된다.
        v.update(cx, |v, _| { let n = v.sheet.as_ref().unwrap().count[0]; v.sel = [0, 8, n - 1, 8] });
        v.update_in(cx, |v, w, cx| v.wear(json!({ "font": { "i": "1" } }), w, cx));
        cx.run_until_parked();
        at(&v, cx, 9, 8);
        cx.simulate_input("기울임");
        cx.simulate_keystrokes("enter");
        assert!(look(&v, cx, 9, 8).italic);
        // 보면서 바꾼 너비는 저장할 때 파일에 적힌다.
        v.update(cx, |v, cx| v.set_wide(0, 211.0, cx));
        v.update_in(cx, |v, w, cx| v.save(None, w, cx));
        cx.run_until_parked();
        v.update_in(cx, |v, w, cx| { v.book = Default::default(); v.open(w, cx) });
        cx.run_until_parked();
        assert!(look(&v, cx, 1, 1).bold && look(&v, cx, 9, 8).italic);
        v.read_with(cx, |v, _| assert_eq!(v.sheet.as_ref().unwrap().cols.size(0), 211.0));
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[gpui::test]
    fn copies_cuts_and_keeps_refused_text(cx: &mut TestAppContext) {
        let (v, path, cx) = open("copy", cx);
        at(&v, cx, 7, 5);
        cx.simulate_input("=B2");
        cx.simulate_keystrokes("enter");
        // 복사는 수식의 자리를 옮기고, 잘라내기는 그대로 옮긴다.
        at(&v, cx, 7, 5);
        keys(cx, "ctrl-c");
        at(&v, cx, 8, 5);
        keys(cx, "ctrl-v");
        assert_eq!(text(&v, cx, 8, 5), "=B3");
        keys(cx, "ctrl-x");
        at(&v, cx, 9, 6);
        keys(cx, "ctrl-v");
        assert_eq!([text(&v, cx, 8, 5), text(&v, cx, 9, 6)], ["", "=B3"]);
        // 다른 곳에서 복사한 글은 칸으로 나눈다.
        cx.write_to_clipboard(ClipboardItem::new_string("1\t2\n3\t\"가\n나\"\n".into()));
        at(&v, cx, 12, 5);
        keys(cx, "ctrl-v");
        assert_eq!([text(&v, cx, 12, 5), text(&v, cx, 12, 6), text(&v, cx, 13, 5), text(&v, cx, 13, 6)], ["1", "2", "3", "가\n나"]);
        v.read_with(cx, |v, _| assert_eq!(v.sel, [12, 5, 13, 6]));
        // 틀린 수식은 적은 글을 든 채로 그 칸이 다시 열린다.
        at(&v, cx, 15, 5);
        cx.simulate_input("=1+");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        v.read_with(cx, |v, cx| assert_eq!((v.editing(), v.edit.pen.read(cx).text.as_str(), v.sel), (true, "=1+", [15, 5, 15, 5])));
        std::fs::remove_dir_all(Path::new(&path).parent().unwrap()).unwrap();
    }

    #[test]
    fn splits_pasted_text_and_names_cells() {
        assert_eq!(split("a\tb\nc"), [vec!["a", "b"], vec!["c"]]);
        assert_eq!(split("\"a\"\"b\"\t\"c\nd\"\n"), [["a\"b", "c\nd"]]);
        assert_eq!(split("\"따옴\"표\t\"x"), [["\"따옴\"표", "\"x"]]);
        assert_eq!((split("\t"), split("a\n\n")), (vec![vec!["".to_string(), "".into()]], vec![vec!["a".to_string()], vec!["".into()]]));
        assert_eq!(["=SUM(A1,(B1", "=\"(\"", "=A(\"x", "(a", "=A1)"].map(|t| close(t.into())), ["=SUM(A1,(B1))", "=\"(\"", "=A(\"x", "(a", "=A1)"]);
        assert_eq!([name([0, 0], [0, 0]), name([4, 27], [1, 0])], ["A1", "A2:AB5"]);
    }

    /// 머리글의 단추를 마우스로 열고 친 글은 뒤의 칸이 아니라 찾기 칸에 들어간다.
    #[gpui::test]
    fn typing_after_a_filter_click_stays_in_the_box(cx: &mut TestAppContext) {
        let (v, _, cx) = open("sieve", cx);
        at(&v, cx, 4, 1);
        let (was, spot) = v.read_with(cx, |v, _| {
            let (s, f) = (v.sheet.as_ref().unwrap(), v.frame());
            let [t, c, _, _] = s.tables[0].at;
            let b = f.cell(s, [s.shown(t).unwrap(), c, s.shown(t).unwrap(), c]);
            let p = (0..40).map(|x| [b[2] - x as f64, (b[1] + b[3]) / 2.0]).find(|p| f.button(s, *p).is_some()).unwrap();
            (s.entry(4, 1), v.area.origin + gpui::point(px((HEAD[0] + p[0]) as f32), px((HEAD[1] + p[1]) as f32)))
        });
        cx.simulate_click(spot, gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(v.read_with(cx, |v, _| v.popped_up()));
        keys(cx, "3 0 1 enter");
        assert_eq!((text(&v, cx, 4, 1), v.read_with(cx, |v, cx| v.unsaved(cx) || v.editing())), (was, false));
    }
}
