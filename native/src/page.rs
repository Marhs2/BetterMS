//! 엔진이 준 쪽 문서(Word)를 종이에 놓는다. 줄 나누기, 양쪽 맞춤, 표, 쪽 나누기를 스스로 한다.
//!
//! 구역 하나를 끝없이 긴 띠(`Canvas`)에 한 번 놓은 뒤, 글줄이나 그림이 걸리지 않는 자리에서 잘라 쪽마다 보여 줄 조각(`Slice`)을 정한다.

use crate::html::{parse, px as len, settle, tags, Node, Tag};
use crate::sheet::color;
use gpui::{font, px, Font, FontFallbacks, FontId, FontStyle, FontWeight, SharedString, TextRun, TextSystem, WindowTextSystem};
use serde::Deserialize;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use unicode_linebreak::linebreaks;

/// 그리지 않는 글자 (빈칸, 탭, 그림 자리)
pub const GAP: u16 = u16::MAX;

#[derive(Clone, Copy)]
pub struct Glyph { pub id: u16, /** 줄의 글에서 몇 번째 바이트인지 */ pub at: u16, /** 줄 왼쪽에서의 거리 */ pub x: f32 }

pub struct Run { pub font: FontId, pub size: f32, pub color: u32, /** 기준선에서 내린 만큼 */ pub drop: f32, pub emoji: bool, pub glyphs: Range<u32> }

pub struct Line {
    pub x: f32, pub y: f32, pub w: f32, pub h: f32,
    /// 줄 위에서 기준선까지
    pub base: f32,
    pub runs: Range<u32>,
    /// 문서 글에서의 자리
    pub text: Range<u32>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Fill, Dots, Solid, Dashed, Dotted, Double }

#[derive(Clone, Copy)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub color: u32, pub kind: Kind, /** 글상자 안이라 그림 위에 그린다 */ pub over: bool }

pub struct Pic { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub src: u32 }

#[derive(Default)]
pub struct Canvas { pub glyphs: Vec<Glyph>, pub runs: Vec<Run>, pub lines: Vec<Line>, pub rects: Vec<Rect>, pub pics: Vec<Pic> }

/// 띠의 `from`~`to`를 종이의 (x, y)에 놓는다.
pub struct Slice {
    pub canvas: u32, pub from: f32, pub to: f32, pub x: f32, pub y: f32,
    pub lines: Range<u32>, pub rects: Range<u32>, pub pics: Range<u32>,
    /// 본문이라 찾고 고를 수 있다.
    pub body: bool,
}

pub struct Page { pub w: f32, pub h: f32, /** 문서 맨 위에서의 거리 */ pub y: f32, pub slices: Vec<Slice> }

#[derive(Default)]
pub struct Doc {
    pub id: u64,
    pub text: String,
    pub canvases: Vec<Canvas>,
    pub pages: Vec<Page>,
    /// 그림마다 하나씩, 그 자체로 온전한 SVG
    pub pics: Vec<String>,
}

impl Drop for Doc {
    fn drop(&mut self) { betterms::handle("/api/close", format!("{{\"id\":{}}}", self.id).as_bytes()); }
}

// ───────────── 글 모양 ─────────────

#[derive(Clone)]
struct Face { font: Font, id: FontId, up: f32, down: f32 }

#[derive(Clone, PartialEq)]
struct Ink<'a> {
    family: &'a str, size: f32, bold: bool, italic: bool, color: u32, back: u32, under: bool, strike: bool,
    space: f32,
    /// 줄 높이: 글자 크기의 배수이거나 px
    tall: (f32, bool),
    drop: f32,
}

fn named(v: &str) -> Option<u32> {
    color(v).or_else(|| Some(match v {
        "yellow" => 0xffff00ff, "green" => 0x008000ff, "cyan" => 0x00ffffff, "magenta" => 0xff00ffff, "blue" => 0x0000ffff, "red" => 0xff0000ff,
        "black" => 0x000000ff, "white" => 0xffffffff, "olive" => 0x808000ff, "lightgray" => 0xd3d3d3ff, "darkgray" => 0xa9a9a9ff, "darkblue" => 0x00008bff,
        "darkcyan" => 0x008b8bff, "darkgreen" => 0x006400ff, "darkmagenta" => 0x8b008bff, "darkred" => 0x8b0000ff,
        _ => return None,
    }))
}

