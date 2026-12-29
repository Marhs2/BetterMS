//! 엔진이 준 시트(JSON)를 그리기 좋은 작은 모양으로 바꿔 담는다. 화면과 무관하다.

use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::{Arc, RwLock};

mod rich;
mod table;
pub use table::{address, by_text, Kept, Moved, Op, Rule, Table};

const COL: u16 = 0x3fff;
const RAW: u16 = 0x4000;
const MID: u16 = 0x8000;

/// 수백만 개가 놓이므로 8바이트로 둔다. 글은 모두 `Sheet::text` 하나에 이어 붙인다.
struct Cell {
    /// 글이 시작하는 자리. 끝은 다음 칸의 시작이다.
    at: u32,
    /// 아래 14비트가 열, 위 2비트는 `RAW`(보이는 글 뒤에 원래 값이 더 있다)와 `MID`(논리값·오류라 가운데에 놓는다)
    c: u16,
    s: u16,
}

/// 이어진 64칸 가운데 숫자인 칸들
#[derive(Default)]
struct Nums {
    /// 글을 그대로 읽으면 그 숫자가 되는 칸
    said: u64,
    /// 그렇지 않아 숫자를 `Body::nums`에 따로 둔 칸
    kept: u64,
    /// `kept`의 첫 칸이 `Body::nums`에서 놓인 자리
    from: u32,
}

/// 행이나 열이 놓인 자리. 크기가 다른 것만 적어 두어 100만 행도 몇 바이트다.
#[derive(Clone)]
pub struct Axis {
    pub size: f64,
    /// (번호, 크기, 이 번호까지 기본 크기보다 늘어난 합)
    odd: Vec<(u32, f64, f64)>,
}

