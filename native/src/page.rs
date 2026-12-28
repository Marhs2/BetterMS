//! 엔진이 준 쪽 문서(Word, 한글)를 종이에 놓는다. 줄 나누기, 양쪽 맞춤, 표, 쪽 나누기를 스스로 한다.
//!
//! 구역 하나를 끝없이 긴 띠(`Canvas`)에 한 번 놓은 뒤, 글줄이나 그림이 걸리지 않는 자리에서 잘라 쪽마다 보여 줄 조각(`Slice`)을 정한다.

use crate::art;
use crate::html::{count, parse, plain as unescape, px as len, settle, tags, Node, Tag};
use crate::sheet::color;
use gpui::{font, px, Font, FontFallbacks, FontId, FontStyle, FontWeight, SharedString, TextRun, TextSystem, WindowTextSystem};
use serde::Deserialize;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use unicode_bidi::Level;
use unicode_linebreak::linebreaks;

mod deck;
pub mod pdf;
pub mod photo;
pub mod plain;
pub mod talk;

/// 그리지 않는 글자 (빈칸, 탭, 그림 자리)
pub const GAP: u16 = u16::MAX;

#[derive(Clone, Copy)]
pub struct Glyph { pub id: u16, /** 줄의 글에서 몇 번째 바이트인지 */ pub at: u16, /** 줄 왼쪽에서의 거리 */ pub x: f32 }

#[derive(Clone)]
pub struct Run { pub font: FontId, pub size: f32, pub color: u32, /** 기준선에서 내린 만큼 */ pub drop: f32, pub emoji: bool, pub glyphs: Range<u32> }

#[derive(Clone)]
pub struct Line {
    pub x: f32, pub y: f32, pub w: f32, pub h: f32,
    /// 줄 위에서 기준선까지
    pub base: f32,
    pub runs: Range<u32>,
    /// 문서 글에서의 자리
    pub text: Range<u32>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Fill, Dots, Solid, Dashed, Dotted, Double, /** 표의 칸이 놓인 자리. 그리지 않는다. `color`가 `Doc::cells`의 번호다. */ Cell }

#[derive(Clone, Copy)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub color: u32, pub kind: Kind, /** 글상자 안이라 그림 위에 그린다 */ pub over: bool }

#[derive(Clone)]
pub struct Pic { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub src: u32 }

#[derive(Clone, Default)]
pub struct Canvas { pub glyphs: Vec<Glyph>, pub runs: Vec<Run>, pub lines: Vec<Line>, pub rects: Vec<Rect>, pub pics: Vec<Pic> }

/// 띠의 `from`~`to`를 종이의 (x, y)에 놓는다.
pub struct Slice {
    pub canvas: u32, pub from: f32, pub to: f32, pub x: f32, pub y: f32,
    pub lines: Range<u32>, pub rects: Range<u32>, pub pics: Range<u32>,
    /// 본문이라 찾고 고를 수 있다.
    pub body: bool,
    /// 발표에서 따로 움직이는 조각의 번호. 0이면 움직이지 않는다.
    pub who: u32,
}

impl Slice {
    /// 띠에서 `y`에 놓이는 높이. 통째로 놓은 것은 끝이 없어 0부터 잰다.
    pub fn zero(&self) -> f32 { if self.from == f32::MIN { 0.0 } else { self.from } }
    pub fn has(&self, y: f32) -> bool { y > self.from && y <= self.to }
}

