//! 텍스트: 글을 창 너비에 맞춰 줄로 나누고, 보이는 줄만 그때그때 그린다. 쪽 문서와 달리 글자마다 자리를 남기지 않아 수십만 줄도 가볍다.

use super::{Doc, Flow, Maker, Page, Section};
use crate::grid::{Theme, FONT};
use crate::html::{parse, settle};
use crate::paper::Sight;
use crate::prefs::Tone;
use gpui::{fill, font, point, px, rgba, size, App, Bounds, Font, FontFallbacks, Hsla, Pixels, ShapedLine, SharedString, TextAlign, TextRun, TextSystem, Window, WindowTextSystem};
use std::ops::Range;
use std::sync::{Arc, RwLock};

/// 줄을 바꾸지 않을 때도 이보다 긴 줄은 나눈다. 한 줄짜리 거대한 파일을 통째로 재지 않으려는 것이다.
const LONG: usize = 4000;
const TAB: f32 = 4.0;

/// 보는 모양. `wide`는 종이의 폭(배율 1에서의 px)이다.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Look { pub wrap: bool, pub nums: bool, pub mono: bool, pub code: bool, pub wide: f32 }

/// 화면의 한 줄: 글에서 시작하는 자리와, 파일의 몇 번째 줄인지(0부터)
#[derive(Clone, Copy)]
struct Row { at: u32, line: u32 }

#[derive(Clone, Default)]
pub struct Rows { pub look: Look, rows: Vec<Row>, pub lines: u32, /** 줄 번호를 적는 폭 */ gut: f32, /** 가장 긴 줄의 폭 */ most: f32 }

/// 파일에서 알게 된 것
#[derive(Default, Clone, serde::Deserialize)]
#[serde(default)]
pub struct Facts { pub encoding: String, pub bad: bool, pub size: u64, pub cut: Option<[u64; 2]> }

pub struct Plain {
    rows: RwLock<Arc<Rows>>,
    ts: Arc<TextSystem>,
    pub facts: Facts,
    /// 사람이 읽으려고 쓴 글이 아니다 (코드, 로그, 설정).
    pub code: bool,
    /// 줄을 나눠 정리해 볼 만한 JSON이다.
    pub json: bool,
    pub md: bool,
}

/// Markdown 종이의 폭과 둘레
const SHEET: [f32; 3] = [crate::md::WIDE + 104.0, 52.0, 44.0];

/// 사람이 읽으려고 쓴 글인가. 나머지(코드, 로그, 설정)는 고정폭 글꼴과 줄 번호로 시작한다.
fn prose(name: &str) -> bool { name.rsplit_once('.').is_none_or(|(_, e)| ["txt", "text", "md", "markdown", "srt", "smi"].contains(&e.to_lowercase().as_str())) }