impl Axis {
    fn new(size: f64, mut odd: Vec<(u32, f64)>) -> Axis {
        odd.sort_by_key(|o| o.0);
        odd.dedup_by_key(|o| o.0);
        let mut sum = 0.0;
        let odd = odd.into_iter().map(|(i, s)| { sum += s - size; (i, s, sum) }).collect();
        Axis { size, odd }
    }
    /// 몇 개의 크기를 바꾼다.
    pub fn set(&mut self, new: impl IntoIterator<Item = (u32, f64)>) {
        let mut all: BTreeMap<u32, f64> = self.odd.iter().map(|o| (o.0, o.1)).collect();
        all.extend(new);
        *self = Axis::new(self.size, all.into_iter().collect());
    }
    /// i번이 시작하는 자리
    pub fn pos(&self, i: u32) -> f64 {
        let k = self.odd.partition_point(|o| o.0 < i);
        i as f64 * self.size + if k > 0 { self.odd[k - 1].2 } else { 0.0 }
    }
    pub fn size(&self, i: u32) -> f64 {
        self.odd.binary_search_by_key(&i, |o| o.0).map_or(self.size, |k| self.odd[k].1)
    }
    /// p가 놓인 번호
    pub fn at(&self, p: f64, count: u32) -> u32 {
        let (mut a, mut b) = (0, count.max(1));
        while b - a > 1 {
            let m = a + (b - a) / 2;
            if self.pos(m) <= p { a = m } else { b = m }
        }
        a
    }
    /// i에서 d 방향으로 가장 가까운, 숨지 않은 번호
    pub fn step(&self, i: u32, d: i64, count: u32) -> u32 {
        let mut k = i as i64;
        loop {
            k += d.signum();
            if k < 0 || k >= count as i64 { return i }
            if self.size(k as u32) > 0.0 { return k as u32 }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Side { #[default] Auto, Start, Mid, End, Fill }

/// 셀 스타일. 엔진이 준 CSS에서 그릴 때 쓰는 것만 뽑는다.
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    /// 색은 0xRRGGBBAA
    pub bg: Option<u32>,
    pub fg: Option<u32>,
    pub font: Option<String>,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    pub h: Side,
    pub v: Side,
    pub wrap: bool,
    pub pad: [f32; 2],
    /// 왼쪽, 오른쪽, 위, 아래: (굵기, 끊긴 선, 색)
    pub line: [Option<(f32, bool, u32)>; 4],
    /// 데이터 막대: (색, 너비 비율)
    pub bar: Option<(u32, f32)>,
    /// 돌린 글: (시계 방향 각도, 돌릴 때 붙드는 곳의 비율)
    pub turn: Option<(f32, f32)>,
}

impl Default for Look {
    fn default() -> Look {
        Look { bg: None, fg: None, font: None, size: 14.67, bold: false, italic: false, under: false, strike: false, h: Side::Auto, v: Side::End, wrap: false, pad: [3.0; 2], line: [None; 4], bar: None, turn: None }
    }
}

/// 돌리지 않고 위에서 아래로 쓴 글
const UPRIGHT: f32 = 360.0;

/// 시트 위에 놓인 그림이나 차트: (시작하는 행, 행 안의 자리, 열, 열 안의 자리)와 크기
#[derive(Clone, Deserialize)]
pub struct Fig {
    pub at: (u32, f64, u32, f64), pub w: f64, pub h: f64,
    #[serde(default)] html: String,
    /// 엔진이 부르는 차례와 번호. 옮길 수 없는 것(돌린 글)이면 없다.
    #[serde(default)] pub n: Option<usize>,
    #[serde(default)] pub id: Option<String>,
    /// 사진이라 비율을 지키며 키우는지와, 안쪽을 눌러도 잡히는지
    #[serde(default)] pub pic: bool,
    #[serde(default)] pub solid: bool,
}

/// 글 안의 첫 색. `#rrggbb`나 `rgba(r,g,b,a)`
pub fn color(s: &str) -> Option<u32> {
    let hex = s.find('#').and_then(|i| u32::from_str_radix(s.get(i + 1..i + 7)?, 16).ok()).map(|c| c << 8 | 255);
    let rgba = || {
        let mut n = s.split_once("rgba(")?.1.split(')').next()?.split(',').map(|n| n.trim().parse::<f32>().ok());
        let mut byte = |k: f32| Some((n.next()?? * k) as u32 & 255);
        Some(byte(1.0)? << 24 | byte(1.0)? << 16 | byte(1.0)? << 8 | byte(255.0)?)
    };
    hex.or_else(rgba)
}

impl Look {
    /// `base` 위에 CSS를 덧입힌다.
    pub fn over(base: &Look, css: &str) -> Look {
        let mut l = base.clone();
        let px = |v: &str| v.trim_end_matches("px").parse::<f32>().ok();
        for (k, v) in css.split(';').filter_map(|d| d.split_once(':')) {
            match k.trim() {
                "background" => l.bg = color(v),
                "background-image" => l.bar = color(v).map(|c| (c, 1.0)),
                "background-size" => if let (Some(b), Some(w)) = (&mut l.bar, v.split('%').next().and_then(|w| w.parse::<f32>().ok())) { b.1 = w / 100.0 },
                "color" => l.fg = color(v),
                "font-family" => l.font = v.split(',').next().map(|f| f.trim_matches(['\'', '"', ' ']).to_string()).filter(|f| !f.is_empty()),
                "font-size" => l.size = px(v).filter(|p| (1.0..600.0).contains(p)).unwrap_or(l.size),
                "font-weight" => l.bold = v == "700",
                "font-style" => l.italic = v == "italic",
                "text-decoration" => (l.under, l.strike) = (v.contains("underline"), v.contains("line-through")),
                "justify-content" => l.h = match v { "center" => Side::Mid, "flex-end" => Side::End, _ => Side::Start },
                "--fill" => l.h = Side::Fill,
                "align-items" => l.v = if v == "center" { Side::Mid } else { Side::Start },
                "--wrap" => l.wrap = true,
                "writing-mode" => l.turn = Some((match v { "sideways-lr" => -90.0, "sideways-rl" => 90.0, _ => UPRIGHT }, 0.0)),
                "--rot" => l.turn = v.trim_end_matches("deg").parse().ok().map(|d| (d, 0.0)),
                "--pin" => if let (Some(t), Some(y)) = (&mut l.turn, v.rsplit(' ').next().and_then(|y| y.trim_end_matches('%').parse::<f32>().ok())) { t.1 = y / 100.0 },
                "padding-left" => l.pad[0] = px(v).unwrap_or(3.0),
                "padding-right" => l.pad[1] = px(v).unwrap_or(3.0),
                k => if let Some(i) = k.strip_prefix("border-").and_then(|s| ["left", "right", "top", "bottom"].iter().position(|n| *n == s)) {
                    l.line[i] = color(v).zip(px(v.split(' ').next().unwrap_or(""))).map(|(c, w)| (w, v.contains("dashed") || v.contains("dotted"), c));
                },
            }
        }
        l
    }
}

#[derive(Default)]
#[derive(Clone)]
pub struct Meta {
    pub id: u64,
    _open: Arc<Open>,
    pub names: Vec<String>,
    /// 시트마다 바뀌지 않는 이름. 차례와 이름이 바뀌어도 같은 시트를 찾는다.
    pub keys: Vec<String>,
    pub tint: Vec<Option<u32>>,
    pub hide: Vec<bool>,
    pub active: usize,
    /// 스타일과, 스타일마다의 표시 형식. 형식은 0이면 일반, 음수면 날짜다. 칸을 고치면 뒤에 새것이 붙는다.
    styles: Arc<RwLock<(Vec<Look>, Arc<Vec<i64>>)>>,
    d1904: bool,
    /// 메모: (시트, 행, 열, 주고받은 말)
    pub notes: Vec<(usize, u32, u32, Vec<Said>)>,
}

/// 메모 한마디: 쓴 이, 때, 글
#[derive(Clone, Deserialize, PartialEq, Debug)]
pub struct Said(pub Option<String>, pub Option<String>, pub String);

/// 파일에 적힌 칸들. 정렬하고 걸러도 바뀌지 않으므로 여럿이 나눠 쓴다.
#[derive(Default)]
pub struct Body {
    cells: Vec<Cell>,
    marks: Vec<Nums>,
    nums: Vec<f64>,
    text: String,
    /// (행, 그 행의 첫 칸). 마지막은 끝을 알리는 행이다.
    rows: Vec<(u32, u32)>,
    /// 조건부 서식처럼 그 칸에만 있는 모양: (칸, `looks`의 번호)
    own: Vec<(u32, u32)>,
    /// 글자마다 모양이 다른 칸: (칸, [(바이트 수, 모양)])
    rich: Vec<(u32, Vec<(usize, Look)>)>,
    looks: Vec<Look>,
}

/// 행은 두 가지로 센다. 밖에서 쓰는 행은 화면에서 몇 번째 줄인지이고, 파일의 행과는 `file`과 `shown`으로 오간다.
/// 정렬·필터·숨은 행은 그 대응(`order`)만 바꾼다.
#[derive(Clone)]
pub struct Sheet {
    body: Arc<Body>,
    order: Option<Arc<Order>>,
    pub cols: Axis,
    pub lines: Axis,
    /// 파일의 행마다의 높이. 숨은 행도 원래 높이로 적는다.
    high: Axis,
    /// 열에 정해진 스타일 (빈 칸을 칠한다): (처음, 끝, 스타일)
    pub col_look: Vec<(u32, u32, usize)>,
    /// 보이는 줄에 남은 합친 칸
    pub merges: Vec<[u32; 4]>,
    /// 파일의 합친 칸(첫 행의 차례)과, 그 가운데 가장 많이 걸친 행의 수
    joined: Arc<(Vec<[u32; 4]>, u32)>,
    /// 화면에 고정한 줄과 열의 수
    pub freeze: [u32; 2],
    /// 파일에 적힌 필터의 조건. `adopt`가 `tables`로 옮긴다.
    filed: Vec<Value>,
    /// 파일이나 사용자가 고정한 곳(파일의 행). 창을 다 덮으면 `freeze`에는 넣지 않는다.
    pub fixed: [u32; 2],
    pub grid: bool,
    /// 화면에 놓을 행과 열의 수
    pub count: [u32; 2],
    /// 자료가 있는 마지막 행과 열
    pub used: [u32; 2],
    /// 파일에서 자료가 있는 마지막 행과 열
    pub ends: [u32; 2],
    pub tables: Vec<Table>,
    /// 숨은 행(파일)과 숨은 열의 원래 너비
    pub rows_off: BTreeSet<u32>,
    pub cols_off: BTreeMap<u32, f64>,
    /// 파일의 (행, 열)에 걸린 것
    pub links: Arc<HashMap<(u32, u32), String>>,
    pub notes: Arc<BTreeMap<(u32, u32), Vec<Said>>>,
    /// 드롭다운 목록이 걸린 자리
    pub picks: Arc<Vec<[u32; 4]>>,
    /// 피벗 테이블들의 자리
    pub pivots: Arc<Vec<[u32; 4]>>,
    /// CSV를 읽은 방법: 인코딩과 구분자
    pub csv: Option<[String; 2]>,
    /// 그림과 차트, 돌린 글. `art`의 쪽 하나가 `figs` 하나다.
    pub figs: Arc<Vec<Fig>>,
    pub art: Option<Arc<crate::page::Doc>>,
    /// 그린 것의 지문. 같으면 전에 그린 것을 그대로 쓴다.
    drawn: u64,
    /// `figs`마다 시작하는 줄. 숨었으면 없다.
    fig_rows: Vec<Option<u32>>,
    fmts: Arc<Vec<i64>>,
    d1904: bool,
    /// 엑셀 한도를 넘어 다 보이지 못한 CSV일 때 알릴 말
    pub cut: String,
    pub page: Setup,
}

/// 화면의 줄 → 파일의 행, 파일의 행 → 화면의 줄(숨었으면 `u32::MAX`)
#[derive(Clone)]
struct Order { at: Vec<u32>, inv: Vec<u32> }

impl std::ops::Deref for Sheet { type Target = Body; fn deref(&self) -> &Body { &self.body } }

/// 인쇄 설정
#[derive(Clone)]
pub struct Setup {
    /// 엑셀이 쓰는 종이 번호
    pub paper: u32,
    /// 적혀 있지 않으면 표의 폭을 보고 정한다.
    pub wide: Option<bool>,
    /// 여백(인치): 위, 오른쪽, 아래, 왼쪽
    pub margin: [f64; 4],
    pub grid: bool,
    pub area: Vec<[u32; 4]>,
    /// 쪽마다 되풀이할 행: 처음과 끝
    pub titles: Option<[u32; 2]>,
}

fn setup(v: &Value) -> Setup {
    let n = |v: &Value| v.as_u64().and_then(|n| n.try_into().ok());
    let four = |v: &Value| Some([n(&v[0])?, n(&v[1])?, n(&v[2])?, n(&v[3])?]);
    let m = &v["margin"];
    Setup {
        paper: n(&v["paper"]).or(v["paper"].as_f64().map(|n| n as u32)).unwrap_or(9), wide: v["wide"].as_bool(), grid: v["grid"] == true,
        margin: [(0, 0.5), (1, 0.4), (2, 0.5), (3, 0.4)].map(|(i, d)| m[i].as_f64().unwrap_or(d)),
        area: v["area"].as_array().map_or(vec![], |a| a.iter().filter_map(four).collect()),
        titles: Some(&v["titles"]).and_then(|t| Some([n(&t[0])?, n(&t[1])?])),
    }
}

fn cut(rows: u64, cols: u64) -> String {
    match (rows > 1 << 20, cols > 1 << 14) {
        (true, _) => format!("{}행 중 1,048,576행까지만 표시", crate::view::number(rows as f64)),
        (_, true) => format!("{}열 중 16,384열까지만 표시", crate::view::number(cols as f64)),
        _ => String::new(),
    }
}

/// 그릴 칸 하나
pub struct View<'a> {
    pub c: u32,
    pub s: usize,
    /// 조건부 서식을 입히기 전의 스타일
    pub st: usize,
    pub text: &'a str,
    pub raw: Option<&'a str>,
    pub num: Option<f64>,
    pub mid: bool,
    pub rich: Option<&'a [(usize, Look)]>,
}

/// 엔진에 묻는다. 창이 있는 앱과 같은 문을 쓰므로 엔진은 고치지 않는다.
pub fn ask(path: &str, body: Value) -> Result<Vec<u8>, String> {
    let r = betterms::handle(path, body.to_string().as_bytes());
    // 엔진은 실패도 200으로 알린다. 시트는 수백 MB일 수 있어 짧은 답만 풀어 본다.
    let v: Value = if r.body.len() < 1 << 14 { serde_json::from_slice(&r.body).unwrap_or_default() } else { Value::Null };
    v["error"].as_str().map_or(Ok(r.body), |e| Err(e.into()))
}

/// 엔진이 연 통합 문서의 겉모습
pub fn meta(body: &[u8]) -> Result<Meta, String> {
    let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let id = v["id"].as_u64().unwrap_or(0);
    Ok(listed(&v, id, Arc::new(Open(id)), Arc::new(RwLock::new(styles(&v)))))
}
fn listed(v: &Value, id: u64, open: Arc<Open>, styles: Arc<RwLock<(Vec<Look>, Arc<Vec<i64>>)>>) -> Meta {
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    Meta {
        id, _open: open, styles,
        names: list("sheets").iter().map(|s| s.as_str().unwrap_or("").into()).collect(),
        keys: list("keys").iter().map(|s| s.as_str().unwrap_or("").into()).collect(),
        tint: list("tint").iter().map(|c| c.as_str().and_then(color)).collect(),
        hide: list("hide").iter().map(|h| h.as_u64().unwrap_or(0) > 0).collect(),
        active: v["active"].as_u64().unwrap_or(0) as usize,
        d1904: v["d1904"] == true,
        notes: serde_json::from_value(v["notes"].clone()).unwrap_or_default(),
    }
}

fn styles(v: &Value) -> (Vec<Look>, Arc<Vec<i64>>) {
    let list = |k: &str| v[k].as_array().map_or(&[][..], |a| a);
    (list("css").iter().map(|c| Look::over(&Look::default(), c.as_str().unwrap_or(""))).collect(), Arc::new(list("fmts").iter().map(|n| n.as_i64().unwrap_or(1)).collect()))
}
impl Meta {
    /// 칸을 고친 답에 새 스타일이 있으면 바꾼다.
    pub fn restyle(&self, v: &Value) { if v["css"].is_array() { *self.styles.write().unwrap_or_else(|e| e.into_inner()) = styles(v) } }
    /// 시트의 목록이나 메모가 바뀐 답으로 만든 새 겉모습. 같은 문서를 함께 쥔다.
    pub fn relist(&self, v: &Value) -> Meta { listed(v, self.id, self._open.clone(), self.styles.clone()) }
}

/// 엔진이 열어 둔 문서. 여는 도중에 취소되어도 엔진이 놓게 한다.
#[derive(Default)]
pub struct Open(pub u64);
impl Drop for Open {
    fn drop(&mut self) {
        if self.0 > 0 { let _ = ask("/api/close", serde_json::json!({ "id": self.0 })); }
    }
}

/// 엔진이 넘기는 칸을 `Body`에 담는다.
struct Fill<F> {
    b: Body,
    /// 문서의 스타일 수. 그 뒤의 `looks`는 조건부 서식의 것이다.
    base: usize,
    /// 문서의 스타일. 엔진이 시트를 읽은 뒤에 꺼내야 그 시트가 쓰는 것이 모두 있다.
    looks: F,
}

impl<F: Fn() -> Vec<Look>> Fill<F> {
    fn ready(&mut self) {
        if self.base > 0 { return }
        self.b.looks = (self.looks)();
        if self.b.looks.is_empty() { self.b.looks.push(Look::default()) }
        self.base = self.b.looks.len();
    }
    fn done(mut self) -> (Body, usize) {
        self.ready();
        let b = &mut self.b;
        b.rows.push((u32::MAX, b.cells.len() as u32));
        b.cells.shrink_to_fit();
        b.nums.shrink_to_fit();
        b.text.shrink_to_fit();
        (self.b, self.base)
    }
}

impl<F: Fn() -> Vec<Look>> betterms::Sink for Fill<F> {
    fn room(&mut self, cells: usize, text: usize) {
        self.b.cells.reserve_exact(cells);
        self.b.text.reserve_exact(text);
    }
    fn put(&mut self, v: betterms::Item) -> Result<(), String> {
        self.ready();
        let (base, b) = (self.base, &mut self.b);
        let (i, st) = (b.cells.len() as u32, (v.s as usize).min(base - 1));
        if b.rows.last().is_none_or(|l| l.0 != v.r) { b.rows.push((v.r, i)) }
        // shortcut: 글이 4GB를 넘는 시트는 자리를 u32로 적을 수 없어 열지 않는다.
        let at = u32::try_from(b.text.len()).map_err(|_| "시트의 글이 너무 많아 열 수 없습니다.")?;
        b.text += v.text;
        if let Some(r) = v.raw {
            b.text.push('\0');
            b.text += r;
        }
        b.cells.push(Cell { at, c: v.c as u16 & COL | if v.raw.is_some() { RAW } else { 0 } | if v.kind == 2 { MID } else { 0 }, s: st as u16 });
        if i.is_multiple_of(64) { b.marks.push(Nums { from: b.nums.len() as u32, ..Nums::default() }) }
        if let Some(n) = v.num.filter(|_| v.kind == 1) {
            let m = b.marks.last_mut().unwrap();
            let same = v.text.parse::<f64>().is_ok_and(|t| t.to_bits() == n.to_bits());
            *(if same { &mut m.said } else { &mut m.kept }) |= 1 << (i % 64);
            if !same { b.nums.push(n) }
        }
        if let Some(l) = v.html.and_then(|h| spans(h, v.text, &b.looks[st])) { b.rich.push((i, l)) }
        if !v.css.is_empty() {
            let look = Look::over(&b.looks[st], v.css);
            // 조건부 서식은 같은 모양이 이어지는 일이 많다.
            if b.looks.len() == base || b.looks.last() != Some(&look) { b.looks.push(look) }
            b.own.push((i, b.looks.len() as u32 - 1));
        }
        Ok(())
    }
}

impl Body {
    /// 글을 다 보이려면 필요한 행 높이. `wide`는 열의 너비
    fn height(&self, wide: f64, st: usize, text: &str) -> f64 {
        let l = &self.looks[st];
        betterms::tall(l.size as f64, (l.wrap && l.turn.is_none()).then_some(wide), text)
    }

    /// 파일의 행 r에 있는 칸들의 번호
    fn row_at(&self, r: u32) -> Range<usize> {
        match self.rows[..self.rows.len() - 1].binary_search_by_key(&r, |x| x.0) {
            Ok(i) => self.rows[i].1 as usize..self.rows[i + 1].1 as usize,
            Err(_) => 0..0,
        }
    }
    /// 파일의 행 r에서 열 c와 같거나 뒤에 있는 첫 칸
    fn from_at(&self, r: u32, c: u32) -> usize {
        let row = self.row_at(r);
        row.start + self.cells[row].partition_point(|x| ((x.c & COL) as u32) < c)
    }
    /// 파일의 (행, 열)에 있는 칸
    pub fn at(&self, r: u32, c: u32) -> Option<View<'_>> {
        let i = self.from_at(r, c);
        self.row_at(r).contains(&i).then(|| self.view(i)).filter(|v| v.c == c)
    }

    pub fn view(&self, i: usize) -> View<'_> {
        let c = &self.cells[i];
        let all = &self.text[c.at as usize..self.cells.get(i + 1).map_or(self.text.len(), |n| n.at as usize)];
        // 보이는 글에 \0이 섞인 칸이 있어도 원래 값은 마지막 \0 뒤에 있다.
        let (text, raw) = if c.c & RAW != 0 { all.rsplit_once('\0').map_or((all, None), |(t, r)| (t, Some(r))) } else { (all, None) };
        let (m, bit) = (&self.marks[i / 64], 1 << (i % 64));
        let num = if m.said & bit != 0 { text.parse().ok() } else if m.kept & bit != 0 { Some(self.nums[m.from as usize + (m.kept & (bit - 1)).count_ones() as usize]) } else { None };
        View { c: (c.c & COL) as u32, s: self.own.binary_search_by_key(&(i as u32), |o| o.0).map_or(c.s as usize, |k| self.own[k].1 as usize), st: c.s as usize, text, raw, num, mid: c.c & MID != 0, rich: self.rich.binary_search_by_key(&(i as u32), |o| o.0).ok().map(|k| &self.rich[k].1[..]) }
    }

