//! 쪽으로 된 문서를 읽을 때의 일: 옆 목록, 링크, 오간 자리, 바뀐 곳과 메모, 보는 방식

use super::*;
use crate::page::talk::aim;
use crate::page::{Goal, Memo, Pin, Way, WHO};
use crate::sheet::Said;
use gpui::{anchored, deferred, fill, list, uniform_list, CursorStyle, ListAlignment, ListState, ScrollStrategy, UniformListScrollHandle};
use std::ops::Range;

/// 옆 목록의 가장 좁은 폭과 넓은 폭
const WIDE: [f32; 2] = [150.0, 520.0];
/// 목록이 이보다 길면 거르는 칸을 둔다.
const LONG: usize = 12;
const ROW: f32 = 30.0;
/// 바뀐 곳의 종류와 보일 이름
const KINDS: [(&str, &str); 5] = [("ins", "넣음"), ("del", "지움"), ("from", "옮겨 나감"), ("to", "옮겨 옴"), ("fmt", "서식 바꿈")];

/// 보던 자리. 바뀐 곳을 보이거나 쪽을 없애도 같은 문단을 찾아간다.
#[derive(Clone, Copy)]
pub struct Anchor { /** 문단의 번호. 0이면 쪽으로 찾는다. */ para: u32, page: usize, /** 그 위에서의 거리 */ dy: f32 }

#[derive(Default)]
pub struct Read {
    pub way: Way,
    /// PDF의 메모와 표시
    pub ink: ink::Ink,
    /// 옆 목록을 열었는지
    pub open: Option<bool>,
    /// 끌어서 바꾸는 중인 옆 목록의 폭
    pub wide: Option<f32>,
    /// 배율을 고르지 않아 창과 옆 목록에 맞춰 따라간다.
    pub auto: bool,
    sift: Option<Entity<Field>>,
    list: UniformListScrollHandle,
    /// 목록에서 지금 보는 항목. 바뀌면 목록도 따라간다.
    now: Option<usize>,
    pub thumbs: Rc<RefCell<HashMap<u32, Shot>>>,
    /// 쪽 목록의 자리와 그것을 만든 문서, 폭. 구역 이름이나 숨김 표시가 있는 줄은 더 높다.
    roll: Option<(ListState, usize, f32)>,
    /// 슬라이드 아래의 노트를 열었는지, 끌어서 바꾸는 중인 높이, 보인 슬라이드와 그 안의 자리
    pub notes: bool,
    pub tall: Option<f32>,
    pub noted: usize,
    pub page: gpui::ScrollHandle,
    /// 노트를 적는 칸과, 문서에 넣은 글, 마지막으로 넣은 때의 고친 횟수와 커서 앞의 글자 수
    pub pad: Option<Entity<Field>>,
    pub jotted: String,
    pub jot: Option<(usize, usize)>,
    /// 떠나온 자리와 돌아오면서 떠난 자리
    been: Vec<Anchor>,
    gone: Vec<Anchor>,
    /// 다시 놓은 뒤 찾아갈 자리와 배율을 새로 맞출지
    keep: Option<(Anchor, bool)>,
    /// 다시 놓은 뒤 갈 바뀐 곳: 다음 1, 이전 -1
    then: i64,
    pub(super) edit: Option<u32>,
    memo: Option<u32>,
    /// 메모 목록을 닫았다.
    shut: bool,
    /// 가리키는 것이 붙은 글과 그 자리, 잠깐 뒤에 띄울 말
    tip: Option<(Range<u32>, Point<Pixels>, Option<String>, Task<()>)>,
}

impl Read {
    pub(super) fn show_memos(&mut self) { (self.memo, self.shut) = (None, false) }
}

enum List { Heads, Thumbs }

impl Read { pub(super) fn tip_off(&mut self) { self.tip = None } }

fn note(key: &str, text: impl Into<String>) -> Say { Say::Note(Note::new(key, text)) }

/// 적은 사람의 시각 그대로 보인다. 시간대를 믿을 수 없는 파일이 많다.
pub(super) fn when(at: &str) -> String {
    let Ok(t) = at.trim_end_matches('Z').parse::<jiff::civil::DateTime>() else { return at.chars().take(40).collect() };
    let h = t.hour();
    format!("{}. {}. {}. {} {}:{:02}", t.year(), t.month(), t.day(), if h < 12 { "오전" } else { "오후" }, (h + 11) % 12 + 1, t.minute())
}

impl View {
    /// 쪽이나 한 줄기로 놓인 글
    pub(super) fn leaf(&self) -> Option<&Arc<Doc>> { self.pages.as_ref().filter(|d| d.plain.is_none() && d.photo.is_none()) }
    /// 쪽을 우리가 놓은 Word와 한글 문서
    fn wordy(&self) -> bool { self.leaf().is_some_and(|d| !d.deck && d.pdf.is_none() && d.html.is_none()) }

    // ── 보던 자리 ──

