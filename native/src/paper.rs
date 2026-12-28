//! 놓인 쪽을 화면에 그린다. 보이는 쪽만 다룬다.

use crate::prefs::Tone;
use crate::grid::Theme;
use crate::page::{Canvas, Doc, Kind, Line, Page, Pin, Slice, GAP as BLANK};
use gpui::{fill, point, px, rgba, size, App, Bounds, Pixels, RenderImage, Window};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// 첫 쪽 위, 쪽 사이, 옆에 두는 빈 곳
pub const TOP: f32 = 28.0;
pub const GAP: f32 = 24.0;
const SIDE: f32 = 40.0;

#[derive(Clone, Copy)]
pub struct Sight { pub zoom: f64, pub scroll: [f64; 2], pub room: [f64; 2] }

/// 그림의 한 조각: 점으로 잰 [왼쪽, 위, 오른쪽, 아래]와, 한 색뿐이면 그 색
pub type Part = ([i32; 4], Option<u32>);

/// 그림을 한 색인 곳과 아닌 곳으로 나눈다. 쪽의 대부분은 빈 자리라, 그림을 통째로 까는 것보다 스크롤이 훨씬 가볍다.
pub fn parts(px: &[u8], w: usize, h: usize) -> Vec<Part> {
    const N: usize = 32;
    let mut out: Vec<Part> = vec![];
    let mut above = 0..0;
    for y in (0..h).step_by(N) {
        let e = (y + N).min(h);
        let from = out.len();
        for x in (0..w).step_by(N) {
            let r = (x + N).min(w);
            let c = &px[(y * w + x) * 4..][..4];
            let flat = (c[3] == 0 || c[3] == 255) && (y..e).all(|y| px[(y * w + x) * 4..(y * w + r) * 4].chunks_exact(4).all(|p| p == c));
            let c = flat.then(|| if c[3] == 0 { 0 } else { u32::from_be_bytes([c[2], c[1], c[0], 255]) });
            match out[from..].last_mut() { Some(p) if p.1 == c => p.0[2] = r as i32, _ => out.push(([x as i32, y as i32, r as i32, e as i32], c)) }
        }
        // 바로 위와 똑같이 나뉘었으면 아래로 늘린다.
        let same = above.len() == out.len() - from && out[above.clone()].iter().zip(&out[from..]).all(|(a, b)| a.1 == b.1 && a.0[0] == b.0[0] && a.0[2] == b.0[2]);
        if same { out.truncate(from); for p in &mut out[above.clone()] { p.0[3] = e as i32 } } else { above = from..out.len() }
    }
    out.retain(|p| p.1 != Some(0));
    // 잘게 나뉘기만 하면 나눈 보람이 없다.
    if out.len() > 600 { vec![] } else { out }
}

/// 그려 둔 그림. `scale`은 그릴 때의 배율이다.
pub struct Shot { pub scale: f32, /** 크게 키운 PDF 쪽에서 그리려는 부분 */ pub area: [f32; 4], /** `image`가 담은 부분. 크게 키운 것은 쪽에서의, 나머지는 그림이 놓일 곳에서의 자리다. */ pub at: [f32; 4], pub image: Option<Arc<RenderImage>>, /** 움직이는 그림에서 지금 보이는 장면 */ pub frame: usize, /** `image`를 나눈 조각. 비었으면 통째로 그린다. */ pub parts: Vec<Part>, /** 버리면 그리기도 그만둔다 */ pub job: gpui::Task<()> }

/// 크게 키운 PDF 쪽에서 보이는 부분만 또렷하게 그린 그림의 번호
pub const SHARP: u32 = 1 << 31;

/// 새로 놓은 문서에서도 쓸 수 있게 그려 둔 그림의 번호를 바꾼다. 바뀐 그림은 새로 그릴 때까지 같은 곳의 옛것을 보인다.
pub fn reshoot(old: &Doc, new: &Doc, shots: &std::cell::RefCell<HashMap<u32, Shot>>, window: &mut Window) {
    let mut had = std::mem::take(&mut *shots.borrow_mut());
    let was: HashMap<&str, u32> = old.pics.iter().enumerate().map(|(i, p)| (p.as_str(), i as u32)).collect();
    let mut now: HashMap<u32, Shot> = new.pics.iter().enumerate().filter_map(|(i, p)| Some((i as u32, had.remove(was.get(p.as_str())?)?))).collect();
    if old.pages.len() == new.pages.len() {
        let all = |d: &Doc, i: usize| d.pages[i].slices.iter().flat_map(|s| d.canvases[s.canvas as usize].pics.iter().map(|p| (p.src, [p.x, p.y, p.w, p.h]))).collect::<Vec<_>>();
        for i in 0..new.pages.len() {
            for ((a, p), (b, q)) in all(old, i).into_iter().zip(all(new, i)) {
                if now.contains_key(&b) { continue }
                let Some(s) = had.remove(&a) else { continue };
                now.insert(b, Shot { scale: 0.0, at: [s.at[0] + p[0] - q[0], s.at[1] + p[1] - q[1], s.at[2], s.at[3]], job: gpui::Task::ready(()), ..s });
            }
        }
    }
    for i in had.into_values().filter_map(|s| s.image) { let _ = window.drop_image(i); }
    *shots.borrow_mut() = now;
}