    /// 이 문서가 쓰는 글꼴
    pub fn fonts(&self) -> Vec<String> {
        let mut l: Vec<String> = vec![];
        for f in self.looks.iter().filter_map(|k| k.font.as_ref()) { if l.len() < 8 && !l.contains(f) { l.push(f.clone()) } }
        l
    }
    /// 이 문서가 쓰는 글자색이나 채우기 색 (0xRRGGBB)
    pub fn dyes(&self, ink: bool) -> Vec<u32> {
        let mut l: Vec<u32> = vec![];
        for c in self.looks.iter().filter_map(|k| if ink { k.fg } else { k.bg }).filter(|c| c & 255 == 255).map(|c| c >> 8) { if l.len() < 9 && !l.contains(&c) { l.push(c) } }
        l
    }
    pub fn look(&self, s: usize) -> &Look { &self.looks[s.min(self.looks.len() - 1)] }
}

impl Sheet {
    /// `read`: CSV를 읽는 인코딩과 구분자. 비었으면 엔진이 알아낸다.
    pub fn load(meta: &Meta, i: usize, read: &[String; 2]) -> Result<Sheet, String> {
        let mut b = Fill { b: Body::default(), base: 0, looks: || meta.styles.read().unwrap_or_else(|e| e.into_inner()).0.clone() };
        let head = betterms::cells(meta.id, i, read, &mut b)?;
        let mut s = Sheet::build(&head, b.done());
        let fmts = meta.styles.read().unwrap_or_else(|e| e.into_inner()).1.clone();
        (s.fmts, s.d1904) = (fmts, meta.d1904);
        s.notes = Arc::new(meta.notes.iter().filter(|n| n.0 == i).map(|n| ((n.1, n.2), n.3.clone())).collect());
        s.adopt();
        s.arrange();
        Ok(s)
    }

