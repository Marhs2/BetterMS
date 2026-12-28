//! 한글 문서(HWP·HWPX)가 함께 쓰는 문서 꼴과, 그것을 Word와 같은 쪽 화면의 HTML로 바꾸는 일.
//! 읽는 일은 `hwp5`(이진)와 `hwpx`(XML)가, 그림·도형·수식은 `hwpdraw`가 맡는다.
//! 길이는 HWPUNIT(1/7200인치)이고 화면의 1px은 75다. 번호로 된 종류 값은 HWP 5.0의 번호를 따른다.

use crate::hwpdraw::{self, Fill, Shape};
use crate::ooxml::{esc, font_name, number, Res, Size};
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

pub const UNIT: f64 = 75.0;
pub const LOCKED: &str = "암호가 걸린 한글 문서입니다. 한글에서 암호를 풀어 저장한 뒤 다시 열어 주세요.";
/// 표 안의 표를 이보다 깊게 그리면 브라우저의 요소 깊이 한계(512)에 걸려 글이 뒤섞인다.
const DEEP: u32 = 40;

// ───────────────────────── 문서 꼴 ─────────────────────────

#[derive(Default)]
pub struct Doc {
    pub id: u32,
    /// 언어(한글·영문·한자·일어·외국어·기호·사용자)마다 따로 있는 글꼴 이름
    pub fonts: [HashMap<u32, String>; 7],
    pub chars: HashMap<u32, Char>,
    pub paras: HashMap<u32, ParaPr>,
    pub borders: HashMap<u32, Border>,
    pub tabs: HashMap<u32, Tabs>,
    pub nums: HashMap<u32, Vec<Level>>,
    pub bullets: HashMap<u32, Level>,
    /// 스타일 번호 → (이름, 글자 모양)
    pub styles: HashMap<u32, (String, u32)>,
    /// Word의 줄 높이를 따르게 만든 문서인지
    pub word: bool,
    pub sections: Vec<Section>,
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Line {
    pub kind: u8,
    /// 굵기(px)
    pub w: f64,
    pub color: u32,
}

#[derive(Default, Clone)]
pub struct Border {
    /// 왼쪽, 오른쪽, 위, 아래
    pub side: [Line; 4],
    /// 대각선 `/`, `\`
    pub slash: (bool, bool),
    pub diag: Line,
    pub fill: Fill,
}

#[derive(Clone)]
pub struct Char {
    pub size: f64,
    pub font: [u32; 7],
    /// 장평, 자간, 상대 크기, 글자 위치 (%)
    pub ratio: [f64; 7],
    pub gap: [f64; 7],
    pub rel: [f64; 7],
    pub up: [f64; 7],
    pub bold: bool,
    pub italic: bool,
    pub outline: bool,
    pub shadow: Option<u32>,
    pub sup: bool,
    pub sub: bool,
    /// 밑줄: (글자 위인지, 선 모양, 색)
    pub under: Option<(bool, u8, u32)>,
    pub strike: Option<(u8, u32)>,
    pub dot: u8,
    pub color: u32,
    pub shade: Option<u32>,
    pub border: u32,
    /// 빈칸의 폭을 글꼴에서 가져올지
    pub space: bool,
}

impl Default for Char {
    fn default() -> Char {
        let all = |v| [v; 7];
        Char {
            size: 1000.0, font: [0; 7], ratio: all(100.0), gap: all(0.0), rel: all(100.0), up: all(0.0), bold: false, italic: false,
            outline: false, shadow: None, sup: false, sub: false, under: None, strike: None, dot: 0, color: 0, shade: None, border: 0, space: false,
        }
    }
}

#[derive(Clone)]
pub struct ParaPr {
    /// 0 양쪽, 1 왼쪽, 2 오른쪽, 3 가운데, 4 배분, 5 나눔
    pub align: u8,
    /// (0 글자에 따라 %, 1 고정, 2 여백만, 3 최소, 값)
    pub line: (u8, f64),
    pub left: f64,
    pub right: f64,
    pub indent: f64,
    pub before: f64,
    pub after: f64,
    pub tab: u32,
    /// 0 없음, 1 개요, 2 번호, 3 글머리표
    pub head: u8,
    pub num: u32,
    pub level: usize,
    pub border: u32,
    /// 테두리와 글 사이: 왼쪽, 오른쪽, 위, 아래
    pub inset: [f64; 4],
    pub keep_next: bool,
    pub keep_lines: bool,
    /// 외톨이줄 보호
    pub no_orphan: bool,
    pub page_before: bool,
    /// 한글을 글자 단위로 줄바꿈하는지. 아니면 어절 단위다.
    pub by_char: bool,
}

impl Default for ParaPr {
    fn default() -> ParaPr {
        ParaPr {
            align: 0, line: (0, 160.0), left: 0.0, right: 0.0, indent: 0.0, before: 0.0, after: 0.0, tab: 0, head: 0, num: 0, level: 0,
            border: 0, inset: [0.0; 4], keep_next: false, keep_lines: false, no_orphan: false, page_before: false, by_char: true,
        }
    }
}

#[derive(Default, Clone)]
pub struct Tabs {
    /// (위치, 0 왼쪽 1 오른쪽 2 가운데 3 소수점, 채움 선 모양)
    pub at: Vec<(f64, u8, u8)>,
    pub auto_right: bool,
}

/// 번호 한 수준, 또는 글머리표 하나.
#[derive(Default, Clone)]
pub struct Level {
    pub fmt: u8,
    /// `^1.` 꼴의 본보기, 또는 글머리표 글자
    pub text: String,
    pub start: i64,
    pub chr: Option<u32>,
    /// 본문과의 거리: 글자 크기의 %, 또는 길이
    pub gap: f64,
    pub gap_fixed: bool,
    pub widen: f64,
    /// 이어지는 줄을 첫 줄의 글에 맞춘다.
    pub auto: bool,
}

#[derive(Clone, Copy)]
pub struct Page {
    pub w: f64,
    pub h: f64,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub head: f64,
    pub foot: f64,
    pub gutter: f64,
}

impl Default for Page {
    fn default() -> Page {
        Page { w: 59528.0, h: 84188.0, left: 8504.0, right: 8504.0, top: 5668.0, bottom: 4252.0, head: 4252.0, foot: 4252.0, gutter: 0.0 }
    }
}

#[derive(Default)]
pub struct Section {
    pub page: Page,
    /// 개요 번호 모양
    pub outline: u32,
    pub tab: f64,
    /// 첫 쪽에서 감출 것: 1 머리말, 2 꼬리말, 4 바탕쪽, 8 테두리, 16 배경, 32 쪽 번호
    pub hide: u32,
    /// 첫 쪽이 아닌 쪽에서 감추는 것.
    pub rest: u32,
    pub start: Option<i64>,
    /// 쪽 테두리/배경: (모양, 종이 기준인지, 왼쪽·오른쪽·위·아래 간격)
    pub frame: Option<(u32, bool, [f64; 4])>,
    /// 바탕쪽: (0 양쪽, 1 짝수, 2 홀수, 내용)
    pub masters: Vec<(u8, Vec<Para>)>,
    pub paras: Vec<Para>,
}

#[derive(Default)]
pub struct Para {
    pub shape: u32,
    pub style: u32,
    /// 앞에서 나눔: 2 다단, 4 쪽, 8 단
    pub brk: u8,
    /// (글자 모양, 내용)
    pub runs: Vec<(u32, Item)>,
    /// 문단 끝의 글자 모양. 빈 줄의 높이를 정한다.
    pub end: u32,
    /// 한글이 저장해 둔 줄마다의 세로 자리(쪽 본문의 위 끝부터).
    pub lines: Vec<i32>,
    /// 고칠 수 있게 열었을 때의 문단 번호와, `runs`마다의 [시작하는 자리, 차지하는 자리 수]
    pub seat: Option<u32>,
    pub at: Vec<[u32; 2]>,
}

impl Para {
    /// 연결된 글상자: 파일에는 글이 첫 상자에 모두 들어 있다. 줄의 자리가 처음으로 돌아간 곳부터 다음 빈 상자로 옮긴다.
    pub fn link(&mut self) {
        let mut boxes: Vec<_> = self.runs.iter_mut().filter_map(|r| match &mut r.1 {
            Item::Obj(b) => match &mut b.what { What::Shape(s) => s.text.as_mut(), _ => None },
            _ => None,
        }).collect();
        for i in 1..boxes.len() {
            let (from, to) = boxes.split_at_mut(i);
            let from = &mut from[i - 1].paras;
            let cut = from.windows(2).position(|w| matches!((w[0].lines.last(), w[1].lines.first()), (Some(a), Some(b)) if b < a));
            let next = to.iter_mut().find(|t| t.paras.iter().all(|p| p.runs.is_empty() && p.lines.is_empty()));
            if let (Some(k), Some(next)) = (cut, next) {
                next.paras = from.split_off(k + 1);
            }
        }
    }
}

pub enum Item {
    Text(String),
    Tab,
    Br,
    Obj(Box<Obj>),
    Note(Box<Note>),
    /// 메모의 시작과, 번호로 짝을 찾는 끝
    Memo(Box<Memo>),
    Said(String),
    /// 하이퍼링크의 시작. 다른 필드는 주소가 없다.
    Open(Option<String>),
    Close,
    /// 자동 번호 (0 쪽, 1 각주, 2 미주, 3 그림, 4 표, 5 수식, 6 전체 쪽수)
    Num(Num),
    /// 머리말·꼬리말: (꼬리말인지, 0 양쪽 1 짝수 2 홀수, 내용)
    Band(bool, u8, Vec<Para>),
    PageNo(PageNo),
    /// 쪽 번호를 새로 시작
    Restart(i64),
    Hide(u32),
    Cols(Cols),
    Mark(String),
    Ruby(String, String),
    /// 글자 겹침: (글자, 1 원 2 반전 원 3 사각형 4 반전 사각형)
    Over(String, u8),
    /// 형광펜의 시작(색)과 끝
    Pen(Option<u32>),
    /// 변경 내용 추적에서 지운 글의 시작과 끝
    Del(bool),
}

#[derive(Default, Clone)]
pub struct Num {
    pub kind: u8,
    pub n: i64,
    pub fmt: u8,
    pub pre: String,
    pub post: String,
    pub sup: bool,
}

pub struct Note {
    /// 0 각주, 1 미주
    pub kind: u8,
    pub num: Num,
    pub paras: Vec<Para>,
}

#[derive(Default)]
pub struct Memo {
    /// 비었으면 고칠 수 없다. 같은 것이 또 나오면 처음 것에 글을 보탠다.
    pub id: String,
    pub who: String,
    pub when: Option<String>,
    /// 끝이 따로 적혀 있는지
    pub open: bool,
    pub paras: Vec<Para>,
}

#[derive(Default, Clone)]
pub struct PageNo {
    /// 0 없음, 1~3 위, 4~6 아래 (왼쪽·가운데·오른쪽), 7~10 바깥쪽 위·아래, 안쪽 위·아래
    pub pos: u8,
    pub fmt: u8,
    pub side: String,
}

#[derive(Default, Clone, PartialEq)]
pub struct Cols {
    pub n: u32,
    pub gap: f64,
    pub balance: bool,
    pub rule: Line,
}

/// 표·그림·도형·수식 하나와 그 자리.
#[derive(Default)]
pub struct Obj {
    pub inline: bool,
    /// 0 어울림, 1 자리 차지, 2 글 뒤, 3 글 앞
    pub wrap: u8,
    /// 가로 기준(0 종이, 1 쪽, 2 단, 3 문단), 세로 기준(0 종이, 1 쪽, 2 문단)
    pub rel: (u8, u8),
    /// 0 왼쪽/위, 1 가운데, 2 오른쪽/아래
    pub align: (u8, u8),
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// 겹치는 순서
    pub z: i32,
    /// 바깥 여백: 왼쪽, 오른쪽, 위, 아래
    pub out: [f64; 4],
    /// 돌리기 전의 크기와 각도, 뒤집기
    pub turn: Option<Turn>,
    /// 캡션: (0 왼쪽, 1 오른쪽, 2 위, 3 아래), 간격, 내용
    pub cap: Option<(u8, f64, Vec<Para>)>,
    pub what: What,
}

#[derive(Clone, Copy)]
pub struct Turn {
    pub w: f64,
    pub h: f64,
    pub deg: f64,
    pub flip: (bool, bool),
}

#[derive(Default)]
pub enum What {
    #[default]
    None,
    Table(Table),
    Shape(Box<Shape>),
    Pic(Box<hwpdraw::Pic>),
    Group(Vec<Obj>),
    /// (스크립트, 글자 크기, 색)
    Eq(String, f64, u32),
    /// 다른 모듈이 그린 HTML (차트)
    Html(String),
    /// 그릴 수 없는 개체. 무엇인지는 알린다.
    Lost(String),
}

#[derive(Default)]
pub struct Table {
    pub gap: f64,
    /// 0 나누지 않음, 1 줄 사이에서만 나눔, 2 나눔
    pub split: u8,
    pub repeat: bool,
    pub cells: Vec<Td>,
    /// 셀 영역의 배경: (첫 줄, 첫 칸, 끝 줄, 끝 칸, 모양)
    pub zones: Vec<([usize; 4], u32)>,
}

#[derive(Default)]
pub struct Td {
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    pub w: f64,
    pub h: f64,
    pub pad: [f64; 4],
    pub border: u32,
    /// 0 위, 1 가운데, 2 아래
    pub valign: u8,
    /// 세로쓰기: 1 영문 눕힘, 2 영문 세움
    pub upright: u8,
    pub head: bool,
    pub paras: Vec<Para>,
}

impl Table {
    /// 셀이 하나도 시작하지 않는 줄과 칸을 없앤다. 크기를 부풀린 표도 셀 수보다 커지지 않는다.
    pub fn tidy(mut self) -> Table {
        let starts = |mut v: Vec<usize>| {
            v.sort_unstable();
            v.dedup();
            v
        };
        let rows = starts(self.cells.iter().map(|c| c.row).collect());
        let cols = starts(self.cells.iter().map(|c| c.col).collect());
        let fit = |list: &[usize], at: &mut usize, n: &mut usize| {
            let from = list.partition_point(|v| v < at);
            *n = (list.partition_point(|v| *v < at.saturating_add(*n)) - from).max(1);
            *at = from;
        };
        for c in &mut self.cells {
            fit(&rows, &mut c.row, &mut c.rows);
            fit(&cols, &mut c.col, &mut c.cols);
            c.cols = c.cols.min(1000);
        }
        for ([r0, c0, r1, c1], _) in &mut self.zones {
            (*r0, *r1) = (rows.partition_point(|v| v < r0), rows.partition_point(|v| v <= r1).saturating_sub(1));
            (*c0, *c1) = (cols.partition_point(|v| v < c0), cols.partition_point(|v| v <= c1).saturating_sub(1));
        }
        self
    }
}

/// 하이퍼링크의 명령(`https\://…;1;0;0;`)에서 열어도 되는 주소만 꺼낸다.
pub fn address(raw: &str) -> Option<String> {
    let mut s = String::new();
    let mut it = raw.trim().chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => s.extend(it.next()),
            ';' => break,
            _ => s.push(c),
        }
    }
    let low = s.to_ascii_lowercase();
    match s.strip_prefix(['?', '#']) {
        Some(mark) => (!mark.is_empty()).then(|| format!("#{mark}")),
        None if low.starts_with("www.") => Some(format!("http://{s}")),
        None => ["http://", "https://", "mailto:", "ftp://"].iter().any(|p| low.starts_with(p)).then_some(s),
    }
}

