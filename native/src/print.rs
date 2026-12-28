//! 인쇄할 쪽을 만든다. 글과 선은 그대로 찍어 PDF로 저장해도 글을 고를 수 있고, 그림이 있는 자리만 점으로 찍는다.

use crate::grid::{rect, theme, Frame, Pane};
use crate::page::{pdf, plain::{Look, Plain, Rows}, Doc, Maker};
use crate::paper;
use crate::pen::{font_of, spell, Board, Mark, Pen, Text};
use crate::sheet::Sheet;
use crate::view::{load, Opened};
use gpui::{App, DevicePixels, Font, FontId, SvgRenderer, TextSystem};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

#[cfg(windows)]
mod gdi;
#[cfg(target_os = "macos")]
mod mac;

/// 찍을 문서
pub enum What { Pages(Arc<Doc>), Book(Arc<Sheet>) }

/// 시트의 한 쪽
struct Part { cols: Range<u32>, /** 쪽마다 되풀이하는 행 */ head: Range<u32>, rows: Range<u32>, zoom: f64 }

pub struct Job { pub name: String, what: What, parts: Vec<Part>, /** 시트를 찍을 종이의 너비와 높이 */ paper: [f32; 2], /** 텍스트를 종이의 폭에 맞춰 나눈 줄 */ rows: Option<Rows>, /** 유인물 */ hand: Option<Hand>, /** 그림을 빌려 오는 원래 문서 */ _keep: Option<Arc<Doc>>, ts: Arc<TextSystem>, svg: SvgRenderer }

/// 한 쪽에 슬라이드 여러 장을, 또는 한 장과 노트를 찍는다.
struct Hand { per: usize, plain: Plain, /** 슬라이드마다 아래에 적을 글과 나눈 줄 */ text: Vec<(String, Rows)>, /** 쪽마다 처음 슬라이드와 적을 줄 */ pages: Vec<(usize, Range<usize>)> }
/// 유인물의 둘레: 위아래와 옆
const EDGE: [f32; 2] = [14.0 * MM, 17.0 * MM];

/// 엑셀이 쓰는 종이 번호와 크기(mm)
const PAPERS: [(u32, [f32; 2]); 7] = [(9, [210.0, 297.0]), (1, [215.9, 279.4]), (5, [215.9, 355.6]), (8, [297.0, 420.0]), (11, [148.0, 210.0]), (12, [257.0, 364.0]), (13, [182.0, 257.0])];
const MM: f32 = 96.0 / 25.4;
/// 텍스트를 찍을 때 종이의 둘레
const TEXT: f32 = 18.0 * MM;

/// 이 크기와 같은 종이의 번호
fn paper_no([w, h]: [f32; 2]) -> Option<u32> {
    PAPERS.iter().find(|p| (p.1[0] * MM - w.min(h)).abs() < 8.0 && (p.1[1] * MM - w.max(h)).abs() < 8.0).map(|p| p.0)
}

/// 쪽을 종이에 놓는 배율과 자리(1/96인치). 종이보다 크면 줄이고, 슬라이드만 종이에 맞춰 키운다.
fn fit([w, h]: [f32; 2], paper: [f32; 2], grow: bool) -> (f32, [f32; 2]) {
    let k = (paper[0] / w).min(paper[1] / h);
    // 반올림이나 1mm도 안 되는 차이로 줄이면 줄의 굵기만 달라진다.
    let k = if grow || k < 0.99 { k } else { 1.0 };
    (k, [(paper[0] - w * k) / 2.0, (paper[1] - h * k) / 2.0].map(|n| if grow || n > 4.0 { n } else { 0.0 }))
}