impl Maker {
    /// 텍스트 파일. `raw`가 아니면 Markdown은 읽기 모양으로 놓는다.
    pub fn text(mut self, bytes: Vec<u8>, name: &str, raw: bool) -> Result<Doc, String> {
        #[derive(serde::Deserialize)]
        struct Reply { id: u64, text: String, #[serde(flatten)] facts: Facts }
        let r: Reply = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        drop(bytes);
        self.doc.id = r.id;
        let low = name.to_lowercase();
        let md = (low.ends_with(".md") || low.ends_with(".markdown")) && r.facts.cut.is_none() && r.text.len() < 1_000_000;
        let t = r.text.trim();
        let json = t.starts_with(['{', '[']) && t.ends_with(['}', ']']) && (low.ends_with(".json") || t.bytes().filter(|b| *b == b'\n').count() < 3);
        let p = Plain { json, md, code: !prose(name), ..Plain::new(r.facts, self.raw.clone()) };
        if !md || raw {
            (self.doc.text, self.doc.plain) = (r.text, Some(p));
            return Ok(self.doc);
        }
        // 문서가 있는 폴더 안의 그림만 보인다. 인터넷 그림을 부르면 읽었다는 사실이 밖으로 나간다.
        let html = crate::md::html(&r.text, &|u| {
            if u.starts_with(['/', '\\', '#']) || u.contains(':') || u.contains("..") { return None }
            let at = format!("/m/{}/{}", r.id, u.split(['?', '#']).next()?);
            let b = betterms::handle(&at, b"");
            let [w, h] = super::photo::measure(&b.body, &b.mime).filter(|_| b.status == 200)?;
            Some((at, w, h))
        });
        let [w, x, y] = SHEET;
        let mut n = parse(&html);
        settle(&mut n, false, false);
        let f = self.flow(&n, crate::md::WIDE);
        self.roll(f, w, x, y);
        self.doc.html = Some(html);
        self.finish()
    }

    /// 끝없이 긴 쪽 하나에 놓는다.
    pub(super) fn roll(&mut self, f: Flow, w: f32, x: f32, y: f32) {
        let h = f.y + f.gap + y * 2.0;
        self.doc.roll = true;
        self.doc.pages.push(Page::new(w, h, vec![]));
        self.place(f, &[vec![(f32::MIN, f32::MAX, 0.0, 0.0)]], 0, x, y, &Section { w, h, mt: y, mb: y, ml: x, mr: x, hd: 0.0, ft: 0.0, title: false, start: None, nums: None, hf: Default::default(), edge: [0.0; 4], html: String::new(), pages: None }, y, true);
    }

    /// 읽기 모양을 A4 비율의 쪽으로 나눈다. 찍을 때만 쓴다.
    pub fn sheets(self, html: &str) -> Result<Doc, String> {
        let (w, m) = (crate::md::WIDE + 136.0, 68.0);
        let body = serde_json::json!({ "id": 0, "sections": [{ "w": w, "h": w * 297.0 / 210.0, "mt": m, "mb": m, "ml": m, "mr": m, "hd": 0, "ft": 0, "html": html }] });
        self.open(body.to_string().into_bytes())
    }
}

/// 글자마다의 폭. 글꼴에 물어보는 것은 처음 한 번뿐이다.
struct Widths<'a> { ts: &'a WindowTextSystem, font: Font, size: f32, low: Vec<f32>, more: std::collections::HashMap<char, f32> }

impl Widths<'_> {
    fn of(&mut self, c: char) -> f32 {
        let i = c as usize;
        if let Some(w) = self.low.get(i).filter(|w| !w.is_nan()) { return *w }
        if let Some(w) = self.more.get(&c) { return *w }
        // 앞 글자에 붙는 글자는 혼자 재면 폭이 생긴다.
        let w = if c < ' ' || matches!(c, '\u{300}'..='\u{36f}' | '\u{1160}'..='\u{11ff}' | '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}') { 0.0 } else {
            let s: SharedString = c.to_string().into();
            f32::from(self.ts.layout_line(s.clone(), px(self.size), &[run(s.len(), self.font.clone(), 0)], None).width)
        };
        if i < self.low.len() { self.low[i] = w } else { self.more.insert(c, w); }
        w
    }
}

fn run(len: usize, font: Font, color: u32) -> TextRun { TextRun { len, font, color: Hsla::from(rgba(color)), background_color: None, underline: None, strikethrough: None } }

impl Look {
    pub fn em(&self) -> f32 { if self.mono { 13.5 } else { 14.5 } }
    /// 줄 높이
    pub fn high(&self) -> f32 { if self.mono { 21.6 } else { 25.4 } }
    fn pad(&self) -> [f32; 2] { if self.code { [24.0, 20.0] } else { [52.0, 44.0] } }
    pub fn font(&self) -> Font {
        if !self.mono { return font(FONT) }
        let mut f = font(if cfg!(windows) { "Consolas" } else if crate::cmd::MAC { "Menlo" } else { "DejaVu Sans Mono" });
        f.fallbacks = Some(FontFallbacks::from_fonts(vec![FONT.into(), "Malgun Gothic".into()]));
        f
    }
}