// ───────────────────────── HTML ─────────────────────────

/// 글이 놓이는 자리.
#[derive(Clone, Copy)]
pub struct Cx {
    /// 쓸 수 있는 폭(px)
    pub w: f64,
    pub deep: u32,
    /// 셀·글상자 안: 첫 줄 위와 끝 줄 아래의 줄 간격을 두지 않는다.
    pub boxed: bool,
    /// 머리말처럼 모든 쪽에 되풀이되는 자리면, 그 상자의 종이 위 좌표.
    pub band: Option<(f64, f64)>,
}

/// 종이의 치수(px).
#[derive(Default, Clone, Copy)]
struct Geo {
    w: f64,
    h: f64,
    ml: f64,
    mr: f64,
    mt: f64,
    mb: f64,
    hd: f64,
    ft: f64,
    /// 본문을 끌어올린 길이
    lead: f64,
}

pub struct Render<'a> {
    pub doc: &'a Doc,
    css: RefCell<HashMap<(u32, usize), Rc<str>>>,
    geo: Cell<Geo>,
    tab: Cell<f64>,
    outline: Cell<u32>,
    counts: RefCell<HashMap<(bool, u32), [i64; 10]>>,
    notes: RefCell<Vec<(u8, String)>>,
    /// 메모와, 이름과 메모 번호의 짝
    memos: RefCell<(Vec<Value>, Vec<String>, HashMap<String, usize>)>,
    heads: Cell<u32>,
    /// 각주를 적는 동안에는 글의 자리를 적지 않는다.
    mute: Cell<bool>,
    plain: (Char, ParaPr),
    size: Size,
}

/// 문서 → `{type:"pages", sections}`.
pub fn view(doc: &Doc) -> Res<Value> {
    let r = Render {
        doc, css: RefCell::default(), geo: Cell::default(), tab: Cell::new(0.0), outline: Cell::new(0), counts: RefCell::default(),
        notes: RefCell::default(), memos: RefCell::default(), heads: Cell::new(0), mute: Cell::new(false), plain: Default::default(), size: Size::default(),
    };
    let mut out: Vec<Value> = vec![];
    let mut hold = Hold::default();
    for s in &doc.sections {
        r.section(s, &mut hold, &mut out);
        r.size.check()?;
    }
    let Some(last) = out.last_mut() else { return Err("문서에 표시할 내용이 없습니다.".into()) };
    // shortcut: 각주는 쪽 아래가 아니라 문서 끝에 모은다. 쪽 아래에 두려면 쪽 나누기를 직접 계산해야 한다.
    let notes = r.notes.take();
    for kind in 0..2 {
        let list: String = notes.iter().filter(|n| n.0 == kind).map(|n| n.1.as_str()).collect();
        if !list.is_empty() {
            last["html"] = json!(format!("{}<div class=\"notes\">{list}</div>", last["html"].as_str().unwrap_or("")));
        }
    }
    let mut o = json!({ "type": "pages", "sections": out });
    let (memos, people, _) = r.memos.take();
    if !memos.is_empty() { o["review"] = json!({ "people": people, "changes": [], "memos": memos }) }
    Ok(o)
}

/// 서식을 뺀 글
fn said(l: &[Para]) -> String {
    let one = |p: &Para| p.runs.iter().map(|r| match &r.1 { Item::Text(t) => t.as_str(), Item::Tab => "\t", Item::Br => "\n", Item::Obj(b) => if matches!(b.what, What::Table(_)) { "(표)" } else { "(그림)" }, _ => "" }).collect::<String>();
    l.iter().map(one).collect::<Vec<_>>().join("\n")
}

/// 다시 정할 때까지 이어지는 머리말·꼬리말·쪽 번호.
#[derive(Default)]
struct Hold<'a> {
    /// (꼬리말인지, 0 양쪽 1 짝수 2 홀수) → 내용
    band: HashMap<(bool, u8), &'a [Para]>,
    page_no: PageNo,
}

/// 겹치는 순서. 글 앞의 개체는 언제나 글과 어울리는 개체보다 위에 있다.
fn layer(b: &Obj) -> i32 {
    b.z.clamp(0, 30000) + if b.wrap == 3 { 30001 } else { 1 }
}

/// 쪽 전체에 듣는 설정. 표나 글상자 안에 넣어도 그 쪽에 듣는다.
fn controls(p: &Para) -> Vec<&Item> {
    let mut out = vec![];
    let mut todo: Vec<&Para> = vec![p];
    let mut groups: Vec<&Obj> = vec![];
    while let Some(p) = todo.pop() {
        for (_, i) in &p.runs {
            match i {
                Item::Band(..) | Item::PageNo(_) | Item::Restart(_) | Item::Hide(_) => out.push(i),
                Item::Obj(b) => groups.push(b),
                _ => {}
            }
        }
        while let Some(b) = groups.pop() {
            match &b.what {
                What::Table(t) => todo.extend(t.cells.iter().flat_map(|c| &c.paras)),
                What::Shape(s) => todo.extend(s.text.iter().flat_map(|t| &t.paras)),
                What::Group(v) => groups.extend(v),
                _ => {}
            }
        }
    }
    out
}

pub fn px(v: f64) -> f64 {
    (v / UNIT).clamp(-20000.0, 20000.0)
}

pub fn hex(c: u32) -> String {
    format!("#{:06x}", c & 0xff_ffff)
}

impl Line {
    pub fn css(&self) -> Option<String> {
        let kind = match self.kind {
            0 => return None,
            2 | 4..=6 => "dashed",
            3 | 7 => "dotted",
            8..=11 => "double",
            _ => "solid",
        };
        Some(format!("{:.2}px {kind} {}", self.width(), hex(self.color)))
    }

    fn width(&self) -> f64 {
        self.w.clamp(if matches!(self.kind, 8..=11) { 3.0 } else { 0.4 }, 30.0)
    }
}

impl<'a> Render<'a> {
    // ───────────── 구역과 쪽 ─────────────

    /// 머리말이나 쪽 번호가 중간의 쪽에서 바뀌면 거기서 새 구역처럼 나눈다.
    fn section(&self, s: &'a Section, hold: &mut Hold<'a>, out: &mut Vec<Value>) {
        let p = &s.page;
        // 쪽 높이가 정수가 아니면 화면에서 쪽마다 어긋남이 쌓인다.
        let (w, h) = (px(p.w).round().clamp(100.0, 6000.0), px(p.h).round().clamp(100.0, 6000.0));
        let side = |v: f64| px(v).max(0.0);
        let mut g = Geo {
            w, h, ml: side(p.left + p.gutter), mr: side(p.right), mt: side(p.top + p.head), mb: side(p.bottom + p.foot), hd: side(p.top), ft: side(p.bottom), lead: 0.0,
        };
        // 파일에 적힌 여백: 위, 아래, 왼쪽, 오른쪽
        let edge = [p.top, p.bottom, p.left, p.right].map(side);
        if g.ml + g.mr > w - 40.0 {
            (g.ml, g.mr) = (20.0, 20.0);
        }
        if g.mt + g.mb > h - 40.0 {
            (g.mt, g.mb, g.hd, g.ft) = (20.0, 20.0, 10.0, 10.0);
        }
        self.tab.set(if s.tab > 0.0 { px(s.tab) } else { 4000.0 / UNIT });
        self.outline.set(s.outline);
        // 한글은 줄 사이 간격을 글자 아래에만 두지만 CSS는 위아래로 나눈다. 그만큼 본문을 끌어올린다.
        g.lead = self.usual_lead(&s.paras).min(g.mt / 2.0).min(g.mb / 2.0);
        self.geo.set(g);

        let ctl: Vec<Vec<&Item>> = s.paras.iter().map(controls).collect();
        let mut cuts = vec![0];
        let mut from = 0;
        for i in 1..=s.paras.len() {
            if i == s.paras.len() || self.turns(&s.paras[i]) {
                if from > 0 && ctl[from..i].iter().any(|c| !c.is_empty()) {
                    cuts.push(from);
                }
                from = i;
            }
        }
        cuts.push(s.paras.len());
        let mut cols = Cols::default();
        for (n, c) in cuts.windows(2).enumerate() {
            let paras = &s.paras[c[0]..c[1]];
            let (mut hide, mut start) = if n == 0 { (s.hide, s.start) } else { (s.rest, None) };
            let first = paras.iter().skip(1).position(|p| self.turns(p)).map_or(paras.len(), |i| i + 1);
            let mut fresh: HashMap<(bool, u8), &[Para]> = HashMap::new();
            for (i, item) in ctl[c[0]..c[1]].iter().enumerate().flat_map(|(i, v)| v.iter().map(move |c| (i, *c))) {
                match item {
                    // shortcut: 쪽을 나누지 않고 도중에 바뀐 머리말은 쓰지 않는다. 화면이 쪽을 나눈 뒤에야 어느 쪽인지 알 수 있다.
                    Item::Band(foot, on, list) => {
                        fresh.entry((*foot, *on)).or_insert(list);
                    }
                    Item::PageNo(p) => hold.page_no = p.clone(),
                    Item::Hide(h) if i < first => hide |= h,
                    Item::Restart(v) if i < first => start = Some(*v),
                    _ => {}
                }
            }
            for foot in [false, true] {
                if fresh.keys().any(|k| k.0 == foot) {
                    hold.band.retain(|k, _| k.0 != foot);
                }
            }
            hold.band.extend(fresh);

            let mut hf = Map::new();
            for foot in [false, true] {
                let name = |k: &str| format!("{}-{k}", if foot { "footer" } else { "header" });
                let (odd, even) = (self.band(s, hold, foot, false, s.rest), self.band(s, hold, foot, true, s.rest));
                self.size.add(odd.len() + even.len());
                if hide != s.rest {
                    hf.insert(name("first"), json!(self.band(s, hold, foot, start.is_some_and(|n| n % 2 == 0), hide)));
                }
                if even != odd {
                    hf.insert(name("even"), json!(if even.is_empty() { "<i></i>".into() } else { even }));
                }
                hf.insert(name("default"), json!(odd));
            }
            let (html, pages) = self.flow(paras, &mut cols);
            out.push(json!({
                "w": w, "h": h, "mt": g.mt - g.lead, "mb": g.mb - g.lead, "ml": g.ml, "mr": g.mr, "hd": g.hd, "ft": g.ft, "edge": edge,
                "titlePg": hide != s.rest, "start": start, "hf": hf, "html": html, "pages": pages,
            }));
        }
    }