impl<'a> Ink<'a> {
    fn over(&self, t: &Tag<'a>) -> Ink<'a> {
        let mut o = self.clone();
        if t.name == "sup" { (o.drop, o.size, o.tall) = (o.drop - self.size / 3.0 - 1.0, self.size * 0.833, (0.0, false)) }
        if t.name == "a" { o.under = true }
        for (k, v) in t.css() {
            match k {
                "font-family" => o.family = v,
                "font-size" => o.size = len(v).filter(|s| (0.5..2000.0).contains(s)).unwrap_or(o.size),
                "font-weight" => o.bold = v == "bold" || v.parse::<u32>().is_ok_and(|w| w >= 600),
                "font-style" => o.italic = v == "italic",
                "color" => o.color = named(v).unwrap_or(o.color),
                "background" | "background-color" if t.name != "td" && !t.is("p") => o.back = named(v).unwrap_or(0),
                "text-decoration" => { o.under |= v.contains("underline"); o.strike |= v.contains("line-through") }
                "letter-spacing" => o.space = len(v).unwrap_or(0.0),
                "line-height" => o.tall = (len(v).unwrap_or(1.2), v.ends_with("px")),
                "vertical-align" if v == "super" => o.drop = self.drop - self.size / 3.0 - 1.0,
                "vertical-align" if v == "sub" => o.drop = self.drop + self.size / 5.0 + 1.0,
                _ => {}
            }
        }
        o
    }
    fn height(&self) -> f32 { if self.tall.1 { self.tall.0 } else { self.tall.0 * self.size } }
}

/// 한 줄에 차례로 놓이는 것
#[derive(Clone, Copy, PartialEq)]
enum What { Glyph, Space, Tab, Break, Box(u32) }

#[derive(Clone, Copy)]
struct Unit { what: What, font: FontId, id: u16, emoji: bool, wide: bool, at: u32, adv: f32, ink: u16, /** 이 앞에서 줄을 바꿀 수 있다 */ cut: bool }

#[derive(Default)]
struct Para<'a, 'b> { units: Vec<Unit>, inks: Vec<(Ink<'a>, Face)>, boxes: Vec<&'b Tag<'a>> }

// ───────────── 띠에 놓기 ─────────────

/// 종이를 기준으로 떠 있는 그림. 쪽을 나눈 다음 자리를 정한다.
struct Anchor { canvas: u32, y: f32, x: f32, size: [f32; 2], /** 가로와 세로의 (어디서, 맞춤, 거리) */ at: [(String, String, f32); 2], front: bool }

/// 여러 단으로 놓인 부분
struct Cols { from: f32, to: f32, n: usize, step: f32 }

#[derive(Default)]
struct Flow {
    c: Canvas,
    y: f32,
    /// 앞 문단이 남긴 아래 여백
    gap: f32,
    /// 자를 수 없는 구간과, 되도록 자르지 않는 구간
    hard: Vec<[f32; 2]>,
    soft: Vec<[f32; 2]>,
    /// 표의 줄 경계. 여기 있으면 글 바로 뒤가 아니라 여기서 자른다.
    rows: Vec<f32>,
    turns: Vec<(f32, u8)>,
    /// 쪽마다 되풀이하는 표 제목: 처음, 끝, 표의 끝
    heads: Vec<[f32; 3]>,
    cols: Vec<Cols>,
    /// 다음 것과 떨어지지 않으려는 문단이 시작한 자리
    keep: Option<f32>,
    /// 글이 비켜 가는 그림: 위, 아래, 왼쪽, 오른쪽, 왼쪽에 있는지
    floats: Vec<(f32, f32, f32, f32, bool)>,
    anchors: Vec<Anchor>,
    over: bool,
}

type Mark = [usize; 7];

impl Flow {
    fn atom(&mut self, y: f32, h: f32) {
        self.hard.push([y, y + h]);
        if let Some(k) = self.keep.take() { self.soft.push([k, y + h]) }
    }
    fn mark(&self) -> Mark { [self.c.lines.len(), self.c.rects.len(), self.c.pics.len(), self.hard.len(), self.soft.len(), self.rows.len(), self.anchors.len()] }
    /// `a`와 `b` 사이에 놓은 것을 옮긴다.
    fn shift(&mut self, a: Mark, b: Mark, dx: f32, dy: f32) {
        for l in &mut self.c.lines[a[0]..b[0]] { l.x += dx; l.y += dy }
        for r in &mut self.c.rects[a[1]..b[1]] { r.x += dx; r.y += dy }
        for p in &mut self.c.pics[a[2]..b[2]] { p.x += dx; p.y += dy }
        for i in self.hard[a[3]..b[3]].iter_mut().chain(&mut self.soft[a[4]..b[4]]) { *i = i.map(|y| y + dy) }
        for y in &mut self.rows[a[5]..b[5]] { *y += dy }
        for n in &mut self.anchors[a[6]..b[6]] { n.x += dx; n.y += dy }
    }
    /// 여백을 겹쳐 내려간다.
    fn skip(&mut self, top: f32) {
        let (a, b) = (self.gap, top);
        self.y += a.max(b).max(0.0) + a.min(b).min(0.0);
        self.gap = 0.0;
    }
}

/// 쪽 번호가 들어갈 곳에 적을 말
#[derive(Default)]
struct Numbers { page: u32, label: String, total: String, section: String }

pub struct Maker {
    raw: Arc<TextSystem>,
    ts: WindowTextSystem,
    faces: HashMap<(String, bool, bool), Face>,
    doc: Doc,
    f: Flow,
    numbers: Numbers,
    jobs: usize,
}

fn edge(v: &str) -> Option<(f32, Kind, u32)> {
    let w = len(v.split(' ').next()?)?;
    let kind = if v.contains("dashed") { Kind::Dashed } else if v.contains("dotted") { Kind::Dotted } else if v.contains("double") { Kind::Double } else { Kind::Solid };
    // 브라우저처럼 굵기를 정수로 맞춘다. 줄마다 어긋난 것이 쌓이면 쪽이 달라진다.
    (w > 0.0).then_some((w.floor().max(1.0), kind, color(v).unwrap_or(0x000000ff)))
}

const SIDES: [&str; 4] = ["border-top", "border-right", "border-bottom", "border-left"];

impl Maker {
    pub fn new(ts: Arc<TextSystem>) -> Maker {
        Maker { ts: WindowTextSystem::new(ts.clone()), raw: ts, faces: HashMap::new(), doc: Doc::default(), f: Flow::default(), numbers: Numbers::default(), jobs: 0 }
    }

    /// CSS의 글꼴 목록에서 이 컴퓨터에 있는 첫 글꼴. 나머지는 없는 글자를 채운다.
    fn face(&mut self, k: &Ink) -> Face {
        if let Some(f) = self.faces.get(&(k.family.to_string(), k.bold, k.italic)) { return f.clone() }
        let mut have: Vec<String> = vec![];
        for name in k.family.split(',').map(|n| n.trim().trim_matches(['\'', '"'])).filter(|n| !n.is_empty() && *n != "sans-serif" && *n != "serif") {
            // 엔진이 기호를 유니코드로 바꿔 주었다. 기호 글꼴에는 그 글자가 없어 빈 네모가 나온다.
            if name == "Symbol" || name.starts_with("Wingdings") { continue }
            let f = font(SharedString::from(name.to_string()));
            let id = self.ts.resolve_font(&f);
            if self.ts.get_font_for_id(id).is_some_and(|g| g.family == f.family) { have.push(name.into()) }
        }
        have.push(crate::grid::FONT.into());
        let mut f = font(SharedString::from(have.remove(0)));
        if k.bold { f.weight = FontWeight::BOLD }
        if k.italic { f.style = FontStyle::Italic }
        if !have.is_empty() { f.fallbacks = Some(FontFallbacks::from_fonts(have)) }
        let id = self.ts.resolve_font(&f);
        let m = |p: gpui::Pixels| f32::from(p).abs() / 1000.0;
        let face = Face { id, up: m(self.ts.ascent(id, px(1000.0))), down: m(self.ts.descent(id, px(1000.0))), font: f };
        self.faces.insert((k.family.to_string(), k.bold, k.italic), face.clone());
        face
    }

    // ── 글 모으기 ──

    fn gather<'a, 'b>(&mut self, n: &'b [Node<'a>], ink: &Ink<'a>, p: &mut Para<'a, 'b>) {
        for n in n {
            let t = match n {
                Node::Text(t) => { self.shape(t, ink, p, false); continue }
                Node::Tag(t) => t,
            };
            let i = ink.over(t);
            if t.name == "br" { self.put(What::Break, "\n", &i, p) }
            else if t.is("ts") { self.put(What::Tab, "\t", &i, p) }
            else if t.is("im") {
                p.boxes.push(t);
                self.put(What::Box(p.boxes.len() as u32 - 1), "\u{fffc}", &i, p);
            }
            else if t.is("bu") {
                let from = p.units.len();
                let mut j = i.clone();
                // 번호 상자는 밑줄이나 바탕을 물려받지 않는다.
                j.back = 0;
                for n in &t.kids { if let Node::Text(s) = n { self.shape(s, &j, p, true) } }
                let w: f32 = p.units[from..].iter().map(|u| u.adv).sum();
                if let (Some(min), Some(u)) = (t.px("min-width"), p.units[from..].last_mut()) { u.adv += (min - w).max(0.0) }
            }
            else if t.is("pn") {
                let page = self.numbers.page.saturating_add_signed(t.a("data-add").and_then(|n| n.parse().ok()).unwrap_or(0));
                let own = t.a("data-list").and_then(|l| l.split(['|', ',', ' ']).nth(page.saturating_sub(1) as usize)).filter(|s| !s.is_empty());
                let s = own.map_or_else(|| if page == self.numbers.page { self.numbers.label.clone() } else { page.to_string() }, str::to_string);
                self.shape(&s, &i, p, false);
            }
            else if t.is("np") { let s = self.numbers.total.clone(); self.shape(&s, &i, p, false) }
            else if t.is("sn") { let s = self.numbers.section.clone(); self.shape(&s, &i, p, false) }
            else { self.gather(&t.kids, &i, p) }
        }
    }

    fn ink<'a>(&mut self, i: &Ink<'a>, p: &mut Para<'a, '_>) -> u16 {
        if p.inks.last().is_none_or(|k| k.0 != *i) { let f = self.face(i); p.inks.push((i.clone(), f)) }
        p.inks.len() as u16 - 1
    }

    fn put<'a>(&mut self, what: What, s: &str, i: &Ink<'a>, p: &mut Para<'a, '_>) {
        let ink = self.ink(i, p);
        p.units.push(Unit { what, font: p.inks[ink as usize].1.id, id: GAP, emoji: false, wide: false, at: self.doc.text.len() as u32, adv: 0.0, ink, cut: false });
        self.doc.text += s;
    }