impl Rows {
    pub fn new(text: &str, look: Look, ts: &Arc<TextSystem>) -> Rows {
        let mut r = Rows { look, ..Rows::default() };
        r.lay(text, 0, ts);
        r
    }

    /// 글의 `from`(줄의 처음)부터 뒤를 나눈다. 뒤에 덧붙은 글은 마지막 줄부터만 다시 나눈다.
    fn lay(&mut self, text: &str, from: u32, ts: &Arc<TextSystem>) {
        self.rows.truncate(self.rows.partition_point(|r| r.at < from));
        let no = self.rows.last().map_or(0, |r| r.line + 1);
        let window = WindowTextSystem::new(ts.clone());
        let mut w = Widths { ts: &window, font: self.look.font(), size: self.look.em(), low: vec![f32::NAN; 0x10000], more: Default::default() };
        self.gut = self.gutter(no as usize + text[from as usize..].bytes().filter(|b| *b == b'\n').count() + 1, &mut w);
        self.lines(text, from as usize, text.len(), no, &mut w);
        self.close(text);
    }
    /// 글의 끝에 놓을 빈 줄과 줄 수
    fn close(&mut self, text: &str) {
        // 줄 바꿈으로 끝나면 빈 줄이 하나 더 있다. 글의 끝을 고르거나 찾아갈 자리가 된다.
        if self.rows.is_empty() || text.ends_with('\n') && self.rows.last().is_some_and(|r| (r.at as usize) < text.len()) { let line = self.rows.last().map_or(0, |r| r.line + 1); self.rows.push(Row { at: text.len() as u32, line }) }
        self.lines = self.rows.last().map_or(0, |r| r.line + (r.at < text.len() as u32) as u32).max(1);
    }
    fn gutter(&self, lines: usize, w: &mut Widths) -> f32 { if self.look.nums { lines.to_string().len() as f32 * w.of('0') + 34.0 } else { 0.0 } }

    /// `a`부터 `old`바이트를 `new`바이트로 바꾼 글에 맞춘다. 고친 줄만 다시 나누고 뒤의 줄은 자리만 옮긴다.
    pub fn splice(&mut self, text: &str, a: usize, old: usize, new: usize, ts: &Arc<TextSystem>) {
        let from = text[..a].rfind('\n').map_or(0, |i| i + 1);
        let end = text[a + new..].find('\n').map(|i| a + new + i + 1);
        let i = self.rows.partition_point(|r| (r.at as usize) < from);
        let k = end.map_or(self.rows.len(), |e| self.rows.partition_point(|r| (r.at as usize) < e - new + old));
        let mut tail = self.rows.split_off(k);
        let no = self.rows.get(i).map_or(0, |r| r.line);
        self.rows.truncate(i);
        let window = WindowTextSystem::new(ts.clone());
        let mut w = Widths { ts: &window, font: self.look.font(), size: self.look.em(), low: vec![f32::NAN; 0x10000], more: Default::default() };
        let next = self.lines(text, from, end.unwrap_or(text.len()), no, &mut w);
        if let Some(was) = tail.first().map(|r| r.line) { for r in &mut tail { (r.at, r.line) = ((r.at as usize + new - old) as u32, r.line - was + next) } }
        self.rows.append(&mut tail);
        self.close(text);
        let gut = self.gutter(self.rows.last().map_or(0, |r| r.line as usize) + 1, &mut w);
        // 줄 번호의 자릿수가 바뀌면 글을 놓을 폭도 바뀐다.
        if gut != self.gut { if self.look.wrap { self.rows.clear(); self.lay(text, 0, ts) } else { self.gut = gut } }
    }

