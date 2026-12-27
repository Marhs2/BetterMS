//! 엔진이 준 시트(JSON)를 그리기 좋은 작은 모양으로 바꿔 담는다. 화면과 무관하다.

use serde::de::{Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde::Deserialize;
use serde_json::Value;
use std::borrow::Cow;
use std::fmt;
use std::ops::Range;

const COL: u16 = 0x3fff;
const RAW: u16 = 0x4000;
const MID: u16 = 0x8000;

/// 수백만 개가 놓이므로 16바이트로 둔다. 글은 모두 `Sheet::text` 하나에 이어 붙인다.
struct Cell {
    /// 글이 시작하는 자리. 끝은 다음 칸의 시작이다.
    at: u32,
    /// 아래 14비트가 열, 위 2비트는 `RAW`(보이는 글 뒤에 원래 값이 더 있다)와 `MID`(논리값·오류라 가운데에 놓는다)
    c: u16,
    s: u16,
    /// 숫자가 아니면 NaN
    num: f64,
}

/// 행이나 열이 놓인 자리. 크기가 다른 것만 적어 두어 100만 행도 몇 바이트다.
pub struct Axis {
    size: f64,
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
}

impl Default for Look {
    fn default() -> Look {
        Look { bg: None, fg: None, font: None, size: 14.67, bold: false, italic: false, under: false, strike: false, h: Side::Auto, v: Side::End, wrap: false, pad: [3.0; 2], line: [None; 4], bar: None }
    }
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
pub struct Meta {
    pub id: u64,
    pub names: Vec<String>,
    pub tint: Vec<Option<u32>>,
    pub hide: Vec<bool>,
    pub active: usize,
    pub looks: Vec<Look>,
}

pub struct Sheet {
    cells: Vec<Cell>,
    text: String,
    /// (행, 그 행의 첫 칸). 마지막은 끝을 알리는 행이다.
    rows: Vec<(u32, u32)>,
    /// 조건부 서식처럼 그 칸에만 있는 모양: (칸, `looks`의 번호)
    own: Vec<(u32, u32)>,
    looks: Vec<Look>,
    pub cols: Axis,
    pub lines: Axis,
    /// 열에 정해진 스타일 (빈 칸을 칠한다): (처음, 끝, 스타일)
    pub col_look: Vec<(u32, u32, usize)>,
    pub merges: Vec<[u32; 4]>,
    pub freeze: [u32; 2],
    pub grid: bool,
    /// 화면에 놓을 행과 열의 수
    pub count: [u32; 2],
    /// 자료가 있는 마지막 행과 열
    pub used: [u32; 2],
    /// 엑셀 한도를 넘어 다 보이지 못한 CSV일 때 알릴 말
    pub cut: String,
    pub page: Setup,
}

/// 인쇄 설정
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
    pub text: &'a str,
    pub raw: Option<&'a str>,
    pub num: Option<f64>,
    pub mid: bool,
}

/// `[열, 스타일, 글, 종류, 숫자?, 원래 값?, CSS?, HTML?]`
struct Item<'a>(u32, u32, Cow<'a, str>, u8, Option<f64>, Option<Cow<'a, str>>, Option<Cow<'a, str>>);

impl<'de: 'a, 'a> Deserialize<'de> for Item<'a> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        /// 따로 옮겨 담지 않고 읽는 글
        #[derive(Deserialize)]
        struct S<'a>(#[serde(borrow)] Cow<'a, str>);
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Item<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("칸") }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Item<'de>, A::Error> {
                let need = || serde::de::Error::custom("칸에 빠진 값이 있다");
                let (c, s) = (a.next_element()?.ok_or_else(need)?, a.next_element()?.ok_or_else(need)?);
                let (t, k): (S, _) = (a.next_element()?.ok_or_else(need)?, a.next_element()?.ok_or_else(need)?);
                let (n, raw, css) = (a.next_element()?.flatten(), a.next_element::<Option<S>>()?.flatten(), a.next_element::<Option<S>>()?.flatten());
                while a.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Item(c, s, t.0, k, n, raw.map(|r| r.0), css.map(|c| c.0).filter(|c| !c.is_empty())))
            }
        }
        d.deserialize_seq(V)
    }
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
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let id = v["id"].as_u64().unwrap_or(0);
    Ok(Meta {
        id,
        names: list("sheets").iter().map(|s| s.as_str().unwrap_or("").into()).collect(),
        tint: list("tint").iter().map(|c| c.as_str().and_then(color)).collect(),
        hide: list("hide").iter().map(|h| h.as_bool().unwrap_or(false)).collect(),
        active: v["active"].as_u64().unwrap_or(0) as usize,
        looks: list("css").iter().map(|c| Look::over(&Look::default(), c.as_str().unwrap_or(""))).collect(),
    })
}