pub struct Page { pub w: f32, pub h: f32, /** 문서의 가운데에서 왼쪽 끝까지 */ pub x: f32, /** 문서 맨 위에서의 거리 */ pub y: f32, pub slices: Vec<Slice>,
    /** 본문이 놓이는 높이. 그 위와 아래는 머리글과 바닥글의 자리다. */ pub body: [f32; 2], /** 파일에 적힌 여백: 위, 아래, 왼쪽, 오른쪽 */ pub edge: [f32; 4], /** 따르는 머리글: default, first, even */ pub kind: &'static str, /** 첫 쪽이 다른 구역 */ pub title: bool }
impl Page { fn new(w: f32, h: f32, slices: Vec<Slice>) -> Page { Page { w, h, x: -w / 2.0, y: 0.0, slices, body: [0.0, h], edge: [0.0; 4], kind: "default", title: false } } }

/// 글 속의 자리: 몇 번째 문단의 몇 번째 글자 앞인지. 엔진과 같은 말을 쓴다.
pub type Pos = [u32; 2];

/// 고칠 수 있는 글 한 도막: 문서 글에서의 자리, 문단에서의 첫 자리, `Doc::wears`에서의 번호
#[derive(Clone)]
pub struct Seat { pub text: Range<u32>, pub at: Pos, /** 그림처럼 나눌 수 없는 것이 차지하는 자리 수 */ pub solid: Option<u32>, pub wear: u32 }

/// 글자의 서식. 크기는 포인트다.
#[derive(Clone, PartialEq, Debug)]
pub struct Wear { pub font: String, pub size: f32, pub bold: bool, pub italic: bool, pub under: bool, pub strike: bool, pub color: u32, pub back: u32, /** 위 첨자 1, 아래 첨자 -1 */ pub up: i8 }

/// 고칠 수 있는 문단: 번호, 스타일의 이름, 목록의 종류(`bullet`, `number`), 맞춤, 몇 번째 표의 칸 안인지(밖이면 0)
#[derive(Clone, PartialEq, Debug)]
pub struct Spot { pub para: u32, pub style: String, pub list: String, pub align: String, pub cell: u32 }

/// 표의 칸: 어느 표인지, 격자에서의 처음과 끝의 다음, 글에서의 자리
pub struct Cell { pub table: u32, pub at: [usize; 2], pub end: [usize; 2], pub text: Range<u32> }

/// 슬라이드에 바로 놓인 도형. 묶음은 하나로 친다.
pub struct Frame {
    pub page: usize,
    /// 엔진이 부르는 번호
    pub n: u32,
    /// 돌리기 전의 [왼쪽, 위, 폭, 높이]와, 상자 안의 자리를 쪽의 자리로 바꾸는 셈
    pub at: [f32; 4],
    pub turn: [f32; 6],
    /// 글이 없을 때 보일 말
    pub ask: String,
    /// 문서의 글에서 차지하는 자리와, 첫 문단과 끝 문단의 번호
    pub text: Range<u32>,
    pub paras: Option<Pos>,
    /// 글 말고도 그린 것이 있다. 비치는 글상자는 뒤에 있는 것에 누르기를 내준다.
    pub solid: bool,
    /// 그림이라 비율을 지키며 키운다.
    pub photo: bool,
    /// 파일에 적힌 종류: `sp`, `grpSp`, `graphicFrame` 따위
    pub kind: String,
    /// 애니메이션이 가리키는 번호. 움직이지 않으면 비었다.
    pub who: String,
}

/// 글자처럼 놓인 그림
pub struct Still {
    /// 글에서의 자리
    pub at: u32,
    /// 글자 자리의 왼쪽과 줄 바닥에서 떨어진 만큼, 폭과 높이
    pub seat: [f32; 4],
    /// 엔진에서의 주소. 차트처럼 파일이 아니면 없다.
    pub src: Option<String>,
}

/// 문서를 보는 방식: 바뀐 곳과 메모를 보일지, 쪽 없이 한 줄기로 읽을지, 두 쪽씩 놓을지
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Way { pub marks: bool, pub read: bool, pub two: bool, /** 고치고 있는 머리글: (쪽, 바닥글인지) */ pub band: Option<(u32, bool)> }

/// 쪽에 놓인 머리글이나 바닥글과 그 문단들
pub struct Band { pub page: u32, pub foot: bool, pub paras: [u32; 2] }

/// 링크가 가리키는 곳
#[derive(Clone, PartialEq, Debug)]
pub enum Goal { Url(String), Id(String), /** 쪽과 쪽 안의 높이 */ At(u32, f32), /** 슬라이드의 이름이나 next, prev, first, last, back, end */ Show(String), /** 슬라이드에 든 영상과 소리 */ Play(Arc<Film>), /** 여기서 틀 수 없는 것: 다른 앱으로 연다 */ App }

/// 영상이나 소리: 엔진에서의 주소와, 몇 번째 슬라이드의 `Talk::hot` 몇 번째인지
#[derive(PartialEq, Debug)]
pub struct Film { pub src: String, pub sound: bool, pub key: (usize, usize) }

/// 글의 한 부분에 붙은 것. 바뀐 곳과 메모는 그 번호다.
pub enum Pin { Link(Goal), Id(String), Note(String), Head(u8), Edit(u32), Memo(u32) }

/// 차례에 적을 제목
pub struct Head { pub page: u32, /** 쪽 안의 높이 */ pub y: f32, pub level: u8, pub text: String }

/// 메모 하나. 때는 적은 사람의 시각 그대로다.
#[derive(Deserialize)]
pub struct Memo { /** 고칠 때 부를 번호. 없으면 고칠 수 없다. */ #[serde(default)] pub id: Option<String>, #[serde(default)] pub who: usize, #[serde(default)] pub at: Option<String>, pub text: String, #[serde(default)] pub done: bool, #[serde(default)] pub replies: Vec<Memo> }

/// 바뀐 곳은 [종류, 사람, 때]
#[derive(Deserialize)]
pub struct Review { pub people: Vec<String>, pub changes: Vec<(String, usize, Option<String>)>, pub memos: Vec<Memo> }

/// 사람마다의 색
pub const WHO: [u32; 6] = [0x8f1d17ff, 0x164797ff, 0x085432ff, 0x642aa8ff, 0x793a00ff, 0x094f59ff];
/// 읽기 화면에서 글의 폭과 둘레
const READ: [f32; 3] = [640.0, 56.0, 40.0];

#[derive(Default)]
pub struct Doc {
    pub id: u64,
    pub text: String,
    /// 머리글과 바닥글의 글. 찾거나 고를 수 없고 인쇄할 때만 쓴다.
    pub side: String,
    pub canvases: Vec<Canvas>,
    pub pages: Vec<Page>,
    pub stills: Vec<Still>,
    /// 그림마다 하나씩, 그 자체로 온전한 SVG
    pub pics: Vec<String>,
    /// 슬라이드라 한 장씩 넘겨 본다.
    pub deck: bool,
    /// PDF라 쪽을 통째로 그림으로 그린다. 그림 번호가 쪽 번호다.
    pub pdf: Option<Arc<hayro::hayro_syntax::Pdf>>,
    /// 그림 파일. 쪽은 하나뿐이다.
    pub photo: Option<photo::Photo>,
    /// 텍스트. 쪽이 없고 글만 있다.
    pub plain: Option<plain::Plain>,
    /// Markdown을 바꾼 HTML. 끝없이 긴 쪽 하나에 놓았다.
    pub html: Option<String>,
    /// 끝없이 긴 쪽 하나에 놓았다.
    pub roll: bool,
    pub pins: Vec<(Range<u32>, Pin)>,
    /// 문단마다 [번호, 글에서의 자리]
    pub paras: Vec<[u32; 2]>,
    pub heads: Vec<Head>,
    /// PDF에서 링크가 놓인 자리: 쪽, 쪽 안의 [왼쪽, 위, 오른쪽, 아래]
    pub areas: Vec<(u32, [f32; 4], Goal)>,
    /// PDF의 메모와 표시, 서명한 PDF인지
    pub marks: Vec<pdf::ink::Mark>,
    pub signed: bool,
    pub review: Option<Review>,
    /// 고치는 것을 변경 내용으로 기록하는 문서
    pub track: bool,
    /// 슬라이드마다 하나씩
    pub talk: Vec<talk::Talk>,
    /// 슬라이드를 묶은 이름과 그 첫 슬라이드
    pub parts: Vec<(String, usize)>,
    /// 문서에 나오는 차례대로 놓은 메모의 번호
    pub order: Vec<u32>,
    /// 고칠 수 있는 문서에만 있다.
    pub seats: Vec<Seat>,
    pub wears: Vec<Wear>,
    pub spots: Vec<Spot>,
    pub cells: Vec<Cell>,
    pub bands: Vec<Band>,
    /// 고치고 있는 머리글의 문단들과 글. 이것만 본문처럼 고를 수 있다.
    pub band: Option<([u32; 2], Range<u32>)>,
    /// 도형을 놓인 차례대로
    pub frames: Vec<Frame>,
    /// 고칠 수 있는 슬라이드의 레이아웃 이름들
    pub layouts: Option<Vec<String>>,
    /// 고를 수 있는 문단 스타일. 한글 문서는 저마다 다르다.
    pub styles: Vec<String>,
    /// 엔진이 열어 둔 문서. 고칠 때마다 새로 놓은 것들이 함께 쥔다.
    pub open: Option<Arc<crate::sheet::Open>>,
}

impl Doc {
    /// 글의 `at`이 문서의 어디인지. 고칠 수 없는 곳이면 같은 문단에서 가장 가까운 자리다.
    pub fn pos(&self, at: u32) -> Option<Pos> {
        // 텍스트는 글 전체가 문단 하나이고 바이트로 센다.
        if self.plain.is_some() { return Some([0, at]) }
        // 두 도막 사이는 앞 도막의 끝이다.
        if let Some(s) = self.seats.iter().filter(|s| s.text.start <= at && at <= s.text.end).min_by_key(|s| (s.text.start == at, s.text.len())) {
            let n = match s.solid { Some(n) => if at > s.text.start { n } else { 0 }, None => self.text[s.text.start as usize..at as usize].chars().count() as u32 };
            return Some([s.at[0], s.at[1] + n]);
        }
        let one = |a: u32, b: u32| !self.text[a as usize..b as usize].contains('\n');
        self.seats.iter().filter(|s| s.text.start > at).min_by_key(|s| s.text.start).filter(|s| one(at, s.text.start)).map(|s| s.at)
            .or_else(|| self.seats.iter().filter(|s| s.text.end < at).max_by_key(|s| s.text.end).filter(|s| one(s.text.end, at)).map(|s| [s.at[0], s.at[1] + self.seat_len(s)]))
    }
    /// 글의 도막들이 문단의 어디부터 어디까지인지 [문단, 처음, 끝]. 고칠 수 없는 것이 끼어 있으면 없다.
    pub fn spans(&self, l: &[(u32, u32)]) -> Vec<Option<[u32; 3]>> {
        let mut seats: Vec<&Seat> = self.seats.iter().filter(|s| s.solid.is_none() && !s.text.is_empty()).collect();
        seats.sort_by_key(|s| s.text.start);
        let far = |s: &Seat, at: u32| [s.at[0], s.at[1] + self.text[s.text.start as usize..at as usize].chars().count() as u32];
        l.iter().map(|&(a, b)| {
            let i = seats.partition_point(|s| s.text.end <= a);
            let (from, mut at) = (far(seats.get(i).filter(|s| s.text.start <= a)?, a), a);
            // 사이가 비거나 자리가 건너뛰면 보이지 않는 것이 있다.
            for s in &seats[i..] {
                let end = far(s, s.text.end.min(b));
                if s.text.start > at || end[0] != from[0] || end[1] - from[1] != self.text[a as usize..s.text.end.min(b) as usize].chars().count() as u32 { return None }
                at = s.text.end;
                if at >= b { return Some([from[0], from[1], end[1]]) }
            }
            None
        }).collect()
    }
    fn seat_len(&self, s: &Seat) -> u32 { s.solid.unwrap_or_else(|| self.text[s.text.start as usize..s.text.end as usize].chars().count() as u32) }
    /// 문서의 자리가 글의 어디인지. 보이지 않는 자리는 바로 앞의 글 뒤다.
    pub fn byte(&self, [para, off]: Pos) -> Option<u32> {
        if self.plain.is_some() { return Some(off.min(self.text.len() as u32)) }
        let own = || self.seats.iter().filter(|s| s.at[0] == para);
        let next = own().filter(|s| s.at[1] == off).min_by_key(|s| s.text.start);
        let Some(s) = own().filter(|s| s.at[1] < off).max_by_key(|s| s.at[1]) else { return next.or_else(|| own().min_by_key(|s| s.at[1])).map(|s| s.text.start) };
        let n = off - s.at[1];
        Some(match (s.solid, next) {
            // 쪽 나누기 뒤는 다음 쪽이다.
            (Some(_), Some(k)) => k.text.start,
            (Some(k), _) => if n >= k { s.text.end } else { s.text.start },
            _ => { let t = &self.text[s.text.start as usize..s.text.end as usize]; s.text.start + t.char_indices().nth(n as usize).map_or(t.len(), |c| c.0) as u32 }
        })
    }
    /// 문단의 글자마다 (차지하는 자리, 글자). 나눌 수 없는 것은 `\u{fffc}` 하나다.
    pub fn units(&self, para: u32) -> Vec<(Range<u32>, char)> {
        let mut l: Vec<_> = self.seats.iter().filter(|s| s.at[0] == para).flat_map(|s| {
            let o = s.at[1];
            match s.solid { Some(n) => vec![(o..o + n, '\u{fffc}')], None => self.text[s.text.start as usize..s.text.end as usize].chars().enumerate().map(|(i, c)| (o + i as u32..o + i as u32 + 1, c)).collect() }
        }).collect();
        l.sort_by_key(|u| u.0.start);
        l
    }
    /// 글의 `a`부터 `b`까지에 입힌 서식들. 고른 것이 없으면 커서 앞 글자의 것이다.
    pub fn worn(&self, a: u32, b: u32) -> Vec<&Wear> {
        let mut l: Vec<u32> = self.seats.iter().filter(|s| if a < b { s.text.start < b && a < s.text.end } else { s.text.start < a && a <= s.text.end }).map(|s| s.wear).collect();
        if l.is_empty() { l.extend(self.seats.iter().filter(|s| s.text.start >= a).min_by_key(|s| s.text.start).map(|s| s.wear)) }
        l.sort_unstable();
        l.dedup();
        l.into_iter().filter_map(|i| self.wears.get(i as usize)).collect()
    }
}

// ───────────── 글 모양 ─────────────

#[derive(Clone)]
struct Face { font: Font, id: FontId, up: f32, down: f32, /** 한글처럼 빈칸이 글자 크기의 절반이다 */ half: bool }

#[derive(Clone, PartialEq)]
struct Ink<'a> {
    family: &'a str, size: f32, bold: bool, italic: bool, color: u32, back: u32, under: bool, strike: bool,
    space: f32,
    /// 빈칸에만 더하는 폭
    word: f32,
    /// 줄 높이: 글자 크기의 배수이거나 px
    tall: (f32, bool),
    drop: f32,
    /// 줄 높이에 들지 않게 내린 만큼
    rise: f32,
    over: bool,
    /// 밑줄의 모양과 색
    deco: Option<(Kind, u32)>,
    caps: Caps,
    /// 바꾼 사람의 색. 글에 적힌 색보다 앞선다.
    who: Option<u32>,
}

/// 소문자를 대문자로 바꾸어 보이는 방식
#[derive(Clone, Copy, PartialEq)]
enum Caps { No, All, Small }

const PLAIN: Ink = Ink { family: crate::grid::FONT, size: 16.0, bold: false, italic: false, color: 0x000000ff, back: 0, under: false, strike: false, space: 0.0, word: 0.0, tall: (1.2, false), drop: 0.0, rise: 0.0, over: false, deco: None, caps: Caps::No, who: None };

const BASE: Ink = Ink { family: "'맑은 고딕','Malgun Gothic',Pretendard", tall: (1.6, false), ..PLAIN };

fn named(v: &str) -> Option<u32> {
    color(v).or_else(|| Some(match v {
        "yellow" => 0xffff00ff, "green" => 0x008000ff, "cyan" => 0x00ffffff, "magenta" => 0xff00ffff, "blue" => 0x0000ffff, "red" => 0xff0000ff,
        "black" => 0x000000ff, "white" => 0xffffffff, "olive" => 0x808000ff, "lightgray" => 0xd3d3d3ff, "darkgray" => 0xa9a9a9ff, "darkblue" => 0x00008bff,
        "darkcyan" => 0x008b8bff, "darkgreen" => 0x006400ff, "darkmagenta" => 0x8b008bff, "darkred" => 0x8b0000ff,
        _ => return None,
    }))
}

/// 오른쪽에서 왼쪽으로 쓰는 글자나 방향을 바꾸는 표시가 있는지
fn turns(s: &str) -> bool { s.contains(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{200f}' | '\u{202b}' | '\u{202e}' | '\u{2067}' | '\u{fb1d}'..='\u{fefc}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}')) }

impl<'a> Ink<'a> {
    fn over(&self, t: &Tag<'a>) -> Ink<'a> {
        let mut o = self.clone();
        if t.name == "sup" { (o.drop, o.size) = (o.drop - self.size / 3.0 - 1.0, self.size * 0.833); if !self.family.starts_with("hwp") { o.tall = (0.0, false) } }
        if t.name == "a" { o.under = true }
        if t.name == "s" { o.strike = true }
        let em = |v: &str, size: f32| match (v.strip_suffix("em"), v.strip_suffix('%')) { (Some(n), _) => len(n).map(|n| n * size), (_, Some(n)) => len(n).map(|n| n * size / 100.0), _ => len(v) };
        let (mut space, mut word, mut rise) = (None, None, None);
        for (k, v) in t.css() {
            match k {
                "font-family" => o.family = v,
                "font-size" => o.size = em(v, self.size).filter(|s| (0.5..2000.0).contains(s)).unwrap_or(o.size),
                "font-weight" => o.bold = v == "bold" || v.parse::<u32>().is_ok_and(|w| w >= 600),
                "font-style" => o.italic = v == "italic",
                "color" => o.color = named(v).unwrap_or(o.color),
                "background" | "background-color" if t.name != "td" && !t.is("p") => o.back = named(v).unwrap_or(0),
                "text-decoration" => {
                    o.under |= v.contains("underline");
                    o.over |= v.contains("overline");
                    o.strike |= v.contains("line-through");
                    let kind = if v.contains("dashed") { Kind::Dashed } else if v.contains("dotted") { Kind::Dotted } else if v.contains("double") { Kind::Double } else { Kind::Fill };
                    if let Some(c) = color(v) { o.deco = Some((kind, c)) }
                }
                "text-transform" => o.caps = if v == "uppercase" { Caps::All } else { Caps::No },
                "font-variant-caps" => o.caps = if v == "small-caps" { Caps::Small } else { Caps::No },
                "letter-spacing" => space = Some(v),
                "word-spacing" => word = Some(v),
                "top" if t.get("position") == Some("relative") => rise = Some(v),
                // shortcut: 외곽선 글자는 선의 색으로 채워 그린다. 글자를 선으로만 그리는 길이 GPUI에 없다.
                "-webkit-text-stroke" => o.color = color(v).unwrap_or(o.color),
                "line-height" => o.tall = (len(v).unwrap_or(1.2), v.ends_with("px")),
                "vertical-align" if v == "super" => o.drop = self.drop - self.size / 3.0 - 1.0,
                "vertical-align" if v == "sub" => o.drop = self.drop + self.size / 5.0 + 1.0,
                _ => {}
            }
        }
        if let Some(v) = space { o.space = em(v, o.size).unwrap_or(0.0) }
        if let Some(v) = word { o.word = em(v, o.size).unwrap_or(0.0) }
        if let Some(v) = rise { o.rise += em(v, o.size).unwrap_or(0.0) }
        if let Some(c) = o.who { o.color = c }
        o
    }
    /// 바꾼 사람의 색으로 넣은 글에는 밑줄, 지운 글에는 가운뎃줄, 서식만 바뀐 글에는 점선을 긋는다.
    fn edited(&mut self, t: &Tag) {
        let c = whose(t);
        let twice = if t.is("from") || t.is("to") { Kind::Double } else { Kind::Fill };
        let kind = match t.name { "ins" => { self.under = true; twice } "del" => { self.strike = true; twice } _ => { self.under = true; Kind::Dotted } };
        if t.name != "span" { (self.who, self.color) = (Some(c), c) }
        self.deco = Some((kind, c));
    }
    fn whole(&self, t: &Tag) -> bool { t.get("word-break") == Some("keep-all") }
    fn height(&self) -> f32 { if self.tall.1 { self.tall.0 } else { self.tall.0 * self.size } }
}

fn whose(t: &Tag) -> u32 { WHO[(0..6).find(|n| t.is(["w0", "w1", "w2", "w3", "w4", "w5"][*n])).unwrap_or(0)] }

/// 한 줄에 차례로 놓이는 것
#[derive(Clone, Copy, PartialEq)]
enum What { Glyph, Space, Tab, Break, Box(u32) }

#[derive(Clone, Copy)]
struct Unit { what: What, font: FontId, id: u16, emoji: bool, wide: bool, at: u32, adv: f32, ink: u16, /** 이 앞에서 줄을 바꿀 수 있다 */ cut: bool, /** 홀수이면 오른쪽에서 왼쪽으로 읽는다 */ level: Level }

#[derive(Default)]
struct Para<'a, 'b> { units: Vec<Unit>, inks: Vec<(Ink<'a>, Face)>, boxes: Vec<&'b Tag<'a>>,
    /// 상자마다 바깥 여백까지 넣은 크기와, 놓아 보아야 크기를 아는 것은 놓은 결과
    outer: Vec<[f32; 2]>,
    /// 상자 안의 글이 뒤에 붙기 전, 이 문단의 글이 끝나는 자리
    end: u32,
    made: Vec<Option<Flow>>,
}

// ───────────── 띠에 놓기 ─────────────

/// 종이를 기준으로 떠 있는 그림. 쪽을 나눈 다음 자리를 정한다.
struct Anchor { canvas: u32, y: f32, x: f32, size: [f32; 2], /** 가로와 세로의 (어디서, 맞춤, 거리) */ at: [(String, String, f32); 2], front: bool }

/// 여러 단으로 놓인 부분
#[derive(Clone, Copy)]
struct Cols { from: f32, to: f32, n: usize, step: f32, gap: f32, /** 마지막 쪽에서 단의 높이를 맞춘다 */ even: bool, /** 단 사이의 줄 */ rule: Option<(f32, Kind, u32)> }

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
    /// 떠 있는 것 안이라, 다시 떠 있는 것도 같은 띠에 그린다.
    flat: bool,
    /// 자리를 정해 둔 상자의 기준: 가장 가까운 바깥 상자
    frame: Option<art::Area>,
    /// 여러 단으로 놓인 쪽과 그 단 사이의 줄
    rules: Vec<(usize, Rect)>,
}

type Mark = [usize; 7];

impl Flow {
    fn atom(&mut self, y: f32, h: f32) {
        self.hard.push([y, y + h]);
        if let Some(k) = self.keep.take() { self.soft.push([k, y + h]) }
    }
    /// 다른 띠를 통째로 옮겨 온다. 안에서는 쪽을 나누지 않는다.
    fn stamp(&mut self, mut f: Flow, dx: f32, dy: f32) {
        let (g, r, a) = (self.c.glyphs.len() as u32, self.c.runs.len() as u32, self.mark());
        for k in &mut f.c.runs { k.glyphs = k.glyphs.start + g..k.glyphs.end + g }
        for l in &mut f.c.lines { l.runs = l.runs.start + r..l.runs.end + r }
        self.c.glyphs.append(&mut f.c.glyphs);
        self.c.runs.append(&mut f.c.runs);
        self.c.lines.append(&mut f.c.lines);
        self.c.rects.append(&mut f.c.rects);
        self.c.pics.append(&mut f.c.pics);
        self.anchors.append(&mut f.anchors);
        self.shift(a, self.mark(), dx, dy);
    }
    /// 놓은 것을 모두 `z`배로 줄인다.
    fn zoom(&mut self, z: f32) {
        for l in &mut self.c.lines { for v in [&mut l.x, &mut l.y, &mut l.w, &mut l.h, &mut l.base] { *v *= z } }
        for g in &mut self.c.glyphs { g.x *= z }
        for r in &mut self.c.runs { r.size *= z; r.drop *= z }
        for r in &mut self.c.rects { for v in [&mut r.x, &mut r.y, &mut r.w, &mut r.h] { *v *= z } }
        for p in &mut self.c.pics { for v in [&mut p.x, &mut p.y, &mut p.w, &mut p.h] { *v *= z } }
        for i in self.hard.iter_mut().chain(&mut self.soft) { *i = i.map(|y| y * z) }
        for y in &mut self.rows { *y *= z }
        for t in &mut self.turns { t.0 *= z }
        for h in &mut self.heads { *h = h.map(|y| y * z) }
        for a in &mut self.anchors { a.x *= z; a.y *= z }
        self.y *= z;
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

/// 문단 하나. 제목 스타일이 없는 문서에서 제목을 짐작할 때 본다.
struct Bit { no: u32, text: Range<u32>, size: f32, bold: bool, /** 표나 상자 안이 아니다 */ top: bool }

/// 재어 둔 글의 모양: 앞서 놓을 때 쓴 것과 이번에 쓴 것. 고친 문서를 다시 놓을 때 바뀌지 않은 글은 다시 재지 않는다.
#[derive(Default)]
pub struct Shapes([HashMap<(Font, u32), HashMap<Box<str>, Arc<gpui::LineLayout>>>; 2]);

impl Shapes {
    /// 다시 놓기를 시작한다. 지난번에 쓰지 않은 것은 버린다.
    pub fn turn(&mut self) { self.0.swap(0, 1); self.0[1].clear() }
    fn get(&mut self, word: &str, font: Font, size: f32, make: impl FnOnce(Font) -> Arc<gpui::LineLayout>) -> Arc<gpui::LineLayout> {
        let key = (font, size.to_bits());
        if let Some(l) = self.0[1].get(&key).and_then(|m| m.get(word)) { return l.clone() }
        let (w, l) = self.0[0].get_mut(&key).and_then(|m| m.remove_entry(word)).unwrap_or_else(|| (word.into(), make(key.0.clone())));
        self.0[1].entry(key).or_default().insert(w, l.clone());
        l
    }
}

pub struct Maker {
    pub way: Way,
    pub shapes: Option<Arc<std::sync::Mutex<Shapes>>>,
    bits: Vec<Bit>,
    /// 메모가 시작한 자리
    begun: HashMap<u32, usize>,
    /// 몇 겹 안인지. 본문은 1이다.
    deep: usize,
    /// 지금 놓는 표 칸의 번호와 지금까지의 칸 수
    cell: u32,
    cells: u32,
    raw: Arc<TextSystem>,
    ts: WindowTextSystem,
    faces: HashMap<(String, bool, bool), Face>,
    doc: Doc,
    f: Flow,
    numbers: Numbers,
    jobs: usize,
    hwp: bool,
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
        Maker { way: Way::default(), shapes: None, bits: vec![], begun: HashMap::new(), deep: 0, cell: 0, cells: 0, ts: WindowTextSystem::new(ts.clone()), raw: ts, faces: HashMap::new(), doc: Doc::default(), f: Flow::default(), numbers: Numbers::default(), jobs: 0, hwp: false }
    }

    /// 시트의 글 가운데 가장 긴 줄의 폭
    pub fn width(&self, text: &str, l: &crate::sheet::Look) -> f32 { text.split('\n').map(|t| f32::from(crate::grid::shape(&self.ts, t, l).width())).fold(0.0, f32::max) }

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
        // `hwp`는 지금 앱의 ui/hwp.ttf다: 밑선은 글자 크기의 85% 자리, 빈칸은 절반.
        let half = k.family.starts_with("hwp");
        let (up, down) = if half { (0.85, 0.15) } else { (m(self.ts.ascent(id, px(1000.0))), m(self.ts.descent(id, px(1000.0)))) };
        let face = Face { id, up, down, half, font: f };
        self.faces.insert((k.family.to_string(), k.bold, k.italic), face.clone());
        face
    }

    // ── 글 모으기 ──

    fn gather<'a, 'b>(&mut self, n: &'b [Node<'a>], ink: &Ink<'a>, p: &mut Para<'a, 'b>) {
        for n in n {
            let t = match n {
                Node::Text(t) => { self.say_in(t, ink, p); continue }
                Node::Tag(t) => t,
            };
            let from = self.doc.text.len();
            let mut i = ink.over(t);
            if self.way.marks {
                if t.is("rv") && !t.is("pm") { i.edited(t) }
                if let Some(c) = t.a("data-c").and_then(|c| c.parse::<u32>().ok()) {
                    if t.is("ca") { self.begun.insert(c, from); continue }
                    let new = !self.doc.pins.iter().any(|p| matches!(p.1, Pin::Memo(m) if m == c));
                    // 끝 표시가 없는 파일은 메모 자리까지로 본다.
                    if new { let a = self.begun.remove(&c).unwrap_or(from); self.doc.pins.push((a as u32..from as u32, Pin::Memo(c))) }
                    if t.is("cr") {
                        let n = self.doc.order.iter().position(|o| *o == c).map_or(0, |n| n + 1);
                        self.ghost(&format!(" 메모 {n} "), &Ink { size: 11.0, bold: true, color: 0x5b616bff, tall: (0.0, false), drop: -ink.size / 3.0, who: None, ..PLAIN }, p);
                    }
                    continue;
                }
                if t.is("pm") { let c = whose(t); self.ghost("¶", &Ink { size: 11.0, color: c, tall: (0.0, false), ..PLAIN }, p); self.tie(t, from); continue }
            }
            // 빈 상자도 제 글자 크기만큼 줄을 높인다.
            if t.name == "i" && t.kids.is_empty() { if t.get("font-size").is_some() { self.put(What::Space, "", &i, p) } }
            // shortcut: 덧말은 괄호에 넣어 뒤에 적는다. 줄 위에 얹으려면 줄마다 높이를 따로 재야 한다.
            else if t.name == "rt" { self.shape("(", &i, p, false); self.gather(&t.kids, &i, p); self.shape(")", &i, p, false) }
            else if t.name == "math" {
                // 따로 떨어진 수식은 제 줄을 갖는다.
                let own = t.a("display") == Some("block");
                if own && p.units.last().is_some_and(|u| u.what != What::Break) { self.put(What::Break, "\n", &i, p) }
                self.math(t, &i, p);
                if own { self.put(What::Break, "\n", &i, p) }
            }
            else if t.name == "br" { self.put(What::Break, "\n", &i, p) }
            else if t.is("ts") { self.put(What::Tab, "\t", &i, p) }
            else if t.is("im") || t.name == "table" {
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
                // 번호와 글은 폭으로 벌리지만, 차례와 복사한 글에서는 띄어 써야 읽힌다.
                if p.units.len() > from && !self.doc.text.ends_with(char::is_whitespace) { self.doc.text.push(' ') }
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
            self.tie(t, from);
            if let Some(o) = t.a("data-o") { self.seat(o, from, t.name == "br", t.a("data-z").and_then(|z| z.parse().ok()), &i) }
        }
    }

    /// `from`부터 지금까지의 글을 고칠 수 있는 자리로 적어 둔다. 빈 문단의 줄 바꿈은 글이 아니다.
    fn seat(&mut self, o: &str, from: usize, empty: bool, own: Option<f32>, i: &Ink) {
        let mut n = o.split(',').map(|n| n.parse::<u32>().ok());
        let (Some(Some(para)), Some(Some(off)), solid) = (n.next(), n.next(), n.next().flatten()) else { return };
        let up = -i.drop.partial_cmp(&0.0).map_or(0, |o| o as i8);
        // 첨자는 엔진이 0.65배로 줄여 적는다.
        let size = own.unwrap_or(i.size * 0.75 / if up == 0 { 1.0 } else { 0.65 });
        let w = Wear { font: i.family.split(',').map(|f| f.trim().trim_matches(['\'', '"'])).find(|f| *f != "hwp").unwrap_or("").into(), size: (size * 2.0).round() / 2.0, bold: i.bold, italic: i.italic, under: i.under, strike: i.strike, color: i.color, back: i.back, up };
        let k = self.doc.wears.iter().rposition(|k| *k == w).unwrap_or_else(|| { self.doc.wears.push(w); self.doc.wears.len() - 1 });
        self.doc.seats.push(Seat { text: from as u32..if empty { from } else { self.doc.text.len() } as u32, at: [para, off], solid, wear: k as u32 });
    }

    /// 화면에만 보이고 찾거나 복사할 수 없는 글
    fn ghost<'a>(&mut self, s: &str, i: &Ink<'a>, p: &mut Para<'a, '_>) {
        let (from, n) = (self.doc.text.len(), p.units.len());
        self.shape(s, i, p, false);
        for u in &mut p.units[n..] { u.at = from as u32 }
        self.doc.text.truncate(from);
    }

    /// `from`부터 지금까지의 글에 태그가 가리키는 것을 붙인다.
    fn tie(&mut self, t: &Tag, from: usize) {
        if t.rest { return }
        let mut put = |p: Pin| self.doc.pins.push((from as u32..self.doc.text.len() as u32, p));
        if let Some(g) = t.a("data-go") { put(Pin::Link(Goal::Show(unescape(g).into()))) } else if let Some(h) = t.a("href").filter(|_| t.name == "a") { let h = unescape(h); put(Pin::Link(match h.strip_prefix('#') { Some(i) => Goal::Id(i.into()), None => Goal::Url(h.into()) })) }
        if let Some(i) = t.a("id").or(t.a("data-id")) { let i = unescape(i).into(); put(if t.is("note") { Pin::Note(i) } else { Pin::Id(i) }) }
        if let Some(l) = t.a("data-h").and_then(|l| l.parse().ok()) { put(Pin::Head(l)) }
        if let Some(r) = t.a("data-r").filter(|_| self.way.marks).and_then(|r| r.parse().ok()) { put(Pin::Edit(r)) }
    }

    /// shortcut: 수식은 한 줄로 풀어 적는다(분수는 a/b, 근호는 √). 제대로 쌓으려면 수식만의 배치가 있어야 한다.
    fn math<'a, 'b>(&mut self, t: &'b Tag<'a>, i: &Ink<'a>, p: &mut Para<'a, 'b>) {
        let k: Vec<&Tag> = t.tags().collect();
        let small = |by: f32| Ink { size: i.size * 0.7, drop: i.drop + i.size * by, tall: (0.0, false), ..i.clone() };
        let wrap = |k: &Tag| k.tags().count() > 1;
        match (t.name, k.as_slice()) {
            ("mfrac", [a, b]) => for (n, k) in [a, b].into_iter().enumerate() {
                if n > 0 { self.shape("/", i, p, false) }
                if wrap(k) { self.shape("(", i, p, false) }
                self.math(k, i, p);
                if wrap(k) { self.shape(")", i, p, false) }
            },
            ("msup" | "mover", [a, b]) => { self.math(a, i, p); self.math(b, &small(-0.35), p) }
            ("msub" | "munder", [a, b]) => { self.math(a, i, p); self.math(b, &small(0.2), p) }
            ("msubsup" | "munderover", [a, b, c]) => { self.math(a, i, p); self.math(b, &small(0.2), p); self.math(c, &small(-0.35), p) }
            ("mroot", [a, b]) => { self.math(b, &small(-0.35), p); self.shape("√", i, p, false); self.math(a, i, p) }
            ("mspace", _) => self.shape(" ", i, p, false),
            _ => {
                if t.name == "msqrt" { self.shape("√", i, p, false) }
                for n in &t.kids { match n { Node::Text(s) => self.shape(s, i, p, false), Node::Tag(k) => self.math(k, i, p) } }
                if matches!(t.name, "mtd" | "mtr") { self.shape(" ", i, p, false) }
            }
        }
    }

    fn say_in<'a>(&mut self, t: &str, ink: &Ink<'a>, p: &mut Para<'a, '_>) {
        match ink.caps {
            Caps::No => self.shape(t, ink, p, false),
            Caps::All => self.shape(&t.to_uppercase(), ink, p, false),
            Caps::Small => {
                let small = Ink { size: ink.size * 0.8, ..ink.clone() };
                for k in t.as_bytes().chunk_by(|a, b| a.is_ascii_lowercase() == b.is_ascii_lowercase()) {
                    let k = std::str::from_utf8(k).unwrap_or("");
                    if k.starts_with(|c: char| c.is_ascii_lowercase()) { self.shape(&k.to_uppercase(), &small, p, false) } else { self.shape(k, ink, p, false) }
                }
            }
        }
    }

    fn ink<'a>(&mut self, i: &Ink<'a>, p: &mut Para<'a, '_>) -> u16 {
        if p.inks.last().is_none_or(|k| k.0 != *i) { let f = self.face(i); p.inks.push((i.clone(), f)) }
        p.inks.len() as u16 - 1
    }