    /// 엔진이 적는 JSON으로 만든 시트
    #[cfg(test)]
    fn parse(body: &[u8], base: &[Look]) -> Result<Sheet, String> {
        let mut parts = body.split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(|p| serde_json::from_slice::<Value>(p).unwrap());
        let head = parts.next().unwrap();
        let mut b = Fill { b: Body::default(), base: 0, looks: || base.to_vec() };
        for row in parts.flat_map(|p| p.as_array().unwrap().clone()) {
            for c in row[1].as_array().unwrap() {
                let n = |v: &Value| v.as_u64().unwrap() as u32;
                betterms::Sink::put(&mut b, betterms::Item { r: n(&row[0]), c: n(&c[0]), s: n(&c[1]), text: c[2].as_str().unwrap(), kind: n(&c[3]) as u8, num: c[4].as_f64(), raw: c[5].as_str(), css: c[6].as_str().unwrap_or(""), html: c[7].as_str() })?;
            }
        }
        Ok(Sheet::build(&head, b.done()))
    }

    fn build(v: &Value, (mut b, base): (Body, usize)) -> Sheet {
        let n = |v: &Value| v.as_f64().unwrap_or(0.0);
        let list = |k: &str| v[k].as_array().map_or(&[][..], |a| a);
        let four = |m: &Value| [0, 1, 2, 3].map(|i| n(&m[i]) as u32);
        let used = [n(&v["maxR"]) as u32, n(&v["maxC"]) as u32];
        // 숨은 행은 높이가 0으로 오고, 다시 보일 때의 높이는 따로 적혀 있다.
        let off: BTreeMap<u32, f64> = list("hidden").iter().map(|h| (n(&h[0]) as u32, n(&h[1]))).collect();
        let mut heights: Vec<(u32, f64)> = list("heights").iter().map(|h| (n(&h[0]) as u32, n(&h[1]))).map(|(r, h)| (r, off.get(&r).copied().unwrap_or(h))).collect();
        let (fixed, high) = (heights.len(), n(&v["defH"]));
        // 사람이 높이를 정한 행과, 여러 행을 합친 칸의 첫 자리
        let own: BTreeSet<u32> = list("own").iter().map(|r| n(r) as u32).collect();
        let deep: BTreeSet<(u32, u32)> = list("merges").iter().map(four).filter(|m| m[2] > m[0]).map(|m| (m[0], m[1])).collect();
        let cols = Axis::new(n(&v["defW"]), list("cols").iter().flat_map(|c| (n(&c[0]) as u32..=n(&c[1]) as u32).map(|i| (i, n(&c[2])))).collect());
        for w in b.rows.windows(2) {
            let r = w[0].0;
            let (mut tall, mut big) = (0.0f64, 0.0f64);
            for v in (w[0].1..w[1].1).map(|i| b.view(i as usize)).filter(|v| !v.text.is_empty()) {
                if !deep.contains(&(r, v.c)) { tall = tall.max(b.height(cols.size(v.c), v.st, v.text)); big = big.max(b.looks[v.st].size as f64) }
            }
            // 높이가 적혀 있지 않은 행은 글에 맞춘다. 적혀 있어도 사람이 정한 것이 아니면 글자가 잘리지 않게 한다.
            match heights[..fixed].binary_search_by_key(&r, |h| h.0) {
                Err(_) if tall > high => heights.push((r, tall)),
                Ok(i) if heights[i].1 > 0.0 && !own.contains(&r) && betterms::cramped(big, heights[i].1) => heights[i].1 = betterms::tall(big, None, ""),
                _ => {}
            }
        }
        let csv = v["csv"]["enc"].as_str().map(|e| [e.to_string(), v["csv"]["sep"].as_str().unwrap_or("").into()]);
        let mut fixed = [n(&v["freeze"][0]) as u32, n(&v["freeze"][1]) as u32];
        // CSV의 첫 줄이 머리글처럼 생겼으면 굵게 하고 고정한다.
        if csv.is_some() && used[0] > 0 && b.titled(used[1]) {
            fixed = [1, 0];
            for c in b.row_at(0) { b.cells[c].s = 1.min(base - 1) as u16 }
        }
        let mut joined: Vec<[u32; 4]> = list("merges").iter().map(four).collect();
        joined.sort_unstable();
        let span = joined.iter().map(|m| m[2] - m[0]).max().unwrap_or(0);
        let links = v["links"].as_object().into_iter().flatten().filter_map(|(k, l)| { let (r, c) = k.split_once(',')?; Some(((r.parse().ok()?, c.parse().ok()?), l.as_str()?.to_string())) }).collect();
        let mut s = Sheet {
            body: Arc::new(b), order: None, lines: Axis::new(high, vec![]), high: Axis::new(high, heights), merges: vec![], joined: Arc::new((joined, span)), freeze: [0; 2], fixed,
            col_look: list("cols").iter().map(|c| (n(&c[0]) as u32, n(&c[1]) as u32, n(&c[3]) as usize)).filter(|c| c.2 > 0).collect(),
            grid: v["grid"] == true, count: [0; 2], used, ends: used, cut: cut(n(&v["csv"]["rows"]) as u64, n(&v["csv"]["cols"]) as u64), page: setup(&v["page"]),
            tables: list("tables").iter().map(|t| Table::new(four(&t["at"]), t["on"].as_array().map_or(vec![], |a| a.iter().map(|c| n(c) as u32).collect()), used[0]).loose(t["loose"] == true)).collect(),
            rows_off: off.into_keys().collect(), cols_off: list("cols").iter().filter(|c| c[4].is_number()).flat_map(|c| (n(&c[0]) as u32..=n(&c[1]) as u32).map(|i| (i, n(&c[4])))).collect(),
            links: Arc::new(links), notes: Default::default(), picks: Arc::new(list("picks").iter().map(four).collect()), pivots: Arc::new(list("pivots").iter().map(four).collect()), csv, filed: list("tables").iter().map(|t| t["rules"].clone()).collect(), figs: Arc::new(list("drawings").iter().filter_map(|d| Fig::deserialize(d).ok()).collect()), art: None, drawn: 0, fig_rows: vec![], fmts: Default::default(), d1904: false, cols,
        };
        s.arrange();
        s
    }