    fn shape<'a>(&mut self, s: &str, i: &Ink<'a>, p: &mut Para<'a, '_>, flat: bool) {
        for part in s.split_inclusive(['\n', '\t']) {
            let word = part.trim_end_matches(['\n', '\t']);
            if !word.is_empty() {
                let ink = self.ink(i, p);
                let f = p.inks[ink as usize].1.font.clone();
                let start = self.doc.text.len();
                self.doc.text += word;
                let run = TextRun { len: word.len(), font: f, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                let line = self.ts.layout_line(word, px(i.size), &[run], None);
                self.jobs += 1;
                let from = p.units.len();
                for r in &line.runs {
                    for g in r.glyphs.iter() {
                        let c = word.get(g.index..).and_then(|w| w.chars().next()).unwrap_or(' ');
                        let blank = c == ' ' || c == '\u{a0}' || c == '\u{3000}';
                        p.units.push(Unit {
                            what: if c == ' ' { What::Space } else { What::Glyph }, font: r.font_id, id: if blank { GAP } else { g.id.0 as u16 }, emoji: g.is_emoji,
                            wide: blank || matches!(c, '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}'), at: (start + g.index) as u32, adv: g.position.x.into(), ink, cut: false,
                        });
                    }
                }
                // 놓인 자리를 나아간 폭으로 바꾼다.
                for k in from..p.units.len() {
                    let next = p.units.get(k + 1).map_or(line.width.into(), |u| u.adv);
                    let more = p.units.get(k + 1).is_none_or(|u| u.at != p.units[k].at);
                    p.units[k].adv = next - p.units[k].adv + if more { i.space } else { 0.0 };
                }
            }
            match part.as_bytes().last() {
                Some(b'\n') => self.put(What::Break, "\n", i, p),
                Some(b'\t') if flat => self.put(What::Glyph, "\t", i, p),
                Some(b'\t') => self.put(What::Tab, "\t", i, p),
                _ => {}
            }
        }
        // 한 번 쓴 글의 모양은 다시 쓰지 않으므로 모아 두지 않는다.
        if self.jobs > 4000 { self.jobs = 0; self.ts = WindowTextSystem::new(self.raw.clone()) }
    }

    // ── 문단 ──

    fn para<'a>(&mut self, t: &Tag<'a>, base: &Ink<'a>, x: f32, w: f32) {
        let m = t.four("margin");
        if t.nil { return }
        let from = self.doc.text.len();
        let ink = base.over(t);
        let mut p = Para::default();
        self.gather(&t.kids, &ink, &mut p);
        // 줄 바꿈으로 끝나면 그 줄 바꿈은 새 줄을 만들지 않는다.
        if p.units.len() > 1 && p.units.last().unwrap().what == What::Break { p.units.pop(); }
        self.doc.text.push('\n');
        let cuts: Vec<u32> = linebreaks(&self.doc.text[from..]).map(|b| (b.0 + from) as u32).collect();
        let mut c = cuts.iter().peekable();
        for u in &mut p.units {
            while c.peek().is_some_and(|c| **c < u.at) { c.next(); }
            u.cut = c.peek().is_some_and(|c| **c == u.at);
        }
        self.f.skip(m[0]);
        let (pad, lines) = (t.four("padding"), SIDES.map(|s| t.get(s).and_then(edge)));
        let b = lines.map(|l| l.map_or(0.0, |l| l.0));
        let (left, top) = (x + m[3], self.f.y);
        let wide = (w - m[1] - m[3]).max(8.0);
        let (x0, inner) = (left + b[3] + pad[3], (wide - b[1] - b[3] - pad[1] - pad[3]).max(8.0));
        let slot = self.f.c.rects.len();
        let back = t.get("background").and_then(named);
        if let Some(color) = back { self.f.c.rects.push(Rect { x: left, y: top, w: wide, h: 0.0, color, kind: Kind::Fill, over: self.f.over }) }
        self.f.y += b[0] + pad[0];

        // 떠 있는 그림은 문단 맨 위에 놓고 글이 비켜 가게 한다.
        let boxes: Vec<&Tag> = p.boxes.clone();
        let mut loose: Vec<&Tag> = vec![];
        p.units.retain(|u| {
            let What::Box(i) = u.what else { return true };
            let b = boxes[i as usize];
            // 크기가 없는 옛 글상자는 문단 뒤에 풀어 놓는다.
            if b.get("width").is_none() { loose.push(b); return false }
            let (bw, bh, bm) = (b.px("width").unwrap_or(0.0), b.px("height").unwrap_or(0.0), b.four("margin"));
            if b.is("anc") { self.anchor(b, x0, top, [bw, bh]); return false }
            let Some(side) = b.get("float").filter(|s| *s != "none") else { return true };
            let y = self.f.y;
            let bx = if side == "left" { x0 + bm[3] } else { x0 + inner - bw - bm[1] };
            self.picture(b, bx, y + bm[0], bw, bh);
            self.f.atom(y, bh + bm[0] + bm[2]);
            self.f.floats.push((y, y + bh + bm[0] + bm[2], bx - bm[3], bx + bw + bm[1], side == "left"));
            false
        });
        self.lines(t, &p, &ink, x0, inner);

        self.f.y += b[2] + pad[2];
        let (y, h) = (self.f.y, self.f.y - top);
        if back.is_some() { self.f.c.rects[slot].h = h }
        // 테두리와 안쪽 여백은 글과 떨어지지 않는다.
        if b[0] + pad[0] > 0.0 { self.f.hard.push([top, top + b[0] + pad[0] + 1.0]) }
        if b[2] + pad[2] > 0.0 { self.f.hard.push([y - b[2] - pad[2] - 1.0, y]) }
        for (i, l) in lines.iter().enumerate() {
            let Some((n, kind, color)) = *l else { continue };
            let r = [[left, top, wide, n], [left + wide - n, top, n, h], [left, y - n, wide, n], [left, top, n, h]][i];
            self.f.c.rects.push(Rect { x: r[0], y: r[1], w: r[2], h: r[3], color, kind, over: self.f.over });
        }
        if t.get("break-inside") == Some("avoid") { self.f.soft.push([top, y]) }
        if t.get("break-after") == Some("avoid") { self.f.keep = Some(top) }
        self.f.gap = m[2];
        for b in loose { self.blocks(&b.kids, base, x, w) }
    }

    fn lines<'a>(&mut self, t: &Tag<'a>, p: &Para<'a, '_>, base: &Ink<'a>, x0: f32, inner: f32) {
        let align = t.get("text-align").unwrap_or("");
        let indent = if t.rest { 0.0 } else { t.px("text-indent").unwrap_or(0.0) };
        let hang = t.a("data-left").and_then(len).unwrap_or(0.0);
        let stops: Vec<(f32, &str, &str)> = t.a("data-tabs").unwrap_or("").split(';').filter_map(|s| {
            let mut s = s.split(',');
            Some((len(s.next()?)?, s.next()?, s.next().unwrap_or("")))
        }).collect();
        // 문단의 첫 글꼴이 빈 줄의 높이를 정한다.
        let strut = p.inks.first().map_or_else(|| self.face(base), |k| k.1.clone());
        let extent = |tall: f32, size: f32, f: &Face| {
            let (a, d) = ((f.up * size).round(), (f.down * size).round());
            let half = (tall - a - d) / 2.0;
            [a + half, d + half]
        };
        let u = &p.units;
        let (first, mut i, mut n) = (self.f.c.lines.len(), 0, 0);
        let mut later = vec![];
        while i < u.len() || n == 0 {
            // 비켜 갈 그림이 있으면 그만큼 좁은 줄을 쓴다. 너무 좁으면 그림 아래로 간다.
            let (mut l, mut r);
            loop {
                (l, r) = (x0, x0 + inner);
                let (y, mut under) = (self.f.y, f32::MAX);
                for f in self.f.floats.iter().filter(|f| f.0 < y + base.height() && f.1 > y + 0.5) {
                    if f.4 { l = l.max(f.3) } else { r = r.min(f.2) }
                    under = under.min(f.1);
                }
                if r - l >= 40.0 || under == f32::MAX { break }
                self.f.y = under;
            }
            let start = if n == 0 { indent } else { 0.0 };
            let room = r - l;
            let (from, mut x, mut last, mut widths) = (i, start, None, Vec::new());
            let end = loop {
                let Some(k) = u.get(i) else { break i };
                if k.cut && i > from { last = Some(i) }
                if k.what == What::Break { i += 1; break i }
                let w = match k.what {
                    What::Tab => {
                        let at = x + hang;
                        let stop = stops.iter().find(|s| s.0 > at + 1.0).copied().unwrap_or((((at / 48.0 + 0.02).floor() + 1.0) * 48.0, "left", ""));
                        let after = || u[i + 1..].iter().take_while(|k| !matches!(k.what, What::Tab | What::Break)).map(|k| k.adv).sum::<f32>();
                        let back = match stop.1 { "right" | "end" => after(), "center" => after() / 2.0, _ => 0.0 };
                        let w = (stop.0.min(inner + hang) - at - back - 0.5).max(4.0);
                        widths.push((i, w, stop.2));
                        w
                    }
                    What::Box(b) => { let b = p.boxes[b as usize]; let m = b.four("margin"); b.px("width").unwrap_or(0.0) + m[1] + m[3] }
                    _ => k.adv,
                };
                let whole = matches!(k.what, What::Box(b) if p.boxes[b as usize].is("tb"));
                if (x + w > room + 0.05 && k.what != What::Space || whole) && i > from {
                    // 낱말이 줄보다 길면 글자에서 자른다.
                    i = if whole { i } else { last.unwrap_or(i) };
                    break i;
                }
                x += w;
                i += 1;
                if whole { break i }
            };
            i = end;
            let hard = end == u.len() || u[end - 1].what == What::Break;
            let seen = u[from..end].iter().rposition(|k| k.what != What::Space && k.what != What::Break).map_or(from, |k| from + k + 1);
            let width = |k: usize| match u[k].what {
                What::Tab => widths.iter().find(|w| w.0 == k).map_or(4.0, |w| w.1),
                What::Box(b) => { let b = p.boxes[b as usize]; let m = b.four("margin"); b.px("width").unwrap_or(0.0) + m[1] + m[3] }
                _ => u[k].adv,
            };
            let used: f32 = (from..seen).map(width).sum();
            let spare = room - start - used;
            // 마지막 탭 뒤의 빈칸만 늘린다. 앞을 늘리면 탭 자리가 어긋난다.
            let loose = u[from..seen].iter().rposition(|k| k.what == What::Tab).map_or(from, |k| from + k + 1);
            let slots = if align == "justify" && !hard && spare > 0.0 { u[loose..seen].iter().take(seen.saturating_sub(loose + 1)).filter(|k| k.wide).count() } else { 0 };
            let more = if slots > 0 { spare / slots as f32 } else { 0.0 };
            let whole = u[from..end].iter().any(|k| matches!(k.what, What::Box(b) if p.boxes[b as usize].is("tb")));
            let shift = match align { _ if whole => spare / 2.0, "center" => spare / 2.0, "right" | "end" => spare, _ => 0.0 };

            // 줄 높이: 글자마다의 줄 높이와 그림을 모두 품는다.
            let mut ext = if whole { [0.0; 2] } else { extent(base.height(), base.size, &strut) };
            let mut tall: f32 = 0.0;
            for k in &u[from..end] {
                let (ink, f) = &p.inks[k.ink as usize];
                if let What::Box(b) = k.what { let b = p.boxes[b as usize]; let m = b.four("margin"); tall = tall.max(b.px("height").unwrap_or(0.0) + m[0] + m[2]); continue }
                let e = extent(ink.height(), ink.size, f);
                ext = [ext[0].max(e[0] - ink.drop), ext[1].max(e[1] + ink.drop)];
            }
            let h = (ext[0] + ext[1]).max(tall);
            let (y, base_y) = (self.f.y, h - ext[1]);
            let left = l + start + shift;

            // 글자와 그림을 놓는다.
            let text = u.get(from).map_or(self.doc.text.len() as u32 - 1, |k| k.at);
            let runs = self.f.c.runs.len() as u32;
            let mut x = 0.0;
            let mut key = None;
            for k in from..end {
                let (g, (ink, _)) = (u[k], &p.inks[u[k].ink as usize]);
                let shown = k < seen;
                let mut w = if shown || g.what == What::Space { width(k) } else { 0.0 };
                if shown && k >= loose && k + 1 < seen && g.wide { w += more }
                match g.what {
                    What::Box(b) => {
                        let b = p.boxes[b as usize];
                        let (m, bw, bh) = (b.four("margin"), b.px("width").unwrap_or(0.0), b.px("height").unwrap_or(0.0));
                        later.push((b, left + x + m[3], y + h - bh - m[2], bw, bh));
                    }
                    What::Tab => if let Some((_, w, lead)) = widths.iter().find(|w| w.0 == k).filter(|w| !w.2.is_empty() && w.2 != "none") {
                        let kind = if matches!(*lead, "dot" | "middleDot") { Kind::Dots } else { Kind::Fill };
                        self.f.c.rects.push(Rect { x: left + x, y: y + base_y - if kind == Kind::Dots { 1.0 } else { -2.0 }, w: *w, h: 1.0, color: ink.color, kind, over: self.f.over });
                    },
                    _ => {}
                }
                let now = (g.font, g.ink, g.emoji);
                let at = self.f.c.glyphs.len() as u32;
                if key != Some(now) {
                    key = Some(now);
                    self.f.c.runs.push(Run { font: g.font, size: ink.size, color: ink.color, drop: ink.drop, emoji: g.emoji, glyphs: at..at });
                }
                self.f.c.glyphs.push(Glyph { id: g.id, at: (g.at - text).min(u16::MAX as u32) as u16, x });
                self.f.c.runs.last_mut().unwrap().glyphs.end = at + 1;
                if shown && w > 0.0 {
                    let (sx, sy) = (left + x, y + base_y + ink.drop);
                    let mut bar = |y: f32, h: f32, color: u32| {
                        // 이어진 밑줄은 하나로 잇는다.
                        if let Some(r) = self.f.c.rects.last_mut().filter(|r| r.y == y && r.h == h && r.color == color && (r.x + r.w - sx).abs() < 0.1) { r.w += w } else { self.f.c.rects.push(Rect { x: sx, y, w, h, color, kind: Kind::Fill, over: self.f.over }) }
                    };
                    let f = &p.inks[g.ink as usize].1;
                    if ink.back & 255 > 0 { bar(sy - f.up * ink.size, (f.up + f.down) * ink.size, ink.back) }
                    // 목차의 점선처럼 탭에는 밑줄을 긋지 않는다. 지금 앱과 같다.
                    if ink.under && g.what != What::Tab { bar(sy + ink.size * 0.11, (ink.size / 16.0).max(1.0), ink.color) }
                    if ink.strike { bar(sy - ink.size * 0.3, (ink.size / 16.0).max(1.0), ink.color) }
                }
                x += w;
            }
            let stop = u.get(end).map_or(self.doc.text.len() as u32 - 1, |k| k.at);
            let c = &mut self.f.c;
            c.lines.push(Line { x: left, y, w: x, h, base: base_y, runs: runs..c.runs.len() as u32, text: text..stop.max(text) });
            self.f.atom(y, h);
            self.f.y += h;
            n += 1;
            if u.is_empty() { break }
        }
        // 문단의 첫 줄이나 끝 줄 하나만 다른 쪽에 두지 않는다.
        if n > 1 {
            let l = &self.f.c.lines[first..];
            let (a, b) = ([l[0].y, l[1].y + l[1].h], [l[n - 2].y, l[n - 1].y + l[n - 1].h]);
            self.f.soft.extend([a, b]);
        }
        // 글상자도 줄을 만든다. 문단의 줄 사이에 끼지 않게 다 놓은 뒤에 그린다.
        for (b, x, y, w, h) in later { self.picture(b, x, y, w, h) }
    }

    // ── 그림과 글상자 ──

    fn svg(&mut self, body: String, x: f32, y: f32, w: f32, h: f32) {
        self.doc.pics.push(body);
        self.f.c.pics.push(Pic { x, y, w, h, src: self.doc.pics.len() as u32 - 1 });
    }

    fn picture<'a>(&mut self, t: &Tag<'a>, x: f32, y: f32, w: f32, h: f32) {
        for k in t.tags() {
            if k.name == "svg" {
                let raw = if k.raw.contains("xmlns=") { k.raw.to_string() } else { k.raw.replacen("<svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"", 1) };
                self.svg(raw, x, y, w, h);
            } else if k.name == "img" {
                let src = k.a("src").unwrap_or("");
                self.svg(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\"><image href=\"{src}\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\"/></svg>"), x, y, w, h);
            } else if k.is("noimg") || k.is("nochart") {
                self.f.c.rects.push(Rect { x, y, w, h, color: 0x88888822, kind: Kind::Fill, over: self.f.over });
            } else if k.is("sp") {
                // shortcut: 돌리거나 뒤집은 도형은 바로 놓는다. 그런 문서가 나오면 SVG에 transform을 입힌다.
                let g = |n: &str| k.px(n).unwrap_or(0.0);
                self.picture(k, x + g("left"), y + g("top"), g("width"), g("height"));
            } else if k.is("tx") {
                let g = |n: &str| k.px(n).unwrap_or(0.0);
                let pad = k.four("padding");
                let (bx, by) = (x + g("left") + pad[3], y + g("top") + pad[0]);
                let (bw, bh) = (w - g("left") - g("right") - pad[1] - pad[3], h - g("top") - g("bottom") - pad[0] - pad[2]);
                let (mark, at) = (self.f.mark(), (self.f.y, self.f.gap, self.f.over, std::mem::take(&mut self.f.floats), self.f.keep.take()));
                (self.f.y, self.f.gap, self.f.over) = (by, 0.0, true);
                self.blocks(&k.kids, &Ink { family: crate::grid::FONT, size: 16.0, bold: false, italic: false, color: 0x000000ff, back: 0, under: false, strike: false, space: 0.0, tall: (1.2, false), drop: 0.0 }, bx, bw.max(8.0));
                let spare = bh - (self.f.y + self.f.gap - by);
                let dy = match k.get("justify-content") { Some("center") => spare / 2.0, Some("flex-end") => spare, _ => 0.0 };
                let end = self.f.mark();
                self.f.shift(mark, end, 0.0, dy);
                // 글상자 안의 줄은 쪽을 나누는 데 끼지 않는다. 그림이 통째로 움직인다.
                self.f.hard.truncate(mark[3]);
                self.f.soft.truncate(mark[4]);
                self.f.rows.truncate(mark[5]);
                (self.f.y, self.f.gap, self.f.over, self.f.floats, self.f.keep) = at;
            } else {
                self.picture(k, x, y, w, h);
            }
        }
    }

    fn anchor(&mut self, t: &Tag, x: f32, y: f32, size: [f32; 2]) {
        let mine = std::mem::take(&mut self.f);
        self.picture(t, 0.0, 0.0, size[0], size[1]);
        let c = std::mem::replace(&mut self.f, mine).c;
        self.doc.canvases.push(c);
        let a = |k: &str| t.a(k).unwrap_or("").to_string();
        let n = |k: &str| t.a(k).and_then(len).unwrap_or(0.0);
        self.f.anchors.push(Anchor { canvas: self.doc.canvases.len() as u32 - 1, y, x, size, at: [(a("data-fx"), a("data-ax"), n("data-x")), (a("data-fy"), a("data-ay"), n("data-y"))], front: t.px("z-index").unwrap_or(0.0) > 0.0 });
    }

    // ── 표 ──

    // shortcut: 세로로 합친 칸이 쪽에 걸치면 글을 한 번만, 합친 높이에 맞춰 놓는다. 지금 앱처럼 쪽마다 맞추려면 나눈 뒤 다시 놓아야 한다.
    fn table<'a>(&mut self, t: &Tag<'a>, base: &Ink<'a>, x: f32, w: f32) {
        self.f.skip(0.0);
        let mut cols: Vec<f32> = t.tags().filter(|k| k.name == "colgroup").flat_map(|g| g.tags()).map(|c| c.px("width").unwrap_or(0.0)).collect();
        let sum: f32 = cols.iter().sum();
        let want = t.get("width").and_then(|v| v.strip_suffix('%').map_or(len(v), |p| p.parse::<f32>().ok().map(|p| w * p / 100.0))).unwrap_or(sum);
        if want > sum && sum > 0.0 { for c in &mut cols { *c *= want / sum } }
        let full = want.max(sum);
        let left = x + match (t.get("margin-left"), t.get("margin-right")) {
            (Some("auto"), Some("auto")) => ((w - full) / 2.0).max(0.0),
            (Some("auto"), _) => w - full,
            (m, _) => m.and_then(len).unwrap_or(0.0),
        };
        let mut rows: Vec<&Tag> = vec![];
        let mut heads = 0;
        for k in t.tags() {
            if k.name == "tr" { rows.push(k) } else if k.name != "colgroup" { rows.extend(k.tags().filter(|r| r.name == "tr")); if k.name == "thead" { heads = rows.len() } }
        }
        // 칸마다 격자에서의 자리를 정한다.
        struct Cell<'b, 'a> { t: &'b Tag<'a>, r: usize, c: usize, rs: usize, cs: usize, line: [Option<(f32, Kind, u32)>; 4] }
        let mut taken: Vec<usize> = vec![0; cols.len()];
        let mut cells: Vec<Cell> = vec![];
        for (r, tr) in rows.iter().enumerate() {
            let mut c = 0;
            for td in tr.tags().filter(|k| k.name == "td") {
                while taken.get(c).is_some_and(|t| *t > r) { c += 1 }
                let n = |k: &str| td.a(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
                let (cs, rs) = (n("colspan").min(1000), n("rowspan").min(rows.len() - r));
                if c + cs > cols.len() { cols.resize(c + cs, 0.0); taken.resize(c + cs, 0) }
                taken[c..c + cs].fill(r + rs);
                cells.push(Cell { t: td, r, c, rs, cs, line: SIDES.map(|s| td.get(s).and_then(edge)) });
                c += cs;
            }
        }
        if cells.is_empty() { return }
        let mut xs = vec![left];
        for c in &cols { xs.push(xs.last().unwrap() + c) }
        // 맞닿은 칸의 테두리는 굵은 쪽이 이긴다. 가로줄과 세로줄: (줄, 칸) → 테두리
        type Edges = HashMap<(usize, usize), (f32, Kind, u32)>;
        let mut lines: [Edges; 2] = Default::default();
        for c in &cells {
            for (i, l) in c.line.iter().enumerate() {
                let Some(l) = l else { continue };
                let (axis, at, span) = match i { 0 => (0, c.r, c.c..c.c + c.cs), 2 => (0, c.r + c.rs, c.c..c.c + c.cs), 3 => (1, c.c, c.r..c.r + c.rs), _ => (1, c.c + c.cs, c.r..c.r + c.rs) };
                for s in span { let e = lines[axis].entry((at, s)).or_insert(*l); if l.0 > e.0 { *e = *l } }
            }
        }
        let half = |axis: usize, at: usize, span: usize| lines[axis].get(&(at, span)).map_or(0.0, |l| l.0 / 2.0);
        let mut ys = vec![self.f.y];
        let (floats, top) = (std::mem::take(&mut self.f.floats), self.f.y);
        // 여러 줄에 걸쳐 아직 끝나지 않은 칸: (칸, 처음 표시, 끝 표시, 필요한 높이, 바탕)
        let mut open: Vec<(usize, Mark, Mark, f32, Option<usize>)> = vec![];
        let mut next = 0;
        for (r, tr) in rows.iter().enumerate() {
            let y = ys[r];
            let mut h = tr.px("height").unwrap_or(0.0);
            let keep = self.f.keep.take();
            while let Some(c) = cells.get(next).filter(|c| c.r == r) {
                let pad = c.t.four("padding");
                let (cx, cw) = (xs[c.c], xs[c.c + c.cs] - xs[c.c]);
                let b = [half(0, c.r, c.c), half(1, c.c + c.cs, c.r), half(0, c.r + c.rs, c.c), half(1, c.c, c.r)];
                let back = c.t.get("background").and_then(named).map(|color| {
                    self.f.c.rects.push(Rect { x: cx, y, w: cw, h: 0.0, color, kind: Kind::Fill, over: self.f.over });
                    self.f.c.rects.len() - 1
                });
                let mark = self.f.mark();
                (self.f.y, self.f.gap) = (y + b[0] + pad[0], 0.0);
                self.blocks(&c.t.kids, base, cx + b[3] + pad[3], (cw - b[1] - b[3] - pad[1] - pad[3]).max(8.0));
                self.f.keep = None;
                self.f.floats.clear();
                let need = self.f.y + self.f.gap.max(0.0) + pad[2] + b[2] - y;
                if self.doc.text.ends_with('\n') { self.doc.text.pop(); }
                self.doc.text.push('\t');
                open.push((next, mark, self.f.mark(), need, back));
                next += 1;
            }
            if self.doc.text.ends_with('\t') { self.doc.text.pop(); }
            self.doc.text.push('\n');
            for o in open.iter().filter(|o| cells[o.0].r + cells[o.0].rs == r + 1) { h = h.max(o.3 - (y - ys[cells[o.0].r])) }
            ys.push(y + h);
            // 이 줄에서 끝나는 칸을 마무리한다.
            open.retain(|&(i, a, b, need, back)| {
                let c = &cells[i];
                if c.r + c.rs != r + 1 { return true }
                let tall = y + h - ys[c.r];
                if let Some(k) = back { self.f.c.rects[k].h = tall }
                let dy = match c.t.get("vertical-align") { Some("middle") => (tall - need) / 2.0, Some("bottom") => tall - need, _ => 0.0 };
                if dy > 0.0 { self.f.shift(a, b, 0.0, dy) }
                false
            });
            self.f.rows.push(y + h);
            if tr.get("break-inside") == Some("avoid") || r < heads { self.f.soft.push([y, y + h]) }
            if let Some(k) = keep { self.f.soft.push([k, y + h]) }
        }
        // 테두리. 이어진 것은 하나로 잇는다.
        for (axis, set) in lines.iter().enumerate() {
            let mut all: Vec<_> = set.iter().collect();
            all.sort_by_key(|e| *e.0);
            let (along, across) = if axis == 0 { (&xs, &ys) } else { (&ys, &xs) };
            let mut last: Option<(usize, usize, (f32, Kind, u32))> = None;
            for (&(at, s), &l) in all {
                let (a, b, y) = (along[s], along[s + 1], across[at]);
                // 모서리까지 덮는다.
                if last == Some((at, s, l)) {
                    let r = self.f.c.rects.last_mut().unwrap();
                    if axis == 0 { r.w = b + l.0 / 2.0 - r.x } else { r.h = b + l.0 / 2.0 - r.y }
                } else {
                    let (o, n) = (l.0 / 2.0, b - a + l.0);
                    self.f.c.rects.push(if axis == 0 { Rect { x: a - o, y: y - o, w: n, h: l.0, color: l.2, kind: l.1, over: self.f.over } } else { Rect { x: y - o, y: a - o, w: l.0, h: n, color: l.2, kind: l.1, over: self.f.over } });
                }
                last = Some((at, s + 1, l));
            }
        }
        if heads > 0 && heads < rows.len() { self.f.heads.push([top, ys[heads], *ys.last().unwrap()]) }
        self.f.rows.push(top);
        self.f.floats = floats;
        (self.f.y, self.f.gap) = (*ys.last().unwrap(), 0.0);
    }

    // ── 여러 문단 ──

    fn blocks<'a>(&mut self, n: &[Node<'a>], base: &Ink<'a>, x: f32, w: f32) {
        for t in tags(n) {
            if t.turn > 0 {
                self.f.turns.push((self.f.y, t.turn));
                (self.f.gap, self.f.keep) = (0.0, None);
            }
            if t.name == "table" { self.table(t, base, x, w) }
            else if t.is("cols") {
                self.f.skip(0.0);
                let gap = t.px("column-gap").unwrap_or(0.0);
                let k = t.get("columns").and_then(|c| c.parse::<usize>().ok()).unwrap_or(1).clamp(1, 8);
                let (from, each) = (self.f.y, (w - gap * (k - 1) as f32) / k as f32);
                self.blocks(&t.kids, base, x, each.max(8.0));
                self.f.skip(0.0);
                self.f.cols.push(Cols { from, to: self.f.y, n: k, step: each + gap });
            }
            else if t.is("notes") {
                self.f.skip(28.0);
                self.f.c.rects.push(Rect { x, y: self.f.y, w, h: 1.0, color: 0x999999ff, kind: Kind::Solid, over: self.f.over });
                self.f.y += 11.0;
                self.blocks(&t.kids, base, x, w);
            }
            else if t.is("note") {
                // 번호와 글이 나란히 놓인다.
                self.f.skip(0.0);
                let (y, mut ink, mut p) = (self.f.y, base.clone(), Para::default());
                ink.size = 12.0;
                let (no, rest): (Vec<Node>, Vec<Node>) = t.tags().map(|k| Node::Tag(k.clone())).partition(|n| matches!(n, Node::Tag(k) if k.name == "sup"));
                self.gather(&no, &ink, &mut p);
                let wide: f32 = p.units.iter().map(|u| u.adv).sum();
                ink.tall = (1.5, false);
                self.lines(&Tag::default(), &p, &ink, x, w);
                self.doc.text.push(' ');
                self.f.y = y;
                self.blocks(&rest, &ink, x + wide + 6.0, w - wide - 6.0);
                self.f.skip(0.0);
            }
            else if t.is("p") || t.name == "p" { self.para(t, base, x, w) }
            else if t.is("im") { self.para(&Tag::of(vec![Node::Tag(t.clone())]), base, x, w) }
            else { self.blocks(&t.kids, base, x, w) }
        }
    }

    fn flow(&mut self, html: &str, w: f32) -> Flow {
        let mut n = parse(html);
        settle(&mut n, false);
        let base = Ink { family: "'맑은 고딕','Malgun Gothic',Pretendard", size: 16.0, bold: false, italic: false, color: 0x000000ff, back: 0, under: false, strike: false, space: 0.0, tall: (1.6, false), drop: 0.0 };
        let mine = std::mem::take(&mut self.f);
        self.blocks(&n, &base, 0.0, w);
        self.f.y += self.f.gap.max(0.0);
        std::mem::replace(&mut self.f, mine)
    }
}