impl Doc {
    /// 모든 쪽을 담는 크기
    pub fn size(&self) -> [f64; 2] {
        if let Some(p) = &self.plain { return p.rows().size() }
        if self.photo.is_some() { return [self.pages[0].w as f64, self.pages[0].h as f64] }
        let w = self.pages.iter().map(|p| (p.x + p.w).max(-p.x)).fold(0.0, f32::max) * 2.0 + SIDE * 2.0;
        [w as f64, self.pages.iter().rev().take(2).map(|p| p.y + p.h + GAP).fold(0.0, f32::max) as f64]
    }

    /// 쪽의 왼쪽 위가 놓이는 화면 자리
    pub(crate) fn corner(&self, p: &Page, s: Sight, wide: f64) -> [f64; 2] {
        let h = p.h as f64 * s.zoom;
        [(wide * s.zoom).max(s.room[0]) / 2.0 + p.x as f64 * s.zoom - s.scroll[0], if self.photo.is_some() { (h.max(s.room[1]) - h) / 2.0 } else { p.y as f64 * s.zoom } - s.scroll[1]]
    }

    /// 화면에 보이는 쪽의 왼쪽 위
    pub fn place(&self, i: usize, s: Sight) -> Option<[f64; 2]> { self.seen(s).contains(&i).then(|| self.corner(&self.pages[i], s, self.size()[0])) }

    pub fn seen(&self, s: Sight) -> Range<usize> {
        let (a, b) = (s.scroll[1] / s.zoom, (s.scroll[1] + s.room[1]) / s.zoom);
        let from = self.row(self.pages.partition_point(|p| p.y as f64 <= a).max(1) - 1);
        // 위로 다 밀려난 줄은 뺀다.
        let from = if self.pages[from.clone()].iter().all(|p| ((p.y + p.h) as f64) < a) { from.end } else { from.start };
        from..self.pages.partition_point(|p| (p.y as f64) < b)
    }

    /// `i`와 나란히 놓인 쪽들
    pub fn row(&self, i: usize) -> Range<usize> {
        let same = |p: &&Page| p.y == self.pages[i].y;
        i - self.pages[..i].iter().rev().take_while(same).count()..i + self.pages[i..].iter().take_while(same).count()
    }

    /// 화면 가운데에 놓인 쪽. 나란히 놓였으면 왼쪽 것이다.
    pub fn at(&self, s: Sight) -> usize {
        let y = ((s.scroll[1] + s.room[1] / 2.0) / s.zoom) as f32;
        self.row(self.pages.partition_point(|p| p.y <= y).max(1) - 1).start
    }

    pub fn lines<'a>(&'a self, s: &'a Slice) -> impl Iterator<Item = &'a Line> {
        self.canvases[s.canvas as usize].lines[s.lines.start as usize..s.lines.end as usize].iter().filter(|l| s.has(l.y + l.base))
    }