    /// 구역에서 가장 많이 쓴 글자의 줄 간격 절반(px).
    fn usual_lead(&self, paras: &[Para]) -> f64 {
        let mut n: HashMap<i64, usize> = HashMap::new();
        for p in paras {
            let len: usize = p.runs.iter().map(|r| if let Item::Text(t) = &r.1 { t.len() } else { 0 }).sum();
            if len > 0 {
                *n.entry((self.lead(p, false) * 100.0) as i64).or_default() += len;
            }
        }
        n.into_iter().max_by_key(|(k, v)| (*v, *k)).map_or(0.0, |(k, _)| (k as f64 / 100.0).max(0.0))
    }

    /// 한 쪽에 되풀이되는 것: 바탕쪽, 쪽 테두리, 머리말이나 꼬리말, 쪽 번호.
    fn band(&self, s: &Section, hold: &Hold, foot: bool, even: bool, hide: u32) -> String {
        let g = self.geo.get();
        let mut o = String::new();
        let width = g.w - g.ml - g.mr;
        if !foot {
            let mut under = String::new();
            if let Some((b, paper, gap)) = s.frame.filter(|_| hide & 24 != 24) {
                if let Some(b) = self.doc.borders.get(&b) {
                    let i = gap.map(px);
                    let r = if paper { [i[0], i[1], i[2], i[3]] } else { [g.ml - i[0], g.mr - i[1], g.mt - i[2], g.mb - i[3]] };
                    let mut css = if hide & 16 == 0 { b.fill.css() } else { String::new() };
                    if hide & 8 == 0 {
                        css += &sides(&b.side);
                    }
                    if !css.is_empty() {
                        let _ = write!(under, "<i style=\"position:absolute;box-sizing:border-box;inset:{:.1}px {:.1}px {:.1}px {:.1}px;{css}\"></i>", r[2], r[1], r[3], r[0]);
                    }
                }
            }
            let own = |k: u8| s.masters.iter().find(|m| m.0 == k);
            if let Some((_, list)) = own(if even { 1 } else { 2 }).or(own(0)).filter(|_| hide & 4 == 0) {
                let cx = Cx { w: width, deep: 0, boxed: false, band: Some((g.ml, g.mt)) };
                let _ = write!(under, "<div style=\"position:absolute;left:{:.1}px;top:{:.1}px;width:{width:.1}px\">{}</div>", g.ml, g.mt, self.blocks(list, cx));
            }
            if !under.is_empty() {
                let _ = write!(o, "<div style=\"position:absolute;z-index:-1;left:{:.1}px;top:{:.1}px;width:{:.1}px;height:{:.1}px\">{under}</div>", -g.ml, -g.hd, g.w, g.h);
            }
        }
        let list = hold.band.get(&(foot, if even { 1 } else { 2 })).or(hold.band.get(&(foot, 0)));
        if let Some(list) = list.filter(|_| hide & if foot { 2 } else { 1 } == 0) {
            // 꼬리말의 글은 꼬리말 칸의 위쪽부터 시작한다.
            let y = if foot { g.h - g.mb } else { g.hd };
            let html = self.blocks(list, Cx { w: width, deep: 0, boxed: true, band: Some((g.ml, y)) });
            let _ = write!(o, "<div style=\"min-height:{:.1}px\">{html}</div>", if foot { g.mb - g.ft } else { 0.0 });
        }
        let n = &hold.page_no;
        let (at_foot, side) = match n.pos {
            1..=3 => (false, n.pos - 1),
            4..=6 => (true, n.pos - 4),
            7 | 8 => (n.pos == 8, if even { 0 } else { 2 }),
            9 | 10 => (n.pos == 10, if even { 2 } else { 0 }),
            _ => return o,
        };
        if at_foot == foot && hide & 32 == 0 {
            let chr = self.doc.styles.values().find(|s| s.0 == "쪽 번호").map(|s| self.run_css(s.1, 1)).unwrap_or("font-size:13.33px".into());
            let edge = if n.side.is_empty() { (String::new(), String::new()) } else { (format!("{} ", esc(&n.side)), format!(" {}", esc(&n.side))) };
            let _ = write!(
                o, "<div style=\"position:absolute;left:0;right:0;{}:0;text-align:{};line-height:1.2\"><span style=\"{chr}\">{}{}{}</span></div>",
                if foot { "bottom" } else { "top" }, ["left", "center", "right"][side as usize], edge.0, page_no(n.fmt), edge.1
            );
        }
        o
    }

    /// 본문. 단 수가 바뀌는 곳마다 다단 상자를 새로 연다.
    fn flow(&self, paras: &'a [Para], cols: &mut Cols) -> (String, Option<usize>) {
        let g = self.geo.get();
        let full = g.w - g.ml - g.mr;
        let mut o = String::new();
        let mut open = false;
        // 한글이 나눈 쪽: 지금까지의 쪽 수와 마지막 줄의 자리. 화면은 이것으로 넘친 쪽을 알아본다.
        let (mut at, mut low) = (0, None);
        for (i, p) in paras.iter().enumerate() {
            let next = p.runs.iter().rev().find_map(|r| if let Item::Cols(c) = &r.1 { Some(c) } else { None });
            let forced = self.turns(p);
            let turned = !forced && cols.n < 2 && next.is_none() && self.turned(paras, i, low);
            // 글 사이에 놓인 표는 앞쪽에서 시작했을 수 있고, 쪽 맨 위가 아닌 문단은 앞쪽에서 넘어온 표의 뒤를 잇는다.
            let top = p.lines.first().is_some_and(|v| px(*v as f64 - self.para_pr(p).before) < 16.0);
            let page = forced || turned && top && !p.runs.iter().any(|r| matches!(&r.1, Item::Obj(b) if !b.inline && matches!(b.what, What::Table(_))));
            at += ((forced || turned) && i > 0) as usize;
            let mark = format!("<div class=\"break\" data-at=\"{at}\"></div>");
            at += p.lines.windows(2).filter(|w| w[1] < w[0]).count();
            low = p.lines.last().copied().or(low.filter(|_| !page));
            if next.is_some_and(|c| c != cols) || p.brk & 2 != 0 || i == 0 || (page && cols.n > 1) {
                if open {
                    o += "</div>";
                }
                if let Some(c) = next {
                    *cols = c.clone();
                }
                open = cols.n > 1;
                if page {
                    o += &mark;
                }
                if open {
                    // shortcut: 단의 너비가 서로 달라도 같게 나눈다. CSS 다단에는 단마다 다른 너비가 없다.
                    let rule = cols.rule.css().map(|c| format!("column-rule:{c};")).unwrap_or_default();
                    let _ = write!(o, "<div class=\"cols\" style=\"columns:{};column-gap:{:.1}px;column-fill:{};{rule}\">", cols.n, px(cols.gap), if cols.balance { "balance" } else { "auto" });
                }
            } else if page || p.brk & 8 != 0 {
                o += &mark;
            }
            let n = cols.n.max(1) as f64;
            let cx = Cx { w: ((full - px(cols.gap) * (n - 1.0)) / n).max(20.0), deep: 0, boxed: false, band: None };
            self.para(p, cx, (i == 0 || page, false), &mut o);
        }
        if open {
            o += "</div>";
        }
        // 고친 문단에는 한글이 저장한 줄이 없어 쪽 수를 믿을 수 없다.
        (o, low.filter(|_| paras.iter().all(|p| p.seat.is_none() || !p.lines.is_empty())).map(|_| at + 1))
    }

    /// 한글이 저장해 둔 줄의 자리로 보아 앞 문단과 다른 쪽에서 시작하는지. `low`는 앞 문단의 마지막 줄.
    fn turned(&self, paras: &[Para], i: usize, low: Option<i32>) -> bool {
        let (Some(low), Some(&at)) = (low, paras[i].lines.first()) else { return false };
        let g = self.geo.get();
        // 다른 프로그램이 끼워 넣은 문단은 자리가 0이라, 그 뒤의 자리가 앞쪽에서 이어지면 믿지 않는다.
        at < low
            && paras[i..].iter().flat_map(|p| &p.lines).find(|v| **v != at).is_none_or(|v| *v < low)
            && (px(low as f64) > (g.h - g.mt - g.mb) / 2.0 || paras[i.max(1) - 1..=i].iter().flat_map(|p| &p.runs).any(|r| matches!(r.1, Item::Obj(_))))
    }

    pub fn blocks(&self, paras: &[Para], cx: Cx) -> String {
        let mut o = String::new();
        for (i, p) in paras.iter().enumerate() {
            self.para(p, cx, (i == 0, i + 1 == paras.len()), &mut o);
        }
        o
    }

    // ───────────── 문단 ─────────────

    fn para_pr(&self, p: &Para) -> &ParaPr {
        self.doc.paras.get(&p.shape).unwrap_or(&self.plain.1)
    }

    /// 새 쪽에서 시작하는 문단인지.
    fn turns(&self, p: &Para) -> bool {
        p.brk & 4 != 0 || self.para_pr(p).page_before
    }

    fn chr(&self, id: u32) -> &Char {
        self.doc.chars.get(&id).unwrap_or(&self.plain.0)
    }

    /// 첫 줄이나 끝 줄에서 글자 위아래로 벌어지는 간격(px).
    fn lead(&self, p: &Para, last: bool) -> f64 {
        let mut ids = p.runs.iter().filter(|r| matches!(r.1, Item::Text(_) | Item::Obj(_) | Item::Num(_))).map(|r| r.0);
        let id = if last { ids.next_back() } else { ids.next() }.unwrap_or(p.end);
        self.lead_of(self.para_pr(p), id)
    }

    /// Word에 맞춘 문서는 글자 크기 대신 글꼴 고유의 높이에 1.3을 곱한 것을 한 줄로 친다.
    fn tall(&self, id: u32) -> f64 {
        let font = self.doc.fonts[0].get(&self.chr(id).font[0]);
        match font {
            _ if !self.doc.word => 1.0,
            Some(f) if f.contains("맑은") => 1.73,
            _ => 1.5,
        }
    }

    fn lead_of(&self, pr: &ParaPr, id: u32) -> f64 {
        let size = px(self.chr(id).size) * self.tall(id);
        match pr.line {
            (0, v) => size * (v / 100.0 - 1.0) / 2.0,
            (2, v) => px(v) / 2.0,
            (_, v) => ((px(v) - size) / 2.0).max(0.0),
        }
    }