// ───────────── 쪽 나누기 ─────────────

/// 자를 수 있는 자리. `end`에서 끝내고 다음 쪽은 `next`부터 보인다.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cut { end: f32, next: f32, turn: u8, good: bool }

fn merged(mut v: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    v.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut o: Vec<[f32; 2]> = vec![];
    for i in v {
        match o.last_mut() { Some(l) if i[0] < l[1] - 0.02 => l[1] = l[1].max(i[1]), _ => o.push(i) }
    }
    o
}

impl Flow {
    fn cuts(&mut self) -> Vec<Cut> {
        let (hard, soft) = (merged(std::mem::take(&mut self.hard)), merged(std::mem::take(&mut self.soft)));
        self.rows.extend(self.cols.iter().flat_map(|c| [c.from, c.to]));
        self.rows.sort_by(f32::total_cmp);
        let mut o: Vec<Cut> = vec![];
        let mut ends = hard.iter().map(|i| i[0]).skip(1).collect::<Vec<_>>();
        ends.push(self.y);
        for (i, next) in hard.iter().zip(ends) {
            let end = i[1];
            let (a, b) = (self.rows.partition_point(|y| *y < end - 0.02), self.rows.partition_point(|y| *y <= next + 0.02));
            if let Some(t) = self.turns.iter().find(|t| t.0 >= end - 0.02 && t.0 <= next + 0.02) { o.push(Cut { end, next: t.0, turn: t.1, good: true }) }
            else if a < b { o.extend(self.rows[a..b].iter().map(|y| Cut { end: *y, next: *y, turn: 0, good: true })) }
            else { o.push(Cut { end, next, turn: 0, good: true }) }
        }
        for c in &mut o {
            let k = soft.partition_point(|s| s[0] < c.next - 0.05);
            c.good = c.turn > 0 || k == 0 || soft[k - 1][1] <= c.end + 0.05;
        }
        o
    }
}