/// 여는 도중에 취소되어도 엔진이 문서를 놓게 한다.
impl Drop for Meta {
    fn drop(&mut self) {
        if self.id > 0 { let _ = ask("/api/close", serde_json::json!({ "id": self.id })); }
    }
}

impl Sheet {
    pub fn load(meta: &Meta, i: usize) -> Result<Sheet, String> {
        // shortcut: 엔진이 만든 JSON을 통째로 받아 옮긴다. 읽는 동안의 메모리까지 줄이려면 엔진에 칸을 바로 넘기는 문이 있어야 한다.
        Sheet::parse(&ask("/api/sheet", serde_json::json!({ "id": meta.id, "sheet": i }))?, &meta.looks)
    }

    fn parse(body: &[u8], base: &[Look]) -> Result<Sheet, String> {
        let bad = |e: serde_json::Error| e.to_string();
        let mut parts = body.split(|b| *b == b'\n').filter(|l| !l.is_empty());
        let v: Value = serde_json::from_slice(parts.next().ok_or("빈 시트입니다.")?).map_err(bad)?;
        let n = |v: &Value| v.as_f64().unwrap_or(0.0);
        let list = |k: &str| v[k].as_array().map_or(&[][..], |a| a);
        let used = [n(&v["maxR"]) as u32, n(&v["maxC"]) as u32];
        let mut heights: Vec<(u32, f64)> = list("heights").iter().map(|h| (n(&h[0]) as u32, n(&h[1]))).collect();
        let fixed = heights.len();
        let mut s = Sheet { cells: vec![], text: String::new(), rows: vec![], own: vec![], looks: base.to_vec(), cols: Axis::new(n(&v["defW"]), list("cols").iter().flat_map(|c| (n(&c[0]) as u32..=n(&c[1]) as u32).map(|i| (i, n(&c[2])))).collect()),
            lines: Axis::new(n(&v["defH"]), vec![]),
            col_look: list("cols").iter().map(|c| (n(&c[0]) as u32, n(&c[1]) as u32, n(&c[3]) as usize)).filter(|c| c.2 > 0).collect(),
            merges: list("merges").iter().map(|m| [0, 1, 2, 3].map(|i| n(&m[i]) as u32)).collect(),
            freeze: [n(&v["freeze"][0]) as u32, n(&v["freeze"][1]) as u32], grid: v["grid"] == true,
            // 표보다 조금 넓게 빈 칸을 보인다.
            count: [(used[0] + 41).clamp(80, 1 << 20), (used[1] + 11).clamp(40, 1 << 14)], used, cut: cut(n(&v["csv"]["rows"]) as u64, n(&v["csv"]["cols"]) as u64), page: setup(&v["page"]) };
        if s.looks.is_empty() { s.looks.push(Look::default()) }
        for p in parts {
            for (r, row) in serde_json::from_slice::<Vec<(u32, Vec<Item>)>>(p).map_err(bad)? {
                s.rows.push((r, s.cells.len() as u32));
                let mut tall = 0.0f64;
                for Item(c, st, text, kind, num, raw, css) in row {
                    let (i, st) = (s.cells.len() as u32, (st as usize).min(base.len().saturating_sub(1)));
                    // shortcut: 글이 4GB를 넘는 시트는 자리를 u32로 적을 수 없어 열지 않는다.
                    let at = u32::try_from(s.text.len()).map_err(|_| "시트의 글이 너무 많아 열 수 없습니다.")?;
                    s.text += &text;
                    if let Some(r) = &raw {
                        s.text.push('\0');
                        s.text += r;
                    }
                    if !text.is_empty() { tall = tall.max(s.height(c, st, &text)) }
                    s.cells.push(Cell { at, c: c as u16 & COL | if raw.is_some() { RAW } else { 0 } | if kind == 2 { MID } else { 0 }, s: st as u16, num: num.filter(|_| kind == 1).unwrap_or(f64::NAN) });
                    if let Some(css) = css {
                        let look = Look::over(&s.looks[st], &css);
                        // 조건부 서식은 같은 모양이 이어지는 일이 많다.
                        let k = if s.looks.len() > base.len() && s.looks.last() == Some(&look) { s.looks.len() - 1 } else { s.looks.push(look); s.looks.len() - 1 };
                        s.own.push((i, k as u32));
                    }
                }
                // 높이가 적혀 있지 않은 행만 글에 맞춘다.
                if tall > s.lines.size && heights[..fixed].binary_search_by_key(&r, |h| h.0).is_err() { heights.push((r, tall)) }
            }
        }
        s.lines = Axis::new(s.lines.size, heights);
        s.rows.push((u32::MAX, s.cells.len() as u32));
        s.cells.shrink_to_fit();
        s.text.shrink_to_fit();
        Ok(s)
    }