/// 시트를 쪽으로 나눈다. 폭은 한 쪽에 맞추고, 높이는 행 사이에서 자른다.
fn split(s: &Sheet) -> Result<(Vec<Part>, [f32; 2]), String> {
    // 표 옆이나 아래에 놓인 그림까지 찍는다.
    let ends = (0..s.figs.len()).filter_map(|i| s.place(i)).map(|p| [s.lines.at(p[3] - 0.5, s.count[0]), s.cols.at(p[2] - 0.5, s.count[1])]);
    let used = s.inked().into_iter().chain(ends).reduce(|a, b| [a[0].max(b[0]), a[1].max(b[1])]).ok_or("인쇄할 내용이 없습니다.")?;
    // 합친 칸이 마지막 칸에서 시작하면 끝까지 넣는다.
    let used = s.merges.iter().filter(|m| m[0] <= used[0] && m[1] <= used[1]).fold(used, |u, m| [u[0].max(m[2]), u[1].max(m[3])]);
    let areas: Vec<[u32; 4]> = if s.page.area.is_empty() { vec![[0, 0, used[0], used[1]]] } else { s.page.area.iter().filter_map(|a| { let [r, e] = s.span(a[0], a[2].min(s.ends[0].max(a[0])))?; Some([r, a[1], e.min(used[0].max(r)), a[3].min(used[1].max(a[1]))]) }).collect() };
    let wide = |a: &[u32; 4]| s.cols.pos(a[3] + 1) - s.cols.pos(a[1]);
    let size = PAPERS.iter().find(|p| p.0 == s.page.paper).unwrap_or(&PAPERS[0]).1.map(|n| n * MM);
    let side = s.page.wide.unwrap_or_else(|| areas.iter().map(wide).fold(0.0, f64::max) > size[0] as f64 * 1.25);
    let [w, h] = if side { [size[1], size[0]] } else { size };
    let [top, right, bottom, left] = s.page.margin.map(|n| n * 96.0);
    let (room, high) = ((w as f64 - left - right - 2.0).max(50.0), (h as f64 - top - bottom).max(50.0));
    // 화면에서 거르고 정렬한 그대로 찍는다.
    let titles = s.page.titles.and_then(|t| s.span(t[0], t[1])).or((s.fixed[0] > 0).then(|| s.fixed_rows()).filter(|n| *n > 0).map(|n| [0, n - 1])).or(s.tables.first().and_then(|t| s.shown(t.at[0])).map(|r| [r, r]));
    let mut parts = vec![];
    for a in areas {
        let zoom = (room / wide(&a).max(1.0)).min(1.0);
        let page = high / zoom;
        let mut r = a[0];
        while r <= a[2] {
            // 되풀이할 행이 이 쪽보다 위에 있을 때만 다시 찍는다. 쪽의 절반을 넘으면 되풀이하지 않는다.
            let head = titles.filter(|t| t[1] < r).map_or(0..0, |t| t[0]..t[1] + 1);
            let head = if s.lines.pos(head.end) - s.lines.pos(head.start) > page / 2.0 { 0..0 } else { head };
            let to = s.lines.pos(r) + page - (s.lines.pos(head.end) - s.lines.pos(head.start));
            let mut end = s.lines.at(to, a[2] + 1).max(r);
            if s.lines.pos(end + 1) <= to + 0.01 { end += 1 }
            let end = end.clamp(r + 1, a[2] + 1);
            parts.push(Part { cols: a[1]..a[3] + 1, head, rows: r..end, zoom });
            r = end;
        }
    }
    Ok((parts, [w, h]))
}