    /// 그림과 차트, 돌린 글을 그릴 수 있게 놓는다.
    // shortcut: 돌린 글은 처음 읽은 칸 크기에 맞춰 놓는다. 너비를 바꾼 뒤에도 맞추려면 바뀔 때마다 다시 놓아야 한다.
    pub fn draw(&mut self, maker: crate::page::Maker) {
        let mut figs = (*self.figs).clone();
        for f in figs.iter_mut().filter(|f| f.html.contains("class=\"chart\"")) {
            let (w, h) = (f.w, f.h);
            let back = |r: &str| format!("<svg class=\"bg\" viewBox=\"0 0 {w} {h}\"><defs></defs><rect width=\"100%\" height=\"100%\" {r}/></svg>");
            f.html = format!("{}{}{}", back("fill=\"#ffffff\""), f.html, back("fill=\"none\" stroke=\"#d9d9d9\" stroke-width=\"2\""));
        }
        if self.looks.iter().any(|l| l.turn.is_some()) {
            let turned = self.within([0, 0, self.used[0], self.used[1]]).filter(|(_, v)| !v.text.is_empty() && self.look(v.s).turn.is_some()).take(5000);
            figs.extend(turned.map(|(i, v)| {
                let m = self.merges.iter().find(|m| m[0] == i && m[1] == v.c).copied().unwrap_or([i, v.c, i, v.c]);
                let (w, h) = (self.cols.pos(m[3] + 1) - self.cols.pos(v.c), self.lines.pos(m[2] + 1) - self.lines.pos(i));
                Fig { at: (self.file(i), 0.0, v.c, 0.0), w, h, n: None, id: None, pic: false, solid: false, html: turned_html(self.look(v.s), v.text, v.num.is_some(), [w, h], &maker) }
            }));
        }
        if figs.is_empty() { return }
        let list: Vec<Value> = figs.iter_mut().map(|f| serde_json::json!({ "html": std::mem::take(&mut f.html), "w": f.w.max(1.0), "h": f.h.max(1.0) })).collect();
        let list = serde_json::json!({ "id": 0, "w": 1, "h": 1, "slides": list }).to_string();
        self.drawn = std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), &list);
        self.art = maker.slides(list.into_bytes()).ok().map(Arc::new);
        self.figs = Arc::new(if self.art.is_some() { figs } else { vec![] });
        self.arrange();
    }
    /// 그림이 놓이는 자리: [왼쪽, 위, 오른쪽, 아래]. 한 행 안에 든 그림(상품 사진 등)은 정렬하거나 거를 때 그 행을 따라간다.
    pub fn place(&self, i: usize) -> Option<[f64; 4]> {
        let (f, r) = (&self.figs[i], (*self.fig_rows.get(i)?)?);
        let (x, y) = (self.cols.pos(f.at.2) + f.at.3, self.lines.pos(r) + f.at.1);
        Some([x, y, x + f.w, y + f.h])
    }

    /// 칸을 고친 뒤 다시 읽은 시트에 앞의 모습을 잇는다. 그림이 그대로면 참
    /// `moved`: 그사이에 넣거나 뺀 행과 열
    pub fn follow(&mut self, old: &Sheet, moved: &[Moved]) -> bool {
        let same = self.drawn == old.drawn;
        if same { self.art = old.art.clone() }
        self.line_up(old.order.as_deref().map(|o| moved.iter().fold(o.clone(), |o, m| o.moved(m))).as_ref());
        for i in [0, 1] { self.count[i] = self.count[i].max(old.count[i]) }
        same
    }
    /// 줄 a부터 b까지가 파일에서도 잇달아 있는지
    pub fn straight(&self, a: u32, b: u32) -> bool { self.order.is_none() || (a..=b).all(|i| self.file(i) == self.file(a) + i - a) }
    /// 범위 안에서 비어 있지 않은 칸의 (파일의 행, 열)
    pub fn filled(&self, at: [u32; 4]) -> impl Iterator<Item = (u32, u32)> + use<'_> { self.within(at).filter(|(_, v)| !v.text.is_empty() || v.raw.is_some()).map(|(i, v)| (self.file(i), v.c)) }
    /// 파일의 (행, 열)에 있는 것을 고칠 때 보일 글
    pub fn entry(&self, r: u32, c: u32) -> String {
        // CSV는 적힌 글이 전부다.
        if self.csv.is_some() { return self.at(r, c).map_or(String::new(), |v| v.text.into()) }
        self.at(r, c).map_or(String::new(), |v| { let raw = v.raw.unwrap_or(v.text); betterms::entry(raw, v.num.is_none() && !v.mid && !(v.raw.is_some() && raw.starts_with('='))).into_owned() })
    }

    /// 화면의 줄 i에 놓인 파일의 행
    pub fn file(&self, i: u32) -> u32 {
        let Some(o) = &self.order else { return i };
        let n = o.at.len() as u32;
        if i < n { o.at[i as usize] } else { i - n + o.inv.len() as u32 }
    }
    /// 파일의 행 r이 보이는 줄
    pub fn shown(&self, r: u32) -> Option<u32> {
        let Some(o) = &self.order else { return Some(r) };
        o.inv.get(r as usize).map_or_else(|| Some(r - o.inv.len() as u32 + o.at.len() as u32), |i| Some(*i).filter(|i| *i != u32::MAX))
    }

    /// 줄 i에 있는 칸들의 번호
    pub fn row(&self, i: u32) -> Range<usize> { self.row_at(self.file(i)) }
    /// 줄 i에서 열 c와 같거나 뒤에 있는 첫 칸
    pub fn from(&self, i: u32, c: u32) -> usize { self.from_at(self.file(i), c) }
    pub fn cell(&self, i: u32, c: u32) -> Option<View<'_>> { self.at(self.file(i), c) }

    /// 글자나 채우기, 테두리가 있는 마지막 줄과 열
    pub fn inked(&self) -> Option<[u32; 2]> {
        self.within([0, 0, u32::MAX - 1, COL as u32]).filter_map(|(r, v)| { let l = self.look(v.s); (!v.text.is_empty() || l.bg.is_some() || l.line.iter().any(|l| l.is_some())).then_some([r, v.c]) }).reduce(|a, b| [a[0].max(b[0]), a[1].max(b[1])])
    }

    /// 범위 안의 칸을 차례로. 범위: [첫 줄, 첫 열, 끝 줄, 끝 열]
    fn within(&self, [r0, c0, r1, c1]: [u32; 4]) -> impl Iterator<Item = (u32, View<'_>)> {
        let lines: Box<dyn Iterator<Item = (u32, u32)>> = match &self.order {
            None => { let a = self.rows.partition_point(|x| x.0 < r0); Box::new(self.rows[a..self.rows.len() - 1].iter().map(|x| (x.0, x.0)).take_while(move |x| x.0 <= r1)) }
            Some(o) => Box::new((r0..=r1.min(self.ends[0].max(o.at.len() as u32))).map(|i| (i, self.file(i)))),
        };
        lines.flat_map(move |(i, r)| (self.from_at(r, c0)..self.row_at(r).end).map(|i| self.view(i)).take_while(move |v| v.c <= c1).map(move |v| (i, v)))
    }

    /// 표로 붙여 넣을 수 있는 글. 숨은 행과 열은 빼고, `head`(파일의 행)가 있으면 앞에 더한다. 64MB에서 멈춘다.
    /// shortcut: 합친 칸의 첫 행이 숨으면 그 값은 빠진다.
    pub fn copy(&self, at: [u32; 4], head: Option<u32>) -> String {
        if self.single(at) && head.is_none() { let (r, c) = self.base(at[0], at[1]); return self.at(r, c).map_or(String::new(), |v| self.said(&v).into_owned()) }
        let mut o = String::new();
        let quote = |o: &mut String, t: &str| if t.contains(['\n', '\t', '"']) { *o += &format!("\"{}\"", t.replace('"', "\"\"")) } else { *o += t };
        let gap = |o: &mut String, from: u32, to: u32| for c in from..to { if self.cols.size(c) > 0.0 { o.push('\t') } };
        if let Some(h) = head {
            for c in (at[1]..=at[3].min(self.ends[1])).filter(|c| self.cols.size(*c) > 0.0) {
                if let Some(v) = self.val(h, c) { quote(&mut o, v.text) }
                if c < at[3].min(self.ends[1]) { o.push('\t') }
            }
            o.push('\n');
        }
        let (mut r, mut c) = (at[0], at[1]);
        for (vr, v) in self.within(at) {
            if self.cols.size(v.c) == 0.0 { continue }
            while r < vr { o.push('\n'); r += 1; c = at[1] }
            gap(&mut o, c, v.c);
            c = v.c;
            quote(&mut o, &self.said(&v));
            if o.len() > 64 << 20 { break }
        }
        o
    }

    /// 찾는 글이 있는 (줄, 열)과, 숨거나 걸러져서 뺀 칸의 수. 합친 칸은 한 자리라도 보이면 보이는 것이다.
    pub fn find(&self, f: &crate::find::Finder) -> (Vec<(u32, u32)>, usize) {
        let (mut out, mut lost) = (vec![], 0);
        for w in self.rows.windows(2) {
            for i in w[0].1..w[1].1 {
                let (r, v) = (w[0].0, self.view(i as usize));
                // 줄어 보이는 수는 모두 적은 값으로도 찾는다.
                if f.first(v.text).is_none() && (v.num.is_none() || f.first(&self.said(&v)).is_none()) { continue }
                let m = self.joint(r, v.c).filter(|m| [m[0], m[1]] == [r, v.c]).copied().unwrap_or([r, v.c, r, v.c]);
                match (m[0]..=m[2]).find_map(|r| self.shown(r).filter(|i| self.lines.size(*i) > 0.0)) {
                    Some(i) if (m[1]..=m[3]).any(|c| self.cols.size(c) > 0.0) => out.push((i, v.c)),
                    _ => lost += 1,
                }
            }
        }
        if self.order.is_some() { out.sort_unstable() }
        (out, lost)
    }
}