    fn anchor(&self) -> Option<Anchor> {
        let (d, s) = (self.leaf()?, Sight { scroll: self.goal, ..self.sight() });
        let y = (s.scroll[1] / s.zoom) as f32;
        let i = d.row(d.pages.partition_point(|p| p.y <= y).max(1) - 1).start;
        let para = d.hit(s, [self.room()[0] / 2.0, 0.0]).and_then(|at| d.paras[..d.paras.partition_point(|p| p[1] <= at)].last()).and_then(|p| Some((p[0], d.spot(p[1])?.0)));
        Some(match para { Some((para, from)) => Anchor { para, page: i, dy: y - from }, None => Anchor { para: 0, page: i, dy: y - d.pages[i].y } })
    }
    fn height(&self, a: Anchor) -> Option<f64> {
        let d = self.leaf()?;
        // 지운 문단은 앞 문단에 이어 붙었다.
        let para = d.paras.iter().filter(|p| a.para > 0 && p[0] <= a.para).max_by_key(|p| p[0]).and_then(|p| d.spot(p[1]));
        Some((para.map_or_else(|| d.pages[a.page.min(d.pages.len() - 1)].y, |p| p.0) + a.dy) as f64 * self.zoom)
    }
    fn arrive(&mut self, a: Anchor) {
        if let Some(y) = self.height(a) { self.scroll_to([self.goal[0], y]); self.scroll = self.goal }
    }
    /// 다시 읽은 뒤에 보던 자리로 간다. `fit`은 처음 여는 배율이다.
    pub(super) fn landed_again(&mut self, fit: f64, cx: &mut Context<Self>) {
        if let Some((a, refit)) = self.read.keep.take() {
            if refit { (self.zoom, self.read.auto) = (self.snug().unwrap_or(fit), true) }
            self.text = [0; 2];
            self.arrive(a);
        }
        match std::mem::take(&mut self.read.then) { 0 => {} by => self.next_edit(by, cx) }
    }

    /// 멀리 옮길 때는 떠나는 자리를 적어 둔다.
    pub(super) fn hop(&mut self, to: [f64; 2], cx: &mut Context<Self>) {
        let (from, was) = (self.anchor(), self.goal[1]);
        self.scroll_to(to);
        if let Some(a) = from.filter(|_| (self.goal[1] - was).abs() >= self.room()[1] / 2.0) {
            if self.read.been.len() == 50 { self.read.been.remove(0); }
            self.read.been.push(a);
            self.read.gone.clear();
        }
        cx.notify();
    }
    fn turn_back(&mut self, back: bool, cx: &mut Context<Self>) {
        let here = self.anchor();
        let r = &mut self.read;
        let (from, to) = if back { (&mut r.been, &mut r.gone) } else { (&mut r.gone, &mut r.been) };
        let Some(a) = from.pop() else { return cx.emit(note("hop", if back { "돌아갈 자리가 없습니다" } else { "앞으로 갈 자리가 없습니다" })) };
        to.extend(here);
        if let Some(y) = self.height(a) { self.scroll_to([self.goal[0], y]) }
        cx.notify();
    }

    // ── 보는 방식 ──

    pub(super) fn set_way(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        // 쪽이 없는 모양에는 머리글이 놓이지 않는다.
        let way = Way { band: way.band.filter(|_| !way.read), ..way };
        self.read.keep = self.anchor().map(|a| (a, way.read != self.read.way.read));
        (self.read.way, self.read.edit, self.read.tip) = (way, None, None);
        // 파일을 다시 읽으면 고치던 것이 사라진다.
        if self.is_word() && !self.edit.moving { return self.relay(cx) }
        self.open(window, cx);
    }
    fn two(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (a, way) = (self.anchor(), Way { two: !self.read.way.two, ..self.read.way });
        // 뒤에서 이 문서를 쓰고 있으면 새로 읽는다.
        // PDF를 다시 읽으면 저장하지 않은 메모가 사라진다.
        if self.is_pdf() { self.pages = self.pages.as_ref().map(|d| Arc::new(pdf::twin(d))) }
        let Some(d) = self.pages.as_mut().and_then(Arc::get_mut) else { self.set_way(way, window, cx); if let Some(k) = &mut self.read.keep { k.1 = true } return };
        d.stack(way.two);
        (self.read.way, self.read.auto) = (way, true);
        if let Some(z) = self.snug() { self.zoom = z }
        self.scroll_to(self.goal);
        if let Some(a) = a { self.arrive(a) }
        cx.notify();
    }
    /// 처음 여는 배율: 폭에 맞추되 너무 키우지 않고, 슬라이드는 한 장이 다 보이게 한다. 지금 앱과 같다.
    pub(super) fn snug(&self) -> Option<f64> {
        let (d, [w, h]) = (self.leaf()?, self.room());
        if w <= 0.0 || h <= 0.0 { return None }
        let z = w / d.size()[0];
        Some(if d.deck { z.min(h / (d.pages[0].h + paper::TOP * 2.0) as f64).clamp(0.1, 4.0) } else { z.clamp(0.25, if d.html.is_some() { 1.0 } else { 1.15 }) })
    }
    /// 폭이나 쪽 하나에 배율을 맞춘다.
    fn span(&mut self, whole: bool, cx: &mut Context<Self>) {
        let (Some(d), room) = (self.leaf().cloned(), self.room()) else { return };
        let at = d.at(self.sight());
        let wide = room[0] / d.size()[0];
        self.set_zoom(if whole { wide.min(room[1] / (d.pages[at].h + 24.0) as f64) } else { wide }, [room[0] / 2.0, 0.0], cx);
        if whole { self.scroll_to([self.goal[0], (d.pages[at].y - 12.0) as f64 * self.zoom]); self.scroll = self.goal }
    }
    pub(super) fn zooms(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let me = cx.entity();
        let mut l: Vec<Cmd> = [200, 150, 125, 100, 75, 50].map(|n| Cmd::new(format!("{n}%"), "", act(&me, move |s, _, cx| s.set_zoom(n as f64 / 100.0, [0.0; 2], cx))).on((self.zoom * 100.0).round() as i32 == n)).into();
        if self.leaf().is_some() { l.push(Cmd::line()); l.extend(self.read_commands(&me).into_iter().filter(|c| c.group == "보기" && c.on.is_none())) }
        cx.emit(Say::List(at, l));
    }