/// `y`부터 `h` 높이에 담을 만큼. (끝, 다음, 쪽 나누기). 통째로 넘치면 넘치는 대로 준다.
fn step(cuts: &[Cut], y: f32, to: f32, h: f32) -> (f32, f32, u8) {
    let near = cuts.partition_point(|c| c.next <= y + 0.05 || c.end <= y + 0.05);
    let far = cuts.partition_point(|c| c.end <= (y + h + 0.05).min(to + 0.05));
    let open = &cuts[near.min(far)..far];
    if let Some(c) = open.iter().find(|c| c.turn > 0 && c.next < to - 0.05) { return (c.end, c.next, c.turn) }
    if to <= y + h + 0.05 { return (to, to, 0) }
    let c = open.iter().rfind(|c| c.good).or(open.last()).or(cuts.get(near.max(far)));
    c.map_or((to, to, 0), |c| (c.end.min(to), c.next.min(to), c.turn))
}

/// 한 쪽에 놓을 조각: (from, to, x, y)
type Piece = (f32, f32, f32, f32);

fn paginate(f: &mut Flow, height: f32) -> Vec<Vec<Piece>> {
    let cuts = f.cuts();
    let mut pages: Vec<Vec<Piece>> = vec![vec![]];
    let (mut y, mut used) = (0.0, 0.0);
    // 여러 단인 곳과 아닌 곳을 차례로
    let mut parts: Vec<(f32, f32, usize, f32)> = vec![];
    f.cols.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut at = 0.0;
    for c in &f.cols {
        if c.from > at + 0.05 { parts.push((at, c.from, 1, 0.0)) }
        parts.push((c.from, c.to, c.n, c.step));
        at = c.to;
    }
    if f.y > at + 0.05 || parts.is_empty() { parts.push((at, f.y, 1, 0.0)) }
    for (from, to, n, wide) in parts {
        y = f32::max(y, from);
        while y < to - 0.05 {
            let head = f.heads.iter().find(|t| y > t[1] - 0.05 && y < t[2] - 0.05 && used == 0.0 && t[1] - t[0] <= height / 4.0).copied();
            let mut top = used;
            if let Some(t) = head { pages.last_mut().unwrap().push((t[0], t[1], 0.0, 0.0)); top += t[1] - t[0] }
            let room = height - top;
            if n == 1 {
                let (end, next, turn) = step(&cuts, y, to, room);
                if end - y > room + 0.1 && used > 0.0 { pages.push(vec![]); used = 0.0; continue }
                pages.last_mut().unwrap().push((y, end, 0.0, top));
                (y, used) = (next, top + end - y);
                if turn > 0 || y < to - 0.05 { pages.push(vec![]); used = 0.0 }
                continue;
            }
            // 단을 채운다. 마지막 쪽에서는 높이를 고르게 맞춘다.
            let fill = |h: f32| {
                let (mut y, mut o, mut turn) = (y, vec![], 0);
                while o.len() < n && y < to - 0.05 && turn < 2 {
                    let s = step(&cuts, y, to, h);
                    o.push((y, s.0));
                    (y, turn) = (s.1, s.2);
                }
                (o, y, turn)
            };
            let mut got = fill(room);
            if got.1 >= to - 0.05 && got.2 == 0 {
                let (mut lo, mut hi) = (1.0, room);
                for _ in 0..14 {
                    let mid = (lo + hi) / 2.0;
                    let g = fill(mid);
                    if g.1 >= to - 0.05 && g.0.iter().all(|c| c.1 - c.0 <= mid + 0.1) { hi = mid; got = g } else { lo = mid }
                }
            }
            let tall = got.0.iter().map(|c| c.1 - c.0).fold(0.0, f32::max);
            if tall > room + 0.1 && used > 0.0 { pages.push(vec![]); used = 0.0; continue }
            for (i, c) in got.0.iter().enumerate() { pages.last_mut().unwrap().push((c.0, c.1, wide * i as f32, top)) }
            (y, used) = (got.1, top + tall);
            if got.2 == 2 || y < to - 0.05 { pages.push(vec![]); used = 0.0 }
        }
    }
    pages
}