impl Job {
    pub fn new(name: String, what: What, cx: &App) -> Result<Job, String> {
        Job::with(name, what, cx.text_system().clone(), cx.svg_renderer())
    }
    /// 글이 길면 오래 걸리므로 되도록 뒤에서 부른다.
    pub fn with(name: String, mut what: What, ts: Arc<TextSystem>, svg: SvgRenderer) -> Result<Job, String> {
        let (mut parts, mut paper, mut rows, mut keep) = (vec![], [0.0; 2], None, None);
        match &mut what {
            What::Book(s) => (parts, paper) = split(s)?,
            What::Pages(d) => {
                let a4 = PAPERS[0].1.map(|n| n * MM);
                if let Some(p) = &d.plain {
                    if d.text.trim().is_empty() { return Err("인쇄할 내용이 없습니다.".into()) }
                    let on = p.rows().look;
                    let look = if on == Look::default() { Look { nums: p.code, mono: p.code, code: p.code, ..on } } else { on };
                    (rows, paper) = (Some(p.sheets(&d.text, look, a4[0] - TEXT * 2.0)), a4);
                } else if let Some(p) = &d.photo {
                    let [w, h] = p.size();
                    paper = if w > h { [a4[1], a4[0]] } else { a4 };
                } else if let Some(h) = &d.html {
                    let new = Maker::new(ts.clone()).sheets(h)?;
                    keep = Some(std::mem::replace(d, Arc::new(new)));
                }
            }
        }
        Ok(Job { name, what, parts, paper, rows, hand: None, _keep: keep, ts, svg })
    }
    /// 슬라이드를 유인물로 바꾼다. `per`: 한 쪽에 넣을 장 수(3이나 6). 1은 한 장과 그 노트, 0은 그대로.
    pub fn hand(mut self, per: usize) -> Job {
        let What::Pages(d) = &self.what else { return self };
        if per == 0 || !d.deck { return self }
        self.paper = PAPERS[0].1.map(|n| n * MM);
        let (plain, look) = (Plain::new(Default::default(), self.ts.clone()), Look::default());
        let text: Vec<_> = d.talk.iter().enumerate().map(|(i, t)| {
            let s = format!("{}{}{}", i + 1, if t.hidden { " (숨긴 슬라이드)" } else { "" }, if per == 1 && !t.notes.is_empty() { format!("\n{}", t.notes) } else { String::new() });
            let r = plain.sheets(&s, look, self.paper[0] - EDGE[1] * 2.0);
            (s, r)
        }).collect();
        let mut pages = vec![];
        for (i, (_, r)) in text.iter().enumerate().step_by(per) {
            let n = r.count();
            if per > 1 { pages.push((i, 0..0)); continue }
            // 긴 노트는 다음 쪽으로 이어진다.
            let room = |top: f32| ((self.paper[1] - EDGE[0] - top) / look.high()) as usize;
            let mut at = room(EDGE[0] + Self::small(d, i, 1)[1] + 22.0).min(n);
            pages.push((i, 0..at));
            while at < n { let to = (at + room(EDGE[0])).min(n); pages.push((i, at..to)); at = to }
        }
        self.hand = Some(Hand { per, plain, text, pages });
        self
    }
    /// 유인물에서 슬라이드 한 장의 너비와 높이, 배율
    fn small(d: &Doc, i: usize, per: usize) -> [f32; 3] {
        let (p, [w, h]) = (&d.pages[i], match per { 1 => [660.0, 460.0], 3 => [400.0, 290.0], _ => [317.0, 290.0] });
        let k = (w / p.w).min(h / p.h);
        [p.w * k, p.h * k, k]
    }
    fn handout(&self, d: &Doc, h: &Hand, page: usize) -> Vec<Mark> {
        let (mut out, (from, rows)) = (vec![], &h.pages[page]);
        let look = Look::default();
        let id = self.ts.resolve_font(&look.font());
        let up = f32::from(self.ts.ascent(id, gpui::px(look.em()))).abs();
        let write = |i: usize, row: usize, x: f32, y: f32, k: f32, out: &mut Vec<Mark>| { let (s, r) = &h.text[i]; out.extend(h.plain.marks(r, s, row).into_iter().map(|(dx, text, at, _)| Mark::Text(Text { x: x + dx * k, y: y + up * k, size: look.em() * k, color: 0x333333ff, font: look.font(), text, at: at.iter().map(|a| a * k).collect() }))) };
        let put = |i: usize, x: f32, y: f32, out: &mut Vec<Mark>| {
            let [w, t, k] = Self::small(d, i, h.per);
            let mut m = vec![];
            self.page(d, i, &mut m);
            out.push(Mark::Clip(Some([x, y, w, t])));
            out.extend(m.into_iter().map(|m| m.at([x, y], k)));
            out.push(Mark::Clip(None));
            for q in [[x, y, w, 1.0], [x, y + t - 1.0, w, 1.0], [x, y, 1.0, t], [x + w - 1.0, y, 1.0, t]] { out.push(Mark::Fill(q, 0xbbbbbbff)) }
            [w, t]
        };
        let [top, left] = EDGE;
        if h.per == 1 {
            let y = if rows.start == 0 { top + put(*from, left, top, &mut out)[1] + 22.0 } else { top };
            for (n, row) in rows.clone().enumerate() { write(*from, row, left, y + n as f32 * look.high(), 1.0, &mut out) }
            return out;
        }
        let (cols, wide) = if h.per == 6 { (2, (self.paper[0] - left * 2.0 + 26.0) / 2.0) } else { (1, 0.0) };
        let mut y = top;
        for r in (*from..(from + h.per).min(d.pages.len())).collect::<Vec<_>>().chunks(cols) {
            let mut tall: f32 = 0.0;
            for (c, i) in r.iter().enumerate() {
                let x = left + c as f32 * wide;
                let [w, t] = put(*i, x, y, &mut out);
                write(*i, 0, x, y + t + 5.0, 0.85, &mut out);
                // 옆에 받아 적을 줄
                if cols == 1 { for n in 1..=7 { out.push(Mark::Fill([x + w + 26.0, y + t * n as f32 / 7.0 - 1.0, self.paper[0] - left * 2.0 - w - 26.0, 1.0], 0xaaaaaaff)) } }
                tall = tall.max(t);
            }
            y += tall + 46.0;
        }
        out
    }
    /// 텍스트를 한 쪽에 찍는 줄 수
    fn tall(&self, r: &Rows) -> usize { ((self.paper[1] - TEXT * 2.0) / r.look.high()) as usize }
    pub fn count(&self) -> usize { if let Some(h) = &self.hand { return h.pages.len() } match (&self.what, &self.rows) { (_, Some(r)) => r.count().div_ceil(self.tall(r)), (What::Pages(d), _) => d.pages.len(), _ => self.parts.len() } }
    pub fn size(&self, i: usize) -> [f32; 2] { match &self.what { What::Pages(d) if self.paper[0] == 0.0 => [d.pages[i].w, d.pages[i].h], _ => self.paper } }
    fn deck(&self) -> bool { self.hand.is_none() && matches!(&self.what, What::Pages(d) if d.deck) }

