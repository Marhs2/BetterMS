//! 복사해 둔 조각과, 문서 종류가 달라도 옮길 수 있는 모습. HTML을 이 모습으로 읽고 쓴다.
//! 같은 종류의 문서에는 원래 XML을, 다른 종류나 다른 프로그램에는 이 모습을 준다.

use crate::crypt::base64;
use crate::hwpdraw::dims;
use crate::ooxml::{esc, preset_color, Package, Rgba};
use crate::raw::Node;
use serde_json::{json, Value};
use std::fmt::Write;
use std::sync::{Arc, Mutex};

/// 표의 열은 Word와 한글 모두 이만큼까지다.
pub const MOST: usize = 63;

/// 방금 복사한 것. 원본을 닫아도 붙일 수 있게 그때의 파일을 함께 쥔다.
pub struct Clip {
    mark: String,
    pub kind: &'static str,
    pub pkg: Package,
    /// 조각이 든 파트
    pub part: String,
    /// 그 파트의 맨 위 태그
    pub root: String,
    pub nodes: Vec<Node>,
    /// 마지막 문단의 끝은 고르지 않았다.
    pub open: bool,
    /// 첫 문단을 처음부터, 마지막 문단을 끝까지 골랐는지
    pub full: [bool; 2],
    /// 표의 칸들만 골랐다.
    pub grid: bool,
    pub blocks: Vec<Block>,
}

type Last = Mutex<Option<Arc<Clip>>>;
fn last() -> &'static Last {
    // 시험은 여럿이 함께 돌므로 저마다 따로 쥔다.
    #[cfg(test)]
    { thread_local!(static LAST: &'static Last = Box::leak(Box::default())); LAST.with(|l| *l) }
    #[cfg(not(test))]
    { static LAST: Last = Mutex::new(None); &LAST }
}

impl Clip {
    pub fn new(kind: &'static str, pkg: Package, root: String, nodes: Vec<Node>) -> Clip {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos());
        Clip { mark: format!("betterms-{}-{t:x}", std::process::id()), kind, pkg, part: String::new(), root, nodes, open: true, full: [true; 2], grid: false, blocks: vec![] }
    }
    /// 붙일 때까지 쥐고, 화면에 줄 표시와 HTML을 돌려준다.
    pub fn keep(self) -> Value {
        let o = json!({ "mark": self.mark, "html": format!("<!--{}-->{}", self.mark, write(&self.blocks)) });
        *last().lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(self));
        o
    }
}

/// 붙여 달라는 것에 맞는 조각이나 읽어 낸 모습. 둘 다 없으면 글만 붙인다.
pub fn asked(ask: &Value) -> (Option<Arc<Clip>>, Vec<Block>) {
    let html = ask["html"].as_str().unwrap_or("");
    let had = last().lock().unwrap_or_else(|e| e.into_inner()).clone();
    match had.filter(|c| ask["clip"] == *c.mark || html.contains(&c.mark)) {
        Some(c) => (Some(c), vec![]),
        None => (None, read(html)),
    }
}

// ───────────── 모습 ─────────────

/// 글자의 모습. 정하지 않은 것은 붙인 곳을 따른다.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Look {
    pub b: bool,
    pub i: bool,
    pub u: bool,
    pub s: bool,
    pub up: i8,
    /// 포인트. 0이면 모른다.
    pub size: f64,
    pub color: Option<String>,
    pub mark: Option<String>,
    pub font: String,
    pub link: Option<String>,
}