    /// 한 쪽에 다 들어가지 않는 표. 글 위에 띄운 것이라도 본문에 두어야 다음 쪽으로 이어진다.
    fn long(&self, b: &Obj) -> bool {
        let What::Table(t) = &b.what else { return false };
        let g = self.geo.get();
        let rows = t.cells.iter().map(|c| c.row + c.rows).max().unwrap_or(0);
        spread(rows, t.cells.iter().map(|c| (c.row, c.rows, px(c.h))), 0.0).iter().sum::<f64>() > g.h - g.mt - g.mb
    }

    /// `ends`: 상자 안의 첫 문단, 마지막 문단인지.
    fn para(&self, p: &Para, cx: Cx, ends: (bool, bool), o: &mut String) {
        if self.size.full(0) {
            return;
        }
        let pr = self.para_pr(p);
        let fresh = ends.0 && !cx.boxed && cx.deep == 0;
        let ends = (ends.0 && cx.boxed, ends.1 && cx.boxed);
        let (mut stack, mut fixed, mut over): (Vec<&Obj>, Vec<&Obj>, Vec<&Obj>) = Default::default();
        let mut body = String::new();
        for (_, i) in &p.runs {
            let Item::Obj(b) = i else { continue };
            if b.inline {
                continue;
            }
            let long = cx.band.is_none() && !cx.boxed && self.long(b);
            if !long && (cx.band.is_some() || b.wrap > 1) {
                over.push(b);
            } else if !long && fresh && b.rel.1 != 2 && self.down(b) + px(b.h) < self.geo.get().h {
                fixed.push(b);
                over.push(b);
            } else if b.rel.1 != 2 && !cx.boxed && !matches!(b.what, What::Table(_)) && px(b.w) < cx.w * 0.4 {
                // 쪽의 앞부분을 이미 지나 글을 비켜 가게 할 수 없다. 작은 것은 제자리에 둔다.
                over.push(b);
            } else {
                match self.float(b, cx).filter(|_| b.wrap == 0 && !long) {
                    Some(css) => body += &self.placed(b, &css, "", cx),
                    None => stack.push(b),
                }
            }
        }
        over.sort_by_key(|b| layer(b));
        // 자리를 차지하는 개체가 먼저 나오면 문단은 그 아래로 밀리므로, 기준이 될 빈 문단을 앞에 둔다.
        let hold = !stack.is_empty() && !over.is_empty();
        let ancs: String = over.into_iter().map(|b| self.anchored(b, cx)).collect();
        if hold {
            let _ = write!(o, "<div class=\"p\" style=\"height:0;break-after:avoid\">{ancs}</div>");
        } else {
            body += &ancs;
        }
        self.fence(&fixed, cx, o);
        self.stacked(&stack, pr, cx, o);

        let shown = |i: &Item| !matches!(i, Item::Band(..) | Item::PageNo(_) | Item::Restart(_) | Item::Hide(_) | Item::Cols(_) | Item::Mark(_) | Item::Open(_) | Item::Close | Item::Memo(_) | Item::Said(_) | Item::Pen(_) | Item::Del(_));
        let mut inner = p.runs.iter().filter(|(_, i)| shown(i) && !matches!(i, Item::Obj(b) if !b.inline)).peekable();
        // 자리를 차지하는 개체만 있는 문단에는 제 줄이 없다.
        if !stack.is_empty() && inner.peek().is_none() && body.is_empty() {
            return self.inline(p, pr, cx, o);
        }
        // 줄에 표 하나만 있으면 문단 상자 없이 표만 둔다.
        if let (Some((id, Item::Obj(b))), None, true) = (inner.next(), inner.next(), body.is_empty() && pr.head == 0) {
            if let What::Table(_) = b.what {
                let gap = 2.0 * self.lead_of(pr, *id);
                let (top, bottom) = (px(pr.before + b.out[2]), px(pr.after + b.out[3]) + if ends.1 { 0.0 } else { gap });
                let (l, r) = (px(pr.left + b.out[0]), px(pr.right + b.out[1]));
                let css = match pr.align {
                    2 => format!("margin:{top:.1}px {r:.1}px {bottom:.1}px auto;"),
                    3 => format!("margin:{top:.1}px auto {bottom:.1}px;"),
                    _ => format!("margin:{top:.1}px 0 {bottom:.1}px {l:.1}px;"),
                };
                return self.table(b, &css, cx, o);
            }
        }

        let sizes = || p.runs.iter().filter(|r| matches!(r.1, Item::Text(_) | Item::Tab | Item::Num(_))).map(|r| self.chr(r.0).size);
        let small = px(sizes().min_by(f64::total_cmp).unwrap_or(self.chr(p.end).size));
        let big = px(sizes().max_by(f64::total_cmp).unwrap_or(self.chr(p.end).size));
        let line = match pr.line {
            (0, v) => format!("{:.3}", (v / 100.0 * self.tall(p.runs.iter().find(|r| matches!(r.1, Item::Text(_))).map_or(p.end, |r| r.0))).clamp(0.1, 20.0)),
            (1, v) => format!("{:.2}px", px(v).max(1.0)),
            (2, v) => format!("{:.2}px", (big + px(v)).max(1.0)),
            (_, v) => format!("{:.2}px", px(v).max(big)),
        };

        let mark = self.marker(p, pr, small);
        let zone = mark.as_ref().map_or(0.0, |m| m.1);
        // 한글은 내어쓰기를 둘째 줄부터 안으로 미는 것으로 센다.
        let (indent, rest) = (px(pr.indent), px(-pr.indent).max(0.0));
        let (first, rest) = match &mark {
            Some((_, _, true)) if zone > 0.0 => {
                let text = zone.max(indent);
                (text - zone, text - indent)
            }
            _ => (indent.max(0.0), rest),
        };
        let left = px(pr.left) + rest;
        let (top, bottom) = (if ends.0 && stack.is_empty() { self.lead(p, false) } else { 0.0 }, if ends.1 { self.lead(p, true) } else { 0.0 });
        let (before, after) = (px(pr.before), px(pr.after));

        let mut css = String::new();
        let edge = self.doc.borders.get(&pr.border).map(|b| b.fill.css() + &sides(&b.side)).filter(|c| !c.is_empty());
        match edge {
            Some(e) => {
                let i = pr.inset.map(px);
                let _ = write!(
                    css, "margin:{before:.2}px {:.2}px {after:.2}px {left:.2}px;padding:{:.1}px {:.1}px {:.1}px {:.1}px;{e}",
                    px(pr.right), i[2], i[1], i[3], i[0]
                );
            }
            // 위아래 간격은 서로 겹치지 않고 더해진다.
            None => {
                let _ = write!(css, "margin:{:.2}px {:.2}px {:.2}px {left:.2}px;", before - top, px(pr.right), 0.0 - bottom);
                if after != 0.0 {
                    let _ = write!(css, "padding-bottom:{after:.2}px;");
                }
            }
        }
        // 문단의 글꼴이 글자의 글꼴과 다르면 기준선이 어긋나 줄마다 조금씩 높아진다.
        let first_run = p.runs.iter().find(|r| matches!(r.1, Item::Text(_) | Item::Num(_))).map_or(p.end, |r| r.0);
        if !self.chr(first_run).space {
            css += "font-family:hwp;";
        }
        let _ = write!(css, "line-height:{line};font-size:{small:.2}px;text-align:");
        css += match pr.align {
            1 => "left;",
            2 => "right;",
            3 => "center;",
            4 => "justify;text-align-last:justify;text-justify:inter-character;",
            5 => "justify;text-align-last:justify;",
            _ => "justify;",
        };
        if first - rest != 0.0 {
            let _ = write!(css, "text-indent:{:.2}px;", first - rest);
        }
        if !pr.by_char {
            css += "word-break:keep-all;";
        }
        if pr.keep_next {
            css += "break-after:avoid;";
        }
        if pr.no_orphan {
            css += "orphans:2;widows:2;";
        }
        if pr.keep_lines {
            css += "break-inside:avoid;";
        }

        let level = match self.doc.styles.get(&p.style).and_then(|s| s.0.strip_prefix("개요 ")) {
            _ if cx.boxed || cx.band.is_some() => None,
            _ if pr.head == 1 => Some(pr.level),
            Some(n) => n.trim().parse::<usize>().ok().filter(|n| (1..=10).contains(n)).map(|n| n - 1),
            None => None,
        };
        let head = level.map(|l| {
            self.heads.set(self.heads.get() + 1);
            format!(" id=\"h{}-{}\" data-h=\"{l}\" role=\"heading\" aria-level=\"{}\"", self.doc.id, self.heads.get(), l + 1)
        });
        if let Some((m, ..)) = &mark {
            body += m;
        }
        let bare = body.len();
        let seat = p.seat.filter(|_| self.seated());
        self.inline(p, pr, cx, &mut body);
        let own = seat.is_none_or(|s| body[bare..].contains(&format!(" data-o=\"{s},")));
        if body[bare..].contains("class=\"ts") {
            let _ = write!(css, "\" data-tabs=\"{}\" data-left=\"{left:.1}", self.stops(pr, left, rest, cx.w));
        }
        if body.len() == bare || !own {
            // 빈 문단에 쓸 글의 서식도 알 수 있게 한다.
            body += &seat.map_or("<br>".into(), |s| format!("<span style=\"{}\"><br data-o=\"{s},0\"></span>", self.run_css(p.end, 0)));
        } else if px(self.chr(p.end).size) > big + 0.1 && matches!(pr.line, (0, _)) {
            // 문단 끝 표시의 크기도 마지막 줄의 높이에 든다.
            let _ = write!(body, "<i style=\"font-size:{:.2}px\"></i>", px(self.chr(p.end).size));
        }
        self.size.add(css.len() + body.len());
        let info = seat.map_or(String::new(), |_| {
            let list = match pr.head { 3 => " data-l=\"bullet\"", 1 | 2 => " data-l=\"number\"", _ => "" };
            let list = if pr.head > 0 && pr.level > 0 { format!("{list} data-lv=\"{}\"", pr.level) } else { list.into() };
            format!(" data-s=\"{}\"{list}", esc(self.doc.styles.get(&p.style).map_or("", |s| &s.0)))
        });
        let _ = write!(o, "<div class=\"p\"{}{info} style=\"{css}\">{body}</div>", head.unwrap_or_default());
    }

    fn seated(&self) -> bool {
        !self.mute.get()
    }

    /// 탭 위치 목록. 정한 자리 뒤로는 기본 간격으로 이어진다.
    fn stops(&self, pr: &ParaPr, left: f64, hang: f64, width: f64) -> String {
        let empty = Tabs::default();
        let t = self.doc.tabs.get(&pr.tab).unwrap_or(&empty);
        let mut at: Vec<(f64, u8, u8)> = t.at.iter().take(100).map(|s| (px(s.0) + px(pr.left), s.1, s.2)).collect();
        if hang > 0.0 {
            at.push((left, 0, 0));
        }
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        let end = at.last().map_or(0.0, |s| s.0);
        let step = self.tab.get().max(10.0);
        if t.auto_right {
            at.push((width - px(pr.right), 1, 0));
        } else {
            at.extend((1..60).map(|i| (i as f64 * step, 0, 0)).filter(|s| s.0 > end + 1.0 && s.0 < width));
        }
        let kind = |k: u8| ["left", "right", "center", "left"][k.min(3) as usize];
        let fill = |f: u8| match f {
            0 => "",
            3 | 7 => "dot",
            _ => "line",
        };
        at.iter().map(|s| format!("{:.1},{},{}", s.0, kind(s.1), fill(s.2))).collect::<Vec<_>>().join(";")
    }