    pub fn marks(&self, i: usize) -> Vec<Mark> {
        if let (Some(h), What::Pages(d)) = (&self.hand, &self.what) { return self.handout(d, h, i) }
        let mut out = vec![];
        match &self.what {
            What::Pages(d) => if let (Some(r), Some(p)) = (&self.rows, &d.plain) {
                let (n, look) = (self.tall(r), r.look);
                let id = self.ts.resolve_font(&look.font());
                let m = |v: gpui::Pixels| f32::from(v).abs();
                let (up, down) = (m(self.ts.ascent(id, gpui::px(look.em()))), m(self.ts.descent(id, gpui::px(look.em()))));
                for row in i * n..((i + 1) * n).min(r.count()) {
                    let y = TEXT + (row - i * n) as f32 * look.high() + (look.high() - up - down) / 2.0 + up;
                    out.extend(p.marks(r, &d.text, row).into_iter().map(|(x, text, at, no)| Mark::Text(Text { x: TEXT + x, y, size: look.em(), color: if no { 0x6b7280ff } else { 0xff }, font: look.font(), text, at })));
                }
            } else if let Some(p) = &d.photo {
                let ([w, h], [pw, ph], m) = (p.size(), self.paper, 10.0 * MM);
                let k = ((pw - m * 2.0) / w).min((ph - m * 2.0) / h).min(1.0);
                out.push(Mark::Pic([(pw - w * k) / 2.0, (ph - h * k) / 2.0, w * k, h * k], 0));
            } else { self.page(d, i, &mut out) },
            What::Book(s) => {
                let p = &self.parts[i];
                let [top, _, _, left] = s.page.margin.map(|n| n * 96.0);
                let v = Frame { zoom: p.zoom, scroll: [0.0; 2], sel: [0; 4], ring: [0.0; 4], cross: None, theme: theme("xlsx", false) };
                let mut y = top;
                for rows in [p.head.clone(), p.rows.clone()] {
                    if rows.is_empty() { continue }
                    let (w, h) = ((s.cols.pos(p.cols.end) - s.cols.pos(p.cols.start)) * p.zoom, (s.lines.pos(rows.end) - s.lines.pos(rows.start)) * p.zoom);
                    let pane = Pane { s, v, hits: &[], x: left - s.cols.pos(p.cols.start) * p.zoom, y: y - s.lines.pos(rows.start) * p.zoom, cols: p.cols.clone(), rows, lines: s.page.grid };
                    // 왼쪽과 위의 테두리는 칸 밖에 1px 걸쳐 있다.
                    Pen::paper(&mut out, self.ts.clone()).clip(rect(left - 1.0, y - 1.0, w + 1.0, h + 1.0), |pen| {
                        pane.paint(pen);
                        let (Some(d), Pen::Paper(out, ..)) = (&s.art, pen) else { return };
                        for (i, at) in pane.seen([left, y, left + w, y + h]) {
                            let mut m = vec![];
                            self.page(d, i, &mut m);
                            let (k, [x, y]) = (p.zoom as f32, [at[0] as f32, at[1] as f32]);
                            out.extend(m.into_iter().map(|m| m.at([x, y], k)));
                        }
                    });
                    y += h;
                }
            }
        }
        out
    }