impl Look {
    /// `look` 고치기에 주는 꼴. 형광펜은 문서마다 달라 뺀다.
    pub fn set(&self) -> Value {
        let mut v = json!({});
        for (k, on) in [("b", self.b), ("i", self.i), ("u", self.u), ("strike", self.s)] { if on { v[k] = json!(true) } }
        if self.up != 0 { v["up"] = json!(if self.up > 0 { "super" } else { "sub" }) }
        if self.size > 0.0 { v["size"] = json!(self.size) }
        if let Some(c) = &self.color { v["color"] = json!(c) }
        if !self.font.is_empty() { v["font"] = json!(self.font) }
        v
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Piece {
    /// 탭(`\t`)과 줄바꿈(`\u{b}`)이 들 수 있다.
    Text(String),
    /// 내용과 화소로 적은 크기
    Pic(Vec<u8>, [f64; 2]),
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Line {
    /// 제목 수준. 0이면 본문
    pub head: u8,
    pub align: &'static str,
    /// (번호인지, 수준, 몇 번째인지)
    pub list: Option<(bool, u8, u32)>,
    pub runs: Vec<(Look, Piece)>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Cell {
    /// 줄과 열
    pub at: [usize; 2],
    pub span: [usize; 2],
    pub fill: Option<String>,
    pub body: Vec<Block>,
}

/// 칸들이 겹치지 않고 모든 자리를 채운다.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Grid {
    pub rows: usize,
    /// 화소로 적은 열의 너비. 0이면 모른다.
    pub cols: Vec<f64>,
    pub cells: Vec<Cell>,
}

impl Grid {
    /// 너비 `room`에 맞춘 열의 너비. 화소는 `unit`배 하고, 모르는 열은 남은 너비를 나눈다.
    pub fn fit(&self, unit: f64, room: f64) -> Vec<f64> {
        let known: f64 = self.cols.iter().sum::<f64>() * unit;
        let blank = self.cols.iter().filter(|w| **w <= 0.0).count();
        let each = if blank > 0 { ((room - known) / blank as f64).max(room / self.cols.len() as f64 / 2.0) } else { 0.0 };
        let l: Vec<f64> = self.cols.iter().map(|w| if *w > 0.0 { w * unit } else { each }).collect();
        let k = (room / l.iter().sum::<f64>().max(1.0)).min(1.0);
        l.iter().map(|w| (w * k).round().max(1.0)).collect()
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Block { Line(Line), Grid(Grid) }

/// 이어지는 줄에 줄 목록의 번호. 사이에 다른 글이 있어도 1부터 다시 세지 않으면 같은 목록이다.
#[derive(Default)]
pub struct Lists { had: Vec<((bool, bool), String)>, gap: bool }
impl Lists {
    pub fn id(&mut self, l: &Line) -> Option<&String> {
        let (n, deep, at) = l.list?;
        let key = (n, l.head > 0);
        if std::mem::take(&mut self.gap) && n && deep == 0 && at < 2 { self.had.retain(|k| k.0 != key) }
        self.had.iter().find(|k| k.0 == key).map(|k| &k.1)
    }
    pub fn add(&mut self, l: &Line, id: String) { self.had.push(((l.list.is_some_and(|k| k.0), l.head > 0), id)) }
    pub fn gap(&mut self) { self.gap = true }
}
/// 목록 앞에 적힌 표시가 몇 번째인지. 모르면 이어지는 것으로 친다.
fn nth(mark: &str) -> u32 {
    let l = mark.trim_matches(|c: char| !c.is_alphanumeric()).rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or("").to_lowercase();
    if let Ok(n) = l.parse() { return n }
    ["가나다라마바사아자차카타파하", "abcdefghijklmnopqrstuvwxyz", "①②③④⑤⑥⑦⑧⑨⑩", "ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ", "ⅰⅱⅲⅳⅴⅵⅶⅷⅸⅹ"].iter().find_map(|s| s.chars().position(|c| l.starts_with(c))).filter(|_| l != "i" && l.chars().count() == 1).map_or(if l == "i" { 1 } else { 2 }, |n| n as u32 + 1)
}

/// 첫 줄과 마지막 줄이 문단의 모습을 정하는지. 글자뿐이면 붙인 곳을 따른다.
pub fn shaped(l: &[Block]) -> [bool; 2] {
    [l.first(), l.last()].map(|b| matches!(b, Some(Block::Line(l)) if l.head > 0 || !l.align.is_empty() || l.list.is_some()))
}

/// 글만
fn plain(l: &[Block]) -> String {
    let one = |b: &Block| match b {
        Block::Line(l) => l.runs.iter().map(|r| if let Piece::Text(t) = &r.1 { t.as_str() } else { "" }).collect::<String>(),
        Block::Grid(g) => g.cells.iter().map(|c| plain(&c.body)).collect::<Vec<_>>().join("\t"),
    };
    l.iter().map(one).collect::<Vec<_>>().join(" ")
}

// ───────────── HTML로 쓰기 ─────────────

pub fn write(l: &[Block]) -> String {
    let (mut o, mut open): (String, Vec<bool>) = (String::new(), vec![]);
    let tag = |n: bool| if n { "ol" } else { "ul" };
    for b in l {
        let list = if let Block::Line(Line { list: Some((n, deep, at)), .. }) = b { Some((*n, *deep as usize + 1, *at)) } else { None };
        let same = list.map_or(0, |(n, d, _)| if open.get(d - 1).is_some_and(|k| *k != n) { d - 1 } else { d });
        while open.len() > same { let _ = write!(o, "</{}>", tag(open.pop().unwrap())); }
        if let Some((n, d, at)) = list { while open.len() < d { open.push(n); let _ = if n && at > 1 && open.len() == d { write!(o, "<ol start=\"{at}\">") } else { write!(o, "<{}>", tag(n)) }; } }
        match b {
            Block::Line(l) => line(l, &mut o),
            Block::Grid(g) => {
                o += "<table border=\"1\" style=\"border-collapse:collapse\"><tbody>";
                for r in 0..g.rows {
                    o += "<tr>";
                    for c in g.cells.iter().filter(|c| c.at[0] == r) {
                        let wide: f64 = g.cols[c.at[1]..c.at[1] + c.span[1]].iter().sum();
                        let _ = write!(o, "<td colspan=\"{}\" rowspan=\"{}\" style=\"border:1px solid #000;", c.span[1], c.span[0]);
                        if wide > 0.0 { let _ = write!(o, "width:{wide:.0}px;"); }
                        if let Some(f) = &c.fill { let _ = write!(o, "background:#{f};"); }
                        let _ = write!(o, "\">{}</td>", write(&c.body));
                    }
                    o += "</tr>";
                }
                o += "</tbody></table>";
            }
        }
    }
    while let Some(n) = open.pop() { let _ = write!(o, "</{}>", tag(n)); }
    o
}

fn line(l: &Line, o: &mut String) {
    let tag = match (l.list, l.head) { (Some(_), 0) => "li".into(), (_, 0) => "p".into(), (_, n) => format!("h{}", n.min(6)) };
    let item = l.list.is_some() && l.head > 0;
    if item { *o += "<li>" }
    let align = match l.align { "" => String::new(), "both" => "text-align:justify".into(), a => format!("text-align:{a}") };
    let _ = write!(o, "<{tag} style=\"margin:0;{align}\">");
    if l.runs.is_empty() { *o += "<br>" }
    for (k, p) in &l.runs {
        if let Some(u) = &k.link { let _ = write!(o, "<a href=\"{}\">", esc(u)); }
        match p {
            Piece::Pic(b, [w, h]) => { let _ = write!(o, "<img width=\"{w:.0}\" height=\"{h:.0}\" src=\"data:{};base64,{}\">", crate::parts::drawn(b.clone()).map_or("image/png", |d| d.2), encode(b)); }
            Piece::Text(t) => {
                let mut css = String::new();
                if !k.font.is_empty() { let _ = write!(css, "font-family:'{}';", crate::ooxml::font_name(&k.font)); }
                if k.size > 0.0 { let _ = write!(css, "font-size:{}pt;", k.size); }
                if k.b { css += "font-weight:bold;" }
                if k.i { css += "font-style:italic;" }
                if k.u || k.s { let _ = write!(css, "text-decoration:{};", [(k.u, "underline"), (k.s, "line-through")].iter().filter(|d| d.0).map(|d| d.1).collect::<Vec<_>>().join(" ")); }
                if k.up != 0 { let _ = write!(css, "vertical-align:{};", if k.up > 0 { "super" } else { "sub" }); }
                if let Some(c) = &k.color { let _ = write!(css, "color:#{c};"); }
                if let Some(c) = &k.mark { let _ = write!(css, "background:#{c};"); }
                // 이어진 빈칸은 하나로 줄어들므로 줄지 않는 빈칸을 섞는다.
                let t = t.split('\u{b}').map(esc).collect::<Vec<_>>().join("<br>").replace("  ", "\u{a0} ").replace('\t', "<span style=\"mso-tab-count:1\">\u{a0}\u{a0}\u{a0} </span>");
                let _ = write!(o, "<span style=\"{css}\">{t}</span>");
            }
        }
        if k.link.is_some() { *o += "</a>" }
    }
    let _ = write!(o, "</{tag}>");
    if item { *o += "</li>" }
}

fn encode(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let n = c.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - c.len()));
        for i in 0..4 { o.push(if i <= c.len() { ABC[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }) }
    }
    o
}

// ───────────── HTML 읽기 ─────────────

/// 다른 프로그램이 준 HTML. 스크립트와 바깥 그림은 버리고, 인터넷에서는 아무것도 받지 않는다.
pub fn read(html: &str) -> Vec<Block> {
    // shortcut: 아주 큰 것은 글만 붙인다. 큰 표를 옮길 일이 잦으면 늘린다.
    if html.len() > 16 << 20 { return vec![] }
    parse(html, None)
}
/// 우리 엔진이 그린 HTML. 그림은 `pkg`에서 꺼낸다.
pub fn drawn(html: &str, read: From) -> Vec<Block> { parse(html, Some(read)) }
/// 파일 속 경로의 그림을 읽는다.
type From<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

fn parse(html: &str, own: Option<From>) -> Vec<Block> {
    let first = Ctx { align: if own.is_some() { "left" } else { "" }, raw: own.is_some(), ..Ctx::default() };
    let mut r = Reader { own, live: !html.contains("<!--StartFragment"), stack: vec![(String::new(), first, false)], body: vec![vec![]], tables: vec![], line: None, due: None, mso: None };
    let mut i = 0;
    while i < html.len() {
        let rest = &html[i..];
        let Some(n) = rest.find('<') else { r.text(rest); break };
        if n > 0 { r.text(&rest[..n]); i += n; continue }
        if let Some(c) = rest.strip_prefix("<!--") {
            let end = c.find("-->").unwrap_or(c.len());
            if c[..end].starts_with("StartFragment") { r.live = true }
            if c[..end].starts_with("EndFragment") { r.flush(); r.live = false }
            i += (4 + end + 3).min(rest.len());
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            i += rest.find('>').map_or(rest.len(), |n| n + 1);
        } else if let Some(c) = rest.strip_prefix("</").filter(|c| c.starts_with(|c: char| c.is_ascii_alphabetic())) {
            let end = c.find('>').unwrap_or(c.len());
            r.shut(&c[..end].trim().to_ascii_lowercase());
            i += (2 + end + 1).min(rest.len());
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            let (name, attrs, n) = tag(rest);
            i += n;
            // 속을 글로 읽는 것들은 통째로 지나친다.
            if ["script", "style", "title", "textarea", "xmp", "iframe", "noscript", "template", "select", "object"].contains(&name.as_str()) {
                let (all, shut) = (html[i..].as_bytes(), format!("</{name}"));
                i += all.windows(shut.len()).position(|w| w.eq_ignore_ascii_case(shut.as_bytes())).unwrap_or(all.len());
                continue;
            }
            r.open(name, &attrs);
        } else {
            r.text("&lt;");
            i += 1;
        }
    }
    r.flush();
    while r.stack.len() > 1 { r.pop() }
    r.body.swap_remove(0)
}

/// 여는 태그: (이름, 속성들, 길이). 이름은 소문자로 준다.
fn tag(s: &str) -> (String, Vec<(String, String)>, usize) {
    let b = s.as_bytes();
    let until = |i: usize, f: &dyn Fn(u8) -> bool| (i..b.len()).find(|k| f(b[*k])).unwrap_or(b.len());
    let mut i = until(1, &|c| c.is_ascii_whitespace() || c == b'>' || c == b'/');
    let name = s[1..i].to_ascii_lowercase();
    let mut l = vec![];
    loop {
        i = until(i, &|c| !c.is_ascii_whitespace() && c != b'/');
        if i >= b.len() || b[i] == b'>' { return (name, l, (i + 1).min(b.len())) }
        let k = until(i + 1, &|c| c.is_ascii_whitespace() || matches!(c, b'=' | b'>' | b'/'));
        let key = s[i..k].to_ascii_lowercase();
        i = until(k, &|c| !c.is_ascii_whitespace());
        if i >= b.len() || b[i] != b'=' { l.push((key, String::new())); continue }
        i = until(i + 1, &|c| !c.is_ascii_whitespace());
        let (a, e, n) = match b.get(i) {
            Some(q @ (b'"' | b'\'')) => { let e = until(i + 1, &|c| c == *q); (i + 1, e, (e + 1).min(b.len())) }
            _ => { let e = until(i, &|c| c.is_ascii_whitespace() || c == b'>'); (i, e, e) }
        };
        // 그림의 내용은 풀 것이 없고 길다.
        l.push((key, if s[a..e].starts_with("data:") { s[a..e].into() } else { decode(&s[a..e]) }));
        i = n;
    }
}

fn decode(s: &str) -> String {
    const NAMES: [(&str, &str); 24] = [("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("nbsp", "\u{a0}"), ("middot", "·"), ("bull", "•"), ("hellip", "…"), ("ndash", "–"), ("mdash", "—"), ("lsquo", "‘"), ("rsquo", "’"), ("ldquo", "“"), ("rdquo", "”"), ("copy", "©"), ("reg", "®"), ("trade", "™"), ("times", "×"), ("laquo", "«"), ("raquo", "»"), ("deg", "°"), ("larr", "←"), ("rarr", "→")];
    let (mut o, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(i) = rest.find('&') {
        o += &rest[..i];
        rest = &rest[i..];
        let end = rest.bytes().take(12).position(|c| c == b';').unwrap_or(0);
        let name = rest.get(1..end).unwrap_or("");
        let code = name.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16).ok(), None => n.parse().ok() }).and_then(char::from_u32);
        let hit = code.map(String::from).or_else(|| NAMES.iter().find(|n| n.0 == name).map(|n| n.1.into()));
        match hit { Some(t) => { o += &t; rest = &rest[end + 1..] } None => { o.push('&'); rest = &rest[1..] } }
    }
    o + rest
}

/// 열린 태그가 안의 것에 물려주는 것
#[derive(Clone, Default)]
struct Ctx {
    look: Look,
    align: &'static str,
    head: u8,
    /// 목록이 겹친 깊이와, 가장 안쪽이 번호인지
    deep: u8,
    ordered: bool,
    /// 이 목록에서 센 항목의 수
    count: u32,
    /// 빈칸을 줄이지 않는다.
    raw: bool,
    /// 보이지 않는 것
    dead: bool,
    /// 우리 HTML의 목록 표시
    bullet: bool,
    /// 그림만 꺼내고 글은 버린다.
    mute: bool,
    size: [f64; 2],
}

#[derive(Default)]
struct Table {
    rows: usize,
    /// 줄이 열렸고 칸이 하나는 있다.
    open: bool,
    /// 열마다 위의 칸이 내려오는 끝 줄
    busy: Vec<usize>,
    col: usize,
    cols: Vec<f64>,
    cells: Vec<Cell>,
}

struct Reader<'a> {
    own: Option<From<'a>>,
    /// 조각의 안에 있다.
    live: bool,
    /// (이름, 물려줄 것, 표나 칸을 연 것인지)
    stack: Vec<(String, Ctx, bool)>,
    /// 문서와 열린 칸들에 쌓인 것
    body: Vec<Vec<Block>>,
    tables: Vec<Table>,
    line: Option<Line>,
    /// 다음 줄에 붙일 목록 표시
    due: Option<(bool, u8, u32)>,
    /// Word가 문단에 적은 목록 수준. 종류는 뒤따르는 표시를 보고 안다.
    mso: Option<u8>,
}

/// 줄을 바꾸는 것들
fn block(n: &str) -> bool {
    matches!(n, "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "ul" | "ol" | "table" | "caption" | "tr" | "td" | "th" | "blockquote" | "pre" | "hr" | "section" | "article" | "header" | "footer" | "nav" | "main" | "aside" | "address" | "dl" | "dt" | "dd" | "figure" | "figcaption" | "form" | "center" | "body" | "html")
}

impl Reader<'_> {
    fn ctx(&self) -> &Ctx { &self.stack[self.stack.len() - 1].1 }

    fn line(&mut self) -> &mut Line {
        if self.line.is_none() {
            let list = self.due.take();
            let c = self.ctx();
            self.line = Some(Line { head: c.head, align: c.align, list, runs: vec![] });
        }
        self.line.as_mut().unwrap()
    }
    fn put(&mut self, t: &str) {
        if t.is_empty() { return }
        let look = self.ctx().look.clone();
        let l = self.line();
        match l.runs.last_mut() {
            Some((k, Piece::Text(o))) if *k == look => o.push_str(t),
            _ => l.runs.push((look, Piece::Text(t.into()))),
        }
    }
    fn text(&mut self, t: &str) {
        // 우리 HTML의 목록 표시는 글이 아니지만 몇 번째인지 알려 준다.
        if self.ctx().bullet { if let Some(d) = &mut self.due { d.2 = nth(&decode(t)) } }
        let c = self.ctx();
        if c.dead && self.mso.is_some() {
            let t = decode(t);
            let t = t.trim();
            if !t.is_empty() { self.due = self.mso.take().map(|l| (t.ends_with(['.', ')']) && t.contains(char::is_alphanumeric), l, nth(t))) }
            return;
        }
        if !self.live || c.dead || c.mute { return }
        let raw = c.raw;
        let t: String = decode(t).chars().filter(|c| matches!(c, '\n' | '\t' | '\r' | '\u{c}') || !(c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}' | '\u{fffc}' | '\u{feff}'))).collect();
        if raw {
            let own = self.own.is_some();
            for (i, l) in t.split('\n').enumerate() {
                if i > 0 { if own { self.put(" ") } else { self.line(); self.flush() } }
                self.put(&l.replace('\r', "").replace(['\u{a0}', '\u{c}'], " "));
            }
            return;
        }
        let mut last = match self.line.as_ref().and_then(|l| l.runs.last()) { None => ' ', Some((_, Piece::Text(t))) => t.chars().last().unwrap_or(' '), _ => 'x' };
        let mut o = String::new();
        for c in t.chars() {
            if c == '\u{a0}' { o.push(' '); last = 'x' } else if c.is_ascii_whitespace() {
                if !matches!(last, ' ' | '\u{b}' | '\t') { o.push(' '); last = ' ' }
            } else { o.push(c); last = c }
        }
        self.put(&o);
    }
    /// 쓰던 줄을 끝낸다.
    fn flush(&mut self) {
        let Some(mut l) = self.line.take() else { return };
        // 줄 끝의 줄바꿈은 빈 줄을 만들지 않는다.
        if let Some((_, Piece::Text(t))) = l.runs.last_mut() { if t.ends_with('\u{b}') && (self.own.is_none() || t.len() == 1) { t.pop(); } }
        while self.own.is_none() {
            let Some((_, Piece::Text(t))) = l.runs.last_mut() else { break };
            t.truncate(t.trim_end_matches(' ').len());
            if !t.is_empty() { break }
            l.runs.pop();
        }
        l.runs.retain(|r| r.1 != Piece::Text(String::new()));
        self.body.last_mut().unwrap().push(Block::Line(l));
    }

    fn pop(&mut self) {
        let Some((name, _, real)) = self.stack.pop() else { return };
        if block(&name) { self.flush() }
        if name == "li" { self.due = None }
        if !real { return }
        if name != "table" {
            let body = self.body.pop().unwrap_or_default();
            if let Some(c) = self.tables.last_mut().and_then(|t| t.cells.last_mut()) { c.body = body }
            self.due = None;
        } else if let Some(g) = self.tables.pop().and_then(Table::done) { self.body.last_mut().unwrap().extend(g) }
    }
    /// 가장 가까운 `name`까지 닫는다. 그것이 든 칸이나 표의 밖으로는 나가지 않는다.
    fn shut(&mut self, name: &str) {
        let wall = |n: &str, real: bool| match name { "table" => false, "tr" | "td" | "th" | "thead" | "tbody" | "tfoot" => real && n == "table", "li" => real || matches!(n, "ul" | "ol"), _ => real };
        let mut i = self.stack.len() - 1;
        while i > 0 && self.stack[i].0 != name { if wall(&self.stack[i].0, self.stack[i].2) { return } i -= 1; }
        while i > 0 && self.stack.len() > i { self.pop() }
    }

    fn open(&mut self, name: String, attrs: &[(String, String)]) {
        let a = |k: &str| attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str());
        let n = name.as_str();
        // 닫지 않고 이어지는 것들
        if block(n) { self.shut("p"); self.flush() }
        match n { "li" => self.shut("li"), "td" | "th" => { self.shut("td"); self.shut("th") } "tr" | "tbody" | "tfoot" => self.shut("tr"), _ => {} }
        let class = a("class").filter(|_| self.own.is_some()).unwrap_or("");
        let is = |c: &str| class.split(' ').any(|k| k == c);
        let mut c = self.ctx().clone();
        match n {
            "br" => { if self.live && !c.dead && !c.mute && !is("pb") && !is("cb") { self.put("\u{b}") } return }
            "img" | "image" => { let src = a("src").or(a("href")).unwrap_or(""); css(&mut c, a("style").unwrap_or(""), self.own.is_some(), false); return self.photo(&c, src, [a("width"), a("height")]) }
            "hr" | "input" | "meta" | "link" | "wbr" | "source" | "area" | "base" | "embed" | "param" | "track" => return,
            "col" => {
                css(&mut c, a("style").unwrap_or(""), false, true);
                let w = if c.size[0] > 0.0 { c.size[0] } else { px(a("width").unwrap_or("")) };
                let n = a("span").and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).clamp(1, MOST);
                if let Some(t) = self.tables.last_mut().filter(|t| t.cols.len() + n <= 1000) { t.cols.extend(vec![w; n]) }
                return;
            }
            "b" | "strong" => c.look.b = true,
            "i" | "em" => c.look.i = true,
            "u" | "ins" => c.look.u = true,
            "s" | "strike" | "del" => c.look.s = true,
            "sup" => c.look.up = 1,
            "sub" => c.look.up = -1,
            "mark" => c.look.mark = Some("FFFF00".into()),
            "center" => c.align = "center",
            "pre" => c.raw = true,
            "svg" => c.mute = true,
            "font" => {
                if let Some(f) = a("face") { c.look.font = face(f, false) }
                if let Some(v) = a("color") { c.look.color = ink(v) }
                if let Some(s) = a("size").and_then(|s| s.parse::<usize>().ok()) { c.look.size = [7.5, 10.0, 12.0, 13.5, 18.0, 24.0, 36.0][s.clamp(1, 7) - 1] }
            }
            "a" => if let Some(h) = a("href").map(str::trim).filter(|h| ["http://", "https://", "mailto:"].iter().any(|p| h.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p)))) { c.look.link = crate::parts::address(h).ok() },
            "th" => { c.look.b = true; c.align = "center" }
            "ul" | "ol" => { c.deep = (c.deep + 1).min(9); c.ordered = n == "ol"; c.count = a("start").and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(1).saturating_sub(1) }
            "li" => {
                let at = self.stack.iter_mut().rfind(|s| s.0 == "ol" || s.0 == "ul").map_or(1, |s| { s.1.count = s.1.count.saturating_add(1); s.1.count });
                self.due = Some((c.ordered, c.deep.saturating_sub(1), at));
            }
            _ => if let Some(k) = n.strip_prefix('h').and_then(|k| k.parse().ok()).filter(|k| (1..7).contains(k)) { c.head = k },
        }
        c.size = [0.0; 2];
        if let Some(v) = a("align") { c.align = side(v).unwrap_or(c.align) }
        let more = css(&mut c, a("style").unwrap_or(""), self.own.is_some(), block(n));
        if a("hidden").is_some() { c.dead = true }
        if let Some(l) = more.mso { self.mso = Some(l) }
        if self.own.is_some() {
            if ["bu", "note", "notes", "nomedia", "ts"].iter().any(|k| is(k)) { c.dead = true }
            c.bullet = is("bu");
            if a("role") == Some("heading") { c.head = a("aria-level").and_then(|l| l.parse().ok()).unwrap_or(0).min(9) }
            if let Some(l) = a("data-l") { self.due = Some((l == "number", a("data-lv").and_then(|l| l.parse().ok()).unwrap_or(0), 2)) }
            if let Some(z) = a("data-z").and_then(|z| z.parse().ok()) { c.look.size = z }
        }
        if is("ts") || more.tab { if !c.mute { self.put("\t") } c.dead = true }
        // 끝없이 겹친 것은 더 들어가지 않고 글만 읽는다.
        if self.stack.len() > 600 { return }
        let mut real = false;
        match n {
            "table" if self.tables.len() < 8 && !c.dead => { self.tables.push(Table::default()); real = true; self.due = None }
            "tr" => if let Some(t) = self.tables.last_mut() { t.open = false },
            // 표가 없는 칸은 보통 글이다.
            "td" | "th" => if let Some(t) = self.tables.last_mut().filter(|_| !c.dead) {
                let num = |k: &str, most: usize| a(k).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, most);
                let wide = if c.size[0] > 0.0 { c.size[0] } else { px(a("width").unwrap_or("")) };
                t.cell(num("rowspan", 10000), num("colspan", MOST), wide, more.fill.or_else(|| a("bgcolor").and_then(ink_all)));
                self.body.push(vec![]);
                (real, c.deep, self.due) = (true, 0, None);
            },
            _ => {}
        }
        self.stack.push((name, c, real));
    }

    fn photo(&mut self, c: &Ctx, src: &str, size: [Option<&str>; 2]) {
        if !self.live || c.dead { return }
        let b = match self.own {
            Some(p) => src.strip_prefix("/m/").and_then(|s| p(&crate::ooxml::url_decode(s.split_once('/')?.1))),
            None => src.strip_prefix("data:image/").and_then(|s| Some(base64(s.split_once(";base64,")?.1))),
        };
        // shortcut: 넣을 수 있는 그림만 옮긴다. EMF 같은 것도 옮겨야 하면 넣는 쪽이 먼저 받아야 한다.
        let Some((b, [w, h])) = b.and_then(|b| { let d = dims(&b)?; crate::parts::drawn(b).ok().map(|k| (k.0, [d.0, d.1])) }) else { return };
        let ask = [0, 1].map(|i| if self.own.is_none() && size[i].is_some() { px(size[i].unwrap()) } else { c.size[i] });
        let size = match ask { [0.0, 0.0] => [w, h], [a, 0.0] => [a, a * h / w], [0.0, b] => [b * w / h, b], s => s };
        let look = self.ctx().look.clone();
        self.line().runs.push((look, Piece::Pic(b, size.map(|n| n.clamp(1.0, 20000.0)))));
    }
}