    fn glyphs<'a>(&'a self, s: &Slice, l: &Line) -> impl Iterator<Item = &'a super::page::Glyph> + Clone {
        let c = &self.canvases[s.canvas as usize];
        c.runs[l.runs.start as usize..l.runs.end as usize].iter().flat_map(|r| &c.glyphs[r.glyphs.start as usize..r.glyphs.end as usize])
    }

    /// 글의 `a`부터 `e` 앞까지가 줄의 어디인지
    fn reach(&self, s: &Slice, l: &Line, a: u32, e: u32) -> [f32; 2] {
        let g = self.glyphs(s, l);
        let next = g.clone().skip(1).map(|g| g.x).chain([l.w]);
        // shortcut: 두 방향이 섞인 줄에서 일부만 고르면 그 사이까지 칠한다. 정확히 하려면 조각마다 칠해야 한다.
        g.zip(next).filter(|(g, _)| (a..e).contains(&(l.text.start + g.at as u32))).map(|(g, n)| [g.x, n]).reduce(|p, q| [p[0].min(q[0]), p[1].max(q[1])]).unwrap_or_default()
    }

    /// 글의 `a`부터 `e` 앞까지가 덮는 줄마다의 자리: 쪽, 쪽 안의 [왼쪽, 위, 오른쪽, 아래]
    pub fn bands(&self, a: u32, e: u32) -> Vec<(usize, [f32; 4])> {
        self.pages.iter().enumerate().flat_map(|(i, p)| p.slices.iter().filter(|s| s.body).map(move |s| (i, s))).flat_map(|(i, s)| self.lines(s).filter(|l| l.text.start < e && l.text.end > a).map(move |l| {
            let ([x, r], y) = (self.reach(s, l, a, e), s.y + l.y - s.zero());
            (i, [s.x + l.x + x, y, s.x + l.x + r, y + l.h])
        })).filter(|(_, r)| r[2] - r[0] > 0.1).collect()
    }

    /// 쪽의 `quads` 안에 놓인 글
    pub fn covered(&self, page: usize, quads: &[[f32; 4]]) -> String {
        let l = self.pages[page].slices.iter().filter(|s| s.body).flat_map(|s| self.lines(s).flat_map(move |l| quads.iter().filter_map(move |q| {
            let (y, x) = (s.y + l.y - s.zero() + l.h / 2.0, s.x + l.x);
            if y < q[1] || y > q[3] { return None }
            let g = self.glyphs(s, l);
            let next = g.clone().skip(1).map(|g| g.x).chain([l.w]);
            let at = g.zip(next).filter(|(g, n)| (q[0]..q[2]).contains(&(x + (g.x + n) / 2.0))).map(|(g, _)| l.text.start as usize + g.at as usize);
            let (a, b) = at.fold((usize::MAX, 0), |(a, b), i| (a.min(i), b.max(i)));
            Some(self.text.get(a..)?.get(..b - a + self.text.get(b..)?.chars().next()?.len_utf8())?.trim())
        })));
        l.filter(|t| !t.is_empty()).take(20).collect::<Vec<_>>().join(" ")
    }

    /// 화면 자리에서 가장 가까운 글자의 앞
    pub fn hit(&self, s: Sight, p: [f64; 2]) -> Option<u32> { self.aim(s, p).map(|a| a.0) }
    /// `hit`과, 그 자리가 이어지는 줄의 끝인지. 줄의 끝과 다음 줄의 처음은 글에서는 같은 자리다.
    pub fn aim(&self, s: Sight, p: [f64; 2]) -> Option<(u32, bool)> { self.aim_in(s, p, &(0..u32::MAX)) }
    /// `on` 안의 글에서만 찾는다.
    pub fn aim_in(&self, s: Sight, p: [f64; 2], on: &Range<u32>) -> Option<(u32, bool)> {
        if let Some(t) = &self.plain { return Some(t.hit(&self.text, s, p)) }
        let y = ((p[1] + s.scroll[1]) / s.zoom) as f32;
        let away = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
        let row = self.row(self.pages.partition_point(|p| p.y - GAP / 2.0 <= y).max(1) - 1);
        let (i, q) = row.map(|i| (i, self.inside(i, s, p))).min_by(|a, b| away(a.1[0], 0.0, self.pages[a.0].w).total_cmp(&away(b.1[0], 0.0, self.pages[b.0].w)))?;
        let page = &self.pages[i];
        let near = page.slices.iter().filter(|s| s.body).flat_map(|s| self.lines(s).map(move |l| (s, l))).filter(|(_, l)| on.contains(&l.text.start)).min_by(|a, b| {
            let d = |(s, l): &(&Slice, &Line)| away(q[1], s.y + l.y - s.zero(), s.y + l.y - s.zero() + l.h) * 1000.0 + away(q[0], s.x + l.x, s.x + l.x + l.w);
            d(a).total_cmp(&d(b))
        })?;
        let (slice, l) = near;
        let x = q[0] - slice.x - l.x;
        let g: Vec<_> = self.glyphs(slice, l).collect();
        let next = |i: usize| g.get(i + 1).map_or(l.w, |g| g.x);
        let Some(i) = (0..g.len()).find(|i| x < next(*i)).or(g.len().checked_sub(1)) else { return Some((l.text.start, false)) };
        let at = |g: u16| l.text.start + g as u32;
        // 오른쪽에서 왼쪽으로 읽는 글자는 왼쪽 절반이 글자의 뒤다.
        let back = g.get(i + 1).map_or(i > 0 && g[i - 1].at > g[i].at, |n| n.at < g[i].at);
        if (x < (g[i].x + next(i)) / 2.0) != back || self.text.as_bytes().get(at(g[i].at) as usize) == Some(&b'\n') { return Some((at(g[i].at), false)) }
        Some(g.iter().map(|k| k.at).filter(|k| *k > g[i].at).min().map_or((l.text.end, true), |k| (at(k), false)))
    }

    /// `at`에 놓인 커서의 줄. `tail`이면 `at`에서 끝나는 줄이다.
    fn row_at(&self, at: u32, tail: bool) -> Option<(&Page, &Slice, &Line)> {
        let mut end = None;
        for (p, s) in self.pages.iter().flat_map(|p| p.slices.iter().filter(|s| s.body).map(move |s| (p, s))) {
            for l in self.lines(s) {
                if l.text.contains(&at) { if tail && end.is_some() { break } return Some((p, s, l)) }
                if l.text.end == at && (!tail || l.text.start < at) { end = Some((p, s, l)); if tail { return end } }
            }
        }
        end
    }
    /// 커서가 놓인 줄의 글
    pub fn row_text(&self, at: u32, tail: bool) -> Option<Range<u32>> {
        if let Some(t) = &self.plain { let (r, i) = (t.rows(), t.row(at, tail)); return Some(r.at(i)..if i + 1 < r.count() { r.at(i + 1) } else { self.text.len() as u32 }) }
        self.row_at(at, tail).map(|r| r.2.text.clone())
    }
    /// 커서가 놓이는 화면 자리: 왼쪽, 위, 아래
    pub fn caret(&self, s: Sight, at: u32, tail: bool) -> Option<[f64; 3]> {
        if let Some(t) = &self.plain { return Some(t.caret(&self.text, s, at, tail)) }
        let (p, c, l) = self.row_at(at, tail)?;
        let g: Vec<_> = self.glyphs(c, l).collect();
        let end = |i: usize| g.get(i + 1).map_or(l.w, |g| g.x);
        let k = Some(()).filter(|_| l.text.contains(&at)).and_then(|_| g.iter().position(|g| l.text.start + g.at as u32 >= at));
        // 오른쪽에서 왼쪽으로 읽는 글자의 앞은 오른쪽이다.
        let back = |i: usize| g.get(i + 1).map_or(i > 0 && g[i - 1].at > g[i].at, |n| n.at < g[i].at);
        let x = k.map_or(l.w, |i| if back(i) { end(i) } else { g[i].x });
        let runs = &self.canvases[c.canvas as usize].runs[l.runs.start as usize..l.runs.end as usize];
        // 높이는 바로 앞 글자를 따른다.
        let (size, drop) = g.iter().enumerate().filter(|(_, g)| l.text.start + (g.at as u32) < at).map(|g| g.0).max_by_key(|i| g[*i].at).or(k).and_then(|i| { let i = runs.first()?.glyphs.start + i as u32; runs.iter().find(|r| r.glyphs.contains(&i)) }).map_or((l.h / 1.5, 0.0), |r| (r.size, r.drop));
        let (o, y) = (self.corner(p, s, self.size()[0]), c.y + l.y - c.zero() + l.base + drop);
        let to = |n: f32, k: usize| o[k] + n as f64 * s.zoom;
        Some([to(c.x + l.x + x, 0), to(y - size * 0.92, 1), to(y + size * 0.26, 1)])
    }

    /// 글 속의 그림이 놓인 화면 자리: 왼쪽, 위, 폭, 높이
    pub fn still(&self, s: Sight, f: &crate::page::Still) -> Option<[f64; 4]> {
        let (p, c, l) = self.row_at(f.at, false)?;
        let x = self.glyphs(c, l).find(|g| l.text.start + g.at as u32 == f.at)?.x;
        let (o, [left, gap, w, h]) = (self.corner(p, s, self.size()[0]), f.seat);
        let at = [c.x + l.x + x + left, c.y + l.y - c.zero() + l.h - gap - h].map(|n| n as f64 * s.zoom);
        Some([o[0] + at[0], o[1] + at[1], w as f64 * s.zoom, h as f64 * s.zoom])
    }

    /// 화면 자리를 쪽 안의 자리로 바꾼다.
    pub fn inside(&self, i: usize, s: Sight, p: [f64; 2]) -> [f32; 2] {
        let o = self.corner(&self.pages[i], s, self.size()[0]);
        [0, 1].map(|k| ((p[k] - o[k]) / s.zoom) as f32)
    }

    /// 화면 자리에 놓인 쪽과 그 안의 자리
    pub fn over(&self, s: Sight, p: [f64; 2]) -> Option<(usize, [f32; 2])> {
        self.seen(s).map(|i| (i, self.inside(i, s, p))).find(|(i, q)| (0.0..self.pages[*i].w).contains(&q[0]) && (0.0..self.pages[*i].h).contains(&q[1]))
    }

    /// 바로 그 자리에 있는 글자
    pub fn under(&self, s: Sight, p: [f64; 2]) -> Option<u32> {
        let (i, q) = self.over(s, p)?;
        self.letter(i, |_| Some(q))
    }
    /// 쪽 안의 자리에 있는 글자. 조각마다 자리가 다르거나 보이지 않을 수 있다.
    pub fn letter(&self, page: usize, at: impl Fn(u32) -> Option<[f32; 2]>) -> Option<u32> {
        self.pages[page].slices.iter().filter(|s| s.body).filter_map(|s| Some((s, at(s.who)?))).flat_map(|(s, q)| self.lines(s).map(move |l| (s, q, l))).find_map(|(s, q, l)| {
            let (x, y) = (q[0] - s.x - l.x, q[1] - s.y - l.y + s.zero());
            if !(0.0..l.w).contains(&x) || !(0.0..l.h).contains(&y) { return None }
            self.glyphs(s, l).take_while(|g| g.x <= x).last().map(|g| l.text.start + g.at as u32)
        })
    }

    /// 글자에 붙은 것. 안쪽 것부터 나온다.
    pub fn pinned(&self, at: u32) -> impl Iterator<Item = &(Range<u32>, Pin)> { self.pins.iter().filter(move |p| p.0.contains(&at)) }

    /// 글이 놓인 곳: 문서 위에서의 거리와 높이
    pub fn spot(&self, at: u32) -> Option<(f32, f32)> {
        if let Some(t) = &self.plain { let r = t.rows(); return Some((r.y(r.row(at)) as f32, r.look.high())) }
        // 글이 없는 자리(책갈피)는 바로 앞의 줄로 본다.
        let mut near = None;
        for (p, s) in self.pages.iter().flat_map(|p| p.slices.iter().filter(|s| s.body).map(move |s| (p, s))) {
            for l in self.lines(s) {
                let (from, y) = (l.text.start, (p.y + s.y + l.y - s.zero(), l.h));
                if l.text.contains(&at) { return Some(y) }
                if from <= at && near.is_none_or(|(n, _)| n <= from) { near = Some((from, y)) }
            }
        }
        near.map(|n| n.1)
    }

    pub fn word(&self, at: u32) -> [u32; 2] {
        let (a, b) = self.text.split_at(at as usize);
        let is = |c: &char| c.is_alphanumeric() || *c == '_';
        let n = |i: usize| i as u32;
        [at - n(a.chars().rev().take_while(is).map(char::len_utf8).sum()), at + n(b.chars().take_while(is).map(char::len_utf8).sum())]
    }

    /// `at`이 든 문단
    pub fn para(&self, at: u32) -> [u32; 2] {
        let (a, b) = self.text.split_at(at as usize);
        [a.rfind('\n').map_or(0, |i| i as u32 + 1), at + b.find('\n').unwrap_or(b.len()) as u32]
    }

    pub fn copy(&self, a: u32, b: u32) -> String {
        if self.plain.is_some() { return self.text[a as usize..b as usize].into() }
        let one = |r: Range<u32>| self.text[r.start as usize..r.end as usize].replace('\u{fffc}', "");
        let Some(l) = self.block([a, b]) else { return one(a..b) };
        let (mut o, mut row) = (String::new(), None);
        for c in l.iter().map(|i| &self.cells[*i as usize]) {
            if let Some(r) = row { o.push(if r == c.at[0] { '\t' } else { '\n' }) }
            o += &one(c.text.clone());
            row = Some(c.at[0]);
        }
        o
    }
    /// 글의 두 자리가 같은 표의 다른 칸이면, 둘을 품는 네모 안의 칸들. 합친 칸을 자르지 않게 넓힌다.
    pub fn block(&self, [a, b]: [u32; 2]) -> Option<Vec<u32>> {
        if a >= b { return None }
        let find = |at: u32| self.cells.iter().rposition(|c| c.text.start <= at && at <= c.text.end);
        let (i, k) = (find(a)?, find(b)?);
        let (from, to) = (&self.cells[i], &self.cells[k]);
        if i == k || from.table != to.table { return None }
        let own = || self.cells.iter().enumerate().filter(|c| c.1.table == from.table);
        let mut r = [0, 1].map(|x| (from.at[x].min(to.at[x]), from.end[x].max(to.end[x])));
        let over = |c: &crate::page::Cell, r: [(usize, usize); 2]| (0..2).all(|x| c.at[x] < r[x].1 && r[x].0 < c.end[x]);
        loop {
            let was = r;
            for (_, c) in own().filter(|c| over(c.1, was)) { for x in [0, 1] { r[x] = (r[x].0.min(c.at[x]), r[x].1.max(c.end[x])) } }
            if r == was { break }
        }
        Some(own().filter(|c| over(c.1, r)).map(|c| c.0 as u32).collect())
    }

    #[cfg(test)]
    pub fn find(&self, q: &str) -> Vec<(u32, u32)> { crate::find::Finder::new(&crate::find::Need { q: q.into(), ..Default::default() }).map_or(vec![], |f| f.all(&self.text)) }

    /// 줄마다 (글의 처음, 쪽, 문서 위에서의 거리). 글의 차례로 늘어놓는다.
    pub fn starts(&self) -> Vec<(u32, usize, f32)> {
        let mut l: Vec<_> = self.pages.iter().enumerate().flat_map(|(i, p)| p.slices.iter().filter(|s| s.body).flat_map(move |s| self.lines(s).map(move |l| (l.text.start, i, p.y + s.y + l.y - s.zero())))).collect();
        l.sort_by_key(|x| x.0);
        l
    }
    /// 글의 `a`부터 `e` 앞까지가 화면의 어디부터 어디까지인지
    pub fn along(&self, s: Sight, a: u32, e: u32) -> [f64; 2] {
        if let Some(t) = &self.plain { let x = t.across(&self.text, a) as f64 * s.zoom - s.scroll[0]; return [x, x + 40.0] }
        let wide = self.size()[0];
        self.pages.iter().flat_map(|p| p.slices.iter().filter(|c| c.body).map(move |c| (p, c))).find_map(|(p, c)| self.lines(c).find(|l| l.text.contains(&a)).map(|l| self.reach(c, l, a, e.min(l.text.end)).map(|x| self.corner(p, s, wide)[0] + (c.x + l.x + x) as f64 * s.zoom))).unwrap_or([0.0; 2])
    }

    /// 조각들을 두르는 네모: 왼쪽, 위, 오른쪽, 아래
    pub fn hull(&self, page: usize, mut on: impl FnMut(u32) -> bool) -> Option<[f32; 4]> {
        self.pages[page].slices.iter().filter(|s| s.body && on(s.who)).flat_map(|s| {
            let c = &self.canvases[s.canvas as usize];
            c.lines.iter().map(|l| [l.x, l.y, l.x + l.w, l.y + l.h]).chain(c.rects.iter().map(|r| [r.x, r.y, r.x + r.w, r.y + r.h])).chain(c.pics.iter().map(|p| [p.x, p.y, p.x + p.w, p.y + p.h]))
        }).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
    }

    /// 보이는 그림: (그림, 화면에서의 배율까지 넣은 크기)
    pub fn pics(&self, pages: Vec<usize>) -> impl Iterator<Item = (u32, [f32; 2])> + '_ {
        pages.into_iter().flat_map(|i| &self.pages[i].slices).flat_map(|s| {
            self.canvases[s.canvas as usize].pics[s.pics.start as usize..s.pics.end as usize].iter().filter(|p| s.has(p.y + p.h / 2.0)).map(|p| (p.src, [p.w, p.h]))
        })
    }

    /// 쪽에서 화면에 보이는 부분: [x, y, 너비, 높이]
    pub fn window(&self, page: usize, s: Sight) -> [f32; 4] {
        let p = &self.pages[page];
        let c = self.corner(p, s, self.size()[0]);
        let cut = |i: usize, max: f32| { let a = (-c[i] / s.zoom).max(0.0) as f32; (a.min(max), (((s.room[i] - c[i]) / s.zoom) as f32).min(max)) };
        let ((x, r), (y, b)) = (cut(0, p.w), cut(1, p.h));
        [x, y, (r - x).max(0.0), (b - y).max(0.0)]
    }

    /// 엔진에 든 그림 파일을 SVG 안에 옮겨 적는다. 화면 밖에서 그리려면 주소로는 읽지 못한다.
    pub fn svg(&self, i: u32) -> String {
        let (mut o, mut s) = (String::new(), self.pics[i as usize].as_str());
        while let Some(k) = s.find("href=\"/m/") {
            let (a, b) = s.split_at(k + 6);
            let end = b.find('"').unwrap_or(b.len());
            let r = betterms::handle(&b[..end].replace("&amp;", "&"), b"");
            o += a;
            let png = (r.mime == "image/bmp").then(|| bmp(&r.body)).flatten();
            o += &format!("data:{};base64,", if png.is_some() { "image/png" } else { r.mime.as_ref() });
            base64(png.as_deref().unwrap_or(&r.body), &mut o);
            s = &b[end..];
        }
        o + s
    }
}