    fn put<'a>(&mut self, what: What, s: &str, i: &Ink<'a>, p: &mut Para<'a, '_>) {
        let ink = self.ink(i, p);
        p.units.push(Unit { what, font: p.inks[ink as usize].1.id, id: GAP, emoji: false, wide: false, at: self.doc.text.len() as u32, adv: 0.0, ink, cut: false, level: Level::ltr() });
        self.doc.text += s;
    }

    fn shape<'a>(&mut self, s: &str, i: &Ink<'a>, p: &mut Para<'a, '_>, flat: bool) {
        for part in s.split_inclusive(['\n', '\t']) {
            let word = part.trim_end_matches(['\n', '\t']);
            if !word.is_empty() {
                let ink = self.ink(i, p);
                let (f, half) = (p.inks[ink as usize].1.font.clone(), p.inks[ink as usize].1.half);
                let start = self.doc.text.len();
                self.doc.text += word;
                let (ts, jobs) = (&self.ts, &mut self.jobs);
                let mut make = |font| {
                    *jobs += 1;
                    ts.layout_line(word, px(i.size), &[TextRun { len: word.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None }], None)
                };
                let line = match self.shapes.as_ref().and_then(|s| s.lock().ok()) { Some(mut s) => s.get(word, f, i.size, make), None => make(f) };
                let from = p.units.len();
                for r in &line.runs {
                    for g in r.glyphs.iter() {
                        let c = word.get(g.index..).and_then(|w| w.chars().next()).unwrap_or(' ');
                        let blank = c == ' ' || c == '\u{a0}' || c == '\u{3000}';
                        p.units.push(Unit {
                            what: if c == ' ' { What::Space } else { What::Glyph }, font: r.font_id, id: if blank { GAP } else { g.id.0 as u16 }, emoji: g.is_emoji,
                            wide: blank || matches!(c, '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}'), at: (start + g.index) as u32, adv: g.position.x.into(), ink, cut: false, level: Level::ltr(),
                        });
                    }
                }
                // 글꼴 엔진은 오른쪽에서 왼쪽으로 놓은 글자를 읽는 차례로 줄 수도 있다.
                let turned = turns(word);
                if turned { p.units[from..].sort_by(|a, b| a.adv.total_cmp(&b.adv)) }
                // 놓인 자리를 나아간 폭으로 바꾼다.
                for k in from..p.units.len() {
                    let next = p.units.get(k + 1).map_or(line.width.into(), |u| u.adv);
                    let more = p.units.get(k + 1).is_none_or(|u| u.at != p.units[k].at);
                    p.units[k].adv = next - p.units[k].adv + if more { i.space } else { 0.0 };
                    if matches!(self.doc.text.as_bytes()[p.units[k].at as usize], b' ' | 0xc2) && p.units[k].id == GAP { p.units[k].adv = i.word + if half { i.size / 2.0 + i.space } else { p.units[k].adv } }
                }
                // 오른쪽에서 왼쪽으로 놓인 글도 읽는 차례로 둔다. 줄을 나눈 뒤에 다시 뒤집는다.
                if turned { p.units[from..].sort_by_key(|u| u.at) }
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
        let seats = self.doc.seats.len();
        self.gather(&t.kids, &ink, &mut p);
        let ends = p.units.len() > 1 && p.units.last().unwrap().what == What::Break;
        if let Some(name) = t.a("data-s") {
            // 쪽이 나뉜 문단의 뒷부분이 비었어도 커서가 그 쪽에 놓이게 한다.
            if t.rest && self.doc.seats.len() == seats { if let Some(s) = self.doc.seats.last().cloned() { self.doc.seats.push(Seat { text: from as u32..from as u32, at: [s.at[0], s.at[1] + self.doc.seat_len(&s)], solid: None, wear: s.wear }) } }
            if let Some(n) = self.doc.seats.get(seats).map(|s| s.at[0]).filter(|n| self.doc.spots.last().is_none_or(|s| s.para != *n)) {
                self.doc.spots.push(Spot { para: n, style: unescape(name).into(), list: t.a("data-l").unwrap_or("").into(), align: t.get("text-align").unwrap_or("left").into(), cell: self.cell });
            }
            // Word는 줄 바꿈으로 끝나는 문단에 빈 줄을 하나 더 보인다.
            if ends { self.put(What::Break, "", &ink, &mut p) }
        }
        // 줄 바꿈으로 끝나면 그 줄 바꿈은 새 줄을 만들지 않는다.
        else if ends { p.units.pop(); }
        self.tie(t, from);
        let seen = || p.units.iter().filter(|u| u.what == What::Glyph).map(|u| &p.inks[u.ink as usize].0);
        self.bits.push(Bit { no: t.no, text: from as u32..self.doc.text.len() as u32, size: seen().map(|i| i.size).fold(0.0, f32::max), bold: seen().all(|i| i.bold), top: self.deep == 1 });
        self.doc.text.push('\n');
        let cuts: Vec<u32> = linebreaks(&self.doc.text[from..]).map(|b| (b.0 + from) as u32).collect();
        let mut c = cuts.iter().peekable();
        for u in &mut p.units {
            while c.peek().is_some_and(|c| **c < u.at) { c.next(); }
            u.cut = c.peek().is_some_and(|c| **c == u.at);
        }
        let rtl = t.get("direction") == Some("rtl");
        if rtl || turns(&self.doc.text[from..]) {
            let b = unicode_bidi::BidiInfo::new(&self.doc.text[from..], Some(if rtl { Level::rtl() } else { Level::ltr() }));
            for u in &mut p.units { u.level = b.levels[u.at as usize - from] }
        }
        if ink.whole(t) {
            // 낱말 안에서는 줄을 바꾸지 않는다.
            let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            for u in &mut p.units { let (a, b) = self.doc.text.split_at(u.at as usize); u.cut &= !(word(a.chars().next_back()) && word(b.chars().next())) }
        }
        self.measure(&mut p, &ink, w);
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
        let (boxes, outer) = (p.boxes.clone(), p.outer.clone());
        let mut loose: Vec<&Tag> = vec![];
        let made = &mut p.made;
        p.units.retain(|u| {
            let What::Box(i) = u.what else { return true };
            let b = boxes[i as usize];
            // 크기가 없는 옛 글상자는 문단 뒤에 풀어 놓는다.
            if b.get("width").is_none() { loose.push(b); return false }
            let [bw, bh] = outer[i as usize];
            if b.is("anc") { let f = made[i as usize].take(); self.anchor(b, x0, top, [bw, bh], f); return false }
            if b.get("position") == Some("absolute") { self.fixed(b, &ink, x0, inner); return false }
            let Some(side) = b.get("float").filter(|s| *s != "none") else { return true };
            let y = self.f.y;
            let bx = if side == "left" { x0 } else { x0 + inner - bw };
            self.set(b, made[i as usize].take(), bx, y);
            self.f.atom(y, bh);
            self.f.floats.push((y, y + bh, bx, bx + bw, side == "left"));
            false
        });
        // 떠 있는 것만 매어 둔 문단에는 줄이 없다.
        if t.get("height") != Some("0") { self.lines(t, &mut p, &ink, x0, inner) }

        self.f.y += b[2] + pad[2];
        let (y, h) = (self.f.y, self.f.y - top);
        if back.is_some() { self.f.c.rects[slot].h = h }
        // 테두리와 안쪽 여백은 글과 떨어지지 않는다.
        if b[0] + pad[0] > 0.0 { self.f.hard.push([top, top + b[0] + pad[0] + 1.0]) }
        if b[2] + pad[2] > 0.0 { self.f.hard.push([y - b[2] - pad[2] - 1.0, y]) }
        self.sides(lines, [left, top, wide, h]);
        if t.get("break-inside") == Some("avoid") { self.f.soft.push([top, y]) }
        if t.get("break-after") == Some("avoid") { self.f.keep = Some(top) }
        self.f.gap = m[2];
        for b in loose { self.blocks(&b.kids, base, x, w) }
    }

    /// 글 속의 상자가 차지할 크기를 잰다. 표처럼 놓아 보아야 아는 것은 미리 놓는다.
    fn measure<'a>(&mut self, p: &mut Para<'a, '_>, base: &Ink<'a>, w: f32) {
        p.end = self.doc.text.len() as u32;
        for b in p.boxes.clone() {
            let (m, bw) = (b.four("margin"), b.px("width").unwrap_or(0.0));
            let (tall, big) = (b.px("height").unwrap_or(0.0), self.way.read && b.name != "table" && bw > w);
            // 읽기 화면보다 넓은 그림은 폭에 맞춰 줄인다.
            if big { let z = w / bw; let mut f = self.apart(|s| s.picture(b, 0.0, 0.0, bw, tall)); f.zoom(z); f.y = tall * z; p.outer.push([w, tall * z]); p.made.push(Some(f)); continue }
            let f = if b.name == "table" { Some(self.apart(|s| { s.table(b, base, 0.0, w); s.f.y += s.f.gap })) }
                else if self.hwp && b.get("height").is_none() { Some(self.apart(|s| { s.f.y = m[0]; s.blocks(&b.kids, base, m[3], bw); s.f.y += s.f.gap + m[2] })) }
                else { None };
            p.outer.push([bw + m[1] + m[3], f.as_ref().map_or_else(|| b.px("height").unwrap_or(0.0) + m[0] + m[2], |f| f.y)]);
            p.made.push(f);
        }
    }

    /// 잰 상자를 바깥 여백의 왼쪽 위가 (x, y)에 오게 놓는다.
    fn set<'a>(&mut self, b: &Tag<'a>, f: Option<Flow>, x: f32, y: f32) {
        let m = b.four("margin");
        match f { Some(f) => self.f.stamp(f, x, y), None => self.picture(b, x + m[3], y + m[0], b.px("width").unwrap_or(0.0), b.px("height").unwrap_or(0.0)) }
    }

    fn lines<'a>(&mut self, t: &Tag<'a>, p: &mut Para<'a, '_>, base: &Ink<'a>, x0: f32, inner: f32) {
        let align = t.get("text-align").unwrap_or("");
        let rtl = t.get("direction") == Some("rtl");
        let all = t.get("text-align-last") == Some("justify");
        let each = t.get("text-justify") == Some("inter-character");
        let indent = if t.rest { 0.0 } else { t.px("text-indent").unwrap_or(0.0) };
        let hang = t.a("data-left").and_then(len).unwrap_or(0.0);
        let stops: Vec<(f32, &str, &str)> = t.a("data-tabs").unwrap_or("").split(';').filter_map(|s| {
            let mut s = s.split(',');
            Some((len(s.next()?)?, s.next()?, s.next().unwrap_or("")))
        }).collect();
        // 문단의 첫 글꼴이 빈 줄의 높이를 정한다.
        let strut = if base.family.starts_with("hwp") { self.face(base) } else { p.inks.first().map_or_else(|| self.face(base), |k| k.1.clone()) };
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
                        // 가운데나 오른쪽에 맞춘 줄은 이미 밀려난 자리에서 다음 탭 자리를 찾는다.
                        let rest: f32 = u[i..].iter().take_while(|k| k.what != What::Break).map(|k| if k.what == What::Tab { 4.0 } else { k.adv }).sum();
                        let push = (room - x - rest).max(0.0) * match align { "center" => 0.5, "right" | "end" => 1.0, _ => 0.0 };
                        let at = x + hang + push;
                        let stop = stops.iter().find(|s| s.0 > at + 1.0).copied().unwrap_or((((at / 48.0 + 0.02).floor() + 1.0) * 48.0, "left", ""));
                        let after = || u[i + 1..].iter().take_while(|k| !matches!(k.what, What::Tab | What::Break)).map(|k| k.adv).sum::<f32>();
                        let back = match stop.1 { "right" | "end" => after(), "center" => after() / 2.0, _ => 0.0 };
                        let w = (stop.0.min(inner + hang) - at - back - 0.5).max(4.0);
                        widths.push((i, w, stop.2));
                        w
                    }
                    What::Box(b) => p.outer[b as usize][0],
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
            let mut seen = u[from..end].iter().rposition(|k| k.what != What::Space && k.what != What::Break).map_or(from, |k| from + k + 1);
            let width = |k: usize| match u[k].what {
                What::Tab => widths.iter().find(|w| w.0 == k).map_or(4.0, |w| w.1),
                What::Box(b) => p.outer[b as usize][0],
                _ => u[k].adv,
            };
            let mut used: f32 = (from..seen).map(width).sum();
            // 한글은 문단 끝의 빈칸도 글자로 쳐서 가운데를 맞춘다.
            if self.hwp && hard {
                let tail = (seen..end).filter(|k| u[*k].what == What::Space).count();
                let more: f32 = (seen..seen + tail).map(width).sum();
                if used + more <= room - start { (seen, used) = (seen + tail, used + more) }
            }
            let spare = room - start - used;
            // 마지막 탭 뒤의 빈칸만 늘린다. 앞을 늘리면 탭 자리가 어긋난다.
            let loose = u[from..seen].iter().rposition(|k| k.what == What::Tab).map_or(from, |k| from + k + 1);
            let slots = if align == "justify" && (!hard || all) && spare > 0.0 { u[loose..seen].iter().take(seen.saturating_sub(loose + 1)).filter(|k| k.wide || each).count() } else { 0 };
            let more = if slots > 0 { spare / slots as f32 } else { 0.0 };
            let whole = u[from..end].iter().any(|k| matches!(k.what, What::Box(b) if p.boxes[b as usize].is("tb")));
            let shift = match align { _ if whole => spare / 2.0, "center" => spare / 2.0, "right" => spare, "left" => 0.0, _ if slots == 0 && rtl != (align == "end") => spare, _ => 0.0 };

            // 줄 높이: 글자마다의 줄 높이와 그림을 모두 품는다.
            let mut ext = if whole { [0.0; 2] } else { extent(base.height(), base.size, &strut) };
            let mut tall: f32 = 0.0;
            for k in &u[from..end] {
                let (ink, f) = &p.inks[k.ink as usize];
                if let What::Box(b) = k.what { tall = tall.max(p.outer[b as usize][1]); continue }
                let e = extent(ink.height(), ink.size, f);
                ext = [ext[0].max(e[0] - ink.drop), ext[1].max(e[1] + ink.drop)];
            }
            let h = (ext[0] + ext[1]).max(tall);
            let (y, base_y) = (self.f.y, h - ext[1]);
            let mut left = l + if rtl { 0.0 } else { start } + shift;
            // 보이는 차례: 줄 끝의 빈칸은 문단의 방향을 따르고, 한 글자를 이루는 여러 모양은 그대로 둔다.
            let mut order: Vec<usize> = (from..end).collect();
            if rtl || u[from..end].iter().any(|k| k.level.is_rtl()) {
                let base = if rtl { Level::rtl() } else { Level::ltr() };
                let levels: Vec<Level> = (from..end).map(|k| if k < seen { u[k].level } else { base }).collect();
                order = unicode_bidi::BidiInfo::reorder_visual(&levels).into_iter().map(|k| from + k).collect();
                for s in order.chunk_by_mut(|a, b| u[*a].at == u[*b].at) { s.sort_unstable() }
                if rtl { left -= (seen..end).filter(|k| u[*k].what == What::Space).map(width).sum::<f32>() }
            }

            // 글자와 그림을 놓는다.
            let text = u.get(from).map_or(p.end - 1, |k| k.at);
            let runs = self.f.c.runs.len() as u32;
            let mut x = 0.0;
            let mut key = None;
            for k in order {
                let (g, (ink, _)) = (u[k], &p.inks[u[k].ink as usize]);
                let shown = k < seen;
                let mut w = if shown || g.what == What::Space { width(k) } else { 0.0 };
                if shown && k >= loose && k + 1 < seen && (g.wide || each) { w += more }
                match g.what {
                    What::Box(b) => {
                        later.push((b as usize, left + x, y + h - p.outer[b as usize][1]));
                        let t = p.boxes[b as usize];
                        if let (true, Some(w), Some(h)) = (t.is("im"), t.px("width"), t.px("height")) { let m = t.four("margin"); self.doc.stills.push(Still { at: g.at, seat: [m[3], m[2], w, h], src: t.media() }) }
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
                    self.f.c.runs.push(Run { font: g.font, size: ink.size, color: ink.color, drop: ink.drop + ink.rise, emoji: g.emoji, glyphs: at..at });
                }
                self.f.c.glyphs.push(Glyph { id: g.id, at: (g.at - text).min(u16::MAX as u32) as u16, x });
                self.f.c.runs.last_mut().unwrap().glyphs.end = at + 1;
                if shown && w > 0.0 {
                    let (sx, sy) = (left + x, y + base_y + ink.drop + ink.rise);
                    let mut bar = |y: f32, h: f32, color: u32, kind: Kind| {
                        // 이어진 밑줄은 하나로 잇는다.
                        if let Some(r) = self.f.c.rects.last_mut().filter(|r| r.y == y && r.h == h && r.color == color && r.kind == kind && (r.x + r.w - sx).abs() < 0.1) { r.w += w } else { self.f.c.rects.push(Rect { x: sx, y, w, h, color, kind, over: self.f.over }) }
                    };
                    let (kind, tint) = ink.deco.unwrap_or((Kind::Fill, ink.color));
                    let f = &p.inks[g.ink as usize].1;
                    if ink.back & 255 > 0 { bar(sy - f.up * ink.size, (f.up + f.down) * ink.size, ink.back, Kind::Fill) }
                    // 목차의 점선처럼 탭에는 밑줄을 긋지 않는다. 지금 앱과 같다.
                    let thick = (ink.size / 16.0).max(if kind == Kind::Double { 3.0 } else { 1.0 });
                    if ink.under && (self.hwp || g.what != What::Tab) { bar(sy + ink.size * 0.11, thick, tint, kind) }
                    if ink.over { bar(sy - f.up * ink.size, thick, tint, kind) }
                    if ink.strike { bar(sy - ink.size * 0.3, thick, tint, kind) }
                }
                x += w;
            }
            let stop = u.get(end).map_or(p.end - 1, |k| k.at);
            let c = &mut self.f.c;
            c.lines.push(Line { x: left, y, w: x, h, base: base_y, runs: runs..c.runs.len() as u32, text: text..stop.max(text) });
            self.f.atom(y, h);
            self.f.y += h;
            n += 1;
            if u.is_empty() { break }
        }
        // 문단의 첫 줄이나 끝 줄 하나만 다른 쪽에 두지 않는다.
        if n > 1 && (!self.hwp || t.get("orphans") == Some("2")) {
            let l = &self.f.c.lines[first..];
            let (a, b) = ([l[0].y, l[1].y + l[1].h], [l[n - 2].y, l[n - 1].y + l[n - 1].h]);
            self.f.soft.extend([a, b]);
        }
        // 글상자도 줄을 만든다. 문단의 줄 사이에 끼지 않게 다 놓은 뒤에 그린다.
        for (b, x, y) in later { let f = p.made[b].take(); self.set(p.boxes[b], f, x, y) }
    }

    // ── 그림과 글상자 ──

    fn svg(&mut self, body: String, x: f32, y: f32, w: f32, h: f32) {
        self.doc.pics.push(body);
        self.f.c.pics.push(Pic { x, y, w, h, src: self.doc.pics.len() as u32 - 1 });
    }

    /// 따로 놓은 띠
    fn apart(&mut self, lay: impl FnOnce(&mut Self)) -> Flow {
        let own = Flow { over: self.f.over, flat: self.f.flat, frame: self.f.frame, ..Flow::default() };
        let mine = std::mem::replace(&mut self.f, own);
        self.deep += 1;
        lay(self);
        self.deep -= 1;
        std::mem::replace(&mut self.f, mine)
    }

    /// 글상자 안에 놓는다. 안의 줄은 쪽을 나누는 데 끼지 않고, 그림이 통째로 움직인다.
    fn inside(&mut self, [x, y, _, h]: art::Area, at: &str, lay: impl FnOnce(&mut Self)) {
        let f = self.apart(|s| {
            (s.f.over, s.f.flat, s.f.frame) = (true, s.hwp || s.f.flat, None);
            lay(s);
        });
        let spare = h - f.y - f.gap;
        self.f.stamp(f, x, y + match at { "center" => spare / 2.0, "flex-end" => spare, _ => 0.0 });
    }

    /// 한글 개체 안의 글
    fn words<'a>(&mut self, t: &Tag<'a>, b: art::Area) {
        for k in t.tags() {
            // shortcut: 돌린 도형의 글은 바로 놓는다. GPUI는 글자를 돌려 그리지 못한다.
            let r = if k.get("position") == Some("absolute") { art::spot(k, b) } else { b };
            if k.name == "table" { self.inside(r, "", |s| s.table(k, &PLAIN, 0.0, r[2])) }
            else if k.get("display") == Some("flex") { self.inside(r, k.get("justify-content").unwrap_or(""), |s| s.blocks(&k.kids, &PLAIN, 0.0, r[2])) }
            else if k.get("display") == Some("grid") || k.is("noimg") { self.inside(r, "center", |s| { let ink = PLAIN.over(k); s.para(&Tag::of("style=\"text-align:center\"", k.kids.clone()), &ink, 0.0, r[2]) }) }
            else if !matches!(k.name, "svg" | "img" | "i") { self.words(k, r) }
        }
    }

    fn picture<'a>(&mut self, t: &Tag<'a>, x: f32, y: f32, w: f32, h: f32) {
        if self.hwp {
            let mut o = String::new();
            art::draw(t, [0.0, 0.0, w, h], &mut o);
            // 선의 굵기, 화살표, 그림자는 상자 밖으로 나온다.
            let p = if o.contains("stroke") || o.contains("drop-shadow") { 16.0 } else { 0.0 };
            let (bw, bh) = (w + p * 2.0, h + p * 2.0);
            if !o.is_empty() { self.svg(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{0} {0} {bw} {bh}\">{o}</svg>", -p), x - p, y - p, bw, bh) }
            return self.words(t, [x, y, w, h]);
        }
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
                self.inside([bx, by, bw, bh], k.get("justify-content").unwrap_or(""), |s| s.blocks(&k.kids, &PLAIN, 0.0, bw.max(8.0)));
            } else {
                self.picture(k, x, y, w, h);
            }
        }
    }

    /// 자리를 정해 둔 상자. 글의 자리를 차지하지 않는다.
    fn fixed<'a>(&mut self, t: &Tag<'a>, base: &Ink<'a>, x: f32, w: f32) {
        // 읽기 화면에는 쪽을 꾸미는 것이 없다.
        if self.way.read && t.name == "i" { return }
        let still = self.f.y + self.f.gap;
        let frame = self.f.frame.unwrap_or([0.0, 0.0, w, still]);
        let m = t.four("margin");
        // 높이를 적지 않은 것은 놓아 보아야 안다.
        let mut r = art::spot(t, frame);
        if t.get("width").is_none() && t.get("left").is_none() && t.get("inset").is_none() { r[2] = w }
        if t.get("left").is_none() && t.get("inset").is_none() { r[0] = x }
        let tall = t.px("height").or(t.get("inset").map(|_| r[3]));
        let mut f = self.apart(|s| {
            (s.f.flat, s.f.frame) = (true, Some([0.0, 0.0, r[2], tall.unwrap_or(0.0)]));
            let one = |s: &mut Self, k: &Tag<'a>| s.para(k, base, 0.0, r[2]);
            if t.name == "i" { s.block(t, [0.0, 0.0, r[2], r[3]]) }
            else if t.is("im") && tall.is_some() { s.picture(t, 0.0, 0.0, r[2], r[3]) }
            else if t.tags().next().is_some_and(|k| k.name == "span" && !k.is("im")) && t.name == "div" { one(s, t) }
            else { s.blocks(&t.kids, base, 0.0, r[2]) }
        });
        let h = tall.unwrap_or(f.y + f.gap);
        let y = if t.get("top").is_some() || t.get("inset").is_some() { r[1] } else { t.px("bottom").map_or(still, |b| frame[1] + frame[3] - b - h) } + m[0];
        let x = r[0] + m[3];
        if self.way.read && !self.f.flat { self.f.skip(0.0); let y = self.f.y; self.f.stamp(f, 0.0, y); self.f.y += h; return }
        if self.f.flat { return self.f.stamp(f, x, y) }
        self.doc.canvases.push(std::mem::take(&mut f.c));
        let here = |off: f32| ("paragraph".to_string(), String::new(), off);
        self.f.anchors.push(Anchor { canvas: self.doc.canvases.len() as u32 - 1, y: self.f.y, x, size: [r[2], h], at: [here(0.0), here(y - self.f.y)], front: t.px("z-index").unwrap_or(0.0) > 0.0 });
    }

    /// 쪽을 두르는 테두리와 바탕. 곧은 선과 한 가지 색은 그림으로 만들지 않는다.
    fn block(&mut self, t: &Tag, [x, y, w, h]: art::Area) {
        let over = self.f.over;
        match t.get("background") {
            Some(v) if v.contains('(') => { let mut o = String::new(); art::paint(v, [0.0, 0.0, w, h], [0.0; 2], None, &mut o); self.svg(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\">{o}</svg>"), x, y, w, h) }
            v => if let Some(color) = v.and_then(named) { self.f.c.rects.push(Rect { x, y, w, h, color, kind: Kind::Fill, over }) }
        }
        self.sides(SIDES.map(|s| t.get(s).and_then(edge)), [x, y, w, h]);
    }

    fn sides(&mut self, lines: [Option<(f32, Kind, u32)>; 4], [x, y, w, h]: art::Area) {
        for (i, l) in lines.iter().enumerate() {
            let Some((n, kind, color)) = *l else { continue };
            let r = [[x, y, w, n], [x + w - n, y, n, h], [x, y + h - n, w, n], [x, y, n, h]][i];
            self.f.c.rects.push(Rect { x: r[0], y: r[1], w: r[2], h: r[3], color, kind, over: self.f.over });
        }
    }

    fn anchor(&mut self, t: &Tag, x: f32, y: f32, size: [f32; 2], made: Option<Flow>) {
        let f = made.unwrap_or_else(|| self.apart(|s| { (s.f.flat, s.f.frame) = (s.hwp, None); s.picture(t, 0.0, 0.0, size[0], size[1]) }));
        // 읽기 화면에서는 떠 있는 그림도 글 사이에 놓는다.
        if self.way.read { let y = self.f.y; self.f.stamp(f, x, y); self.f.y += size[1]; return }
        let c = f.c;
        self.doc.canvases.push(c);
        let a = |k: &str| t.a(k).unwrap_or("").to_string();
        let n = |k: &str| t.a(k).and_then(len).unwrap_or(0.0);
        self.f.anchors.push(Anchor { canvas: self.doc.canvases.len() as u32 - 1, y, x, size, at: [(a("data-fx"), a("data-ax"), n("data-x")), (a("data-fy"), a("data-ay"), n("data-y"))], front: t.px("z-index").unwrap_or(0.0) > 0.0 });
    }

    // ── 표 ──

    /// 읽기 화면보다 넓은 표는 폭에 맞춰 줄인다.
    fn slim<'a>(&mut self, t: &Tag<'a>, base: &Ink<'a>, x: f32, w: f32) {
        let mut f = self.apart(|s| { s.deep -= 1; s.table(t, base, 0.0, w); s.deep += 1; s.f.y += s.f.gap });
        let wide = f.c.rects.iter().map(|r| r.x + r.w).chain(f.c.lines.iter().map(|l| l.x + l.w)).fold(0.0, f32::max);
        if wide > w + 2.0 { f.zoom(w / wide) }
        self.f.skip(0.0);
        let (y, h) = (self.f.y, f.y);
        self.f.stamp(f, x, y);
        self.f.y += h;
    }

    // shortcut: 세로로 합친 칸이 쪽에 걸치면 글을 한 번만, 합친 높이에 맞춰 놓는다. 지금 앱처럼 쪽마다 맞추려면 나눈 뒤 다시 놓아야 한다.
    fn table<'a>(&mut self, t: &Tag<'a>, base: &Ink<'a>, x: f32, w: f32) {
        let m = t.four("margin");
        self.f.skip(m[0]);
        let mut cols: Vec<f32> = t.tags().filter(|k| k.name == "colgroup").flat_map(|g| g.tags()).map(|c| c.px("width").unwrap_or(0.0)).collect();
        let sum: f32 = cols.iter().sum();
        let want = t.get("width").and_then(|v| v.strip_suffix('%').map_or(len(v), |p| p.parse::<f32>().ok().map(|p| w * p / 100.0))).unwrap_or(sum);
        if want > sum && sum > 0.0 { for c in &mut cols { *c *= want / sum } }
        let full = want.max(sum);
        let mut left = x + match t.auto() { [true, true] => ((w - full) / 2.0).max(0.0), [_, true] => w - full - m[1], _ => m[3] };
        // 띄운 그림 옆에 들어가면 나란히, 아니면 그 아래에 놓는다.
        while let Some(end) = {
            let y = self.f.y;
            let near: Vec<_> = self.f.floats.iter().filter(|f| f.0 < y + 1.0 && f.1 > y + 0.5 && f.3 > f.2).collect();
            let (l, r) = near.iter().fold((left, x + w), |(l, r), f| if f.4 { (l.max(f.3), r) } else { (l, r.min(f.2)) });
            if full <= r - l + 0.5 && !near.is_empty() { left = l; None } else { near.iter().map(|f| f.1).reduce(f32::min) }
        } { self.f.y = end }
        let from = self.f.y;
        let note = t.tags().find(|k| k.name == "caption");
        let above = note.is_some_and(|k| k.get("caption-side") == Some("top"));
        let label = |s: &mut Self| if let Some(k) = note {
            let pad = k.four("padding");
            s.f.y += pad[0];
            s.blocks(&k.kids, base, left, full);
            s.f.y += s.f.gap + pad[2];
            s.f.gap = 0.0;
        };
        if above { label(self); self.f.soft.push([from, self.f.y + 1.0]) }
        let mut rows: Vec<&Tag> = vec![];
        let mut heads = 0;
        for k in t.tags() {
            if k.name == "tr" { rows.push(k) } else if k.name != "colgroup" && k.name != "caption" { rows.extend(k.tags().filter(|r| r.name == "tr")); if k.name == "thead" { heads = rows.len() } }
        }
        // 칸마다 격자에서의 자리를 정한다.
        struct Td<'b, 'a> { t: &'b Tag<'a>, r: usize, c: usize, rs: usize, cs: usize, line: [Option<(f32, Kind, u32)>; 4] }
        let mut taken: Vec<usize> = vec![0; cols.len()];
        let mut cells: Vec<Td> = vec![];
        let table = self.cells;
        for (r, tr) in rows.iter().enumerate() {
            let mut c = 0;
            for td in tr.tags().filter(|k| k.name == "td") {
                while taken.get(c).is_some_and(|t| *t > r) { c += 1 }
                let n = |k: &str| td.a(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).max(1);
                let (cs, rs) = (n("colspan").min(1000), n("rowspan").min(rows.len() - r));
                if c + cs > cols.len() { cols.resize(c + cs, 0.0); taken.resize(c + cs, 0) }
                taken[c..c + cs].fill(r + rs);
                cells.push(Td { t: td, r, c, rs, cs, line: SIDES.map(|s| td.get(s).and_then(edge)) });
                c += cs;
            }
        }
        if cells.is_empty() { return }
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
        // 표를 두르는 테두리는 절반이 표 안쪽의 자리를 차지한다.
        let rim = |axis: usize, at: usize| lines[axis].iter().filter(|l| l.0.0 == at).map(|l| l.1.0 / 2.0).fold(0.0, f32::max);
        let mut xs = vec![left + rim(1, 0)];
        for c in &cols { xs.push(xs.last().unwrap() + c) }
        self.f.y += rim(0, 0);
        let mut ys = vec![self.f.y];
        let (floats, top) = (std::mem::take(&mut self.f.floats), self.f.y);
        // 여러 줄에 걸쳐 아직 끝나지 않은 칸: (칸, 처음 표시, 끝 표시, 필요한 높이, 바탕)
        let mut open: Vec<(usize, Mark, Mark, f32, Option<(usize, bool)>, usize)> = vec![];
        let mut next = 0;
        for (r, tr) in rows.iter().enumerate() {
            let (y, from) = (ys[r], self.doc.text.len());
            let mut h = tr.px("height").unwrap_or(0.0);
            let keep = self.f.keep.take();
            while let Some(c) = cells.get(next).filter(|c| c.r == r) {
                let pad = c.t.four("padding");
                let (cx, cw) = (xs[c.c], xs[c.c + c.cs] - xs[c.c]);
                let b = [half(0, c.r, c.c), half(1, c.c + c.cs, c.r), half(0, c.r + c.rs, c.c), half(1, c.c, c.r)];
                // 번지는 색, 무늬, 대각선은 높이를 안 뒤에 그림으로 채운다.
                let wash = c.t.get("background").filter(|v| ["gradient(", "url("].iter().any(|k| v.contains(k)));
                if wash.is_some() { self.svg(String::new(), cx, y, cw, 0.0) }
                let back = if wash.is_some() { Some((self.f.c.pics.len() - 1, true)) } else { c.t.get("background").and_then(named).map(|color| {
                    self.f.c.rects.push(Rect { x: cx, y, w: cw, h: 0.0, color, kind: Kind::Fill, over: self.f.over });
                    (self.f.c.rects.len() - 1, false)
                }) };
                let slot = self.f.c.rects.len();
                self.f.c.rects.push(Rect { x: cx, y, w: cw, h: 0.0, color: self.cells, kind: Kind::Cell, over: self.f.over });
                let own = self.doc.text.len() as u32;
                self.doc.cells.push(Cell { table, at: [c.r, c.c], end: [c.r + c.rs, c.c + c.cs], text: own..own });
                let me = self.cells as usize;
                let mark = self.f.mark();
                (self.f.y, self.f.gap) = (y + b[0] + pad[0], 0.0);
                self.deep += 1;
                self.cells += 1;
                let outer = std::mem::replace(&mut self.cell, self.cells);
                self.blocks(&c.t.kids, base, cx + b[3] + pad[3], (cw - b[1] - b[3] - pad[1] - pad[3]).max(8.0));
                self.deep -= 1;
                self.cell = outer;
                self.f.keep = None;
                self.f.floats.clear();
                let need = self.f.y + self.f.gap + pad[2] + b[2] - y;
                if self.doc.text.ends_with('\n') { self.doc.text.pop(); }
                self.doc.cells[me].text.end = self.doc.text.len() as u32;
                self.doc.text.push('\t');
                open.push((next, mark, self.f.mark(), need, back, slot));
                next += 1;
            }
            if self.doc.text.ends_with('\t') { self.doc.text.pop(); }
            self.doc.text.push('\n');
            for o in open.iter().filter(|o| cells[o.0].r + cells[o.0].rs == r + 1) { h = h.max(o.3 - (y - ys[cells[o.0].r])) }
            ys.push(y + h);
            if self.way.marks && tr.is("rv") {
                self.tie(tr, from);
                self.f.c.rects.push(Rect { x: xs[0], y, w: xs.last().unwrap() - xs[0], h, color: whose(tr) & !0xff | 0x1f, kind: Kind::Fill, over: self.f.over });
            }
            // 이 줄에서 끝나는 칸을 마무리한다.
            open.retain(|&(i, a, b, need, back, slot)| {
                let c = &cells[i];
                if c.r + c.rs != r + 1 { return true }
                let tall = y + h - ys[c.r];
                self.f.c.rects[slot].h = tall;
                match back {
                    Some((k, false)) => self.f.c.rects[k].h = tall,
                    Some((k, true)) => {
                        let (p, mut o) = (&mut self.f.c.pics[k], String::new());
                        p.h = tall;
                        art::paint(c.t.get("background").unwrap(), [0.0, 0.0, p.w, tall], [0.0; 2], None, &mut o);
                        self.doc.pics[p.src as usize] = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {} {tall}\">{o}</svg>", p.w);
                    }
                    None => {}
                }
                let dy = match c.t.get("vertical-align") { Some("middle") => (tall - need) / 2.0, Some("bottom") => tall - need, _ => 0.0 };
                if dy > 0.0 { self.f.shift(a, b, 0.0, dy) }
                // 한글의 첫 줄과 끝 줄은 줄 간격이 칸 밖으로 나온다. 그 때문에 줄 사이에서 쪽을 못 나누지 않게 한다.
                if self.hwp { for i in &mut self.f.hard[a[3]..b[3]] { *i = i.map(|v| v.clamp(ys[c.r], y + h)) } }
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
        self.f.y = *ys.last().unwrap() + rim(0, rows.len());
        if !above { label(self) }
        if t.get("break-inside") == Some("avoid") { self.f.soft.push([from, self.f.y]) }
        self.f.gap = m[2];
    }

    // ── 여러 문단 ──

    fn blocks<'a>(&mut self, n: &[Node<'a>], base: &Ink<'a>, x: f32, w: f32) {
        for t in tags(n) {
            if t.turn > 0 {
                self.f.turns.push((self.f.y, t.turn));
                (self.f.gap, self.f.keep) = (0.0, None);
            }
            if t.get("position") == Some("absolute") { self.fixed(t, base, x, w) }
            else if t.name == "table" { if self.way.read && self.deep == 1 { self.slim(t, base, x, w) } else { self.table(t, base, x, w) } }
            else if t.name == "i" {
                // 쪽의 정해진 자리에 놓인 것을 글이 비켜 가게 하는 빈 상자. 앞의 것들 아래에 온다.
                let Some(side) = t.get("float") else { continue };
                let (left, wide) = (side == "left", t.px("width").unwrap_or(0.0));
                let y = self.f.floats.iter().fold(self.f.y, |y, f| y.max(f.1));
                let at = if left { x } else { x + w - wide };
                self.f.floats.push((y, y + t.px("height").unwrap_or(0.0), at, at + wide, left));
            }
            else if t.is("im") && t.get("display") == Some("block") {
                let m = t.four("margin");
                let mut p = Para { boxes: vec![t], ..Para::default() };
                self.measure(&mut p, base, w);
                self.f.skip(0.0);
                let (y, [bw, bh]) = (self.f.y, p.outer[0]);
                self.set(t, p.made[0].take(), x + match t.auto() { [true, true] => ((w - bw) / 2.0).max(0.0), [_, true] => w - bw, _ => 0.0 }, y);
                self.f.atom(y + m[0].min(0.0), bh);
                self.f.y += bh;
            }
            else if t.name == "div" && t.get("position") == Some("relative") {
                // 나란히 놓인 개체들
                self.f.skip(t.px("margin-top").unwrap_or(0.0));
                let (y, h) = (self.f.y, t.px("height").unwrap_or(0.0));
                let f = self.apart(|s| { (s.f.flat, s.f.frame) = (true, Some([0.0, 0.0, w, h])); s.blocks(&t.kids, base, 0.0, w) });
                self.f.stamp(f, x, y);
                self.f.atom(y, h);
                self.f.y += h;
            }
            else if t.is("cols") {
                self.f.skip(0.0);
                let gap = t.px("column-gap").unwrap_or(0.0);
                let k = if self.way.read { 1 } else { t.get("columns").and_then(|c| c.parse::<usize>().ok()).unwrap_or(1).clamp(1, 8) };
                let (from, each) = (self.f.y, (w - gap * (k - 1) as f32) / k as f32);
                self.blocks(&t.kids, base, x, each.max(8.0));
                self.f.skip(0.0);
                self.f.cols.push(Cols { from, to: self.f.y, n: k, step: each + gap, gap, even: t.get("column-fill") != Some("auto"), rule: t.get("column-rule").and_then(edge) });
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
                let (y, from, mut ink, mut p) = (self.f.y, self.f.hard.len(), base.clone(), Para::default());
                // 나란히 놓인 번호는 위로 올라가지 않고 크기만 작다.
                (ink.size, ink.tall) = (12.0 * 0.833, (1.5, false));
                let (no, rest): (Vec<Node>, Vec<Node>) = t.tags().map(|k| Node::Tag(k.clone())).partition(|n| matches!(n, Node::Tag(k) if k.name == "sup"));
                for n in &no { if let Node::Tag(k) = n { self.gather(&k.kids, &ink, &mut p) } }
                self.doc.text.push(' ');
                let start = self.doc.text.len();
                self.measure(&mut p, &ink, w);
                let wide: f32 = p.units.iter().map(|u| u.adv).sum();
                let gap = if no.is_empty() { 0.0 } else { self.lines(&Tag::default(), &mut p, &ink, x, w); wide + 6.0 };
                let low = std::mem::replace(&mut self.f.y, y);
                ink.size = 12.0;
                self.blocks(&rest, &ink, x + gap, w - gap);
                self.tie(t, start);
                self.f.skip(0.0);
                self.f.y = self.f.y.max(low);
                // 글의 음수 여백으로 이웃 각주와 겹치면 쪽을 나눌 틈이 없어진다.
                let end = self.f.y;
                for i in &mut self.f.hard[from..] { *i = i.map(|v| v.clamp(y, end)) }
            }
            else if t.is("p") || t.name == "p" { self.para(t, base, x, w) }
            else if t.is("im") { self.para(&Tag::of("", vec![Node::Tag(t.clone())]), base, x, w) }
            else {
                // 첫 문단의 위 여백은 상자까지 함께 옮긴다.
                let from = self.f.y + t.tags().next().map_or(0.0, |k| k.four("margin")[0]);
                let start = self.doc.text.len();
                self.blocks(&t.kids, base, x, w);
                self.tie(t, start);
                if let Some(h) = t.px("min-height").filter(|h| self.f.y + self.f.gap < from + h) { (self.f.y, self.f.gap) = (from + h, 0.0) }
            }
        }
    }

    fn flow(&mut self, n: &[Node], w: f32) -> Flow { self.apart(|s| s.blocks(n, &BASE, 0.0, w)) }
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
    let one = |from: f32, to: f32| Cols { from, to, n: 1, step: 0.0, gap: 0.0, even: false, rule: None };
    let mut parts: Vec<Cols> = vec![];
    f.cols.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut at = 0.0;
    for c in &f.cols {
        if c.from > at + 0.05 { parts.push(one(at, c.from)) }
        parts.push(*c);
        at = c.to;
    }
    if f.y > at + 0.05 || parts.is_empty() { parts.push(one(at, f.y)) }
    for Cols { from, to, n, step: wide, gap, even, rule } in parts {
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
            if even && got.1 >= to - 0.05 && got.2 == 0 {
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
            if let Some((w, kind, color)) = rule {
                for i in 1..got.0.len() { f.rules.push((pages.len() - 1, Rect { x: wide * i as f32 - (gap + w) / 2.0, y: top, w, h: tall, color, kind, over: false })) }
            }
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
    #[serde(default)]
    edge: [f32; 4],
    html: String,
    /// 한글이 이 구역을 나눈 쪽 수
    #[serde(default)]
    pages: Option<usize>,
}

#[derive(Deserialize)]
struct Reply { id: u64, #[serde(default)] kind: String, sections: Vec<Section>, #[serde(default)] review: Option<Review>, #[serde(default)] track: bool, #[serde(default)] styles: Vec<String> }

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
                self.doc.pages[first + i].slices.push(Slice { canvas, from, to, x: x + dx, y: y + dy, lines, rects, pics, body, who: 0 });
            }
        }
        for a in f.anchors {
            // 그림이 매인 문단이 있는 쪽
            let find = |p: &Vec<Piece>| p.iter().rfind(|p| a.y >= p.0 - 0.1 && a.y < p.1 + 0.1).map(|p| (if p.0 == f32::MIN { 0.0 } else { p.0 }, p.1, p.2, p.3));
            let Some((i, p)) = pieces.iter().enumerate().find_map(|(i, p)| Some((i, find(p)?))) else { continue };
            let spot = |k: usize, page: f32, m: [f32; 2], own: f32| {
                let (from, align, off) = &a.at[k];
                let (lo, hi) = match from.as_str() { "page" => (0.0, page), "paragraph" | "line" | "column" | "character" => (own, own + s.w - s.ml - s.mr), _ => (m[0], page - m[1]) };
                match align.as_str() { "center" => (lo + hi - a.size[k]) / 2.0, "right" | "bottom" => hi - a.size[k], "left" | "top" => lo, _ => lo + off }
            };
            let at = [spot(0, s.w, [s.ml, s.mr], x + p.2 + if a.at[0].0 == "column" { 0.0 } else { a.x }), spot(1, s.h, [mt, s.mb], y + p.3 + a.y - p.0)];
            let c = &self.doc.canvases[a.canvas as usize];
            let one = Slice { canvas: a.canvas, from: f32::MIN, to: f32::MAX, x: at[0], y: at[1], lines: 0..c.lines.len() as u32, rects: 0..c.rects.len() as u32, pics: 0..c.pics.len() as u32, body, who: 0 };
            let v = &mut self.doc.pages[first + i].slices;
            if a.front { v.push(one) } else { v.insert(0, one) }
        }
        self.doc.canvases.push(f.c);
        for (i, r) in f.rules {
            let one = Slice { canvas: self.doc.canvases.len() as u32, from: f32::MIN, to: f32::MAX, x, y, lines: 0..0, rects: 0..1, pics: 0..0, body, who: 0 };
            self.doc.pages[first + i].slices.push(one);
            self.doc.canvases.push(Canvas { rects: vec![r], ..Canvas::default() });
        }
    }

    /// 머리글을 놓는다. `own`이면 고치고 있는 것이라 본문처럼 놓는다. 고칠 수 있는 것이면 그 문단들도 준다.
    fn head(&mut self, html: &str, w: f32, own: bool) -> (Flow, Option<[u32; 2]>) {
        // 머리글의 글은 본문을 찾을 때 끼지 않는다.
        let old = (self.doc.pins.len(), self.bits.len(), self.doc.seats.len(), self.doc.spots.len());
        let side = std::mem::take(&mut self.doc.side);
        let cells = self.doc.cells.len();
        let text = if own { String::new() } else { std::mem::replace(&mut self.doc.text, side) };
        let mut n = parse(html);
        settle(&mut n, false, self.way.marks);
        let mut f = self.flow(&n, w);
        self.bits.truncate(old.1);
        let on = || self.doc.seats[old.2..].iter().map(|s| s.at[0]);
        let paras = on().min().zip(on().max()).map(|(a, b)| [a, b]);
        // 본문 끝의 여백은 쪽을 넘기지 않지만, 머리글의 여백은 본문을 민다.
        f.y += f.gap;
        if own {
            // 한글의 쪽 번호처럼 문단이 아닌 글은 고를 수 없다.
            let text = self.doc.seats[old.2..].iter().fold(u32::MAX..0, |t, s| t.start.min(s.text.start)..t.end.max(s.text.end + 1));
            self.doc.band = paras.map(|p| (p, text.start..text.end.min(self.doc.text.len() as u32)));
            return (f, paras);
        }
        self.doc.pins.truncate(old.0);
        self.doc.seats.truncate(old.2);
        self.doc.spots.truncate(old.3);
        self.doc.side = std::mem::replace(&mut self.doc.text, text);
        for c in &mut self.doc.cells[cells..] { c.text = u32::MAX..u32::MAX }
        (f, paras)
    }

    /// 놓고 쪽을 나눈다. 글꼴이 달라 한글이 담은 쪽 수(`want`)를 조금 넘치면, 지금 앱처럼 넘친 만큼 줄여 다시 놓는다.
    fn fit(&mut self, n: &[Node], w: f32, height: f32, want: Option<usize>) -> (Flow, Vec<Vec<Piece>>) {
        let old = (self.doc.text.len(), self.doc.canvases.len(), self.doc.pics.len(), self.doc.pins.len(), self.bits.len(), self.doc.seats.len(), self.doc.spots.len());
        let mut lay = |z: f32| {
            self.doc.text.truncate(old.0);
            self.doc.canvases.truncate(old.1);
            self.doc.pics.truncate(old.2);
            self.doc.pins.truncate(old.3);
            self.bits.truncate(old.4);
            self.doc.seats.truncate(old.5);
            self.doc.spots.truncate(old.6);
            for c in &mut self.doc.cells { if c.text.start >= old.0 as u32 { c.text = u32::MAX..u32::MAX } }
            let mut f = self.flow(n, w / z);
            if z != 1.0 { f.zoom(z) }
            let p = paginate(&mut f, height);
            (f, p)
        };
        let mut got = lay(1.0);
        let Some(want) = want.filter(|n| *n > 0) else { return got };
        if tags(n).any(|t| t.is("cols") || t.is("notes")) { return got }
        let mut z = 1.0;
        for _ in 0..5 {
            if got.1.len() <= want { return got }
            let used = (got.1.len() - 1) as f32 + got.1.last().unwrap().iter().map(|p| p.3 + p.1 - p.0).fold(0.0, f32::max) / height;
            z *= (want as f32 / used * 0.995).max(0.97);
            if z < 0.86 || used > want as f32 + 1.0 { break }
            got = lay(z);
        }
        if got.1.len() <= want { got } else { lay(1.0) }
    }

    /// 엔진의 답을 받아 모든 쪽을 놓는다.
    pub fn open(mut self, bytes: Vec<u8>) -> Result<Doc, String> {
        let r: Reply = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        drop(bytes);
        self.doc.id = r.id;
        self.hwp = r.kind == "hwp";
        // 메모 번호는 놓기 전에 정해 두어야 글 속에 적을 수 있다.
        if let Some(v) = &r.review {
            let said = r.sections.iter().flat_map(|s| s.html.split("data-c=\"").skip(1)).filter_map(|s| s.split('"').next()?.parse().ok());
            for c in said.chain(0..v.memos.len() as u32) { if (c as usize) < v.memos.len() && !self.doc.order.contains(&c) { self.doc.order.push(c) } }
        }
        self.doc.review = r.review;
        self.doc.track = r.track;
        self.doc.styles = r.styles;
        let mut nth = 0;
        if self.way.read {
            let [w, x, y] = READ;
            let f = self.apart(|s| for k in &r.sections {
                let mut n = parse(&k.html);
                count(&mut n, &mut nth);
                settle(&mut n, false, s.way.marks);
                s.blocks(&n, &BASE, 0.0, w);
            });
            self.roll(f, w + x * 2.0, x, y);
            return self.finish();
        }
        let mut made = vec![];
        let mut no = 1;
        for s in &r.sections {
            let w = (s.w - s.ml - s.mr).max(20.0);
            let mut tall = [0.0_f32; 2];
            let old = (self.doc.canvases.len(), self.doc.pics.len(), self.doc.side.len());
            for (k, html) in &s.hf { let h = self.head(html, w, false).0.y; let i = k.starts_with("footer") as usize; tall[i] = tall[i].max(h) }
            self.doc.canvases.truncate(old.0);
            self.doc.pics.truncate(old.1);
            self.doc.side.truncate(old.2);
            let top = s.mt.max((s.h * 0.4).min(s.hd + tall[0]));
            let foot = s.mb.max((s.h * 0.4).min(s.ft + tall[1]));
            let height = (s.h - top - foot).floor().max(40.0);
            let first = self.doc.pages.len();
            let mut n = parse(&s.html);
            count(&mut n, &mut nth);
            settle(&mut n, false, self.way.marks);
            // 한글이 쪽을 나눈 곳마다 따로 놓는다: (한글에서 앞에 있던 쪽 수, 그 뒤의 글)
            let mut parts: Vec<(usize, Vec<Node>)> = vec![(0, vec![])];
            for k in n {
                match &k { Node::Tag(t) if t.is("break") && t.a("data-at").is_some() => parts.push((t.a("data-at").and_then(|v| v.parse().ok()).unwrap_or(0), vec![])), _ => parts.last_mut().unwrap().1.push(k) }
            }
            let ends: Vec<Option<usize>> = (1..=parts.len()).map(|i| parts.get(i).map(|p| p.0).or(s.pages)).collect();
            let whole = parts.iter().all(|p| p.1.is_empty());
            for ((at, n), end) in parts.iter().zip(ends) {
                if n.is_empty() && !whole { continue }
                let (f, pieces) = self.fit(n, w, height, end.filter(|_| s.pages.is_some()).map(|e| e.saturating_sub(*at)));
                let from = self.doc.pages.len();
                self.doc.pages.extend(pieces.iter().map(|_| Page { body: [top, s.h - foot], edge: s.edge, title: s.title, ..Page::new(s.w, s.h, vec![]) }));
                self.place(f, &pieces, from, s.ml, top, s, top, true);
            }
            if let Some(n) = s.start { no = n as u32 }
            let count = self.doc.pages.len() - first;
            made.push((first, count, no));
            no += count as u32;
        }
        let total = self.doc.pages.len().to_string();
        for (s, (first, count, no)) in r.sections.iter().zip(made) {
            for i in 0..count {
                let page = no + i as u32;
                let kind = if i == 0 && s.title { "first" } else if page % 2 == 0 && ["header-even", "footer-even"].iter().any(|k| s.hf.contains_key(*k)) { "even" } else { "default" };
                self.doc.pages[first + i].kind = kind;
                for name in ["header", "footer"] {
                    let Some(html) = s.hf.get(&format!("{name}-{kind}")) else { continue };
                    let label = s.nums.as_ref().and_then(|n| n.get(page.saturating_sub(1) as usize)).cloned().unwrap_or(page.to_string());
                    self.numbers = Numbers { page, label, total: total.clone(), section: count.to_string() };
                    // shortcut: 머리글을 쪽마다 다시 놓는다. 수천 쪽에서 느리면 번호가 없는 것은 돌려 쓴다.
                    let at = ((first + i) as u32, name == "footer");
                    let own = self.way.band == Some(at);
                    let (f, paras) = self.head(html, (s.w - s.ml - s.mr).max(20.0), own);
                    if let Some(paras) = paras { self.doc.bands.push(Band { page: at.0, foot: at.1, paras }) }
                    let y = if name == "header" { s.hd } else { s.h - s.ft - f.y };
                    self.place(f, &[vec![(f32::MIN, f32::MAX, 0.0, 0.0)]], first + i, s.ml, y, s, s.mt, own);
                }
            }
        }
        self.finish()
    }

    /// 쪽을 위에서부터 늘어놓는다.
    fn finish(mut self) -> Result<Doc, String> {
        if self.doc.pages.is_empty() { return Err("보여 줄 쪽이 없습니다.".into()) }
        self.doc.stack(self.way.two);
        self.titles();
        self.doc.paras = self.bits.iter().map(|b| [b.no, b.text.start]).collect();
        for c in &mut self.doc.canvases { c.glyphs.shrink_to_fit(); c.lines.shrink_to_fit(); c.runs.shrink_to_fit(); c.rects.shrink_to_fit() }
        Ok(self.doc)
    }
}