impl Table {
    fn cell(&mut self, tall: usize, wide: usize, size: f64, fill: Option<String>) {
        if !std::mem::replace(&mut self.open, true) { self.rows += 1; self.col = 0 }
        let r = self.rows - 1;
        while self.busy.get(self.col).is_some_and(|b| *b > r) { self.col += 1 }
        // 위에서 내려온 칸과 겹치지 않게 줄인다.
        let wide = (1..wide).find(|n| self.busy.get(self.col + n).is_some_and(|b| *b > r)).unwrap_or(wide);
        if self.busy.len() < self.col + wide { self.busy.resize(self.col + wide, 0) }
        self.busy[self.col..self.col + wide].fill(r + tall);
        if wide == 1 && size > 0.0 { if self.cols.len() <= self.col { self.cols.resize(self.col + 1, 0.0) } if self.cols[self.col] <= 0.0 { self.cols[self.col] = size } }
        self.cells.push(Cell { at: [r, self.col], span: [tall, wide], fill, body: vec![] });
        self.col += wide;
    }
    /// 빈 자리를 채운 표. 너무 넓으면 탭으로 나눈 글로 준다.
    fn done(mut self) -> Option<Vec<Block>> {
        let n = self.busy.len();
        if self.cells.is_empty() { return None }
        if n > MOST || self.rows * n > 200_000 {
            let mut l = vec![String::new(); self.rows];
            for c in &self.cells { let o = &mut l[c.at[0]]; if !o.is_empty() { o.push('\t') } *o += &plain(&c.body); }
            return Some(l.into_iter().map(|t| Block::Line(Line { runs: vec![(Look::default(), Piece::Text(t))], ..Line::default() })).collect());
        }
        let mut seen = vec![false; self.rows * n];
        for c in &mut self.cells {
            c.span[0] = c.span[0].min(self.rows - c.at[0]);
            for r in c.at[0]..c.at[0] + c.span[0] { seen[r * n + c.at[1]..r * n + c.at[1] + c.span[1]].fill(true) }
        }
        self.cells.extend(seen.iter().enumerate().filter(|s| !s.1).map(|(i, _)| Cell { at: [i / n, i % n], span: [1, 1], ..Cell::default() }));
        self.cells.sort_by_key(|c| c.at);
        self.cols.resize(n, 0.0);
        Some(vec![Block::Grid(Grid { rows: self.rows, cols: self.cols, cells: self.cells })])
    }
}