/// SVG 그리개는 BMP를 읽지 못한다.
fn bmp(b: &[u8]) -> Option<Vec<u8>> {
    let mut o = std::io::Cursor::new(Vec::new());
    image::load_from_memory_with_format(b, image::ImageFormat::Bmp).ok()?.write_to(&mut o, image::ImageFormat::Png).ok()?;
    Some(o.into_inner())
}

fn base64(b: &[u8], o: &mut String) {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    o.reserve(b.len() / 3 * 4 + 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { o.push(if i <= c.len() { T[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }) }
    }
}

/// 조각의 선과 바탕을 네모로 바꾼다. 조각의 왼쪽 위는 `[sx, sy]`, 배율은 `z`, 네모는 1/`sf`에 맞춘다.
#[allow(clippy::too_many_arguments)]
pub fn rects(k: &Canvas, s: &Slice, over: bool, [sx, sy]: [f32; 2], z: f32, sf: f32, mut put: impl FnMut([f32; 4], u32)) {
    let snap = |v: f32| (v * sf).round() / sf;
    for r in k.rects[s.rects.start as usize..s.rects.end as usize].iter().filter(|r| r.over == over) {
        let flat = r.w >= r.h;
        let (mut a, mut e) = (r.y, r.y + r.h);
        if matches!(r.kind, Kind::Fill | Kind::Dots) && r.h < 3.0 {
            if a < s.from - 0.1 || a >= s.to { continue }
        } else if r.kind != Kind::Fill && flat {
            // 가로줄은 쪽이 나뉜 양쪽에 모두 온전히 그린다.
            let mid = (a + e) / 2.0;
            if mid < s.from - 0.3 || mid > s.to + 0.3 { continue }
        } else { (a, e) = (a.max(s.from), e.min(s.to)); if e <= a { continue } }
        let line = r.kind != Kind::Fill;
        let (x, y) = (snap(sx + r.x * z), snap(sy + a * z));
        // 바탕은 이웃과 틈이 없게 두 끝을 따로 맞추고, 선은 굵기를 지킨다.
        let thick = |v: f32| snap(v * z).max(1.0 / sf);
        let (w, h) = (if line && !flat || r.w < 3.0 { thick(r.w) } else { snap(sx + (r.x + r.w) * z) - x }, if line && flat || r.h < 3.0 { thick(r.h) } else { snap(sy + e * z) - y });
        let bits = |on: f32, off: f32, put: &mut dyn FnMut([f32; 4], u32)| {
            let (len, mut at) = (if flat { w } else { h }, 0.0);
            while at < len {
                let n = on.min(len - at);
                put(if flat { [x + at, y, n, h] } else { [x, y + at, w, n] }, r.color);
                at += on + off;
            }
        };
        match r.kind {
            Kind::Fill | Kind::Solid => put([x, y, w, h], r.color),
            Kind::Cell => {}
            Kind::Dots => bits(1.25 * z, 3.75 * z, &mut put),
            Kind::Dashed => bits(w.min(h) * 3.0, w.min(h) * 2.0, &mut put),
            Kind::Dotted => bits(w.min(h), w.min(h), &mut put),
            Kind::Double => {
                let n = (w.min(h) / 3.0).max(1.0 / sf);
                for q in if flat { [[x, y, w, n], [x, y + h - n, w, n]] } else { [[x, y, n, h], [x + w - n, y, n, h]] } { put(q, r.color) }
            }
        }
    }
}

/// 비치는 그림 뒤에 까는 바둑판
fn check(b: Bounds<Pixels>, dark: bool, window: &mut Window) {
    const N: f32 = 9.0;
    let (a, c) = if dark { (0x2c2f37ff, 0x343841ff) } else { (0xffffffff, 0xe9ebeeff) };
    window.paint_quad(fill(b, rgba(a)));
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    window.with_content_mask(Some(gpui::ContentMask { bounds: b }), |window| for y in 0..(h / N).ceil() as usize { for x in (y % 2..(w / N).ceil() as usize).step_by(2) {
        window.paint_quad(fill(Bounds { origin: b.origin + point(px(x as f32 * N), px(y as f32 * N)), size: size(px(N), px(N)) }, rgba(c)));
    } });
}

/// 글 뒤에 칠하는 것: 고른 글, 찾은 글과 그 가운데 지금 것, 메모가 붙은 글과 그 색
pub type Lit<'a> = ([u32; 2], &'a [(u32, u32)], usize, &'a [(Range<u32>, u32)]);

/// 쪽 하나를 (left, top)에 그린다. `b` 밖의 글은 건너뛴다.
#[allow(clippy::too_many_arguments)]
pub fn page(d: &Doc, p: &Page, [left, top]: [f32; 2], z: f32, t: Theme, (sel, hits, on, marks): Lit, shots: &HashMap<u32, Shot>, b: Bounds<Pixels>, window: &mut Window) {
    for s in &p.slices { slice(d, s, [left, top], z, t, (sel, hits, on, marks), shots, b, window) }
}

/// 쪽의 조각 하나. 차례는 `page`와 같다.
#[allow(clippy::too_many_arguments)]
pub fn slice(d: &Doc, s: &Slice, [left, top]: [f32; 2], z: f32, t: Theme, (sel, hits, on, marks): Lit, shots: &HashMap<u32, Shot>, b: Bounds<Pixels>, window: &mut Window) {
    let (sf, night) = (window.scale_factor(), t.tone == Tone::Dark);
    let snap = |v: f32| (v * sf).round() / sf;
    let area = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
    let k = &d.canvases[s.canvas as usize];
    let (sx, sy) = (left + s.x * z, top + (s.y - s.zero()) * z);
    let rects = |over: bool, window: &mut Window| rects(k, s, over, [sx, sy], z, sf, |q, c| window.paint_quad(fill(area(q[0], q[1], q[2], q[3]), rgba(t.tone.turn(c)))));
    rects(false, window);
    for p in k.pics[s.pics.start as usize..s.pics.end as usize].iter().filter(|p| s.has(p.y + p.h / 2.0)) {
        let mut put = |[x, y, w, h]: [f32; 4], shot: &Shot| {
            let Some(i) = &shot.image else { return };
            // 화면의 점에 딱 맞춰야 글자가 번지지 않는다.
            let [x, y, w, h] = [snap(sx + x * z), snap(sy + y * z), snap(w * z), snap(h * z)];
            let (at, n) = (area(x, y, w, h), i.size(0));
            // 배율을 바꾸는 동안에는 점이 맞지 않아 조각 사이에 틈이 보일 수 있다.
            let same = n.width.0 == (w * sf).round() as i32 && n.height.0 == (h * sf).round() as i32;
            if !same || shot.parts.is_empty() { let _ = window.paint_image(at, at, Default::default(), i.clone(), shot.frame, false); return }
            for (q, color) in &shot.parts {
                let [l, t, r, b] = q.map(|n| n as f32 / sf);
                let q = area(x + l, y + t, r - l, b - t);
                match color { Some(c) => window.paint_quad(fill(q, rgba(*c))), None => { let _ = window.paint_image(q, at, Default::default(), i.clone(), 0, false); } }
            }
        };
        if let Some(s) = shots.get(&p.src) { put([p.x + s.at[0], p.y + s.at[1], s.at[2], s.at[3]], s) }
        if let Some(s) = shots.get(&(p.src | SHARP)) { put(s.at, s) }
    }
    rects(true, window);
    let block = d.block(sel).filter(|_| s.body);
    if let Some(l) = &block {
        for r in k.rects[s.rects.start as usize..s.rects.end as usize].iter().filter(|r| r.kind == Kind::Cell && l.contains(&r.color)) {
            let (a, e) = (r.y.max(s.from), (r.y + r.h).min(s.to));
            if a < e { window.paint_quad(fill(area(sx + r.x * z, sy + a * z, r.w * z, (e - a) * z), rgba(t.accent & !0xff | 0x40))) }
        }
    }
    for l in d.lines(s) {
        let (x, y) = (sx + l.x * z, sy + l.y * z);
        if f32::from(b.origin.y) > y + l.h * z || y > f32::from(b.origin.y + b.size.height) { continue }
        if s.body {
            let mut band = |a: u32, e: u32, color: u32| {
                let [a, e] = d.reach(s, l, a, e);
                window.paint_quad(fill(area(x + a * z, y, ((e - a) * z).max(if l.text.is_empty() { 5.0 } else { 0.0 }), l.h * z), rgba(color)));
            };
            for (r, c) in marks.iter().filter(|m| m.0.start < l.text.end && m.0.end > l.text.start) { band(r.start, r.end, *c) }
            let from = hits.partition_point(|h| h.1 <= l.text.start);
            for (i, h) in hits.iter().enumerate().skip(from).take_while(|h| h.1.0 < l.text.end) { band(h.0, h.1, match (d.pdf.is_some(), i == on) { (true, true) => 0xff8f0073, (true, _) => 0xffd23366, (_, true) if night => 0xb86e00cc, _ if night => 0x7a5a00cc, (_, true) => 0xffa726cc, _ => 0xffe27acc }) }
            if block.is_none() && sel[0] < sel[1] && sel[0] <= l.text.start.max(l.text.end.saturating_sub(1)) && sel[1] > l.text.start { band(sel[0], sel[1], t.accent & !0xff | 0x40) }
        }
        let base = snap(y + l.base * z);
        for r in &k.runs[l.runs.start as usize..l.runs.end as usize] {
            let (color, at) = (rgba(t.tone.turn(r.color)).into(), base + snap(r.drop * z));
            for g in k.glyphs[r.glyphs.start as usize..r.glyphs.end as usize].iter().filter(|g| g.id != BLANK) {
                let (o, id, n) = (point(px(x + g.x * z), px(at)), gpui::GlyphId(g.id as u32), px(r.size * z));
                let _ = if r.emoji { window.paint_emoji(o, r.font, id, n) } else { window.paint_glyph(o, r.font, id, n, color) };
            }
        }
    }
}

pub fn paint(d: &Doc, s: Sight, t: Theme, lit: Lit, shots: &HashMap<u32, Shot>, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if let Some(p) = &d.plain { return p.paint(&d.text, s, t, lit.0, lit.1, lit.2, b, window, cx) }
    let (z, sf, wide) = (s.zoom as f32, window.scale_factor(), d.size()[0]);
    let snap = |v: f32| (v * sf).round() / sf;
    let (ox, oy) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let area = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
    for p in &d.pages[d.seen(s)] {
        let c = d.corner(p, s, wide);
        let (left, top) = (snap(ox + c[0] as f32), snap(oy + c[1] as f32));
        let sheet = area(left, top, p.w * z, p.h * z);
        if let Some(p) = &d.photo { if p.clear { check(sheet.intersect(&b), t.ink >> 24 > 0x80, window) } } else {
        window.paint_quad(fill(sheet, rgba(t.tone.paper())));
        // 테두리 하나로 그리면 쪽 전체를 다시 칠하는 셈이라 가는 네모 넷으로 그린다.
        let (w, h, n, ink) = (p.w * z, p.h * z, 1.0 / sf, rgba(t.ink & !0xff | 0x26));
        for q in [area(left, top, w, n), area(left, top + h - n, w, n), area(left, top, n, h), area(left + w - n, top, n, h)] { window.paint_quad(fill(q, ink)) }
        }
        // 종이 밖으로 나간 것은 보이지 않는다.
        window.with_content_mask(Some(gpui::ContentMask { bounds: sheet }), |window| page(d, p, [left, top], z, t, lit, shots, b, window));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bitmaps_become_png() {
        let mut b = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(3, 2).write_to(&mut b, image::ImageFormat::Bmp).unwrap();
        assert!(super::bmp(&b.into_inner()).unwrap().starts_with(b"\x89PNG") && super::bmp(b"BM").is_none());
    }

    #[test]
    fn base64_pads() {
        let f = |b: &[u8]| { let mut o = String::new(); super::base64(b, &mut o); o };
        assert_eq!([f(b"a"), f(b"ab"), f(b"abc"), f(b"abcd")], ["YQ==", "YWI=", "YWJj", "YWJjZA=="]);
    }

    #[test]
    fn pictures_split_into_plain_and_busy_parts() {
        use super::parts;
        let (w, h) = (100usize, 96usize);
        let mut px = vec![0u8; w * h * 4];
        for (i, p) in px.chunks_exact_mut(4).enumerate() { if i % w < 64 { p.copy_from_slice(&[1, 2, 3, 255]) } }
        px[(40 * w + 5) * 4] = 9;
        let c = Some(0x030201ff);
        assert_eq!(parts(&px, w, h), [([0, 0, 64, 32], c), ([0, 32, 32, 64], None), ([32, 32, 64, 64], c), ([0, 64, 64, 96], c)]);
        px[(40 * w + 5) * 4] = 1;
        assert_eq!(parts(&px, w, h), [([0, 0, 64, 96], c)]);
        // 비치는 색은 바탕과 섞어야 하므로 그림으로 둔다.
        assert_eq!(parts(&[9, 9, 9, 128], 1, 1), [([0, 0, 1, 1], None)]);
    }
}