impl Doc {
    /// 쪽을 위에서부터 늘어놓는다. `two`이면 두 쪽씩 나란히 놓는다.
    pub fn stack(&mut self, two: bool) {
        let (mut y, gap) = (crate::paper::TOP, crate::paper::GAP);
        for row in self.pages.chunks_mut(if two { 2 } else { 1 }) {
            let h = row.iter().map(|p| p.h).fold(0.0, f32::max);
            for (i, p) in row.iter_mut().enumerate() { p.y = y; p.x = match (two, i) { (false, _) => -p.w / 2.0, (_, 0) => -p.w - gap / 2.0, _ => gap / 2.0 } }
            y += h + gap;
        }
    }
}

impl Maker {
    /// 차례를 모은다. 제목 스타일이 없으면 굵거나 큰 짧은 문단이 고르게 나올 때만 그것을 제목으로 본다. 지금 앱과 같다.
    fn titles(&mut self) {
        let d = &self.doc;
        let say = |r: &Range<u32>| d.text[r.start as usize..r.end as usize].replace('\u{fffc}', "").split_whitespace().collect::<Vec<_>>().join(" ");
        let mut l: Vec<(u32, u8, String)> = d.pins.iter().filter_map(|(r, p)| match p { Pin::Head(l) => Some((r.start, *l, say(r))), _ => None }).filter(|h| !h.2.is_empty()).collect();
        if l.is_empty() && !d.deck {
            let all: Vec<(&Bit, String)> = self.bits.iter().filter(|b| b.top).map(|b| (b, say(&b.text))).filter(|b| !b.1.is_empty()).collect();
            let mut sizes: HashMap<u32, usize> = HashMap::new();
            for (b, t) in &all { *sizes.entry(b.size.to_bits()).or_default() += t.chars().count() }
            let usual = sizes.into_iter().max_by_key(|s| (s.1, s.0)).map_or(0.0, |s| f32::from_bits(s.0));
            let heads: Vec<_> = all.iter().filter(|(b, t)| t.chars().count() <= 60 && !t.ends_with(['.', ',', ';', ':', '。']) && t.contains(char::is_alphanumeric) && (b.size >= usual * 1.15 || b.bold)).collect();
            if heads.len() >= 3 && heads.len() * 4 <= all.len() {
                let mut steps: Vec<f32> = heads.iter().map(|h| h.0.size).collect();
                steps.sort_by(|a, b| b.total_cmp(a));
                steps.dedup();
                l = heads.into_iter().map(|(b, t)| (b.text.start, steps.iter().position(|s| *s == b.size).unwrap_or(0).min(2) as u8, t.clone())).collect();
            }
        }
        if l.is_empty() { return }
        let mut at: Vec<(u32, u32, f32)> = d.pages.iter().enumerate().flat_map(|(i, p)| p.slices.iter().filter(|s| s.body).flat_map(move |s| d.lines(s).map(move |l| (l.text.start, i as u32, s.y + l.y - s.zero())))).collect();
        at.sort_by_key(|a| a.0);
        self.doc.heads = l.into_iter().filter_map(|(t, level, text)| { let (_, page, y) = *at.get(at.partition_point(|a| a.0 <= t).checked_sub(1)?)?; Some(Head { page, y, level, text: text.chars().take(200).collect() }) }).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maker() -> Maker { Maker::new(Arc::new(TextSystem::new(crate::grid::test_text()))) }

    /// 폭 200, 본문 높이 100인 종이에 놓고 쪽마다의 줄을 (x, y, 폭, 글)로 돌려준다.
    fn set(html: &str) -> (Doc, Vec<Vec<(f32, f32, f32, String)>>) {
        let body = serde_json::json!({ "id": 0, "sections": [{ "w": 240, "h": 140, "mt": 20, "mb": 20, "ml": 20, "mr": 20, "hd": 0, "ft": 0, "html": html }] });
        let d = maker().open(body.to_string().into_bytes()).unwrap();
        let pages = d.pages.iter().map(|p| p.slices.iter().flat_map(|s| {
            d.canvases[s.canvas as usize].lines[s.lines.start as usize..s.lines.end as usize].iter().filter(|l| s.has(l.y + l.base))
                .map(|l| (s.x + l.x, s.y + l.y - s.zero(), l.w, d.text[l.text.start as usize..l.text.end as usize].trim().to_string()))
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
    fn reads_right_to_left() {
        let (d, pages) = set(&p("direction:rtl;", "<span>אבג 12 </span><b>דה</b>"));
        let c = &d.canvases[0];
        let l = &c.lines[0];
        // 오른쪽 끝에 붙고, 뒤에 읽을 글자가 왼쪽에 오며, 숫자는 그대로 읽는다.
        assert!((pages[0][0].0 + l.w - 220.0).abs() < 0.1);
        let g: Vec<_> = c.glyphs.iter().map(|g| g.at as usize).collect();
        let at = |s: &str| g.iter().position(|a| *a == d.text.find(s).unwrap()).unwrap();
        assert!(at("ה") < at("ד") && at("ד") < at("1") && at("1") < at("2") && at("2") < at("ג") && at("ג") < at("א"), "{g:?}");
        assert!(c.glyphs.is_sorted_by(|a, b| a.x <= b.x));
        // 방향만 뒤집는 표시가 있어도 읽는 차례를 지킨다.
        assert_eq!(set(&p("", "a \u{202e}bc de")).0.find("bc de").len(), 1);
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

    fn hwp(sections: serde_json::Value) -> Doc { maker().open(serde_json::json!({ "id": 0, "kind": "hwp", "sections": [sections] }).to_string().into_bytes()).unwrap() }

    #[test]
    fn hangul_spaces_are_half_an_em() {
        let wide = |s: &str| hwp(serde_json::json!({ "w": 240, "h": 140, "mt": 20, "mb": 20, "ml": 20, "mr": 20, "hd": 0, "ft": 0, "html": format!("<div class=\"p\" style=\"font-family:hwp;font-size:12px;line-height:20px\">{s}</div>") })).canvases[0].lines[0].w;
        assert!((wide("a b") - wide("ab") - 6.0).abs() < 0.01);
        // 문단 끝의 빈칸도 자리를 차지한다.
        assert!((wide("ab ") - wide("ab") - 6.0).abs() < 0.01);
    }

    #[test]
    fn shrinks_a_page_that_barely_overflows() {
        let pages = |n: usize| hwp(serde_json::json!({ "w": 240, "h": 140, "mt": 20, "mb": 20, "ml": 20, "mr": 20, "hd": 0, "ft": 0, "pages": 2,
            "html": p("line-height:17px;", "a").repeat(n) + "<div class=\"break\" data-at=\"1\"></div>" + &p("", "z") })).pages.len();
        // 102픽셀은 줄여서 한 쪽에 담고, 153픽셀은 그대로 넘긴다.
        assert_eq!([pages(6), pages(9)], [2, 3]);
    }

    #[test]
    fn notes_go_on_to_the_next_page() {
        let note = format!("<div class=\"note\"><sup>1)</sup><div>{}</div></div>", p("margin:-4px 0px -4px 0px;", "n"));
        let d = hwp(serde_json::json!({ "w": 240, "h": 140, "mt": 20, "mb": 20, "ml": 20, "mr": 20, "hd": 0, "ft": 0, "html": format!("<div class=\"notes\">{}</div>", note.repeat(12)) }));
        assert!(d.pages.len() > 1 && d.pages.iter().flat_map(|p| &p.slices).all(|s| s.to - s.from <= 100.1));
    }

    #[test]
    fn opens_a_hangul_document() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/공문.hwpx");
        let d = maker().open(crate::sheet::ask("/api/open", serde_json::json!({ "path": path })).unwrap()).unwrap();
        let s = d.pages[3].slices.iter().find(|s| s.body).unwrap();
        let last: Vec<_> = d.canvases[s.canvas as usize].lines[s.lines.start as usize..s.lines.end as usize].iter().filter(|l| s.has(l.y + l.base)).map(|l| d.text[l.text.start as usize..l.text.end as usize].trim()).collect();
        assert_eq!((d.pages.len(), &last[last.len() - 2..]), (4, &["1)", "시범 운영 결과는 다음 달에 따로 알린다."][..]));
    }

    #[test]
    fn documents_know_their_headings_links_and_changes() {
        let read = |name: &str, way: Way| { let mut m = maker(); m.way = way; let crate::view::Opened::Pages(d) = crate::view::load(&format!("{}/../tests/samples/{name}", env!("CARGO_MANIFEST_DIR")), m).unwrap() else { panic!() }; d };
        let d = read("보고서.docx", Way::default());
        assert!(d.heads.len() > 2 && d.heads.windows(2).all(|h| (h[0].page, h[0].y) <= (h[1].page, h[1].y)), "{:?}", d.heads.iter().map(|h| (h.page, h.y, &h.text)).collect::<Vec<_>>());
        // 문서 안을 가리키는 링크에는 가는 곳이 있다.
        for (_, p) in &d.pins { if let Pin::Link(Goal::Id(i)) = p { assert!(d.pins.iter().any(|q| matches!(&q.1, Pin::Id(k) | Pin::Note(k) if k == i)), "{i}") } }

        let (plain, marked) = (read("검토.docx", Way::default()), read("검토.docx", Way { marks: true, ..Way::default() }));
        let n = |d: &Doc| [d.pins.iter().filter(|p| matches!(p.1, Pin::Memo(_))).count(), d.pins.iter().filter(|p| matches!(p.1, Pin::Edit(_))).map(|p| if let Pin::Edit(e) = p.1 { e } else { 0 }).collect::<std::collections::HashSet<_>>().len()];
        let v = marked.review.as_ref().unwrap();
        // 바뀐 곳 둘은 머리글에 있다.
        assert_eq!((n(&plain), n(&marked)), ([0, 0], [v.memos.len(), v.changes.len() - 2]));
        assert!(marked.text.len() > plain.text.len() && !marked.text.contains('¶'));
        // 지운 문단이 사라져도 남은 문단의 번호는 그대로다.
        let say = |d: &Doc, no: u32| d.paras.iter().find(|p| p[0] == no).map(|p| d.text[p[1] as usize..].lines().next().unwrap_or("").to_string());
        let last = plain.paras.last().unwrap()[0];
        assert_eq!((marked.paras.last().unwrap()[0], say(&plain, last)), (last, say(&marked, last)));

        let two = read("보고서.docx", Way { two: true, ..Way::default() });
        assert!(two.pages.len() > 1 && two.pages[0].y == two.pages[1].y && two.pages[0].x + two.pages[0].w < two.pages[1].x);
        let one = read("보고서.docx", Way { read: true, ..Way::default() });
        assert_eq!((one.pages.len(), one.heads.len()), (1, d.heads.len()));
    }
}