    /// 문단 머리: (HTML, 차지하는 폭, 이어지는 줄도 맞추는지)
    fn marker(&self, p: &Para, pr: &ParaPr, size: f64) -> Option<(String, f64, bool)> {
        let known = usual();
        let (l, text) = match pr.head {
            3 => {
                let b = self.doc.bullets.get(&pr.num)?;
                (b, b.text.clone())
            }
            1 | 2 => {
                let id = if pr.head == 1 { self.outline.get() } else { pr.num };
                let list = self.doc.nums.get(&id).filter(|l| !l.is_empty()).or((pr.head == 1).then_some(&known))?;
                let at = pr.level.min(list.len() - 1).min(9);
                let mut all = self.counts.borrow_mut();
                let c = all.entry((pr.head == 1, id)).or_insert([i64::MIN; 10]);
                c[at] = if c[at] == i64::MIN { list[at].start } else { c[at] + 1 };
                c[at + 1..].fill(i64::MIN);
                let nth = |i: usize| {
                    let l = list.get(i)?;
                    Some(count(if c[i] == i64::MIN { l.start } else { c[i] }, l.fmt))
                };
                (&list[at], template(&list[at].text, at, nth))
            }
            _ => return None,
        };
        if text.is_empty() {
            return None;
        }
        let chr = l.chr.filter(|c| self.doc.chars.contains_key(c)).unwrap_or(p.runs.first().map_or(p.end, |r| r.0));
        let em = px(self.chr(chr).size).max(size);
        let wide = |c: char| if (c as u32) < 0x2e80 && !matches!(c, '\u{2190}'..='\u{27ff}') { if c.is_ascii_punctuation() || c == ' ' { 0.35 } else { 0.55 } } else { 1.0 };
        let gap = if l.gap_fixed { px(l.gap) } else { em * l.gap / 100.0 };
        let zone = (text.chars().map(wide).sum::<f64>() * em + gap + px(l.widen)).max(0.0);
        let html = format!("<span class=\"bu\" style=\"{}min-width:{zone:.2}px;\">{}</span>", self.run_css(chr, 0), esc(&glyphs(&text)));
        Some((html, zone, l.auto))
    }

    fn inline(&self, p: &Para, pr: &ParaPr, cx: Cx, o: &mut String) {
        let mut links: Vec<bool> = vec![];
        let (mut pen, mut del, from) = (None, false, o.len());
        let seat = p.seat.filter(|_| self.seated());
        for (n, (id, item)) in p.runs.iter().enumerate() {
            if self.size.full(o.len() - from) {
                break;
            }
            let at = seat.and_then(|s| p.at.get(n).filter(|a| a[1] > 0).map(|a| (s, *a)));
            // 글이 아닌 것은 통째로 자리를 차지한다.
            let whole = at.filter(|(_, a)| match item {
                Item::Text(t) => t.chars().count() != a[1] as usize,
                Item::Obj(b) => b.inline,
                Item::Open(_) | Item::Close | Item::Memo(_) | Item::Said(_) => false,
                _ => true,
            });
            if let Some((s, [off, n])) = whole {
                let _ = write!(o, "<span data-o=\"{s},{off},{n}\">");
            }
            match item {
                Item::Text(t) => {
                    if let Some(c) = pen {
                        let _ = write!(o, "<mark style=\"background:{};color:inherit\">", hex(c));
                    }
                    *o += if del { "<s>" } else { "" };
                    self.text(*id, t, at.filter(|_| whole.is_none()).map(|(s, a)| (s, a[0])), o);
                    *o += if del { "</s>" } else { "" };
                    *o += if pen.is_some() { "</mark>" } else { "" };
                }
                Item::Pen(c) => pen = *c,
                Item::Del(on) => del = *on,
                Item::Tab => {
                    let line = if self.chr(*id).under.is_some() { " line" } else { "" };
                    let _ = write!(o, "<span style=\"{}\"><span class=\"ts{line}\"></span></span>", self.run_css(*id, 0));
                }
                Item::Br => *o += "<br>",
                Item::Obj(b) if b.inline => {
                    let lead = self.lead_of(pr, *id).max(0.0);
                    let m = b.out.map(px);
                    let css = format!("margin:{:.1}px {:.1}px {:.1}px {:.1}px;", m[2] + lead, m[1], m[3] + lead, m[0]);
                    *o += &self.placed(b, &css, "", cx);
                }
                Item::Obj(_) => {}
                Item::Note(n) => self.note(n, *id, o),
                Item::Memo(m) => self.memo(m, o),
                Item::Said(k) => if let Some(i) = self.memos.borrow().2.get(k) { let _ = write!(o, "<i class=\"cz\" data-c=\"{i}\"></i><i class=\"cr\" data-c=\"{i}\"></i>"); },
                Item::Open(href) => {
                    if let Some(h) = href {
                        let _ = write!(o, "<a href=\"{}\">", esc(&self.link(h)));
                    }
                    links.push(href.is_some());
                }
                Item::Close => {
                    if links.pop() == Some(true) {
                        *o += "</a>";
                    }
                }
                Item::Num(n) => {
                    let body = match n.kind {
                        0 if cx.band.is_some() => page_no(n.fmt),
                        6 => "<span class=\"np\"></span>".into(),
                        _ => format!("{}{}{}", esc(&n.pre), count(n.n, n.fmt), esc(&n.post)),
                    };
                    let tag = if n.sup { ("<sup>", "</sup>") } else { ("", "") };
                    let _ = write!(o, "<span style=\"{}\">{}{body}{}</span>", self.run_css(*id, 1), tag.0, tag.1);
                }
                Item::Mark(n) => {
                    let _ = write!(o, "<i id=\"{}\"></i>", esc(&self.anchor(n)));
                }
                Item::Ruby(a, b) => {
                    let _ = write!(o, "<ruby style=\"{}\">{}<rt>{}</rt></ruby>", self.run_css(*id, 0), esc(&glyphs(a)), esc(&glyphs(b)));
                }
                Item::Over(t, k) => {
                    let ring = match k {
                        1 | 2 => "border:1px solid;border-radius:50%;",
                        3 | 4 => "border:1px solid;",
                        _ => "",
                    };
                    let back = if matches!(k, 2 | 4) { "background:#000;color:#fff;" } else { "" };
                    let small = if ring.is_empty() { "" } else { "display:inline-block;min-width:1.2em;line-height:1.2;text-align:center;text-indent:0;font-size:.72em;vertical-align:.1em;" };
                    let _ = write!(o, "<span style=\"{}\"><span style=\"{small}{ring}{back}\">{}</span></span>", self.run_css(*id, 0), esc(&glyphs(t)));
                }
                _ => {}
            }
            *o += if whole.is_some() { "</span>" } else { "" };
        }
        for _ in links.iter().filter(|l| **l) {
            *o += "</a>";
        }
    }

    fn anchor(&self, name: &str) -> String {
        format!("b{}-{name}", self.doc.id)
    }

    fn link(&self, h: &str) -> String {
        match h.strip_prefix(['#', '?']) {
            Some(n) => format!("#{}", self.anchor(n)),
            None => h.into(),
        }
    }

    /// 꼴은 `docx::memos`와 같다.
    fn memo(&self, m: &Memo, o: &mut String) {
        let (list, people, by) = &mut *self.memos.borrow_mut();
        let text = said(&m.paras);
        self.size.add(text.len());
        if let Some(i) = by.get(&m.id).filter(|_| !m.id.is_empty()) {
            if list[*i]["text"] == "" { list[*i]["text"] = json!(text) }
            return;
        }
        let who = people.iter().position(|p| *p == m.who).unwrap_or_else(|| { people.push(m.who.clone()); people.len() - 1 });
        let _ = write!(o, "<i class=\"{}\" data-c=\"{}\"></i>", if m.open { "ca" } else { "cr" }, list.len());
        by.insert(m.id.clone(), list.len());
        list.push(json!({ "id": Some(&m.id).filter(|i| !i.is_empty()), "who": who, "at": m.when, "text": text, "done": false, "replies": [] }));
    }

    fn note(&self, n: &Note, id: u32, o: &mut String) {
        let at = {
            let mut all = self.notes.borrow_mut();
            all.push((n.kind, String::new()));
            all.len() - 1
        };
        let label = format!("{}{}{}", esc(&n.num.pre), count(n.num.n, n.num.fmt), esc(&n.num.post));
        let _ = write!(o, "<span style=\"{}\"><sup><a href=\"#n{}-{at}\">{label}</a></sup></span>", self.run_css(id, 1), self.doc.id);
        // 각주 본문은 대개 제 번호로 시작한다. 없을 때만 붙인다.
        let own = n.paras.iter().flat_map(|p| &p.runs).any(|r| matches!(&r.1, Item::Num(k) if matches!(k.kind, 1 | 2)));
        let g = self.geo.get();
        let was = self.mute.replace(true);
        let html = self.blocks(&n.paras, Cx { w: g.w - g.ml - g.mr, deep: 1, boxed: true, band: None });
        self.mute.set(was);
        let label = if own { String::new() } else { format!("<sup style=\"white-space:nowrap\">{label}</sup>") };
        self.notes.borrow_mut()[at].1 = format!("<div class=\"note\" id=\"n{}-{at}\">{label}<div>{html}</div></div>", self.doc.id);
    }

    // ───────────── 글자 ─────────────

    /// 언어마다 글꼴이나 장평이 다르면 글자를 언어별로 나눠 담는다.
    fn text(&self, id: u32, t: &str, seat: Option<(u32, u32)>, o: &mut String) {
        let c = self.chr(id);
        let name = |k: usize| self.doc.fonts[k].get(&c.font[k]).map(String::as_str);
        let key = |k: usize| (name(k), c.ratio[k], c.gap[k], c.rel[k], c.up[k], k == 1 && (c.ratio[k], c.gap[k]) != (100.0, 0.0));
        let slot = |k: usize| if k == 1 && self.latin(c).is_some() { 0 } else { k };
        let same = |a: usize, b: usize| a == b || key(a) == key(b);
        let (mut from, mut now, was) = (0, None, o.len());
        // 장평이나 상대 크기 때문에 화면의 크기가 글자 크기와 다르면 따로 알린다.
        let size = |k: usize| if c.ratio[k] < 90.0 || c.rel[k] != 100.0 { format!(" data-z=\"{}\"", c.size / 100.0) } else { String::new() };
        let mut off = seat.map_or(0, |s| s.1);
        let mut put = |s: &str, k: usize| {
            if self.size.full(o.len() - was) {
                return;
            }
            let info = seat.map_or(String::new(), |(p, _)| format!(" data-o=\"{p},{off}\"{}", size(k)));
            off += s.chars().count() as u32;
            let _ = write!(o, "<span{info} style=\"{}\">{}</span>", self.run_css(id, k), esc(&glyphs(s)));
        };
        if (1..7).all(|k| same(0, slot(k))) {
            return put(t, 0);
        }
        for (i, ch) in t.char_indices() {
            let Some(k) = lang(ch).map(slot) else { continue };
            match now {
                Some(n) if !same(n, k) => {
                    put(&t[from..i], n);
                    from = i;
                    now = Some(k);
                }
                None => now = Some(k),
                _ => {}
            }
        }
        put(&t[from..], now.unwrap_or(0));
    }

    /// 한글이 없는 영문 글꼴은 한글 글꼴 앞에 두기만 하면 글을 언어마다 나누지 않아도 된다.
    fn latin(&self, c: &Char) -> Option<&str> {
        let f = self.doc.fonts[1].get(&c.font[1])?.as_str();
        let plain = (c.ratio[1], c.gap[1]) == (100.0, 0.0) && (c.ratio[0], c.gap[0], c.rel[0], c.up[0]) == (100.0, 0.0, c.rel[1], c.up[1]);
        let low = f.to_ascii_lowercase();
        let known = ["times", "arial", "calibri", "cambria", "tahoma", "verdana", "georgia", "courier", "helvetica", "century", "garamond", "palatino", "book antiqua", "trebuchet", "consolas"];
        (plain && f.is_ascii() && known.iter().any(|w| low.starts_with(w))).then_some(f)
    }