    /// 글을 다 보이려면 필요한 행 높이
    fn height(&self, c: u32, st: usize, text: &str) -> f64 {
        let l = &self.looks[st];
        // 위아래 여백까지. 기본 글자(11pt)는 엑셀처럼 20px에 들어간다.
        let (line, pad) = (l.size as f64 * 1.25, l.size as f64 * 0.1);
        if !l.wrap { return (line + pad).ceil() }
        // shortcut: 글자 폭을 어림한다. 글꼴마다 한 줄쯤 틀릴 수 있어, 정확해야 하면 화면에서 재야 한다.
        let room = (self.cols.size(c) - 6.0).max(8.0);
        let rows: f64 = text.split('\n').map(|t| (t.chars().map(|c| if c as u32 > 0x1100 { 0.95 } else { 0.55 }).sum::<f64>() * l.size as f64 / room).ceil().max(1.0)).sum();
        (rows * line + pad).ceil().min(546.0)
    }

    /// 행 r에 있는 칸들의 번호
    pub fn row(&self, r: u32) -> Range<usize> {
        match self.rows[..self.rows.len() - 1].binary_search_by_key(&r, |x| x.0) {
            Ok(i) => self.rows[i].1 as usize..self.rows[i + 1].1 as usize,
            Err(_) => 0..0,
        }
    }