    fn page(&self, d: &Doc, i: usize, out: &mut Vec<Mark>) {
        let mut fonts: HashMap<FontId, Font> = HashMap::new();
        // 슬라이드에서 본문이 아닌 것은 "숨긴 슬라이드" 표시뿐이라 찍지 않는다.
        for s in d.pages[i].slices.iter().filter(|s| s.body || !d.deck) {
            let k = &d.canvases[s.canvas as usize];
            let (sx, sy) = (s.x, s.y - s.zero());
            paper::rects(k, s, false, [sx, sy], 1.0, 4.0, |q, c| out.push(Mark::Fill(q, c)));
            for p in k.pics[s.pics.start as usize..s.pics.end as usize].iter().filter(|p| s.has(p.y + p.h / 2.0)) { out.push(Mark::Pic([sx + p.x, sy + p.y, p.w, p.h], p.src)) }
            paper::rects(k, s, true, [sx, sy], 1.0, 4.0, |q, c| out.push(Mark::Fill(q, c)));
            let all_text = if s.body { &d.text } else { &d.side };
            for l in d.lines(s) {
                let runs = &k.runs[l.runs.start as usize..l.runs.end as usize];
                let all = &k.glyphs[runs.first().map_or(0, |r| r.glyphs.start as usize)..runs.last().map_or(0, |r| r.glyphs.end as usize)];
                for r in runs {
                    let g = &k.glyphs[r.glyphs.start as usize..r.glyphs.end as usize];
                    // 그리지 않는 글자(빈칸, 탭)에서 끊는다.
                    for g in g.split(|g| g.id == crate::page::GAP).filter(|g| !g.is_empty()) {
                        // 이 조각 바로 뒤의 글자가 놓인 자리에서 끝난다.
                        let after = |at: u16| all.iter().map(|n| n.at).filter(|n| *n > at).min().map_or(l.text.end - l.text.start, |n| n as u32) as usize;
                        let last = g.iter().map(|g| g.at).max().unwrap();
                        let end = all.iter().map(|n| n.x).filter(|x| *x > g[g.len() - 1].x).fold(l.w, f32::min);
                        let part: Vec<_> = g.iter().map(|n| (n.at as usize, n.x - g[0].x)).collect();
                        let (text, at) = spell(&part, &all_text[l.text.start as usize..], after(last), end - g[0].x);
                        out.push(Mark::Text(Text { x: sx + l.x + g[0].x, y: sy + l.y + l.base + r.drop, size: r.size, color: r.color, font: fonts.entry(r.font).or_insert_with(|| font_of(&self.ts, r.font)).clone(), text, at }));
                    }
                }
            }
        }
    }