pub fn col_name(mut n: u32) -> String {
    let mut s = vec![];
    loop {
        s.insert(0, b'A' + (n % 26) as u8);
        if n < 26 { return String::from_utf8(s).unwrap() }
        n = n / 26 - 1;
    }
}

/// 칸보다 긴 숫자를 `###`로 바꾼다. `fits`는 그 글이 칸에 들어가는지 잰다. 표시 형식이 "일반"인 칸은 소수를 먼저 줄인다.
pub fn fit_number(text: &str, num: f64, fits: impl Fn(&str) -> bool) -> Cow<'_, str> {
    if fits(text) { return text.into() }
    // shortcut: 표시 형식을 모르므로 글이 값 그대로일 때만 일반 형식으로 본다. 지수 표기로는 줄이지 않는다.
    if let Some((_, d)) = text.split_once('.').filter(|_| text.parse() == Ok(num)) {
        if let Some(t) = (0..d.len().min(9)).rev().map(|p| format!("{num:.p$}")).find(|t| !t.trim_matches(['-', '0', '.']).is_empty() && fits(t)) { return t.into() }
    }
    let n = (1..256).take_while(|n| fits(&"#".repeat(*n))).last().unwrap_or(1);
    "#".repeat(n).into()
}

/// 모양이 다른 글자들의 HTML을 (바이트 수, 모양)으로 나눈다. 이으면 `text`가 되어야 한다.
fn spans(html: &str, text: &str, base: &Look) -> Option<Vec<(usize, Look)>> {
    let mut at = 0;
    let l = html.split("<span style=\"").skip(1).filter_map(|p| {
        let (css, s) = p.split_once("\">")?;
        let plain = |s: &str| s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
        let n = plain(s.strip_suffix("</span>")?);
        text[at..].starts_with(&n).then(|| { at += n.len(); (n.len(), Look::over(base, &plain(css))) })
    }).collect();
    (at == text.len()).then_some(l)
}