// ───────────── 문서 ─────────────

#[derive(Deserialize)]
struct Section {
    w: f32, h: f32, mt: f32, mb: f32, ml: f32, mr: f32, hd: f32, ft: f32,
    #[serde(default, rename = "titlePg")]
    title: bool,
    #[serde(default)]
    start: Option<f64>,
    #[serde(default)]
    nums: Option<Vec<String>>,
    #[serde(default)]
    hf: HashMap<String, String>,
    html: String,
}

#[derive(Deserialize)]
struct Reply { id: u64, sections: Vec<Section> }

impl Maker {
    /// 띠를 쪽의 (x, y)에 놓고, 떠 있는 그림도 종이에 맞춰 놓는다.
    fn place(&mut self, f: Flow, pieces: &[Vec<Piece>], first: usize, x: f32, y: f32, s: &Section, mt: f32, body: bool) {
        let canvas = self.doc.canvases.len() as u32;
        // 조각마다 그릴 것의 범위를 미리 정해 둔다. 문서 차례와 자리의 차례가 거의 같아 범위가 좁다.
        let span = |from: f32, to: f32, at: &mut dyn Iterator<Item = (f32, f32)>| {
            let (mut a, mut b) = (u32::MAX, 0);
            for (i, (y, h)) in at.enumerate() { if y < to + 1.0 && y + h > from - 1.0 { a = a.min(i as u32); b = i as u32 + 1 } }
            a.min(b)..b
        };
        for (i, page) in pieces.iter().enumerate() {
            for &(from, to, dx, dy) in page {
                let c = &f.c;
                let lines = span(from, to, &mut c.lines.iter().map(|l| (l.y, l.h)));
                let rects = span(from, to, &mut c.rects.iter().map(|l| (l.y, l.h)));
                let pics = span(from, to, &mut c.pics.iter().map(|l| (l.y, l.h)));
                self.doc.pages[first + i].slices.push(Slice { canvas, from, to, x: x + dx, y: y + dy, lines, rects, pics, body });
            }
        }
        for a in f.anchors {
            // 그림이 매인 문단이 있는 쪽
            let find = |p: &Vec<Piece>| p.iter().rfind(|p| a.y >= p.0 - 0.1 && a.y < p.1 + 0.1).copied();
            let Some((i, p)) = pieces.iter().enumerate().find_map(|(i, p)| Some((i, find(p)?))) else { continue };
            let spot = |k: usize, page: f32, m: [f32; 2], own: f32| {
                let (from, align, off) = &a.at[k];
                let (lo, hi) = match from.as_str() { "page" => (0.0, page), "paragraph" | "line" | "column" | "character" => (own, own + s.w - s.ml - s.mr), _ => (m[0], page - m[1]) };
                match align.as_str() { "center" => (lo + hi - a.size[k]) / 2.0, "right" | "bottom" => hi - a.size[k], "left" | "top" => lo, _ => lo + off }
            };
            let at = [spot(0, s.w, [s.ml, s.mr], x + p.2 + if a.at[0].0 == "column" { 0.0 } else { a.x }), spot(1, s.h, [mt, s.mb], y + p.3 + a.y - p.0)];
            let c = &self.doc.canvases[a.canvas as usize];
            let one = Slice { canvas: a.canvas, from: f32::MIN, to: f32::MAX, x: at[0], y: at[1], lines: 0..c.lines.len() as u32, rects: 0..c.rects.len() as u32, pics: 0..c.pics.len() as u32, body };
            let v = &mut self.doc.pages[first + i].slices;
            if a.front { v.push(one) } else { v.insert(0, one) }
        }
        self.doc.canvases.push(f.c);
    }