// ───────────── CSS ─────────────

#[derive(Default)]
struct More { fill: Option<String>, mso: Option<u8>, tab: bool }

fn side(v: &str) -> Option<&'static str> {
    Some(match v.trim().to_ascii_lowercase().as_str() { "left" | "start" => "left", "center" | "middle" => "center", "right" | "end" => "right", "justify" => "both", _ => return None })
}
/// 화소로 적은 길이. 비율이나 모르는 것은 0
fn px(v: &str) -> f64 {
    let v = v.trim();
    let n = v.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let k = match v[n.len()..].to_ascii_lowercase().as_str() { "" | "px" => 1.0, "pt" => 4.0 / 3.0, "in" => 96.0, "cm" => 96.0 / 2.54, "mm" => 96.0 / 25.4, _ => return 0.0 };
    n.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0).map_or(0.0, |n| (n * k).min(20000.0))
}
/// 여섯 자리 색. 비치는 색이면 없다.
fn ink_all(v: &str) -> Option<String> {
    let v = v.trim().to_ascii_lowercase();
    let c = if let Some(h) = v.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) { return None }
        if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.get(..6)?.to_string() }
    } else if let Some(l) = v.strip_prefix("rgba(").or(v.strip_prefix("rgb(")) {
        let n: Vec<f64> = l.trim_end_matches(')').split([',', ' ', '/']).filter(|p| !p.is_empty()).map(|p| p.trim_end_matches('%').parse().unwrap_or(0.0)).collect();
        if n.len() < 3 || n.get(3).is_some_and(|a| *a < 0.05) { return None }
        n[..3].iter().map(|c| format!("{:02x}", c.round().clamp(0.0, 255.0) as u8)).collect()
    } else { preset_color(&v)?.css()[1..].to_string() };
    Rgba::hex(&c).map(|_| c.to_uppercase())
}
/// 글자색. 검은색은 정하지 않은 것과 같다.
fn ink(v: &str) -> Option<String> { ink_all(v).filter(|c| c != "000000") }