    /// 글자 모양 → CSS. `k`는 언어.
    pub fn run_css(&self, id: u32, k: usize) -> Rc<str> {
        if let Some(s) = self.css.borrow().get(&(id, k)) {
            return s.clone();
        }
        let c = self.chr(id);
        let mut s = font_css(!c.space, self.latin(c).filter(|_| k == 0), self.doc.fonts[k].get(&c.font[k]).map_or("", String::as_str));
        // shortcut: 장평은 글자를 눕히거나 좁히지 못하므로 자간과 크기로 폭만 맞춘다. 줄바꿈 자리는 같고 글자 모양은 조금 다르다.
        let (r, em) = ((c.ratio[k] / 100.0).clamp(0.3, 3.0), if k == 1 { 0.5 } else { 1.0 });
        let shrink = (r / 0.9).min(1.0);
        // 자간의 비율은 글자 크기가 아니라 글자마다의 폭에 듣는다.
        let gap = (c.gap[k] / 100.0 / shrink + r / shrink - 1.0) * em;
        let mut size = px(c.size) * (c.rel[k] / 100.0).clamp(0.1, 3.0) * shrink;
        if c.sup || c.sub {
            size *= 0.65;
            s += if c.sup { "vertical-align:super;line-height:0;" } else { "vertical-align:sub;line-height:0;" };
        } else if c.up[k] != 0.0 {
            let _ = write!(s, "position:relative;top:{:.2}em;", c.up[k] / 100.0);
        }
        let _ = write!(s, "font-size:{:.2}px;font-weight:{};", size.max(1.0), if c.bold { 700 } else { 400 });
        if c.italic {
            s += "font-style:italic;";
        }
        if gap.abs() > 0.001 {
            let _ = write!(s, "letter-spacing:{gap:.3}em;");
            // 빈칸은 폭이 절반이라 자간도 절반만 듣는다.
            if k != 1 {
                let _ = write!(s, "word-spacing:{:.3}em;", -gap / 2.0);
            }
        }
        let style = |k: u8| match k {
            2 | 4..=6 => " dashed",
            3 | 7 => " dotted",
            8..=11 => " double",
            12 | 13 => " wavy",
            _ => "",
        };
        // CSS는 밑줄과 취소선의 색을 따로 둘 수 없어 밑줄의 것을 쓴다.
        let deco: Vec<&str> = [c.under.map(|u| if u.0 { "overline" } else { "underline" }), c.strike.map(|_| "line-through")].into_iter().flatten().collect();
        if let Some((kind, color)) = c.under.map(|u| (u.1, u.2)).or(c.strike) {
            let _ = write!(s, "text-decoration:{}{} {};", deco.join(" "), style(kind), hex(color));
        }
        if c.outline {
            let _ = write!(s, "color:#fff;-webkit-text-stroke:.5px {};", hex(c.color));
        } else if c.color != 0 {
            let _ = write!(s, "color:{};", hex(c.color));
        }
        if let Some(v) = c.shadow {
            let _ = write!(s, "text-shadow:.07em .07em {};", hex(v));
        }
        if let Some(d) = ["", "filled dot", "open dot", "'ˇ'", "'˜'", "'･'", "':'"].get(c.dot as usize).filter(|d| !d.is_empty()) {
            let _ = write!(s, "text-emphasis:{d};");
        }
        if let Some(v) = c.shade {
            let _ = write!(s, "background:{};", hex(v));
        } else if let Some(b) = self.doc.borders.get(&c.border) {
            s += &b.fill.css();
            s += &sides(&b.side);
        }
        let s: Rc<str> = s.into();
        self.css.borrow_mut().insert((id, k), s.clone());
        s
    }

    // ───────────── 개체의 자리 ─────────────

    /// 글과 나란히 놓을 자리가 있으면 그 CSS.
    fn float(&self, b: &Obj, cx: Cx) -> Option<String> {
        let (w, m) = (px(b.w), b.out.map(px));
        if w + m[0] + m[1] > cx.w - 48.0 {
            return None;
        }
        let x = self.across(b, cx.w, cx);
        let right = x + w / 2.0 > cx.w / 2.0;
        let (l, r) = if right { (m[0], (cx.w - x - w).max(0.0)) } else { (x.max(0.0), m[1]) };
        let y = if b.rel.1 == 2 { px(b.y).max(0.0) } else { 0.0 };
        Some(format!("float:{};margin:{:.1}px {r:.1}px {:.1}px {l:.1}px;", if right { "right" } else { "left" }, y + m[2], m[3]))
    }

    /// 단(또는 셀)의 왼쪽 끝에서 잰 가로 자리.
    fn across(&self, b: &Obj, width: f64, cx: Cx) -> f64 {
        let g = self.geo.get();
        // 글 영역에 맞출 때는 개체의 바깥 여백까지 센다.
        let out = b.rel.0 != 0 || cx.boxed;
        let (from, room) = if out { (0.0, width) } else { (-g.ml, g.w) };
        from + match b.align.0 {
            1 => (room - px(b.w)) / 2.0 + px(b.x),
            2 => room - px(b.w) - px(b.x) - if out { px(b.out[1]) } else { 0.0 },
            _ => px(b.x) + if out { px(b.out[0]) } else { 0.0 },
        }
    }

    /// 종이의 위쪽 끝에서 잰 세로 자리.
    fn down(&self, b: &Obj) -> f64 {
        let g = self.geo.get();
        let (from, room) = if b.rel.1 == 0 { (0.0, g.h) } else { (g.mt, g.h - g.mt - g.mb) };
        from + match b.align.1 {
            1 => (room - px(b.h)) / 2.0 + px(b.y),
            2 => room - px(b.h) - px(b.y),
            _ => px(b.y),
        }
    }

    /// 쪽의 정해진 자리에 놓인 개체를 글이 비켜 가게 한다. 쪽 맨 위에서부터 너비 0인 띄움 상자로 높이를 맞춘다.
    fn fence(&self, list: &[&Obj], cx: Cx, o: &mut String) {
        let g = self.geo.get();
        let mut all: Vec<[f64; 5]> = list.iter().map(|b| {
            let (m, x, y) = (b.out.map(px), self.across(b, cx.w, cx), self.down(b) - g.mt + g.lead);
            [y - m[2], y + px(b.h) + m[3], x - m[0], x + px(b.w) + m[1], b.wrap as f64]
        }).filter(|z| z[1] > 0.0 && z[2] < cx.w && z[3] > 0.0).collect();
        all.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut at = 0.0;
        let mut i = 0;
        while i < all.len() {
            let mut z = all[i];
            i += 1;
            while let Some(n) = all.get(i).filter(|n| n[0] < z[1]) {
                z = [z[0], z[1].max(n[1]), z[2].min(n[2]), z[3].max(n[3]), z[4].max(n[4])];
                i += 1;
            }
            let (left, right) = (z[2], cx.w - z[3]);
            let (side, w) = match () {
                _ if z[4] > 0.0 || left.max(right) < 48.0 => ("left", cx.w),
                _ if left > right => ("right", cx.w - left),
                _ => ("left", cx.w - right),
            };
            let top = z[0].max(at);
            for (side, w, h) in [("left", 0.0, top - at), (side, w, z[1] - top)] {
                if h > 0.0 {
                    let _ = write!(o, "<i style=\"float:{side};clear:both;width:{w:.1}px;height:{h:.1}px\"></i>");
                }
            }
            at = z[1].max(at);
        }
    }

    /// 자리를 차지하는 개체들을 글 위에 차례로 놓는다. 세로로 겹치는 것끼리는 한 상자에 나란히 둔다.
    fn stacked(&self, list: &[&Obj], pr: &ParaPr, cx: Cx, o: &mut String) {
        let y = |b: &Obj| if b.rel.1 == 2 { px(b.y).max(0.0) } else { 0.0 };
        let mut list: Vec<&&Obj> = list.iter().collect();
        list.sort_by(|a, b| y(a).total_cmp(&y(b)));
        let (mut used, mut i) = (0.0f64, 0);
        while i < list.len() {
            let (top, mut end, mut j) = (y(list[i]), y(list[i]) + px(list[i].h), i + 1);
            while j < list.len() && y(list[j]) < end - 2.0 && self.apart(&list[i..=j], cx) {
                end = end.max(y(list[j]) + px(list[j].h));
                j += 1;
            }
            let before = (top - used).max(0.0);
            if j == i + 1 {
                let b = list[i];
                let m = b.out.map(px);
                let x = self.across(b, cx.w, cx);
                let side = match (b.align.0, b.x == 0.0 && (cx.boxed || b.rel.0 != 0)) {
                    (1, true) => "auto".into(),
                    _ => format!("{:.1}px", x.max(if cx.boxed { 0.0 } else { -self.geo.get().ml })),
                };
                let right = if side == "auto" { "auto" } else { "0" };
                let above = if i == 0 { px(pr.before) } else { 0.0 };
                let css = format!("margin:{:.1}px {right} {:.1}px {side};", before + m[2] + above, m[3]);
                match b.what {
                    What::Table(_) => self.table(b, &css, cx, o),
                    _ => *o += &self.placed(b, &format!("display:block;{css}"), "", cx),
                }
            } else {
                let _ = write!(o, "<div style=\"position:relative;height:{:.1}px;margin-top:{before:.1}px;break-inside:avoid\">", end - top);
                for b in &list[i..j] {
                    let css = format!("position:absolute;left:{:.1}px;top:{:.1}px;", self.across(b, cx.w, cx), y(b) - top);
                    *o += &self.placed(b, &css, "", cx);
                }
                *o += "</div>";
            }
            used = end;
            i = j;
        }
    }

    /// 마지막 개체가 앞의 것들과 가로로 떨어져 있는지.
    fn apart(&self, list: &[&&Obj], cx: Cx) -> bool {
        let span = |b: &Obj| (self.across(b, cx.w, cx), self.across(b, cx.w, cx) + px(b.w));
        let (l, r) = span(list[list.len() - 1]);
        list[..list.len() - 1].iter().map(|b| span(b)).all(|s| r <= s.0 + 2.0 || l >= s.1 - 2.0)
    }

    /// 글과 무관하게 종이나 문단에 붙은 개체.
    fn anchored(&self, b: &Obj, cx: Cx) -> String {
        let g = self.geo.get();
        let x = self.across(b, cx.w, cx);
        let y = (b.rel.1 != 2).then(|| self.down(b));
        let z = if b.wrap == 2 { -1 } else { layer(b) };
        if let Some((ox, oy)) = cx.band {
            let left = if cx.boxed && cx.deep > 0 { x } else { g.ml + x - ox };
            let top = y.map_or(format!("margin-top:{:.1}px;", px(b.y)), |y| format!("top:{:.1}px;", y - oy));
            return self.placed(b, &format!("display:block;position:absolute;z-index:{z};left:{left:.1}px;{top}"), "", cx);
        }
        if cx.boxed {
            return self.placed(b, &format!("display:block;position:absolute;z-index:{z};margin:{:.1}px 0 0 {x:.1}px;", px(b.y)), "", cx);
        }
        let (fy, y) = y.map_or(("paragraph", px(b.y)), |y| ("page", y));
        let data = format!(" data-x=\"{:.1}\" data-y=\"{y:.1}\" data-fx=\"page\" data-fy=\"{fy}\" data-ax=\"\" data-ay=\"\"", g.ml + x);
        // 화면이 쪽 위로 옮기기 전에도 글의 자리를 차지하지 않아야 쪽을 바로 나눈다.
        self.placed(b, &format!("position:absolute;z-index:{z};"), &data, cx)
    }

    /// 개체 하나를 제 크기의 상자에 담는다. `data`가 있으면 화면이 쪽 위로 옮긴다.
    fn placed(&self, b: &Obj, css: &str, data: &str, cx: Cx) -> String {
        let class = if data.is_empty() { "im" } else { "im anc" };
        // 문단의 정렬과 줄바꿈 방식이 상자 안으로 넘어오지 않게 한다.
        let reset = "text-align:left;text-align-last:auto;word-break:normal;";
        if self.size.full(0) {
            return String::new();
        }
        let s = match &b.what {
            What::Table(_) if data.is_empty() && !css.contains("position") => {
                let mut o = String::new();
                let own = if css.contains("float") { "" } else { "display:inline-table;vertical-align:bottom;" };
                self.table(b, &format!("{own}{reset}text-indent:0;{css}"), cx, &mut o);
                o
            }
            What::Table(_) => {
                let mut o = format!("<span class=\"{class}\" style=\"width:{:.1}px;height:{:.1}px;{reset}{css}\"{data}>", px(b.w), px(b.h));
                self.table(b, "", cx, &mut o);
                o + "</span>"
            }
            What::Eq(s, size, color) if b.inline => {
                format!("<span style=\"font-size:{:.1}px;color:{};\">{}</span>", px(*size), hex(*color), hwpdraw::equation(s))
            }
            _ => {
                let body = hwpdraw::body(self, b, cx);
                let size = format!("width:{:.1}px;height:{:.1}px;", px(b.w), px(b.h));
                match &b.cap {
                    None => format!("<span class=\"{class}\" style=\"{size}{reset}{css}\"{data}>{body}</span>"),
                    Some((side, gap, paras)) => {
                        let cap = format!("<span style=\"display:block;margin-{}:{:.1}px\">{}</span>", if *side == 2 { "bottom" } else { "top" }, px(*gap).max(0.0), self.blocks(paras, Cx { w: px(b.w), boxed: true, ..cx }));
                        let pic = format!("<span class=\"im\" style=\"display:block;{size}\">{body}</span>");
                        let both = if *side == 2 { cap + &pic } else { pic + &cap };
                        format!("<span class=\"{class}\" style=\"width:{:.1}px;{reset}{css}\"{data}>{both}</span>", px(b.w))
                    }
                }
            }
        };
        self.size.add(s.len());
        s
    }