    /// 그림을 `scale`배로 그린다.
    fn pic(&self, src: u32, size: [f32; 2], scale: f32) -> Option<([usize; 2], Arc<gpui::RenderImage>)> {
        let d = match &self.what { What::Pages(d) => d, What::Book(s) => s.art.as_ref()? };
        let n = size.map(|n| (n * scale).round().clamp(1.0, 16000.0) as i32);
        let image = if let Some(p) = &d.pdf { pdf::paint(p, src as usize, [0.0, 0.0, size[0], size[1]], n.map(|n| n as u16), Default::default()).map(Arc::new)? } else if let Some(p) = d.photo.as_ref().filter(|p| !p.svg) {
            let [w, h] = p.size();
            Arc::new(p.draw([0.0, 0.0, w, h], n.map(|n| n as u32), false)?)
        } else {
            let tree = self.svg.parse_svg(d.svg(src).as_bytes()).ok()?;
            self.svg.render_parsed(&tree, gpui::SvgSize::ExactSize(gpui::size(DevicePixels(n[0]), DevicePixels(n[1])))).ok()?
        };
        let s = image.size(0);
        Some(([s.width.0 as usize, s.height.0 as usize], image))
    }

    /// 마지막 그림까지는 한 장의 그림판에 겹쳐 그리고, 그 위에 찍을 것을 남긴다. `scale`은 1/96인치에 놓을 점의 수.
    fn board(&self, i: usize, scale: f32) -> (Option<Board>, Vec<Mark>) {
        let mut marks = self.marks(i);
        let Some(last) = marks.iter().rposition(|m| matches!(m, Mark::Pic(..))) else { return (None, marks) };
        let [w, h] = self.size(i).map(|n| (n * scale).round().max(1.0) as usize);
        let mut b = Board::new(w, h);
        let (mut keep, mut clip) = (vec![], None);
        for m in marks.drain(..=last) {
            match m {
                Mark::Fill([x, y, w, h], c) => {
                    let [l, t, r, e] = clip.map_or([x, y, x + w, y + h], |[a, b, c, d]: [f32; 4]| [x.max(a), y.max(b), (x + w).min(a + c), (y + h).min(b + d)]);
                    if r > l && e > t { b.fill([l, t, r - l, e - t].map(|n| n * scale), c) }
                }
                Mark::Pic([x, y, w, h], src) => if let Some((n, i)) = self.pic(src, [w, h], scale) { b.put(x * scale, y * scale, n, i.as_bytes(0).unwrap_or(&[]), clip.map(|c| c.map(|n| n * scale))) },
                m @ Mark::Clip(c) => { clip = c; keep.push(m) }
                // 글은 늘 그림 위에 놓인다.
                m => keep.push(m),
            }
        }
        keep.extend(marks);
        (Some(b), keep)
    }
}

/// 인쇄 창을 띄우고 찍는다. 그만두면 거짓. 창이 멈추지 않게 따로 만든 스레드에서 부른다.
#[cfg(windows)]
pub fn run(job: &Job, owner: Option<isize>) -> Result<bool, String> { gdi::run(job, owner, None) }
/// 창 없이 PDF 파일로 찍는다.
#[cfg(windows)]
fn save(job: &Job, to: &std::path::Path) -> Result<bool, String> { gdi::run(job, None, Some(to)) }
#[cfg(target_os = "macos")]
pub fn run(job: &Job, _: Option<isize>) -> Result<bool, String> { mac::run(job, None) }
#[cfg(target_os = "macos")]
fn save(job: &Job, to: &std::path::Path) -> Result<bool, String> { mac::run(job, Some(to)) }
#[cfg(not(any(windows, target_os = "macos")))]
fn save(_: &Job, _: &std::path::Path) -> Result<bool, String> { Err("인쇄는 Windows와 맥에서만 됩니다".into()) }
/// `--print 저장할.pdf 문서`: 창 없이 PDF로 찍는다.
pub fn command(to: &str, path: &str, cx: &App) -> Result<bool, String> {
    let what = match load(path, crate::page::Maker::new(cx.text_system().clone()))? { Opened::Book(_, s) => What::Book(Arc::new(s)), Opened::Pages(d) => What::Pages(Arc::new(d)) };
    // GDI는 지금 폴더를 모른다.
    save(&Job::new(crate::view::name_of(path).0, what, cx)?, &std::path::absolute(to).map_err(|e| e.to_string())?)
}
/// 인쇄 창이 위에 떠 있을 창. 화면을 그리는 스레드에서 묻는다.
pub fn owner() -> Option<isize> {
    #[cfg(windows)]
    { Some(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() }.0 as isize) }
    #[cfg(not(windows))]
    { None }
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn run(_: &Job, _: Option<isize>) -> Result<bool, String> { Err("인쇄는 Windows와 맥에서만 됩니다".into()) }