    /// `a`부터 `end`까지의 줄들을 나누고 다음 줄의 번호를 준다.
    fn lines(&mut self, text: &str, mut a: usize, end: usize, mut no: u32, w: &mut Widths) -> u32 {
        let wide = if self.look.wrap { (self.look.wide - self.look.pad()[0] * 2.0 - if self.look.nums { self.gut - self.look.pad()[0] } else { 0.0 }).max(80.0) } else { f32::MAX };
        let tab = w.of(' ') * TAB;
        while a < end {
            let e = text[a..].find('\n').map_or(text.len(), |i| a + i);
            self.split(&text[a..e], a, no, wide, tab, w);
            no += 1;
            a = e + 1;
        }
        no
    }

    fn split(&mut self, s: &str, base: usize, line: u32, wide: f32, tab: f32, w: &mut Widths) {
        self.rows.push(Row { at: base as u32, line });
        let mut x = 0.0;
        let step = |x: f32, c: char, w: &mut Widths| if c == '\t' { ((x / tab + 0.01).floor() + 1.0) * tab } else { x + w.of(c) };
        // 거의 모든 줄은 한 줄에 다 들어간다.
        if s.len() <= LONG {
            for c in s.chars() { x = step(x, c, w) }
            if x <= wide { self.most = self.most.max(x); return }
        }
        let mut cuts = unicode_linebreak::linebreaks(s).map(|b| b.0).peekable();
        let (mut from, mut i, mut n, mut cut) = (0, 0, 0, None);
        x = 0.0;
        while let Some(c) = s[i..].chars().next() {
            while cuts.peek().is_some_and(|k| *k <= i) { cut = cuts.next().filter(|k| *k > from).or(cut) }
            let to = step(x, c, w);
            n += 1;
            // 줄 끝의 빈칸은 종이 밖으로 나가도 된다. 앞 글자에 붙는 글자는 따로 떼지 않는다.
            if i > from && (to > wide && !c.is_whitespace() || n > LONG && to > x) {
                let at = cut.take().filter(|_| wide < f32::MAX).unwrap_or(i);
                self.rows.push(Row { at: (base + at) as u32, line });
                self.most = self.most.max(x);
                (from, i, n, x) = (at, at, 0, 0.0);
                continue;
            }
            x = to;
            i += c.len_utf8();
        }
        self.most = self.most.max(x);
    }

    pub fn row(&self, at: u32) -> usize { self.rows.partition_point(|r| r.at <= at).max(1) - 1 }
    pub fn at(&self, row: usize) -> u32 { self.rows[row.min(self.rows.len() - 1)].at }
    pub fn line(&self, row: usize) -> u32 { self.rows[row.min(self.rows.len() - 1)].line }
    /// `line`번째 줄이 시작하는 글의 자리
    pub fn start(&self, line: u32) -> u32 { self.at(self.rows.partition_point(|r| r.line < line)) }
    /// 줄에 보이는 글. 줄 바꿈은 뺀다.
    fn span(&self, text: &str, row: usize) -> Range<usize> {
        let a = self.rows[row].at as usize;
        let e = self.rows.get(row + 1).map_or(text.len(), |r| r.at as usize);
        a..if text[a..e].ends_with('\n') { e - 1 } else { e }
    }
    pub fn size(&self) -> [f64; 2] {
        let (l, [px, py]) = (self.look, self.look.pad());
        let w = if l.wrap { l.wide } else { l.wide.max(self.left() + self.most + px) };
        [w as f64, self.rows.len() as f64 * l.high() as f64 + py as f64 * 2.0]
    }
    fn left(&self) -> f32 { if self.look.nums { self.gut } else { self.look.pad()[0] } }
    /// 종이 위에서의 거리로 줄을 찾는다.
    pub fn over(&self, y: f64) -> usize { (((y - self.look.pad()[1] as f64) / self.look.high() as f64).max(0.0) as usize).min(self.rows.len() - 1) }
    pub fn count(&self) -> usize { self.rows.len() }
    pub fn y(&self, row: usize) -> f64 { self.look.pad()[1] as f64 + row as f64 * self.look.high() as f64 }
}