    fn head(&mut self, html: &str, w: f32) -> Flow {
        // 머리글의 글은 본문을 찾을 때 끼지 않는다.
        let text = std::mem::take(&mut self.doc.text);
        let f = self.flow(html, w);
        self.doc.text = text;
        f
    }

    /// 엔진의 답을 받아 모든 쪽을 놓는다.
    pub fn open(mut self, bytes: Vec<u8>) -> Result<Doc, String> {
        let r: Reply = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        drop(bytes);
        self.doc.id = r.id;
        let mut made = vec![];
        let mut no = 1;
        for s in &r.sections {
            let w = (s.w - s.ml - s.mr).max(20.0);
            let mut tall = [0.0_f32; 2];
            for (k, html) in &s.hf { let h = self.head(html, w).y; let i = k.starts_with("footer") as usize; tall[i] = tall[i].max(h) }
            let top = s.mt.max((s.h * 0.4).min(s.hd + tall[0]));
            let foot = s.mb.max((s.h * 0.4).min(s.ft + tall[1]));
            let mut f = self.flow(&s.html, w);
            let pieces = paginate(&mut f, (s.h - top - foot).floor().max(40.0));
            let first = self.doc.pages.len();
            self.doc.pages.extend(pieces.iter().map(|_| Page { w: s.w, h: s.h, y: 0.0, slices: vec![] }));
            self.place(f, &pieces, first, s.ml, top, s, top, true);
            if let Some(n) = s.start { no = n as u32 }
            made.push((first, pieces.len(), no));
            no += pieces.len() as u32;
        }
        let total = self.doc.pages.len().to_string();
        for (s, (first, count, no)) in r.sections.iter().zip(made) {
            for i in 0..count {
                let page = no + i as u32;
                let kind = if i == 0 && s.title { "first" } else if page % 2 == 0 && ["header-even", "footer-even"].iter().any(|k| s.hf.contains_key(*k)) { "even" } else { "default" };
                for name in ["header", "footer"] {
                    let Some(html) = s.hf.get(&format!("{name}-{kind}")) else { continue };
                    let label = s.nums.as_ref().and_then(|n| n.get(page.saturating_sub(1) as usize)).cloned().unwrap_or(page.to_string());
                    self.numbers = Numbers { page, label, total: total.clone(), section: count.to_string() };
                    // shortcut: 머리글을 쪽마다 다시 놓는다. 수천 쪽에서 느리면 번호가 없는 것은 돌려 쓴다.
                    let f = self.head(html, (s.w - s.ml - s.mr).max(20.0));
                    let (y, h) = (if name == "header" { s.hd } else { s.h - s.ft - f.y }, f.y);
                    self.place(f, &[vec![(0.0, h, 0.0, 0.0)]], first + i, s.ml, y, s, s.mt, false);
                }
            }
        }
        if self.doc.pages.is_empty() { return Err("보여 줄 쪽이 없습니다.".into()) }
        let mut y = crate::paper::TOP;
        for p in &mut self.doc.pages { p.y = y; y += p.h + crate::paper::GAP }
        for c in &mut self.doc.canvases { c.glyphs.shrink_to_fit(); c.lines.shrink_to_fit(); c.runs.shrink_to_fit(); c.rects.shrink_to_fit() }
        Ok(self.doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maker() -> Maker { Maker::new(Arc::new(TextSystem::new(gpui_platform::bench_text_system()))) }

    /// 폭 200, 본문 높이 100인 종이에 놓고 쪽마다의 줄을 (x, y, 폭, 글)로 돌려준다.
    fn set(html: &str) -> (Doc, Vec<Vec<(f32, f32, f32, String)>>) {
        let body = serde_json::json!({ "id": 0, "sections": [{ "w": 240, "h": 140, "mt": 20, "mb": 20, "ml": 20, "mr": 20, "hd": 0, "ft": 0, "html": html }] });
        let d = maker().open(body.to_string().into_bytes()).unwrap();
        let pages = d.pages.iter().map(|p| p.slices.iter().flat_map(|s| {
            d.canvases[s.canvas as usize].lines[s.lines.start as usize..s.lines.end as usize].iter().filter(|l| l.y > s.from - 0.1 && l.y < s.to - 0.01)
                .map(|l| (s.x + l.x, s.y + l.y - s.from, l.w, d.text[l.text.start as usize..l.text.end as usize].trim().to_string()))
        }).collect()).collect();
        (d, pages)
    }

    fn p(css: &str, html: &str) -> String { format!("<div class=\"p\" style=\"margin:0px;line-height:20px;font-size:12px;{css}\">{html}</div>") }

    fn words(page: &[(f32, f32, f32, String)]) -> Vec<&str> { page.iter().map(|l| l.3.as_str()).collect() }

    #[test]
    fn justifies_all_but_the_last_line() {
        let (_, pages) = set(&p("text-align:justify;", "one two three four five six seven eight nine ten eleven twelve"));
        let (last, full) = pages[0].split_last().unwrap();
        // 줄 끝 빈칸은 오른쪽 여백으로 넘친다.
        assert!(!full.is_empty() && full.iter().all(|l| (200.0..204.0).contains(&(l.2 + 0.01))), "{:?}", pages[0]);
        assert!(last.2 < 199.0);
    }

    #[test]
    fn splits_pages_without_lone_lines() {
        // 한 쪽에 다섯 줄이 들어간다. 네 줄 뒤의 세 줄 문단은 한 줄만 남기지 않고 통째로 넘어간다.
        let four: String = ["a", "b", "c", "d"].iter().map(|t| p("", t)).collect();
        let (_, pages) = set(&(four + &p("", "e<br>f<br>g")));
        assert_eq!([words(&pages[0]), words(&pages[1])], [vec!["a", "b", "c", "d"], vec!["e", "f", "g"]]);
        assert_eq!(pages[1][0].1, 20.0);
    }

    #[test]
    fn places_merged_cells() {
        let td = |a: &str, t: &str| format!("<td {a} style=\"padding:0px;\">{}</td>", p("", t));
        let (_, pages) = set(&format!("<table class=\"wt\" style=\"width:200px;\"><colgroup><col style=\"width:50px\"><col style=\"width:100px\"><col style=\"width:50px\"></colgroup><tr>{}{}</tr><tr>{}{}</tr></table>",
            td("rowspan=\"2\"", "a"), td("colspan=\"2\"", "b"), td("", "c"), td("", "d")));
        let at: Vec<_> = pages[0].iter().map(|l| (l.3.as_str(), l.0, l.1)).collect();
        for want in [("a", 20.0, 20.0), ("b", 70.0, 20.0), ("c", 70.0, 40.0), ("d", 170.0, 40.0)] { assert!(at.contains(&want), "{want:?} {at:?}") }
    }

    #[test]
    fn keeps_text_boxes_out_of_the_line() {
        let im = format!("<span class=\"im\" style=\"width:80px;height:40px;\"><div class=\"sp\" style=\"left:0px;top:0px;width:80px;height:40px;\"><div class=\"tx\" style=\"left:0px;top:0px;right:0px;bottom:0px;padding:0px;\">{}</div></div></span>", p("", "in"));
        let (d, pages) = set(&p("", &format!("{im}out")));
        let c = &d.canvases[0];
        let sizes: Vec<_> = c.lines.iter().map(|l| c.runs[l.runs.start as usize..l.runs.end as usize].iter().map(|r| r.glyphs.len()).sum::<usize>()).collect();
        assert_eq!((words(&pages[0]), sizes), (vec!["\u{fffc}out", "in"], vec![4, 2]));
    }

    #[test]
    fn opens_a_real_document() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/보고서.docx");
        let d = maker().open(crate::sheet::ask("/api/open", serde_json::json!({ "path": path })).unwrap()).unwrap();
        assert!(d.pages.len() >= 4 && d.text.contains("하반기 운영 보고서"));
        // 그림은 다른 파일을 부르지 않는, 그 자체로 그려지는 SVG여야 한다.
        assert!(!d.pics.is_empty() && (0..d.pics.len() as u32).all(|i| { let s = d.svg(i); !s.contains("\"/m/") && gpui::SvgRenderer::new(Arc::new(())).render_single_frame(s.as_bytes(), 1.0).is_ok() }));
    }
}