    // ── 링크와 풀이 ──

    /// 화면 자리에 있는 링크와 그 글
    pub(super) fn link(&self, d: &Doc, p: [f64; 2]) -> Option<(Range<u32>, Goal)> {
        if !d.areas.is_empty() {
            let (i, q) = d.over(self.sight(), p)?;
            return d.areas.iter().enumerate().find(|(_, (page, r, _))| *page == i as u32 && (r[0]..r[2]).contains(&q[0]) && (r[1]..r[3]).contains(&q[1])).map(|(k, a)| (k as u32..k as u32, a.2.clone()));
        }
        let text = d.under(self.sight(), p).and_then(|at| d.pinned(at).find_map(|(r, k)| match k { Pin::Link(g) => Some((r.clone(), g.clone())), _ => None }));
        text.or_else(|| {
            let (i, q) = d.over(self.sight(), p)?;
            // 글자와 겹치지 않는 번호를 붙인다.
            d.talk.get(i)?.hot.iter().enumerate().rev().find(|(_, (_, r, _))| (r[0]..r[2]).contains(&q[0]) && (r[1]..r[3]).contains(&q[1])).map(|(k, h)| { let n = u32::MAX - (i * 1000 + k) as u32; (n..n, h.2.clone()) })
        })
    }
    pub(super) fn goal_at(&self, d: &Doc, p: [f64; 2]) -> Option<Goal> { self.link(d, p).map(|l| l.1) }
    fn follow_goal(&mut self, d: &Doc, g: &Goal, cx: &mut Context<Self>) {
        let y = match g {
            Goal::App => return crate::os::launch(&self.path, cx),
            Goal::Play(f) => return self.run_film(f.clone(), cx),
            Goal::Show(go) => return match aim(&d.talk, go, self.here_slide(d), self.here_slide(d)) {
                None => cx.emit(note("link", "발표를 끝내는 단추입니다. 발표 화면에서만 움직입니다.")),
                Some(None) => cx.emit(note("link", "이 링크가 가리키는 슬라이드가 없습니다")),
                Some(Some(i)) => self.jump(i, cx),
            },
            Goal::Url(u) => { if !crate::os::browse(u, cx) { cx.emit(note("link", format!("이 링크는 열 수 없습니다: {}", u.chars().take(120).collect::<String>()))) } return }
            Goal::At(page, y) => d.pages.get(*page as usize).map(|p| p.y + y),
            Goal::Id(i) => d.pins.iter().find(|p| matches!(&p.1, Pin::Id(k) | Pin::Note(k) if k == i)).and_then(|p| d.spot(p.0.start)).map(|s| s.0),
        };
        let Some(y) = y else { return cx.emit(note("link", "이 링크가 가리키는 곳이 문서에 없습니다")) };
        self.hop([self.goal[0], y as f64 * self.zoom - 60.0], cx);
    }
    /// 누른 자리에서 그대로 뗐다.
    pub(super) fn tap(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        let Some(d) = self.leaf().cloned() else { return };
        if self.aiming() { return self.tap_ink(&d, p, cx) }
        if let Some((_, g)) = self.link(&d, p) { self.leave_caret(cx); if !matches!(g, Goal::Play(_) | Goal::App) { self.drop_picks(cx); } return self.follow_goal(&d, &g, cx) }
        if d.pdf.is_some() { return self.tap_ink(&d, p, cx) }
        let memo = self.read.way.marks.then(|| d.under(self.sight(), p)).flatten().and_then(|at| d.pinned(at).find_map(|p| match p.1 { Pin::Memo(m) => Some(m), _ => None }));
        if memo.is_some() { (self.read.memo, self.read.shut) = (memo, false); cx.notify() }
    }
    pub(super) fn hover_page(&mut self, p: [f64; 2], cx: &mut Context<Self>) {
        if self.plain().is_some() { let c = (p[0] >= 0.0 && p[1] >= 0.0).then_some(CursorStyle::IBeam); if self.book.cursor != c { self.book.cursor = c; cx.notify() } return }
        let (Some(d), room) = (self.leaf().cloned(), self.room()) else { return };
        let inside = p[0] >= 0.0 && p[1] >= 0.0 && p[0] < room[0] && p[1] < room[1];
        let link = inside.then(|| self.link(&d, p)).flatten();
        let cursor = if link.is_some() { Some(CursorStyle::PointingHand) } else { (inside && d.under(self.sight(), p).is_some()).then_some(CursorStyle::IBeam) };
        let cursor = self.shape_cursor(&d, p).filter(|_| inside).unwrap_or(if inside && self.aiming() { Some(CursorStyle::Crosshair) } else { cursor });
        let on = link.as_ref().and_then(|(r, g)| Some((r.clone(), match g {
            Goal::Url(u) => u.chars().take(300).collect::<String>() + &if self.writing() { keys("\nCtrl+클릭으로 열기") } else { String::new() },
            Goal::Id(i) => d.pins.iter().find(|p| matches!(&p.1, Pin::Note(k) if k == i)).map(|p| d.copy(p.0.start, p.0.end).trim().chars().take(600).collect())?,
            Goal::App => "다른 앱으로 열기".into(),
            Goal::Play(_) => keys("재생 (Alt+P)"),
            Goal::At(..) | Goal::Show(_) => return None,
        }))).or_else(|| if inside { self.ink_tip(&d, p) } else { None }).or_else(|| {
            let at = Some(()).filter(|_| inside && self.read.way.marks).and_then(|_| d.under(self.sight(), p))?;
            let open = !self.read.shut;
            d.pinned(at).find_map(|(r, k)| match k {
                Pin::Edit(e) => Some((r.clone(), self.edited(&d, *e)?)),
                Pin::Memo(m) if !open => { let m = d.review.as_ref()?.memos.get(*m as usize)?; Some((r.clone(), m.text.chars().take(600).collect())) }
                _ => None,
            })
        });
        if self.book.cursor != cursor { self.book.cursor = cursor; cx.notify() }
        if on.as_ref().map(|o| &o.0) == self.read.tip.as_ref().map(|t| &t.0) { return }
        if self.read.tip.take().is_some_and(|t| t.2.is_some()) { cx.notify() }
        let Some((r, text)) = on else { return };
        let at = self.area.origin + gpui::point(px(p[0] as f32), px(p[1] as f32 + 18.0));
        self.read.tip = Some((r, at, None, cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(160)).await;
            let _ = me.update(cx, |s, cx| { if let Some(t) = &mut s.read.tip { t.2 = Some(text); cx.notify() } });
        })));
    }
    pub(super) fn tip(&self) -> Option<gpui::AnyElement> {
        let (_, at, text, _) = self.read.tip.as_ref()?;
        let t = self.theme();
        let card = div().max_w(px(380.0)).max_h(px(240.0)).overflow_hidden().px(px(12.0)).py(px(8.0)).rounded(px(9.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).text_size(px(13.5)).shadow_lg().child(text.clone()?);
        Some(deferred(anchored().position(*at).snap_to_window_with_margin(px(8.0)).child(card)).into_any_element())
    }

    // ── 바뀐 곳과 메모 ──

    /// 이름 · 종류 · 때
    fn edited(&self, d: &Doc, i: u32) -> Option<String> {
        let v = d.review.as_ref()?;
        let (kind, who, at) = v.changes.get(i as usize)?;
        let name = v.people.get(*who).filter(|n| !n.is_empty()).map_or("이름 없음", |n| n);
        Some([name.to_string(), KINDS.iter().find(|k| k.0 == kind).map_or(String::new(), |k| k.1.into()), at.as_deref().map(when).unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "))
    }
    /// 처음 놓인 자리로 간다. 이미 보이면 그대로 둔다.
    fn reveal(&mut self, d: &Doc, at: u32, cx: &mut Context<Self>) {
        let Some((y, h)) = d.spot(at) else { return };
        let (top, room) = (y as f64 * self.zoom, self.room()[1]);
        if top < self.goal[1] + 40.0 || top + h as f64 * self.zoom > self.goal[1] + room - 40.0 { self.hop([self.goal[0], top - room * 0.35], cx) }
        cx.notify();
    }
    fn next_edit(&mut self, by: i64, cx: &mut Context<Self>) {
        let Some(d) = self.leaf().cloned() else { return };
        let mut l: Vec<(u32, u32)> = vec![];
        for (r, p) in &d.pins { if let Pin::Edit(e) = p { if !l.iter().any(|k| k.1 == *e) { l.push((r.start, *e)) } } }
        l.sort_unstable();
        if l.is_empty() { return }
        let to = match self.read.edit.and_then(|e| l.iter().position(|k| k.1 == e)) {
            Some(i) => i as i64 + by,
            // 처음에는 지금 보이는 곳부터 찾는다.
            None => { let top = d.hit(Sight { scroll: self.goal, ..self.sight() }, [0.0; 2]).unwrap_or(0); let i = l.partition_point(|k| k.0 < top) as i64; if by > 0 { i.min(l.len() as i64 - 1) } else { (i - 1).max(0) } }
        };
        if to < 0 || to >= l.len() as i64 { return cx.emit(note("edit", if by > 0 { "마지막 바뀐 곳입니다" } else { "첫 바뀐 곳입니다" })) }
        let (at, e) = l[to as usize];
        self.read.edit = Some(e);
        self.reveal(&d, at, cx);
        cx.emit(note("edit", format!("{} / {} · {}", to + 1, l.len(), self.edited(&d, e).unwrap_or_default())));
    }
    fn go_edit(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.read.way.marks { return self.next_edit(by, cx) }
        self.read.then = by;
        self.set_way(Way { marks: true, ..self.read.way }, window, cx);
    }
    fn pick_memo(&mut self, i: u32, cx: &mut Context<Self>) {
        let Some(d) = self.leaf().cloned() else { return };
        self.read.memo = Some(i);
        match d.pins.iter().find(|p| matches!(p.1, Pin::Memo(m) if m == i)).map(|p| p.0.start) { Some(at) => self.reveal(&d, at, cx), None => cx.notify() }
    }
    fn step_memo(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.leaf().cloned().filter(|d| !d.order.is_empty()) else { return };
        if !self.read.way.marks { self.set_way(Way { marks: true, ..self.read.way }, window, cx) }
        let now = self.read.memo.and_then(|m| d.order.iter().position(|o| *o == m)).map(|n| n as i64);
        let n = d.order.len() as i64;
        self.read.shut = false;
        self.pick_memo(d.order[now.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i + by).clamp(0, n - 1)) as usize], cx);
    }
    fn mark(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.read.shut = false; self.set_way(Way { marks: !self.read.way.marks, ..self.read.way }, window, cx) }

    /// 문서 위의 줄에 적을 말
    pub(super) fn reviewed(&self, cx: &mut Context<Self>) -> Option<(String, Option<(&'static str, crate::cmd::Act)>)> {
        let rec = self.tracking();
        let Some(v) = self.leaf()?.review.as_ref() else { return rec.then(|| ("변경 내용을 기록하고 있습니다.".into(), None)) };
        let fmt = v.changes.iter().filter(|c| c.0 == "fmt").count();
        let l: Vec<String> = [("바뀐 곳", v.changes.len() - fmt), ("서식만 바뀐 곳", fmt), ("메모", v.memos.len())].iter().filter(|n| n.1 > 0).map(|(k, n)| format!("{k} {}개", number(*n as f64))).collect();
        if l.is_empty() { return rec.then(|| ("변경 내용을 기록하고 있습니다.".into(), None)) }
        let on = self.read.way.marks;
        Some((format!("{}{}{}", if rec { "변경 내용을 기록하고 있습니다. " } else { "" }, l.join(", "), if on { ". 지운 글까지 모두 보입니다. F8로 하나씩 볼 수 있습니다." } else if v.changes.len() > 0 { ". 모두 반영한 글입니다." } else { "가 있습니다." }), Some((if on { "표시 끄기" } else { "표시하기" }, act(&cx.entity(), Self::mark)))))
    }

    /// 글 뒤에 칠할 것
    pub(super) fn lit(&self, d: &Doc) -> Vec<(Range<u32>, u32)> {
        if !self.read.way.marks { return vec![] }
        let night = self.theme().tone == Tone::Dark;
        // 밑줄과 가운뎃줄을 가리지 않게 비치는 색으로 칠한다.
        let mut l: Vec<_> = d.pins.iter().filter_map(|(r, p)| Some((r.clone(), match p {
            Pin::Memo(m) if self.read.memo == Some(*m) => if night { 0xffcf3a66 } else { 0xffc400a6 },
            Pin::Memo(_) => if night { 0xffcf3a2b } else { 0xffcc004d },
            Pin::Edit(e) if self.read.edit == Some(*e) => { let c = WHO[d.review.as_ref()?.changes.get(*e as usize)?.1 % 6]; c & !0xff | if night { 0x99 } else { 0x33 } }
            _ => return None,
        }))).collect();
        l.sort_by_key(|(r, _)| std::cmp::Reverse(r.len()));
        l
    }

    pub(super) fn memos(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (d, t) = (self.leaf()?, self.theme());
        let v = d.review.as_ref().filter(|v| self.read.way.marks && !self.read.shut && !v.memos.is_empty())?;
        let said = |m: &Memo| Said(v.people.get(m.who).cloned(), m.at.as_deref().map(when), m.text.clone());
        let l = d.order.iter().enumerate().filter_map(|(n, i)| {
            let (i, m) = (*i, v.memos.get(*i as usize)?);
            let (on, lost) = (self.read.memo == Some(i), !d.pins.iter().any(|p| matches!(p.1, Pin::Memo(k) if k == i)));
            let small = |s: String, c: u32| div().text_size(px(12.0)).text_color(rgba(c)).child(s);
            Some(div().id(("memo", i as usize)).role(gpui::Role::Button).aria_label(format!("메모 {}", n + 1)).flex().flex_col().px(px(10.0)).py(px(8.0)).mb(px(6.0)).rounded(px(9.0)).border_1().border_color(rgba(if on { t.mark } else { t.line })).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f)))
                .child(div().flex().gap(px(8.0)).child(small(format!("메모 {}", n + 1), t.mark)).children(m.done.then(|| small("해결됨".into(), t.ink2))))
                .children(self.thread(&[said(m)])).children(self.memo_tools(m, true, cx))
                .children((!m.replies.is_empty()).then(|| div().mt(px(6.0)).pl(px(10.0)).border_l_2().border_color(rgba(t.line)).children(m.replies.iter().map(|r| div().children(self.thread(&[said(r)])).children(self.memo_tools(r, false, cx))).collect::<Vec<_>>())))
                .children(lost.then(|| small("메모가 붙은 글이 문서에 없습니다.".into(), t.ink2)))
                .on_click(cx.listener(move |s, _, _, cx| s.pick_memo(i, cx))).into_any_element())
        }).collect();
        Some(self.aside(format!("메모 {}개", number(v.memos.len() as f64)), vec![], l, |s, w, cx| { s.read.shut = true; s.focus.focus(w, cx); cx.notify() }, cx))
    }

    // ── 옆 목록 ──

    fn list(&self) -> Option<List> {
        let d = self.leaf()?;
        if !d.heads.is_empty() { Some(List::Heads) } else if (d.deck || d.pdf.is_some()) && d.pages.len() > 1 { Some(List::Thumbs) } else { None }
    }
    pub(super) fn toggle_list(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.list().is_none() { return cx.emit(note("list", if self.wordy() { "제목 스타일이 없어 목차를 만들 수 없습니다" } else { "이 문서에는 목록이 없습니다" })) }
        self.read.open = Some(self.read.open != Some(true));
        self.read.now = None;
        cx.notify();
    }
    /// 옆 목록이 차지하는 폭
    pub(super) fn side_width(&self, cx: &gpui::App) -> f32 {
        if self.read.open != Some(true) || self.list().is_none() { return 0.0 }
        self.read.wide.unwrap_or_else(|| cx.try_global::<Prefs>().map_or(212.0, |p| p.side)).clamp(WIDE[0], WIDE[1])
    }
    pub(super) fn drag_side(&mut self, left: f32, x: f64) { self.read.wide = Some((f32::from(self.area.origin.x) + x as f32 - left).clamp(WIDE[0], WIDE[1])) }
    pub(super) fn drop_side(&mut self, cx: &mut Context<Self>) { if let Some(w) = self.read.wide.take() { crate::prefs::change(cx, |p| p.side = w) } }

    pub(super) fn list_view(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let (d, t, w) = (self.leaf()?.clone(), self.theme(), self.side_width(cx));
        if w == 0.0 { return None }
        let kind = self.list()?;
        let here = Sight { scroll: self.goal, ..self.sight() };
        let (mut top, now);
        let pad = |d: Div| d.flex_1().min_h_0().py(px(6.0));
        let body = match kind {
            List::Heads => {
                if d.heads.len() > LONG && self.read.sift.is_none() {
                    let f = cx.new(Field::new);
                    cx.observe(&f, |_, _, cx| cx.notify()).detach();
                    self.read.sift = Some(f);
                }
                top = None;
                let mut q = String::new();
                if let Some(f) = self.read.sift.as_ref().filter(|_| d.heads.len() > LONG) {
                    f.update(cx, |f, _| f.ink = t.ink);
                    q = f.read(cx).text.to_lowercase();
                    top = Some(div().relative().flex_none().h(px(30.0)).m(px(8.0)).mb(px(2.0)).px(px(9.0)).py(px(3.0)).rounded(px(8.0)).border_1().border_color(rgba(t.line)).children(q.is_empty().then(|| div().absolute().left(px(12.0)).top(px(4.0)).text_color(rgba(t.ink2)).child("제목 거르기"))).child(f.clone()));
                }
                let rows: Rc<Vec<usize>> = Rc::new((0..d.heads.len()).filter(|i| q.is_empty() || d.heads[*i].text.to_lowercase().contains(&q)).collect());
                let y = ((self.goal[1] + self.room()[1] * 0.3) / self.zoom) as f32;
                let on = d.heads.iter().rposition(|h| d.pages[h.page as usize].y + h.y <= y);
                now = on.and_then(|o| rows.iter().position(|r| *r == o));
                if rows.is_empty() { top = top.map(|t2| t2.child(div().absolute().left(px(12.0)).top(px(36.0)).text_size(px(13.0)).text_color(rgba(t.ink2)).child("찾는 제목이 없습니다"))) }
                let base = d.heads.iter().map(|h| h.level).min().unwrap_or(0);
                if self.read.now != now { self.read.now = now; if let Some(i) = now { self.read.list.scroll_to_item(i, ScrollStrategy::Nearest) } }
                pad(div()).child(uniform_list("heads", rows.len(), cx.processor(move |_, r: Range<usize>, _, cx| r.map(|k| {
                    let (i, h) = (rows[k], &d.heads[rows[k]]);
                    let cur = Some(i) == on;
                    div().id(("head", i)).role(gpui::Role::Button).aria_label(h.text.clone()).flex().items_center().gap(px(8.0)).h(px(ROW)).w(px(w - 13.0)).mx(px(6.0)).pr(px(8.0)).pl(px(8.0 + (h.level - base).min(6) as f32 * 14.0)).rounded(px(7.0)).text_size(px(13.5)).text_color(rgba(if h.level == base { t.ink } else { t.ink2 })).when(cur, |d| d.bg(rgba(t.pick)).text_color(rgba(t.mark)).font_weight(FontWeight::SEMIBOLD)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x0f)))
                        .child(div().flex_1().min_w_0().truncate().child(h.text.clone())).children((!d.roll).then(|| div().flex_none().text_size(px(12.0)).text_color(rgba(t.ink2)).child((h.page + 1).to_string())))
                        .on_click(cx.listener(move |s, _, _, cx| { let Some(y) = s.leaf().and_then(|d| { let h = d.heads.get(i)?; Some(d.pages[h.page as usize].y + h.y) }) else { return }; s.hop([s.goal[0], y as f64 * s.zoom - 24.0], cx) }))
                }).collect::<Vec<_>>())).track_scroll(&self.read.list).size_full())
            }
            List::Thumbs => {
                top = None;
                let wide = w - 58.0;
                let tall = d.pages.iter().map(|p| p.h / p.w).fold(0.0, f32::max).min(3.0) * wide;
                let on = d.at(here);
                now = Some(on);
                let key = d.pages.len();
                if self.read.roll.as_ref().is_none_or(|r| (r.1, r.2) != (key, wide)) {
                    let l = ListState::new(0, ListAlignment::Top, px(300.0));
                    l.reset_with_uniform_height(d.pages.len(), px(tall + 14.0));
                    // 슬라이드를 넣고 빼도 보던 곳에 머문다.
                    if let Some(old) = &self.read.roll { l.scroll_to(old.0.logical_scroll_top()) }
                    (self.read.roll, self.read.now) = (Some((l, key, wide)), None);
                }
                let roll = self.read.roll.as_ref().unwrap().0.clone();
                if self.read.now != now { self.read.now = now; roll.scroll_to_reveal_item(on) }
                pad(div()).child(list(roll, cx.processor(move |s, i: usize, window, cx| {
                    s.want_thumbs(&d, i..i + 1, wide, window, cx);
                    let (p, cur, doc, shots) = (&d.pages[i], i == on, d.clone(), s.read.thumbs.clone());
                    let z = (wide / p.w).min(tall / p.h);
                    let draw = canvas(|_, _, _| (), move |b, _, window, _| window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| {
                        window.paint_quad(fill(b, rgba(t.tone.paper())));
                        paper::page(&doc, &doc.pages[i], [f32::from(b.origin.x), f32::from(b.origin.y)], z, t, ([0; 2], &[], 0, &[]), &shots.borrow(), b, window);
                    }));
                    let talk = d.talk.get(i);
                    let hidden = talk.is_some_and(|t| t.hidden);
                    let what = [hidden.then(|| "숨김".to_string()), talk.filter(|t| !t.comments.is_empty()).map(|t| format!("메모 {}", t.comments.len()))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                    let name = d.parts.iter().find(|p| p.1 == i).map(|p| div().px(px(12.0)).pt(px(if i == 0 { 2.0 } else { 12.0 })).pb(px(2.0)).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).truncate().child(p.0.clone()));
                    div().w_full().children(name).child(div().id(("thumb", i)).role(gpui::Role::Button).aria_label(format!("{}{}", i + 1, if d.deck { "번 슬라이드" } else { "쪽" })).flex().py(px(7.0)).pl(px(6.0)).gap(px(6.0))
                        .child(div().w(px(26.0)).text_right().text_size(px(12.0)).text_color(rgba(if cur { t.mark } else { t.ink2 })).when(cur, |d| d.font_weight(FontWeight::BOLD)).child((i + 1).to_string()))
                        .child(div().child(div().w(px(p.w * z + 4.0)).h(px(p.h * z + 4.0)).p(px(1.0)).rounded(px(3.0)).border_1().border_color(rgba(if cur { t.mark } else { t.line })).bg(rgba(t.tone.paper())).when(cur, |d| d.shadow_md()).child(div().size_full().when(hidden, |d| d.opacity(0.4)).child(draw.size_full())))
                            .children((!what.is_empty()).then(|| div().mt(px(2.0)).text_size(px(12.0)).text_color(rgba(t.ink2)).child(what))))
                        .when(d.deck, |e| e.on_mouse_down(MouseButton::Right, cx.listener(move |s, e: &MouseDownEvent, _, cx| { let mut l = s.thumb_menu(&cx.entity(), i); l.extend(s.deck_menu(&cx.entity(), Some(i))); cx.emit(Say::List(e.position, l)) })))
                        .when(s.is_deck(), |e| e.on_drag(slide::Lift(i), move |_, _, _, cx| cx.new(|_| crate::Tip(format!("슬라이드 {}", i + 1).into(), t))).drag_over::<slide::Lift>(move |s, _, _, _| s.bg(rgba(t.pick))).on_drop(cx.listener(move |s, l: &slide::Lift, _, cx| s.move_slide(l.0, i, cx))))
                        .on_click(cx.listener(move |s, _, _, cx| s.jump(i, cx)))).into_any_element()
                })).size_full())
            }
        };
        let left = f32::from(self.area.origin.x) - w;
        Some(div().relative().flex().flex_none().flex_col().w(px(w)).h_full().bg(rgba(t.surface)).border_r_1().border_color(rgba(t.line)).children(top).child(body)
            .child(div().id("side-edge").absolute().top_0().bottom_0().right(px(-3.0)).w(px(6.0)).cursor(CursorStyle::ResizeLeftRight).on_mouse_down(MouseButton::Left, cx.listener(move |s, _, _, cx| { s.drag = Drag::Side(left); cx.stop_propagation() }))))
    }

    /// 목록에 보이는 작은 그림을 뒤에서 그린다.
    fn want_thumbs(&mut self, d: &Arc<Doc>, r: Range<usize>, wide: f32, window: &mut Window, cx: &mut Context<Self>) {
        let far = d.pics((r.start.saturating_sub(20)..(r.end + 20).min(d.pages.len())).collect()).map(|p| p.0).collect::<std::collections::HashSet<_>>();
        if self.read.thumbs.borrow().len() > 200 { sweep(&self.read.thumbs, |k| far.contains(&k), window) }
        for i in r {
            let scale = wide / d.pages[i].w * window.scale_factor();
            for (k, [w, h]) in d.pics(vec![i]).collect::<Vec<_>>() {
                let (mut l, area) = (self.read.thumbs.borrow_mut(), [0.0, 0.0, w, h]);
                let shot = l.entry(k).or_insert(Shot { scale: 0.0, area, at: area, image: None, frame: 0, parts: vec![], job: Task::ready(()) });
                if shot.scale == scale || w < 0.5 || h < 0.5 { continue }
                (shot.scale, shot.area) = (scale, area);
                let (d, svg, tone) = (d.clone(), cx.svg_renderer(), self.theme().tone);
                let n = [w, h].map(|n| gpui::DevicePixels((n * scale).round().clamp(1.0, 1024.0) as i32));
                let work = cx.background_spawn(async move { shoot(&d, k, area, n, scale, tone, &svg) });
                shot.job = cx.spawn_in(window, async move |me, cx| {
                    let image = work.await;
                    let _ = me.update_in(cx, |s, window, cx| {
                        if let (Some(t), Some((image, parts))) = (s.read.thumbs.borrow_mut().get_mut(&k), image) { (t.at, t.parts) = (t.area, parts); if let Some(old) = t.image.replace(image) { let _ = window.drop_image(old); } }
                        cx.notify();
                    });
                });
            }
        }
    }

    /// 아래 줄의 왼쪽에 놓는 단추
    pub(super) fn read_buttons(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let t = self.theme();
        let one = |id: &'static str, name: &'static str, on: bool| self.button(id, "").aria_label(name).when(on, |d| d.bg(rgba(t.pick))).child(crate::icon::line(id, if on { t.mark } else { t.ink2 }, 15.0));
        let mut l = vec![];
        if self.list().is_some() { l.push(one("list", "옆 목록", self.read.open == Some(true)).on_click(cx.listener(|s, _, w, cx| s.toggle_list(w, cx)))) }
        l.extend(self.deck_button(cx));
        if !self.read.been.is_empty() { l.push(one("left", "돌아가기", false).on_click(cx.listener(|s, _, _, cx| s.turn_back(true, cx)))) }
        l
    }

    pub(super) fn read_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let Some(d) = self.leaf() else { return vec![] };
        let (way, many) = (self.read.way, d.pages.len() > 1);
        let mut l = vec![
            Cmd::new("옆 목록", "Ctrl+B", act(me, Self::toggle_list)).of("보기").on(self.read.open == Some(true) && self.list().is_some()),
            Cmd::new("폭에 맞춤", "", act(me, |s, _, cx| s.span(false, cx))).of("보기"),
            Cmd::new("돌아가기", "Alt+Left", act(me, |s, _, cx| s.turn_back(true, cx))).of("이동"),
            Cmd::new("앞으로 가기", "Alt+Right", act(me, |s, _, cx| s.turn_back(false, cx))).of("이동"),
        ];
        if !d.roll {
            l.push(Cmd::new(if d.deck { "슬라이드 전체 보기" } else { "쪽 전체 보기" }, "", act(me, |s, _, cx| s.span(true, cx))).of("보기"));
            l.push(Cmd::new(if d.deck { "두 장씩 보기" } else { "두 쪽씩 보기" }, "Alt+2", act(me, Self::two)).of("보기").on(way.two).off(!many));
        }
        if self.wordy() { l.push(Cmd::new("읽기 편하게 보기", "F9", act(me, |s, w, cx| s.set_way(Way { read: !s.read.way.read, ..s.read.way }, w, cx))).of("보기").on(way.read)) }
        if let Some(v) = &d.review {
            l.push(Cmd::new("바뀐 곳과 메모 표시", "Ctrl+Shift+M", act(me, Self::mark)).of("이 문서").on(way.marks));
            for (name, key, by) in [("다음 바뀐 곳", "F8", 1), ("이전 바뀐 곳", "Shift+F8", -1)] { l.push(Cmd::new(name, key, act(me, move |s, w, cx| s.go_edit(by, w, cx))).of("이 문서").off(v.changes.is_empty())) }
            for (name, by) in [("다음 메모", 1), ("이전 메모", -1)] { l.push(Cmd::new(name, "", act(me, move |s, w, cx| s.step_memo(by, w, cx))).of("이 문서").off(v.memos.is_empty())) }
        }
        l
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_are_said_as_written() {
        assert_eq!(["2026-03-04T10:20:00Z", "2026-03-04T00:05:00", "2026-03-04T12:00:00Z", "어제"].map(super::when), ["2026. 3. 4. 오전 10:20", "2026. 3. 4. 오전 12:05", "2026. 3. 4. 오후 12:00", "어제"]);
    }
}