    pub fn view(&self, i: usize) -> View<'_> {
        let c = &self.cells[i];
        let all = &self.text[c.at as usize..self.cells.get(i + 1).map_or(self.text.len(), |n| n.at as usize)];
        // 보이는 글에 \0이 섞인 칸이 있어도 원래 값은 마지막 \0 뒤에 있다.
        let (text, raw) = if c.c & RAW != 0 { all.rsplit_once('\0').map_or((all, None), |(t, r)| (t, Some(r))) } else { (all, None) };
        View { c: (c.c & COL) as u32, s: self.own.binary_search_by_key(&(i as u32), |o| o.0).map_or(c.s as usize, |k| self.own[k].1 as usize), text, raw, num: Some(c.num).filter(|n| !n.is_nan()), mid: c.c & MID != 0 }
    }

    /// 글자나 채우기, 테두리가 있는 마지막 행과 열
    pub fn inked(&self) -> Option<[u32; 2]> {
        let all = self.rows[..self.rows.len() - 1].iter().flat_map(|(r, _)| self.row(*r).map(move |i| (*r, i)));
        all.filter_map(|(r, i)| { let v = self.view(i); let l = self.look(v.s); (!v.text.is_empty() || l.bg.is_some() || l.line.iter().any(|l| l.is_some())).then_some([r, v.c]) }).reduce(|a, b| [a[0].max(b[0]), a[1].max(b[1])])
    }

    pub fn look(&self, s: usize) -> &Look { &self.looks[s.min(self.looks.len() - 1)] }

    /// 행 r에서 열 c와 같거나 뒤에 있는 첫 칸
    pub fn from(&self, r: u32, c: u32) -> usize {
        let row = self.row(r);
        row.start + self.cells[row].partition_point(|x| ((x.c & COL) as u32) < c)
    }

    pub fn cell(&self, r: u32, c: u32) -> Option<View<'_>> {
        let i = self.from(r, c);
        self.row(r).contains(&i).then(|| self.view(i)).filter(|v| v.c == c)
    }

    /// 범위 안의 칸을 차례로. 범위: [첫 행, 첫 열, 끝 행, 끝 열]
    fn within(&self, [r0, c0, r1, c1]: [u32; 4]) -> impl Iterator<Item = (u32, View<'_>)> {
        let a = self.rows.partition_point(|x| x.0 < r0);
        self.rows[a..self.rows.len() - 1].iter().take_while(move |x| x.0 <= r1).flat_map(move |x| {
            let end = self.row(x.0).end;
            (self.from(x.0, c0)..end).map(|i| self.view(i)).take_while(move |v| v.c <= c1).map(|v| (x.0, v))
        })
    }

    /// (글이 있는 칸, 숫자인 칸, 합)
    pub fn tally(&self, at: [u32; 4]) -> (usize, usize, f64) {
        self.within(at).filter(|(_, v)| !v.text.is_empty()).fold((0, 0, 0.0), |t, (_, v)| (t.0 + 1, t.1 + v.num.is_some() as usize, t.2 + v.num.unwrap_or(0.0)))
    }

    /// 표로 붙여 넣을 수 있는 글. 64MB에서 멈춘다.
    pub fn copy(&self, at: [u32; 4]) -> String {
        let (mut o, mut r, mut c) = (String::new(), at[0], at[1]);
        for (vr, v) in self.within(at) {
            while r < vr { o.push('\n'); r += 1; c = at[1] }
            while c < v.c { o.push('\t'); c += 1 }
            if v.text.contains(['\n', '\t', '"']) { o += &format!("\"{}\"", v.text.replace('"', "\"\"")) } else { o += v.text }
            if o.len() > 64 << 20 { break }
        }
        o
    }

    /// 찾는 글이 있는 자리들. 영문 대소문자는 가리지 않는다.
    pub fn find(&self, q: &str) -> Vec<(u32, u32)> {
        if q.is_empty() { return vec![] }
        let (q, fold) = (q.to_ascii_lowercase(), q.bytes().any(|b| b.is_ascii_alphabetic()));
        let has = |t: &str| if fold { t.len() >= q.len() && t.as_bytes().windows(q.len()).any(|w| w.eq_ignore_ascii_case(q.as_bytes())) } else { t.contains(&q) };
        self.within([0, 0, u32::MAX - 1, COL as u32]).filter(|(_, v)| has(v.text)).map(|(r, v)| (r, v.c)).collect()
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use super::*;

    #[test]
    fn csv_through_the_engine() {
        assert_eq!(std::mem::size_of::<Cell>(), 16);
        let p = std::env::temp_dir().join(format!("betterms-native-{}.csv", std::process::id()));
        std::fs::write(&p, "이름,값,비고\n가나다,\"1,200\",Hello\n,30,\"둘째\n줄\"\n").unwrap();
        let m = meta(&ask("/api/open", serde_json::json!({ "path": p })).unwrap()).unwrap();
        let s = Sheet::load(&m, 0).unwrap();
        std::fs::remove_file(&p).unwrap();
        assert_eq!((s.cell(1, 0).unwrap().text, s.cut.as_str()), ("가나다", ""));
        assert_eq!((cut(1 << 20, 1 << 14), cut(1_130_000, 2)), (String::new(), "1,130,000행 중 1,048,576행까지만 표시".into()));
        assert_eq!((s.cell(1, 1).unwrap().num, s.cell(2, 0).is_none(), s.cell(9, 0).is_none()), (Some(1200.0), true, true));
        assert_eq!(s.tally([0, 0, 9, 9]), (8, 2, 1230.0));
        assert_eq!(s.find("hEL"), [(1, 2)]);
        assert_eq!(s.find("나"), [(1, 0)]);
        assert_eq!(s.copy([1, 0, 2, 2]), "가나다\t1,200\tHello\n\t30\t\"둘째\n줄\"");
    }

    #[test]
    fn failures_say_why() {
        let sample = |n: &str| {
            let ts = Arc::new(gpui::TextSystem::new(gpui_platform::bench_text_system()));
            crate::view::load(&format!("{}/../tests/samples/{n}", env!("CARGO_MANIFEST_DIR")), crate::page::Maker::new(ts)).err().unwrap()
        };
        assert!(sample("make.py").contains("PDF만"));
        let (gone, locked) = (sample("없는 파일.xlsx"), sample("잠금2010.xlsx"));
        assert!(!gone.contains("PDF만") && locked.contains("암호"), "{gone} / {locked}");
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