#[cfg(test)]
mod tests {
    use super::*;

    fn job(name: &str, cx: &App) -> Job {
        let ts = Arc::new(TextSystem::new(gpui_platform::bench_text_system()));
        let path = if std::path::Path::new(name).is_absolute() { name.into() } else { format!("{}/../tests/samples/{name}", env!("CARGO_MANIFEST_DIR")) };
        let what = match load(&path, crate::page::Maker::new(ts.clone())).unwrap() { Opened::Book(_, s) => What::Book(Arc::new(s)), Opened::Pages(d) => What::Pages(Arc::new(d)) };
        Job::with(name.into(), what, ts, cx.svg_renderer()).unwrap()
    }
    fn words(m: &[Mark]) -> String { m.iter().filter_map(|m| if let Mark::Text(t) = m { assert_eq!(t.text.chars().count(), t.at.len()); Some(t.text.as_str()) } else { None }).collect::<Vec<_>>().join(" ") }

    #[gpui::test]
    fn every_kind_makes_pages(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            // 보기 모양과 상관없이 글이 빠짐없이 A4에 나뉜다.
            let dir = std::env::temp_dir().join(format!("betterms-paper-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let put = |name: &str, s: String| { let p = dir.join(name); std::fs::write(&p, s).unwrap(); p.display().to_string() };
            let log = put("서버.log", (1..=200).map(|i| format!("{i}번째 줄\t끝\n")).collect());
            let j = job(&log, cx);
            let all: Vec<String> = (0..j.count()).map(|i| words(&j.marks(i))).collect();
            assert!(paper_no(j.size(0)) == Some(9) && all.len() == 5 && all[0].starts_with("1 1번째 줄 끝 2 ") && all[4].ends_with("200번째 줄 끝"), "{all:?}");
            let md = put("안내.md", format!("# 안내\n\n{}", "긴 글이다. ".repeat(4000)));
            let j = job(&md, cx);
            assert!(j.count() > 3 && j.size(0)[1] > j.size(0)[0] && words(&j.marks(0)).starts_with("안내 긴"));
            std::fs::remove_dir_all(dir).unwrap();
            let j = job("보고서.docx", cx);
            assert!(j.count() == 5 && paper_no(j.size(0)) == Some(9));
            let all: Vec<String> = (0..5).map(|i| words(&j.marks(i))).collect();
            assert!(all[0].contains("하반기") && all[0].contains("운영") && all[4].len() > 5, "{all:?}");
            // 머리글과 쪽 번호는 본문의 글이 아니어도 찍는다.
            assert!(all[1].contains("운영 보고") && all[1].contains("2 / 5"), "{}", all[1]);
            let head = words(&job("공문.hwpx", cx).marks(1));
            assert!(head.contains("가람시 도서관 운영 안내"), "{head}");
            let (s, m) = { let j = job("매출.xlsx", cx); (j.size(0), (0..j.count()).map(|i| words(&j.marks(i))).collect::<Vec<_>>()) };
            assert!(s[0] > 500.0 && m[0].contains("지점"), "{s:?} {m:?}");
            // 표 옆의 차트도 찍고, 종이의 여백 밖으로는 나가지 않는다.
            let m = crate::sheet::meta(&crate::sheet::ask("/api/open", serde_json::json!({ "path": format!("{}/../tests/samples/매출.xlsx", env!("CARGO_MANIFEST_DIR")) })).unwrap()).unwrap();
            let ts = Arc::new(TextSystem::new(gpui_platform::bench_text_system()));
            let mut s = Sheet::load(&m, 1, &Default::default()).unwrap();
            s.draw(crate::page::Maker::new(ts.clone()));
            let j = Job::with("분기".into(), What::Book(Arc::new(s)), ts, cx.svg_renderer()).unwrap();
            let (b, _) = j.board(0, 0.5);
            let b = b.unwrap();
            let blue = b.px.chunks(4).filter(|p| p[0] > 150 && p[2] < 110).count();
            assert!(j.marks(0).iter().filter(|m| matches!(m, Mark::Pic(..))).count() == 3 && blue > 200 && b.px[..b.w * 4 * 10].iter().all(|n| *n == 255), "{blue}");
            let j = job("발표.pptx", cx);
            let (b, rest) = j.board(0, 0.5);
            let b = b.unwrap();
            // 유인물: 여섯 장씩 한 쪽에, 노트는 슬라이드 아래에
            let n = j.count();
            let (six, one) = (job("발표.pptx", cx).hand(6), job("발표연습.pptx", cx).hand(1));
            assert!(six.count() == n.div_ceil(6) && paper_no(six.size(0)) == Some(9) && !six.deck(), "{n}");
            assert!(six.marks(0).iter().all(|m| !matches!(m, Mark::Text(t) if t.x > 794.0 || t.y > 1123.0)));
            let What::Pages(d) = &one.what else { panic!() };
            let i = d.talk.iter().position(|t| !t.notes.is_empty()).unwrap();
            let at = one.hand.as_ref().unwrap().pages.iter().position(|p| p.0 == i).unwrap();
            assert!(words(&one.marks(at)).contains(d.talk[i].notes.split_whitespace().next().unwrap()));
            assert!(j.deck() && !words(&rest).trim().is_empty() && !rest.iter().any(|m| matches!(m, Mark::Pic(..))) && b.w * 9 / 16 == b.h && b.px.chunks(4).any(|p| p[..3] != [255; 3]));
        });
    }