/// 탭에서 나눈 글의 조각: 줄 왼쪽에서의 거리, 글에서의 자리, 모양을 잡은 글
struct Bit { x: f32, at: usize, line: ShapedLine }

fn bits(ts: &WindowTextSystem, text: &str, span: Range<usize>, look: Look, zoom: f32, color: u32) -> Vec<Bit> {
    let em = px(look.em() * zoom);
    let shape = |s: &str| { let s: SharedString = s.to_string().into(); let r = run(s.len(), look.font(), color); ts.shape_line(s, em, &[r], None) };
    let tab = if text[span.clone()].contains('\t') { f32::from(shape(" ").width()) * TAB } else { 1.0 };
    let (mut x, mut at, mut out) = (0.0, span.start, vec![]);
    for (i, s) in text[span].split('\t').enumerate() {
        if i > 0 { x = ((x / tab + 0.01).floor() + 1.0) * tab; at += 1 }
        let line = shape(s);
        let w = f32::from(line.width());
        out.push(Bit { x, at, line });
        x += w;
        at += s.len();
    }
    out
}

/// 글의 자리가 줄 왼쪽에서 얼마나 떨어졌는지
fn across(bits: &[Bit], at: usize) -> f32 {
    let b = &bits[bits.partition_point(|b| b.at <= at).max(1) - 1];
    b.x + f32::from(b.line.x_for_index((at - b.at.min(at)).min(b.line.len())))
}

impl Plain {
    pub fn new(facts: Facts, ts: Arc<TextSystem>) -> Plain { Plain { rows: RwLock::new(Arc::new(Rows { rows: vec![Row { at: 0, line: 0 }], lines: 1, ..Rows::default() })), ts, facts, code: false, json: false, md: false } }
    pub fn rows(&self) -> Arc<Rows> { self.rows.read().unwrap_or_else(|e| e.into_inner()).clone() }
    pub fn set(&self, r: Rows) { *self.rows.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(r) }
    pub fn ts(&self) -> &Arc<TextSystem> { &self.ts }
    /// 뒤에 글이 붙었다. `was`는 붙기 전의 길이다.
    pub fn grown(&self, text: &str, was: usize) {
        let mut r = self.rows.write().unwrap_or_else(|e| e.into_inner());
        let r = Arc::make_mut(&mut r);
        r.lay(text, text[..was].rfind('\n').map_or(0, |i| i as u32 + 1), &self.ts);
    }
    /// 글의 여러 곳이 바뀌었다: [처음, 있던 길이, 새 길이]. 자리는 바뀌기 전의 글에서 센다.
    pub fn edited(&self, text: &str, l: &[[usize; 3]]) {
        let mut r = self.rows.write().unwrap_or_else(|e| e.into_inner());
        let r = Arc::make_mut(&mut r);
        match l { [[a, old, new]] => r.splice(text, *a, *old, *new, &self.ts), _ => { r.rows.clear(); r.lay(text, 0, &self.ts) } }
    }
    /// 글과 함께 새 문서에 옮긴다.
    pub fn twin(&self) -> Plain { Plain { rows: RwLock::new(self.rows()), ts: self.ts.clone(), facts: self.facts.clone(), ..*self } }
    /// 파일의 끝부분만 읽었다.
    pub fn tail(&self) -> bool { self.facts.cut.is_some_and(|c| c[0] > 0) }

    fn left(&self, r: &Rows, s: Sight) -> f64 { ((s.room[0] - r.size()[0] * s.zoom) / 2.0).max(0.0) - s.scroll[0] }