/// 여러 글꼴 가운데 쓸 것. 우리 HTML은 영문 글꼴을 앞에 두므로 한글 글꼴을 먼저 찾는다.
fn face(v: &str, own: bool) -> String {
    let l: Vec<&str> = v.split(',').map(|f| f.trim().trim_matches(['"', '\''])).filter(|f| !["", "hwp", "serif", "sans-serif", "monospace", "cursive", "fantasy", "system-ui", "inherit", "initial", "-apple-system", "blinkmacsystemfont"].contains(&f.to_ascii_lowercase().as_str())).collect();
    let has = |f: &&&str| f.contains(|c: char| ('가'..='힣').contains(&c));
    let end = l.iter().position(|f| ["함초롬바탕", "함초롬돋움", "Malgun Gothic"].contains(f)).unwrap_or(0).max(1).min(l.len());
    let hit = l[..end].iter().find(|f| own && has(f)).or(l.first());
    hit.map_or(String::new(), |f| crate::ooxml::font_name(f))
}

/// `style`에 적힌 것을 입힌다. `wide`이면 바탕색이 글이 아니라 상자의 것이다.
fn css(c: &mut Ctx, style: &str, own: bool, wide: bool) -> More {
    let (mut o, mut rest, base) = (More::default(), style, c.look.size);
    while !rest.is_empty() {
        let (mut quote, mut deep) = (None, 0);
        let end = rest.char_indices().find(|(_, ch)| {
            match (quote, *ch) { (Some(q), k) if q == k => quote = None, (None, '"' | '\'') => quote = Some(*ch), (None, '(') => deep += 1, (None, ')') => deep -= 1, (None, ';') if deep <= 0 => return true, _ => {} }
            false
        }).map_or(rest.len(), |e| e.0);
        let one = &rest[..end];
        rest = rest.get(end + 1..).unwrap_or("");
        let Some((k, v)) = one.split_once(':') else { continue };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().trim_end_matches("!important").trim());
        let low = v.to_ascii_lowercase();
        match k.as_str() {
            "font-weight" => c.look.b = matches!(low.as_str(), "bold" | "bolder") || low.parse::<f64>().is_ok_and(|n| n >= 600.0),
            "font-style" => c.look.i = low.starts_with("italic") || low.starts_with("oblique"),
            "text-decoration" | "text-decoration-line" => (c.look.u, c.look.s) = (low.contains("underline") || !low.starts_with("none") && c.look.u, low.contains("line-through") || !low.starts_with("none") && c.look.s),
            "vertical-align" => c.look.up = match low.as_str() { "super" => 1, "sub" => -1, _ => c.look.up },
            "color" if low != "inherit" => c.look.color = ink(v),
            "background" | "background-color" => {
                let hit = if low.contains("url(") { None } else { ink_all(v) };
                if wide { o.fill = hit } else if low != "inherit" && (hit.is_some() || own) { c.look.mark = hit.filter(|h| h != "FFFFFF" || own) }
            }
            "font-family" => c.look.font = face(v, own),
            "font-size" => {
                let n = px(v) * 0.75;
                let part = |s: &str, k: f64| low.strip_suffix(s).and_then(|n| n.trim().parse::<f64>().ok()).map(|n| n * k);
                let n = if n > 0.0 { n } else { part("rem", 12.0).or(part("em", base)).or(part("%", base / 100.0)).unwrap_or(base) };
                // 우리 HTML의 첨자는 줄인 크기로 적혀 있다.
                let n = if own && c.look.up != 0 { n / 0.65 } else { n };
                c.look.size = if n.is_finite() && n > 0.0 { ((n * 10.0).round() / 10.0).clamp(1.0, 1000.0) } else { 0.0 };
            }
            "text-align" => c.align = side(&low).unwrap_or(c.align),
            "white-space" => c.raw = own || low.starts_with("pre"),
            "display" if low == "none" => c.dead = true,
            "mso-hide" if low == "all" => c.dead = true,
            "width" => c.size[0] = px(v),
            "height" => c.size[1] = px(v),
            "mso-tab-count" => o.tab = true,
            "mso-list" => if low == "ignore" { c.dead = true } else { o.mso = low.split("level").nth(1).and_then(|n| n.split(' ').next()?.parse::<u8>().ok()).map(|n| n.clamp(1, 9) - 1) },
            _ => {}
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(h: &str) -> Vec<Line> {
        read(h).into_iter().map(|b| if let Block::Line(l) = b { l } else { panic!("{h}") }).collect()
    }
    fn said(l: &Line) -> String { plain(&[Block::Line(l.clone())]) }

    #[test]
    fn html_from_other_programs_keeps_its_looks() {
        let l = lines("<html><head><style>p{color:red}</style></head><body>x<!--StartFragment--><h2 align=center>제목</h2>\n<p>가 <b>나</b>\n  <span style='font-size:12pt; color:#F00; background-color:rgb(255,255,0); font-family:\"맑은 고딕\", serif'>다 &amp; 라</span> </p><p>&nbsp;</p><a href='https://a.kr/?a=1&amp;b=2'>링크</a><a href='javascript:x()'>글</a><!--EndFragment-->y</body></html>");
        assert_eq!(l.iter().map(said).collect::<Vec<_>>(), ["제목", "가 나 다 & 라", "", "링크글"]);
        assert_eq!((l[0].head, l[0].align, l[1].runs[1].0.b, &l[3].runs[0].0.link, &l[3].runs[1].0.link), (2, "center", true, &Some("https://a.kr/?a=1&b=2".into()), &None));
        let k = &l[1].runs[3].0;
        assert_eq!((k.size, k.color.as_deref(), k.mark.as_deref(), k.font.as_str(), k.b), (12.0, Some("FF0000"), Some("FFFF00"), "맑은 고딕", false));
        // 목록: 보통 것과 Word의 것
        let l = lines("<ol><li>하나<ul><li><p>둘</p><li>셋</ul></ol><p class=MsoListParagraph style='mso-list:l0 level2 lfo1'><![if !supportLists]><span style='mso-list:Ignore'>1.<span>&nbsp;&nbsp;</span></span><![endif]>넷</p><p style='mso-list:l1 level1 lfo2'><span style='mso-list:Ignore'>·</span>다섯</p>");
        assert_eq!(l.iter().map(|l| (said(l), l.list)).collect::<Vec<_>>(), [("하나", Some((true, 0, 1))), ("둘", Some((false, 1, 1))), ("셋", Some((false, 1, 2))), ("넷", Some((true, 1, 1))), ("다섯", Some((false, 0, 2)))].map(|(t, l)| (t.to_string(), l)));
        assert_eq!(lines("<div>가<br>나<br></div><div><br></div><pre>a  b\nc</pre>").iter().map(said).collect::<Vec<_>>(), ["가\u{b}나", "", "a  b", "c"]);
    }

    #[test]
    fn tables_fill_every_seat() {
        let t = "<table><col width=100><col style='width:75pt'><tr><td rowspan=9 bgcolor=yellow>가<th colspan=70>나</tr><tr><td>다<td><table><tr><td>안</table></table>";
        let l = read(&t.replace("70", "2"));
        let [Block::Grid(g)] = &l[..] else { panic!("{l:?}") };
        assert_eq!((g.rows, &g.cols[..], g.cells.iter().map(|c| (c.at, c.span)).collect::<Vec<_>>()), (2, &[100.0, 100.0, 0.0][..], vec![([0, 0], [2, 1]), ([0, 1], [1, 2]), ([1, 1], [1, 1]), ([1, 2], [1, 1])]));
        assert_eq!((g.cells[0].fill.as_deref(), matches!(g.cells[3].body[..], [Block::Grid(_)]), g.fit(15.0, 6000.0)), (Some("FFFF00"), true, vec![1500.0, 1500.0, 3000.0]));
        // 다시 써도 같은 모습이다.
        assert_eq!(read(&write(&l)).len(), 1);
        assert!(matches!(read(t)[..], [Block::Line(_), Block::Line(_)]));
    }

    #[test]
    fn written_html_reads_back() {
        let png = base64("iVBORw0KGgoAAAANSUhEUgAAAAIAAAADCAIAAAA2iEnWAAAAC0lEQVR4nGNgQAcAABIAAbSwe2kAAAAASUVORK5CYII=");
        let look = Look { b: true, u: true, up: 1, size: 9.5, color: Some("112233".into()), mark: Some("00FF00".into()), font: "바탕".into(), link: Some("https://a.kr/".into()), ..Look::default() };
        let l = vec![
            Block::Line(Line { align: "both", runs: vec![(look, Piece::Text("가  <나>\t다\u{b}라".into())), (Look::default(), Piece::Pic(png, [20.0, 30.0]))], ..Line::default() }),
            Block::Line(Line { list: Some((true, 1, 3)), runs: vec![(Look::default(), Piece::Text("항목".into()))], ..Line::default() }),
            Block::Line(Line::default()),
        ];
        assert_eq!(read(&write(&l)), l);
        for n in 0..5 { let b: Vec<u8> = (0..n).map(|i| i as u8 * 77).collect(); assert_eq!(base64(&encode(&b)), b) }
    }

    #[test]
    fn numbers_go_on_after_other_text() {
        let mut had = Lists::default();
        let l = lines("<ol><li>가<ol><li>나</ol></ol><p>글</p><ol start=2><li>다</ol><p>글</p><ol><li>라</ol>");
        let ids: Vec<Option<String>> = l.iter().enumerate().map(|(i, l)| {
            if l.list.is_none() { had.gap(); return None }
            Some(had.id(l).cloned().unwrap_or_else(|| { had.add(l, i.to_string()); i.to_string() }))
        }).collect();
        assert_eq!(ids, [Some("0"), Some("0"), None, Some("0"), None, Some("5")].map(|i| i.map(String::from)));
        assert_eq!(["1.", "(나)", "iii)", "i.", "2.3", "다.", "●"].map(nth), [1, 2, 2, 1, 3, 3, 2]);
    }

    #[test]
    fn hostile_html_ends() {
        let deep = "<div><b><table><tr><td><ul>".repeat(20000);
        let n = read(&format!("{deep}끝")).len();
        assert!(n > 0);
        let huge = "<tr><td>".repeat(300_000);
        assert!(!read(&format!("<table>{huge}")).is_empty());
        for h in ["<", "<a", "<a href", "<a href=", "<a href='", "</", "</table></td></p>", "&", "&#", "&#xffffffff;", "&#0;가", "<!--", "<![", "<script>x", "<td>a</td>", "<table><td colspan=99999999999 rowspan=-1>a", "<table><tr><td rowspan=10000>a<td colspan=63>b</table>", "<p style=':;::;color:;font-size:-1e999px;width:(((\"'>가", "<font size=99 color=#가나 face=','>가</font>", "<img src='data:image/png;base64,iVBORw0KGgo'><img src=//x/y.png>", "<p style='font-size:가em;color:rgb(,,)'>가", "<li>가<li>나", "\u{0}<p>\u{1}가"] {
            for i in 0..=h.len() { if h.is_char_boundary(i) { let l = read(&h[..i]); let _ = write(&l); } }
        }
    }
}