    #[test]
    fn places_pages_on_paper() {
        let a4 = [793.7, 1122.5];
        assert_eq!((fit([794.0, 1123.0], a4, false), paper_no([1123.0, 794.0]), paper_no([500.0, 500.0])), ((1.0, [0.0, 0.0]), Some(9), None));
        let (k, at) = fit([1280.0, 720.0], [1122.5, 793.7], true);
        assert!((k - 0.877).abs() < 0.001 && at[0].abs() < 0.01 && (at[1] - 81.1).abs() < 0.2);
        assert_eq!(fit([400.0, 600.0], a4, false).0, 1.0);
    }

    #[test]
    fn sheets_break_between_rows() {
        let csv: String = std::iter::once("이름,값\n".to_string()).chain((1..200).map(|i| format!("줄{i},{i}\n"))).collect();
        let p = std::env::temp_dir().join(format!("betterms-print-{}.csv", std::process::id()));
        std::fs::write(&p, csv).unwrap();
        let m = crate::sheet::meta(&crate::sheet::ask("/api/open", serde_json::json!({ "path": p })).unwrap()).unwrap();
        let mut s = Sheet::load(&m, 0, &Default::default()).unwrap();
        std::fs::remove_file(&p).unwrap();
        s.fixed = [1, 0];
        let (parts, [w, h]) = split(&s).unwrap();
        let high = (h - 96.0) as f64;
        assert!(w < h && parts.len() > 2 && parts[0].head.is_empty() && parts[1].head == (0..1));
        let mut next = 0;
        for p in &parts {
            assert_eq!(p.rows.start, next);
            next = p.rows.end;
            let tall = |r: &Range<u32>| s.lines.pos(r.end) - s.lines.pos(r.start);
            assert!(tall(&p.rows) + tall(&p.head) <= high + 0.1);
        }
        assert_eq!(next, 200);
        s.page.area = vec![[2, 0, 4, 0]];
        assert_eq!(split(&s).unwrap().0.iter().map(|p| (p.rows.clone(), p.cols.clone())).collect::<Vec<_>>(), [(2..5, 0..1)]);
    }
}