/// 돌린 글을 슬라이드의 글상자처럼 적는다.
fn turned_html(l: &Look, text: &str, num: bool, [w, h]: [f64; 2], maker: &crate::page::Maker) -> String {
    let (deg, pin) = l.turn.unwrap_or_default();
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let c = l.fg.unwrap_or(0xff);
    let mut css = format!("font-size:{}px;line-height:{}px;color:#{:06x};", l.size, l.size * 1.25, c >> 8);
    if let Some(f) = &l.font { css += &format!("font-family:'{}';", esc(f)) }
    if l.bold { css += "font-weight:700;" }
    if l.italic { css += "font-style:italic;" }
    let side = match l.h { Side::Auto if num => Side::End, Side::Auto | Side::Fill => Side::Start, s => s };
    let body = |mode: &str, along: Side, across: Side, more: &str| format!("<div class=\"tx\" style=\"left:0px;top:0px;right:0px;bottom:0px;padding:2px 2px 2px 2px;{mode}justify-content:{};\"><div{more}>{}</div></div>",
        match across { Side::Mid => "center", Side::End => "flex-end", _ => "flex-start" },
        text.split('\n').map(|t| format!("<p style=\"margin:0;text-align:{};{css}\"><span style=\"{css}\">{}</span></p>", match along { Side::Mid => "center", Side::End => "right", _ => "left" }, esc(t))).collect::<String>());
    let back = |s: Side| match s { Side::Start => Side::End, Side::End => Side::Start, s => s };
    if deg == -90.0 { return body("writing-mode:sideways-lr;", back(l.v), side, "") }
    if deg == 90.0 { return body("writing-mode:sideways-rl;", l.v, back(side), "") }
    if deg == UPRIGHT { return body("writing-mode:vertical-rl;", l.v, back(side), "") }
    let (tw, th) = (maker.width(text, l) as f64 + 4.0, l.size as f64 * 1.25 * text.split('\n').count() as f64 + 4.0);
    let put = |s: Side, room: f64| match s { Side::Mid => room / 2.0, Side::End => room, _ => 0.0 };
    let (x, y) = (put(side, w - tw), put(l.v, h - th));
    // 붙드는 곳을 돌린 뒤에도 제자리에 두려면 가운데를 그만큼 옮긴다.
    let (px, py) = (if deg > 0.0 { 1.0 - pin } else { pin } as f64 * tw, pin as f64 * th);
    let ((s, c), dx, dy) = ((deg as f64).to_radians().sin_cos(), tw / 2.0 - px, th / 2.0 - py);
    let (x, y) = (x + px + dx * c - dy * s - tw / 2.0, y + py + dx * s + dy * c - th / 2.0);
    format!("<div class=\"sp\" style=\"left:{x:.1}px;top:{y:.1}px;width:{tw:.1}px;height:{th:.1}px;transform:rotate({deg}deg);\">{}</div>", body("", side, Side::Start, " class=\"nw\""))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use super::*;

    #[test]
    fn csv_through_the_engine() {
        assert_eq!(std::mem::size_of::<Cell>(), 8);
        let p = std::env::temp_dir().join(format!("betterms-native-{}.csv", std::process::id()));
        std::fs::write(&p, "이름,값,비고\n가나다,\"1,200\",Hello\n,30,\"둘째\n줄\"\n").unwrap();
        let m = meta(&ask("/api/open", serde_json::json!({ "path": p })).unwrap()).unwrap();
        let s = Sheet::load(&m, 0, &Default::default()).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!((s.cell(1, 0).unwrap().text, s.cut.as_str()), ("가나다", ""));
        assert_eq!((cut(1 << 20, 1 << 14), cut(1_130_000, 2)), (String::new(), "1,130,000행 중 1,048,576행까지만 표시".into()));
        assert_eq!((s.cell(1, 1).unwrap().num, s.cell(2, 0).is_none(), s.cell(9, 0).is_none()), (Some(1200.0), true, true));
        let t = s.tally([0, 0, 9, 9]);
        assert_eq!((t.all, t.n, t.sum, t.lo, t.hi), (8, 2, 1230.0, 30.0, 1200.0));
        let find = |q: &str| s.find(&crate::find::Finder::new(&crate::find::Need { q: q.into(), ..Default::default() }).unwrap()).0;
        assert_eq!(find("hEL"), [(1, 2)]);
        assert_eq!(find("나"), [(1, 0)]);
        assert_eq!(s.copy([1, 0, 2, 2], None), "가나다\t1,200\tHello\n\t30\t\"둘째\n줄\"");
    }

    #[test]
    fn numbers_come_back_exactly() {
        // 글 그대로인 숫자, 꾸며 적은 숫자, 글이 64칸의 경계를 넘어 섞여 있다.
        let want = |c: usize| match c % 3 { 0 => Some(c as f64 / 4.0), 1 => Some(c as f64 * 1000.0), _ => None };
        let row: Vec<String> = (0..200).map(|c| match c % 3 { 0 => format!("[{c},0,\"{0}\",1,{0}]", c as f64 / 4.0), 1 => format!("[{c},0,\"{c},000\",1,{c}000]"), _ => format!("[{c},0,\"{c}\",0]") }).collect();
        let s = Sheet::parse(format!("{{\"defW\":60,\"defH\":20,\"maxR\":0,\"maxC\":199}}\n[[0,[{}]]]", row.join(",")).as_bytes(), &[]).unwrap();
        assert!((0..200).all(|c| s.view(c).num == want(c)));
        assert_eq!(s.nums.len(), 67);
    }

    #[test]
    fn letters_of_their_own_and_turned_text() {
        let base = Look::default();
        let l = spans("<span style=\"\">가&lt;</span><span style=\"font-weight:700;color:#ff0000;\">나</span>", "가<나", &base).unwrap();
        assert_eq!(l.iter().map(|l| (l.0, l.1.bold, l.1.fg)).collect::<Vec<_>>(), [(4, false, None), (3, true, Some(0xff0000ff))]);
        assert!(spans("<span style=\"\">가</span>", "가나", &base).is_none());
        let turn = |css: &str| Look::over(&base, css).turn;
        assert_eq!([turn("--rot:-45deg;--pin:0% 100%;"), turn("writing-mode:sideways-rl;"), turn("--wrap:1;")], [Some((-45.0, 1.0)), Some((90.0, 0.0)), None]);
    }

    #[test]
    fn failures_say_why() {
        let sample = |n: &str| {
            let ts = Arc::new(gpui::TextSystem::new(crate::grid::test_text()));
            crate::view::load(&format!("{}/../tests/samples/{n}", env!("CARGO_MANIFEST_DIR")), crate::page::Maker::new(ts)).err()
        };
        assert_eq!(sample("make.py"), None);
        let (gone, locked) = (sample("없는 파일.xlsx").unwrap(), sample("잠금2010.xlsx").unwrap());
        assert!(!gone.contains("암호") && locked.contains("암호"), "{gone} / {locked}");
    }

    #[test]
    fn values_styles_and_places() {
        let head = r#"{"cols":[[0,1,50,0],[3,3,0,2]],"heights":[[2,40]],"defW":60,"defH":20,"merges":[[0,0,1,1]],"freeze":[1,0],"grid":true,"maxR":5,"maxC":3}"#;
        let body = format!("{head}\n[[0,[[0,0,\"3\",1,3.0,\"=1+2\"],[2,9,\"TRUE\",2,null,null,\"background:#ff0000;color:rgba(0,0,255,0.5);\"]]]]\n[[5,[[1,0,\"끝\",0]]]]");
        let s = Sheet::parse(body.as_bytes(), &[Look::default()]).unwrap();
        let (a, b) = (s.cell(0, 0).unwrap(), s.cell(0, 2).unwrap());
        assert_eq!((a.text, a.raw, a.num, a.mid), ("3", Some("=1+2"), Some(3.0), false));
        assert_eq!((b.mid, s.look(b.s).bg, s.look(b.s).fg), (true, Some(0xff0000ff), Some(0x0000ff7f)));
        assert_eq!(s.cell(5, 1).unwrap().text, "끝");
        // 높이가 적힌 행은 그대로 두고, 적히지 않은 행은 큰 글자에 맞춘다.
        let big = Sheet::parse(format!("{head}\n[[1,[[0,1,\"가\",0]]],[2,[[0,1,\"가\",0]]]]").as_bytes(), &[Look::default(), Look { size: 32.0, ..Look::default() }]).unwrap();
        assert_eq!([0, 1, 2].map(|r| big.lines.size(r)), [20.0, 44.0, 40.0]);
        // 적혀 있어도 사람이 정한 높이가 아니면 글자가 잘리지 않을 만큼 높인다.
        let low = |own: &str| Sheet::parse(format!("{}\n[[2,[[0,1,\"가\",0]]]]", head.replace("[[2,40]]", &format!("[[2,22]],\"own\":{own}"))).as_bytes(), &[Look::default(), Look { size: 32.0, ..Look::default() }]).unwrap().lines.size(2);
        assert_eq!((low("[]"), low("[2]")), (44.0, 22.0));
        assert_eq!([0, 1, 2, 3, 4].map(|c| s.cols.pos(c)), [0.0, 50.0, 100.0, 160.0, 160.0]);
        assert_eq!((s.lines.at(79.0, 99), s.lines.at(80.0, 99), s.cols.step(2, 1, 9)), (2, 3, 4));
    }

    #[test]
    fn css_and_numbers() {
        let l = Look::over(&Look::default(), "font-family:'맑은 고딕',sans-serif;font-size:20.00px;font-weight:700;text-decoration:underline line-through;border-top:2px dashed #112233;justify-content:flex-end;align-items:center;--wrap:1;");
        assert_eq!((l.font.as_deref(), l.size, l.bold, l.under, l.strike, l.h, l.v, l.wrap), (Some("맑은 고딕"), 20.0, true, true, true, Side::End, Side::Mid, true));
        assert_eq!(l.line, [None, None, Some((2.0, true, 0x112233ff)), None]);
        assert_eq!([0, 25, 26, 701, 702, 16383].map(col_name), ["A", "Z", "AA", "ZZ", "AAA", "XFD"]);
        let wide = |n: usize| move |t: &str| t.len() <= n;
        assert_eq!((fit_number("3.14159", 3.14159, wide(4)), fit_number("1,234.5", 1234.5, wide(4)), fit_number("0.001", 0.001, wide(3))), ("3.14".into(), "####".into(), "###".into()));
    }
}