    /// 화면 자리에서 가장 가까운 글의 자리와, 그것이 이어지는 줄의 끝인지
    pub fn hit(&self, text: &str, s: Sight, p: [f64; 2]) -> (u32, bool) { self.hit_row(text, s, p[0], self.rows().over((p[1] + s.scroll[1]) / s.zoom)) }
    pub fn hit_row(&self, text: &str, s: Sight, x: f64, row: usize) -> (u32, bool) {
        let r = self.rows();
        let span = r.span(text, row);
        let b = bits(&WindowTextSystem::new(self.ts.clone()), text, span.clone(), r.look, s.zoom as f32, 0);
        let x = (x - self.left(&r, s)) as f32 - r.left() * s.zoom as f32;
        let k = &b[b.partition_point(|b| b.x <= x).max(1) - 1];
        let at = (k.at + k.line.closest_index_for_x(px(x - k.x))).min(span.end);
        (at as u32, at > span.start && r.rows.get(row + 1).is_some_and(|n| n.at as usize == at))
    }
    /// 커서가 놓인 줄. `tail`이면 `at`에서 끝나는 줄이다.
    pub fn row(&self, at: u32, tail: bool) -> usize { let r = self.rows(); let i = r.row(at); if tail && i > 0 && r.at(i) == at && r.line(i - 1) == r.line(i) { i - 1 } else { i } }
    /// 커서가 놓이는 화면 자리: 왼쪽, 위, 아래
    pub fn caret(&self, text: &str, s: Sight, at: u32, tail: bool) -> [f64; 3] {
        let (r, row) = (self.rows(), self.row(at, tail));
        let x = r.left() + across(&bits(&WindowTextSystem::new(self.ts.clone()), text, r.span(text, row), r.look, 1.0, 0), at as usize);
        let [y, z] = [r.y(row) - s.scroll[1] / s.zoom, s.zoom];
        let gap = (r.look.high() - r.look.em() * 1.3) as f64 / 2.0;
        [self.left(&r, s) + x as f64 * z, (y + gap) * z, (y + r.look.high() as f64 - gap) * z]
    }

    /// 글의 자리가 종이 왼쪽에서 얼마나 떨어졌는지(배율 1)
    pub fn across(&self, text: &str, at: u32) -> f32 {
        let r = self.rows();
        r.left() + across(&bits(&WindowTextSystem::new(self.ts.clone()), text, r.span(text, r.row(at)), r.look, 1.0, 0), at as usize)
    }