    // ───────────── 표 ─────────────

    fn table(&self, b: &Obj, css: &str, cx: Cx, o: &mut String) {
        let What::Table(t) = &b.what else { return };
        if cx.deep >= DEEP {
            for c in &t.cells {
                *o += &self.blocks(&c.paras, cx);
            }
            return;
        }
        let cols = t.cells.iter().map(|c| c.col + c.cols).max().unwrap_or(0);
        let rows = t.cells.iter().map(|c| c.row + c.rows).max().unwrap_or(0);
        let widths = spread(cols, t.cells.iter().map(|c| (c.col, c.cols, px(c.w))), px(b.w));
        let heights = spread(rows, t.cells.iter().map(|c| (c.row, c.rows, px(c.h))), 0.0);
        let gap = px(t.gap).max(0.0);
        let sep = if gap > 0.5 { format!("border-collapse:separate;border-spacing:{gap:.1}px;") } else { String::new() };
        // 글자처럼 다루는 표와 "나누지 않음"인 표는 되도록 한 쪽에 둔다.
        let keep = if (b.inline || t.split == 0) && !self.long(b) { "break-inside:avoid;" } else { "" };
        let _ = write!(o, "<table class=\"wt\" style=\"width:{:.1}px;{sep}{keep}{css}\">", widths.iter().sum::<f64>());
        if let Some((side, gap, paras)) = &b.cap {
            let html = self.blocks(paras, Cx { w: px(b.w), boxed: true, deep: cx.deep + 1, ..cx });
            let _ = write!(o, "<caption style=\"caption-side:{};padding-{}:{:.1}px\">{html}</caption>", if *side == 2 { "top" } else { "bottom" }, if *side == 2 { "bottom" } else { "top" }, px(*gap).max(0.0));
        }
        *o += "<colgroup>";
        for w in &widths {
            let _ = write!(o, "<col style=\"width:{w:.1}px\">");
        }
        *o += "</colgroup>";

        let mut cells: Vec<&Td> = t.cells.iter().collect();
        cells.sort_by_key(|c| (c.row, c.col));
        // 되풀이할 제목 줄. 아래로 병합된 셀이 걸치면 그 줄까지 넣는다.
        let mut head = 0;
        for c in cells.iter().filter(|_| t.repeat) {
            if c.row <= head && c.head {
                head = head.max(c.row + c.rows);
            }
        }
        if head >= rows {
            head = 0;
        }
        if head > 0 {
            // 나뉘지 않는 제목 줄이라야 브라우저가 쪽마다 되풀이한다.
            *o += "<thead style=\"break-inside:avoid\">";
        }
        let mut busy = vec![0usize; cols];
        let mut next = cells.into_iter().peekable();
        for (r, h) in heights.iter().enumerate() {
            let _ = write!(o, "<tr style=\"height:{h:.1}px{}\">", if t.split == 1 { ";break-inside:avoid" } else { "" });
            let mut at = 0;
            while let Some(c) = next.next_if(|c| c.row == r) {
                // 자리가 겹치는 셀은 글을 잃지 않도록 비어 있는 다음 칸에 놓는다.
                let skip = |at: &mut usize, to: usize, o: &mut String| {
                    let free = (*at..to.min(cols)).filter(|i| busy[*i] <= r).count();
                    if free > 0 {
                        let _ = write!(o, "<td colspan=\"{free}\"></td>");
                    }
                    *at = (*at).max(to);
                };
                skip(&mut at, c.col, o);
                self.cell(t, c, cx, o);
                busy.iter_mut().take(c.col + c.cols).skip(c.col).for_each(|b| *b = (*b).max(r + c.rows));
                at = at.max(c.col + c.cols);
            }
            *o += "</tr>";
            if r + 1 == head {
                *o += "</thead>";
            }
        }
        *o += "</table>";
    }

    fn cell(&self, t: &Table, c: &Td, cx: Cx, o: &mut String) {
        if self.size.full(0) {
            return;
        }
        let empty = Border::default();
        let mut b = self.doc.borders.get(&c.border).unwrap_or(&empty).clone();
        for ([r0, c0, r1, c1], id) in &t.zones {
            let Some(z) = self.doc.borders.get(id).filter(|_| (*r0..=*r1).contains(&c.row) && (*c0..=*c1).contains(&c.col)) else { continue };
            if b.fill.is_none() {
                b.fill = z.fill.clone();
            }
            let edge = [c.col == *c0, c.col + c.cols > *c1, c.row == *r0, c.row + c.rows > *r1];
            for (i, _) in edge.iter().enumerate().filter(|(i, e)| **e && z.side[*i].kind != 0) {
                b.side[i] = z.side[i];
            }
        }
        // 한글은 테두리를 칸의 크기에 넣지 않는다. 브라우저가 더하는 굵기(맞붙은 칸끼리는 절반씩)를 여백에서 뺀다.
        let share = if px(t.gap) > 0.5 { 1.0 } else { 0.5 };
        let mut p = c.pad.map(|v| px(v).max(0.0));
        for (p, l) in p.iter_mut().zip(&b.side).filter(|(_, l)| l.kind != 0) {
            *p = (*p - l.width().max(1.0) * share).max(0.0);
        }
        let mut css = b.back() + &sides(&b.side);
        let _ = write!(css, "padding:{:.1}px {:.1}px {:.1}px {:.1}px;", p[2], p[1], p[3], p[0]);
        css += ["", "vertical-align:middle;", "vertical-align:bottom;"][c.valign.min(2) as usize];
        css += ["", "writing-mode:vertical-rl;", "writing-mode:vertical-rl;text-orientation:upright;"][c.upright.min(2) as usize];
        let w = if c.upright > 0 { px(c.h) - p[2] - p[3] } else { px(c.w) - p[0] - p[1] };
        self.size.add(css.len());
        let html = self.blocks(&c.paras, Cx { w: w.max(8.0), deep: cx.deep + 1, boxed: true, ..cx });
        *o += "<td";
        for (k, n) in [("colspan", c.cols), ("rowspan", c.rows)] {
            if n > 1 {
                let _ = write!(o, " {k}=\"{n}\"");
            }
        }
        let _ = write!(o, " style=\"{css}\">{html}</td>");
    }
}

/// 네 변의 선 → CSS.
pub fn sides(s: &[Line; 4]) -> String {
    let mut o = String::new();
    for (name, l) in ["left", "right", "top", "bottom"].iter().zip(s) {
        if let Some(v) = l.css() {
            let _ = write!(o, "border-{name}:{v};");
        }
    }
    o
}

/// 셀의 크기에서 칸 너비(줄 높이)를 푼다. 한 칸짜리 셀이 먼저 정하고, 병합된 셀은 남은 칸을 채운다.
fn spread(n: usize, cells: impl Iterator<Item = (usize, usize, f64)>, total: f64) -> Vec<f64> {
    let mut v: Vec<Option<f64>> = vec![None; n];
    let mut list: Vec<(usize, usize, f64)> = cells.filter(|c| c.2 > 0.0).collect();
    list.sort_by_key(|c| c.1);
    for (at, span, size) in list {
        let part = &mut v[at..at + span];
        let left = part.iter().filter(|p| p.is_none()).count();
        if span == 1 {
            part[0] = Some(part[0].unwrap_or(0.0).max(size));
        } else if left > 0 {
            let each = ((size - part.iter().flatten().sum::<f64>()) / left as f64).max(0.0);
            part.iter_mut().filter(|p| p.is_none()).for_each(|p| *p = Some(each));
        }
    }
    let left = v.iter().filter(|p| p.is_none()).count().max(1) as f64;
    let rest = ((total - v.iter().flatten().sum::<f64>()) / left).max(0.0);
    v.into_iter().map(|p| p.unwrap_or(rest)).collect()
}

// ───────────────────────── 번호와 글자 ─────────────────────────

/// 개요 번호 모양을 정하지 않은 문서의 기본 모양.
fn usual() -> Vec<Level> {
    let one = |fmt, text: &str| Level { fmt, text: text.into(), start: 1, gap: 50.0, auto: true, ..Level::default() };
    vec![one(0, "^1."), one(8, "^2."), one(0, "^3)"), one(8, "^4)"), one(0, "(^5)"), one(8, "(^6)"), one(1, "^7")]
}

/// `^1.^2` 꼴의 본보기에 번호를 넣는다. `^n`은 1수준부터 지금 수준까지를 점으로 잇는다.
fn template(t: &str, at: usize, nth: impl Fn(usize) -> Option<String>) -> String {
    let mut o = String::new();
    let mut it = t.chars();
    while let Some(c) = it.next() {
        if c != '^' {
            o.push(c);
            continue;
        }
        match it.next() {
            // 10수준은 '9' 다음 글자인 ':'로 쓴다.
            Some(d @ '1'..=':') => o += &nth(d as usize - '1' as usize).unwrap_or_default(),
            Some(d @ ('n' | 'N')) => {
                o += &(0..=at).filter_map(&nth).collect::<Vec<_>>().join(".");
                if d == 'N' {
                    o.push('.');
                }
            }
            Some(c) => o.push(c),
            None => {}
        }
    }
    o
}

/// 화면이 쪽을 나눈 뒤에 채우는 쪽 번호. 숫자가 아닌 모양은 차례대로 적어 보낸다.
fn page_no(fmt: u8) -> String {
    if count(2, fmt) == "2" {
        return "<span class=\"pn\"></span>".into();
    }
    // shortcut: 200쪽부터는 숫자로 보인다. 로마 숫자 쪽이 그보다 긴 문서가 나오면 화면에서 만든다.
    let list: Vec<String> = (1..200).map(|n| count(n, fmt)).collect();
    format!("<span class=\"pn\" data-list=\"{}\"></span>", list.join(" "))
}

/// HWP의 번호 모양 값으로 숫자를 쓴다.
pub fn count(n: i64, fmt: u8) -> String {
    let turn = |s: &str| s.chars().nth(((n - 1).max(0) as usize) % s.chars().count()).unwrap_or(' ').to_string();
    let ring = |from: u32, len: i64| char::from_u32(from + ((n - 1).max(0) % len) as u32).unwrap_or(' ').to_string();
    match fmt {
        1 => match n {
            1..=20 => ring(0x2460, 20),
            21..=35 => char::from_u32(0x3251 + n as u32 - 21).unwrap_or(' ').to_string(),
            _ => n.to_string(),
        },
        2 => number(n, "upperRoman"),
        3 => number(n, "lowerRoman"),
        4 => turn("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        5 => turn("abcdefghijklmnopqrstuvwxyz"),
        6 => ring(0x24b6, 26),
        7 => ring(0x24d0, 26),
        8 => turn("가나다라마바사아자차카타파하"),
        9 => ring(0x326e, 14),
        10 => turn("ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ"),
        11 => ring(0x3260, 14),
        12 => spell(n, "일이삼사오육칠팔구", "십백천"),
        13 => spell(n, "一二三四五六七八九", "十百千"),
        14 if (1..=10).contains(&n) => ring(0x3280, 10),
        15 => turn("갑을병정무기경신임계"),
        16 => turn("甲乙丙丁戊己庚辛壬癸"),
        _ => n.to_string(),
    }
}

/// 12 → 십이
fn spell(n: i64, digits: &str, units: &str) -> String {
    if !(1..10000).contains(&n) {
        return n.to_string();
    }
    let s = n.to_string();
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        let (d, u) = (c as usize - '0' as usize, s.len() - 1 - i);
        if d == 0 {
            continue;
        }
        if d > 1 || u == 0 {
            o.extend(digits.chars().nth(d - 1));
        }
        if u > 0 {
            o.extend(units.chars().nth(u - 1));
        }
    }
    o
}