    /// 찍을 때의 모양: 종이에서 둘레를 뺀 폭에 맞춘다.
    pub fn sheets(&self, text: &str, look: Look, wide: f32) -> Rows { Rows::new(text, Look { wide: wide + if look.nums { look.pad()[0] } else { look.pad()[0] * 2.0 }, wrap: true, ..look }, &self.ts) }
    /// 한 줄에 찍을 것: (종이 왼쪽에서의 거리, 글, 글자마다의 자리, 줄 번호인지)
    pub fn marks(&self, r: &Rows, text: &str, row: usize) -> Vec<(f32, String, Vec<f32>, bool)> {
        let ts = WindowTextSystem::new(self.ts.clone());
        let l = r.rows[row];
        let mut out = vec![];
        let x0 = if r.look.nums { r.gut } else { 0.0 };
        if r.look.nums && l.line < r.lines && (row == 0 || r.rows[row - 1].line != l.line) {
            let n = (l.line + 1).to_string();
            let s = bits(&ts, &n, 0..n.len(), r.look, 1.0, 0).remove(0).line;
            let x = r.gut - 20.0 - f32::from(s.width());
            out.push((x, n.clone(), (0..n.len()).map(|i| s.x_for_index(i).into()).collect(), true));
        }
        for b in bits(&ts, text, r.span(text, row), r.look, 1.0, 0) {
            let s = &text[b.at..b.at + b.line.len()];
            if !s.trim().is_empty() { out.push((x0 + b.x, s.into(), s.char_indices().map(|c| b.line.x_for_index(c.0).into()).collect(), false)) }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(&self, text: &str, s: Sight, t: Theme, sel: [u32; 2], hits: &[(u32, u32)], on: usize, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let (r, z) = (self.rows(), s.zoom as f32);
        // 제 종이 색이 없는 파일이라, 흰 종이를 고르면 화면의 밝기를 따른다.
        let (paper, ink, dim) = if t.tone == Tone::White { (t.surface, t.ink, t.ink2) } else { (t.tone.paper(), t.tone.turn(0x1a1f28ff), t.tone.turn(0x6b7280ff)) };
        let dark = t.tone == Tone::Dark || t.tone == Tone::White && t.ink >> 24 > 0x80;
        let (ox, oy, h) = (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.height));
        let area = |x: f32, y: f32, w: f32, h: f32| Bounds { origin: point(px(x), px(y)), size: size(px(w), px(h)) };
        let (left, [pw, ph]) = (ox + self.left(&r, s) as f32, r.size());
        let bottom = ((ph * s.zoom - s.scroll[1]) as f32).max(if r.look.code { h } else { 0.0 }).min(h);
        window.paint_quad(fill(area(left, oy, pw as f32 * z, bottom), rgba(paper)));
        // 아직 줄을 나누지 않았다.
        if r.look.wide == 0.0 { return }
        let ts = window.text_system().clone();
        let (from, to) = (r.over(s.scroll[1] / s.zoom), r.over((s.scroll[1] + s.room[1]) / s.zoom));
        let (high, x0) = (r.look.high() * z, left + r.left() * z);
        let mut k = hits.partition_point(|h| h.1 <= r.at(from));
        for row in from..=to {
            let y = oy + (r.y(row) * s.zoom - s.scroll[1]) as f32;
            let span = r.span(text, row);
            let end = r.rows.get(row + 1).map_or(text.len(), |r| r.at as usize);
            let bits = bits(&ts, text, span.clone(), r.look, z, ink);
            let band = |a: u32, e: u32, color: u32, window: &mut Window| {
                let (p, q) = ((a as usize).clamp(span.start, span.end), (e as usize).clamp(span.start, span.end));
                let (l, q) = (across(&bits, p), across(&bits, q));
                // 줄 바꿈까지 골랐으면 조금 더 칠한다.
                let more = if e as usize > span.end && end > span.end { 5.0 } else { 0.0 };
                window.paint_quad(fill(area(x0 + l, y, q - l + more, high), rgba(color)));
            };
            while hits.get(k).is_some_and(|h| (h.1 as usize) <= span.start) { k += 1 }
            for (i, h) in hits.iter().enumerate().skip(k).take_while(|h| (h.1.0 as usize) < end) { band(h.0, h.1, match (dark, i == on) { (true, true) => 0xb86e00cc, (true, _) => 0x7a5a00cc, (_, true) => 0xffa726cc, _ => 0xffe27acc }, window) }
            if sel[0] < sel[1] && (sel[0] as usize) < end.max(span.start + 1) && sel[1] as usize > span.start { band(sel[0], sel[1], t.accent & !0xff | 0x40, window) }
            for b in &bits { let _ = b.line.paint(point(px(x0 + b.x), px(y)), px(high), TextAlign::Left, None, window, cx); }
        }
        if !r.look.nums { return }
        // 줄 번호는 옆으로 밀어도 제자리에 있다.
        let gut = r.gut * z;
        if s.scroll[0] > 0.0 { window.paint_quad(fill(area(ox, oy, gut - 8.0 * z, h.min(bottom)), rgba(paper))) }
        for row in from..=to {
            if row > 0 && r.rows[row - 1].line == r.rows[row].line || r.rows[row].line >= r.lines { continue }
            let n: SharedString = (r.rows[row].line + 1).to_string().into();
            let l = ts.shape_line(n.clone(), px(r.look.em() * z), &[run(n.len(), r.look.font(), dim)], None);
            let y = oy + (r.y(row) * s.zoom - s.scroll[1]) as f32;
            let _ = l.paint(point(px(left.max(ox) + gut - 20.0 * z) - l.width(), px(y)), px(high), TextAlign::Left, None, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, look: Look) -> (Rows, Vec<String>) {
        let r = Rows::new(text, look, &Arc::new(TextSystem::new(crate::grid::test_text())));
        let l = (0..r.rows.len()).map(|i| text[r.span(text, i)].to_string()).collect();
        (r, l)
    }

    #[test]
    fn wraps_at_words_and_grows() {
        let look = Look { wrap: true, code: true, wide: 48.0 + 140.0, ..Look::default() };
        let text = "짧은 줄\n\n이 줄은 길어서 여러 줄로 나뉘고 낱말 사이에서 바뀐다 그리고 끝난다\n끝";
        let (r, l) = rows(text, look);
        assert_eq!((r.lines, l[0].as_str(), l[1].as_str(), l.last().unwrap().as_str()), (4, "짧은 줄", "", "끝"));
        // 한글은 글자 사이에서도 바뀐다. 빠지거나 겹치는 글자는 없다.
        assert!(l.len() > 5 && l[2..l.len() - 1].concat() == text.split('\n').nth(2).unwrap(), "{l:?}");
        assert_eq!((r.start(3) as usize, r.line(r.row(r.start(2) + 60))), (text.len() - 3, 2));
        // 덧붙은 글은 처음부터 나눈 것과 같다.
        let p = Plain::new(Facts::default(), Arc::new(TextSystem::new(crate::grid::test_text())));
        p.set(r);
        let more = format!("{text}에 이어 쓴다\n새 줄\n");
        p.grown(&more, text.len());
        let (whole, _) = rows(&more, look);
        assert_eq!((p.rows().rows.iter().map(|r| (r.at, r.line)).collect::<Vec<_>>(), p.rows().lines), (whole.rows.iter().map(|r| (r.at, r.line)).collect(), 5));
    }

    #[test]
    fn edits_lay_only_their_lines() {
        let ts = Arc::new(TextSystem::new(crate::grid::test_text()));
        for look in [Look { wrap: true, code: true, nums: true, wide: 48.0 + 140.0, ..Look::default() }, Look { wide: 300.0, ..Look::default() }] {
            let mut text = "가 나 다 라 마 바 사 아 자 차 카 타 파 하 이어지는 긴 줄\n둘\n\n넷 하나 둘 셋 넷 다섯 여섯 일곱 여덟\n".to_string();
            let mut r = Rows::new(&text, look, &ts);
            let mut seed = 7usize;
            for i in 0..400 {
                let mut next = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) % n };
                let at = |n: usize| (n..).find(|i| text.is_char_boundary(*i)).unwrap();
                let (mut a, mut b) = (at(next(text.len() + 1)), at(next(text.len() + 1)));
                if a > b { (a, b) = (b, a) }
                if i % 9 > 0 { b = at((a + next(6)).min(text.len())).max(a) }
                let new = ["", "가", "\n", "나\n\n다", "긴 글을 넣어 줄이 여러 개가 되게 한다", "\n\n\n\n\n\n\n"][next(6)];
                text.replace_range(a..b, new);
                r.splice(&text, a, b - a, new.len(), &ts);
                let whole = Rows::new(&text, look, &ts);
                let of = |r: &Rows| (r.rows.iter().map(|r| (r.at, r.line)).collect::<Vec<_>>(), r.lines, r.gut);
                assert_eq!(of(&r), of(&whole), "{i} {a}..{b} {new:?} {text:?}");
            }
        }
    }

    #[test]
    fn long_lines_and_empty_files() {
        let (r, l) = rows(&"a".repeat(10_000), Look { wide: 300.0, ..Look::default() });
        assert_eq!((r.lines, l.len(), l.concat().len()), (1, 3, 10_000));
        assert_eq!(rows("", Look::default()).1, [""]);
    }

    #[test]
    fn leaves_the_web_screen_out() { assert_eq!(betterms::handle("/app.js", b"").status, 404) }
}