/// 글자의 언어. 빈칸은 앞 글자를 따른다.
fn lang(c: char) -> Option<usize> {
    Some(match c as u32 {
        0x20 | 0xa0 => return None,
        0x21..=0x24f | 0x1e00..=0x1eff => 1,
        0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xac00..=0xd7ff => 0,
        0x3400..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x3ffff => 2,
        0x3040..=0x30ff | 0x31f0..=0x31ff => 3,
        0x2000..=0x2bff | 0x3000..=0x303f | 0x3200..=0x33ff | 0xff00..=0xffef => 5,
        0xe000..=0xf8ff | 0xf0000..=0x10ffff => 6,
        _ => 4,
    })
}

/// 한컴 글꼴에만 있는 기호를 어느 글꼴에서나 보이는 글자로 바꾼다.
pub fn glyphs(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.chars().any(|c| matches!(c as u32, 0xf000..=0xf0ff | 0xf0000..=0xf0fff)) {
        return s.into();
    }
    let boxes: Vec<char> = "┌┬┐├┼┤└┴┘─│".chars().collect();
    let one = |c: char| match c as u32 {
        0xf020..=0xf0ff => crate::ooxml::symbol("Wingdings", c),
        0xf003b => '↓',
        0xf00da | 0xf02fb => '▸',
        n @ 0xf0288..=0xf0291 => char::from_u32(if n == 0xf0288 { 0x24ea } else { 0x2460 + n - 0xf0289 }).unwrap_or(c),
        0xf02ec => '◇',
        0xf02ef => '·',
        0xf02fc => '▶',
        0xf031c => '■',
        0xf03a0 => '↵',
        0xf03a7 => '⊟',
        0xf03a8 => '⊞',
        0xf03c5 | 0xf03da | 0xf03ff => '□',
        n @ 0xf0806..=0xf0810 => boxes[n as usize - 0xf0806],
        n @ 0xf0811..=0xf081b => boxes[n as usize - 0xf0811],
        0xf081c => '┈',
        0xf0827 | 0xf0832 => '═',
        0xf0848 => '━',
        0xf0854 => '『',
        0xf0855 => '』',
        _ => c,
    };
    s.chars().map(one).collect::<String>().into()
}

/// 문서의 글꼴을 먼저 쓰고, 없으면 같은 갈래(바탕·돋움)의 글꼴로 잇는다.
/// `hwp`는 한글의 빈칸 폭과 밑선 자리를 담은 글꼴(`assets/hwp-space.py`).
fn font_css(space: bool, latin: Option<&str>, name: &str) -> String {
    let f = font_name(name);
    let low = f.to_lowercase();
    let has = |list: &[&str]| list.iter().any(|w| low.contains(w));
    let serif = !has(&["sans", "고딕", "gothic"]) && has(&["명조", "바탕", "batang", "궁서", "serif", "times", "roman", "georgia", "cambria", "옛체", "궁체", "song", "ming", "mincho", "해서"]);
    let own: String = latin.map(font_name).into_iter().chain([f]).filter(|f| !f.trim().is_empty()).map(|f| format!("'{f}',")).collect();
    let rest = if serif { "'함초롬바탕','HCR Batang','바탕',Batang,serif" } else { "'함초롬돋움','HCR Dotum','맑은 고딕','Malgun Gothic',Pretendard,sans-serif" };
    format!("font-family:{}{own}{rest};", if space { "hwp," } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_templates_follow_hwp() {
        let list = [(1, 0, "1"), (3, 1, "③"), (4, 2, "IV"), (2, 8, "나"), (15, 8, "가"), (12, 12, "십이"), (20, 13, "二十"), (2, 15, "을"), (1, 9, "㉮")];
        for (n, fmt, want) in list {
            assert_eq!(count(n, fmt), want);
        }
        let nth = |i: usize| Some((i + 1).to_string());
        assert_eq!((template("제^1장", 0, nth), template("^1.^2)", 1, nth), template("^N", 2, nth), template("^^1^", 0, nth)), ("제1장".into(), "1.2)".into(), "1.2.3.".into(), "^1".into()));
    }

    #[test]
    fn merged_cells_share_what_is_left() {
        assert_eq!(spread(3, [(0, 1, 100.0), (0, 3, 300.0)].into_iter(), 0.0), [100.0, 100.0, 100.0]);
        assert_eq!(spread(2, [(0, 2, 90.0)].into_iter(), 0.0), [45.0, 45.0]);
    }

    fn text(s: &str) -> Para {
        Para { runs: vec![(0, Item::Text(s.into()))], ..Para::default() }
    }

    #[test]
    fn pages_break_where_hwp_broke_them() {
        let html = |tops: &[&[i32]]| {
            let paras = tops.iter().map(|l| Para { lines: l.to_vec(), ..text("글") }).collect();
            let v = view(&Doc { sections: vec![Section { paras, ..Section::default() }], ..Doc::default() }).unwrap();
            let s = &v["sections"][0];
            (s["html"].as_str().unwrap().split("data-at=\"").skip(1).map(|p| p[..1].to_string()).collect::<Vec<_>>().join(","), s["pages"].clone())
        };
        assert_eq!(html(&[&[0], &[60000], &[0], &[2000]]), ("1".into(), json!(2)));
        // 쪽을 넘어 이어진 문단은 나누지 않고 쪽만 센다.
        assert_eq!(html(&[&[0], &[60000, 0], &[2000, 60000], &[0]]), ("2".into(), json!(3)));
        // 다른 프로그램이 끼워 넣어 자리가 0인 문단, 줄 배치가 없는 문서
        assert_eq!(html(&[&[0], &[50000], &[0], &[52000]]), ("".into(), json!(1)));
        assert_eq!(html(&[&[], &[]]), ("".into(), json!(null)));
    }

    #[test]
    fn text_flows_into_the_linked_box() {
        let of = |paras: Vec<Para>| (0, Item::Obj(Box::new(Obj { what: What::Shape(Box::new(Shape { text: Some(hwpdraw::Text { paras, ..Default::default() }), ..Default::default() })), ..Obj::default() })));
        let line = |s: &str, v: i32| Para { lines: vec![v], ..text(s) };
        let mut p = Para { runs: vec![of(vec![line("가", 0), line("나", 900), line("다", 0), line("라", 900), line("마", 0)]), of(vec![Para::default()]), of(vec![Para::default()])], ..Para::default() };
        p.link();
        let got: Vec<usize> = p.runs.iter().map(|r| match &r.1 {
            Item::Obj(b) => match &b.what { What::Shape(s) => s.text.as_ref().map_or(0, |t| t.paras.len()), _ => 0 },
            _ => 0,
        }).collect();
        assert_eq!(got, [2, 2, 1]);
    }

    #[test]
    fn page_numbers_restart_where_the_document_says() {
        let mut body = text("본문");
        body.brk = 4;
        body.runs.push((0, Item::Restart(1)));
        let mut cover = text("표지");
        cover.runs.push((0, Item::Hide(32)));
        cover.runs.push((0, Item::PageNo(PageNo { pos: 5, side: "-".into(), ..PageNo::default() })));
        let doc = Doc { id: 7, sections: vec![Section { paras: vec![cover, body], ..Section::default() }], ..Doc::default() };
        let v = view(&doc).unwrap();
        let s = v["sections"].as_array().unwrap();
        assert_eq!((s.len(), &s[0]["titlePg"], &s[1]["titlePg"], &s[1]["start"]), (2, &json!(true), &json!(false), &json!(1)));
        assert!(!s[0]["hf"]["footer-first"].as_str().unwrap().contains("pn"));
        assert!(s[1]["hf"]["footer-default"].as_str().unwrap().contains("- <span class=\"pn\"></span> -"));
    }

    #[test]
    fn a_small_file_that_repeats_a_long_number_ends_with_an_error() {
        let list = vec![Level { text: "가".repeat(40_000), ..Level::default() }];
        let shape = ParaPr { head: 2, num: 1, ..ParaPr::default() };
        let doc = |n: usize| Doc {
            nums: [(1, list.clone())].into(),
            paras: [(1, shape.clone())].into(),
            sections: vec![Section { paras: (0..n).map(|_| Para { shape: 1, ..text("글") }).collect(), ..Section::default() }],
            ..Doc::default()
        };
        assert!(view(&doc(3)).is_ok());
        assert!(view(&doc(100)).unwrap_err().contains("너무 커서"));
    }

    #[test]
    fn a_small_file_that_repeats_a_long_picture_name_ends_with_an_error() {
        let fill = Fill { img: Some(("a".repeat(100_000), 5)), ..Fill::default() };
        let doc = |runs: Vec<(u32, Item)>| Doc {
            borders: [(1, Border { fill: fill.clone(), ..Border::default() })].into(),
            chars: [(1, Char { border: 1, ..Char::default() })].into(),
            sections: vec![Section { paras: vec![Para { runs, ..Para::default() }], ..Section::default() }],
            ..Doc::default()
        };
        // 글자의 배경, 칸의 배경
        let runs = |n: usize| (0..n).map(|_| (1, Item::Text("글".into()))).collect();
        let cells = |n: usize| {
            let cells = (0..n).map(|row| Td { row, col: 0, rows: 1, cols: 1, border: 1, paras: vec![text("칸")], ..Td::default() }).collect();
            vec![(0, Item::Obj(Box::new(Obj { inline: true, what: What::Table(Table { cells, ..Table::default() }), ..Obj::default() })))]
        };
        for (few, many) in [(runs(3), runs(1000)), (cells(3), cells(1000))] {
            assert!(view(&doc(few)).is_ok());
            assert!(view(&doc(many)).unwrap_err().contains("너무 커서"));
        }
    }

    #[test]
    fn page_numbers_follow_the_number_shape() {
        assert_eq!(page_no(0), "<span class=\"pn\"></span>");
        assert!(page_no(3).starts_with("<span class=\"pn\" data-list=\"i ii iii iv "));
    }

    #[test]
    fn a_table_taller_than_the_page_splits() {
        let html = |rows: usize| {
            let cells = (0..rows).map(|row| Td { row, col: 0, rows: 1, cols: 1, w: 7500.0, h: 3000.0, head: row == 0, paras: vec![text("칸")], ..Td::default() }).collect();
            let t = Table { cells, repeat: true, split: 2, ..Table::default() };
            let p = Para { runs: vec![(0, Item::Obj(Box::new(Obj { inline: true, what: What::Table(t), ..Obj::default() })))], ..Para::default() };
            view(&Doc { sections: vec![Section { paras: vec![p], ..Section::default() }], ..Doc::default() }).unwrap()["sections"][0]["html"].as_str().unwrap().to_string()
        };
        let whole = |h: String| h[h.find("<table").unwrap()..h.find("<colgroup").unwrap()].contains("break-inside:avoid");
        assert!(whole(html(3)) && !whole(html(60)) && html(60).contains("<thead style=\"break-inside:avoid\">"));
    }

    #[test]
    fn broken_tables_lose_no_text() {
        let cell = |row, col, rows, cols, s: &str| Td { row, col, rows, cols, w: 7500.0, h: 1000.0, paras: vec![text(s)], ..Td::default() };
        // 둘째 셀은 첫 셀과 겹치고, 셋째 줄에는 앞이 비어 있다.
        let t = Table { cells: vec![cell(0, 0, 2, 2, "가"), cell(1, 1, 1, 1, "나"), cell(2, 2, 1, 1, "<다>")], ..Table::default() };
        let p = Para { runs: vec![(0, Item::Obj(Box::new(Obj { inline: true, what: What::Table(t), ..Obj::default() })))], ..Para::default() };
        let doc = Doc { sections: vec![Section { paras: vec![p], ..Section::default() }], ..Doc::default() };
        let html = view(&doc).unwrap()["sections"][0]["html"].as_str().unwrap().to_string();
        for s in ["가", "나", "&lt;다&gt;", "<td colspan=\"2\" rowspan=\"2\"", "<td colspan=\"2\"></td>"] {
            assert!(html.contains(s), "{s} / {html}");
        }
    }
}
