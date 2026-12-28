//! 통합 문서 고치기. 시트의 XML에서 바뀐 칸만 갈아 끼우고 나머지 글자는 그대로 둔다. 모르는 내용도 사라지지 않게 하려는 것이다.

use super::*;
use crate::calc::{self, Model, V};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write as _};

mod lines;
mod look;
mod table;
mod tabs;
pub use table::Table;

/// (행, 열). 0부터 센다.
type Pos = (u32, u32);
/// 시트마다 고친 칸들의 XML. 칸이 없으면 None
type Cells = Vec<(usize, Vec<(Pos, Option<String>)>)>;

#[derive(Default)]
pub struct State {
    /// 암호가 걸린 파일. 고쳐 저장하면 암호가 풀리므로 고치지 않는다.
    pub sealed: bool,
    model: Option<Model>,
    /// 나눠 쓰는 수식의 첫 칸: (시트, 묶음 번호) → (행, 열, 수식)
    masters: HashMap<(usize, u32), (u32, u32, String)>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// 파일과 같을 때의 `undo` 길이
    saved: Option<usize>,
}

impl State {
    pub fn new() -> State {
        State { saved: Some(0), ..State::default() }
    }
}

/// 되돌릴 때 갈아 끼울 것
struct Step {
    sheet: usize,
    at: [u32; 4],
    cells: Cells,
    /// 통째로 갈아 끼울 파트. 고친 적이 없던 파트면 None
    parts: Vec<(String, Option<Packed>)>,
    /// 행이나 열을 넣거나 뺀 것이면 [축, 뺐는지, 묶음들]
    moved: Value,
}

/// 되돌릴 때까지 눌러 둔 글
struct Packed(Vec<u8>);
impl Packed {
    fn new(t: &str) -> Packed {
        let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
        let _ = z.write_all(t.as_bytes());
        Packed(z.finish().unwrap_or_default())
    }
    fn text(&self) -> Res<String> {
        let mut o = String::new();
        flate2::read::DeflateDecoder::new(&self.0[..]).read_to_string(&mut o).map_err(|e| e.to_string())?;
        Ok(o)
    }
}

/// 칸에 넣을 것. `s`가 없으면 칸의 서식을 그대로 둔다.
struct Put {
    v: V,
    f: Option<(String, bool)>,
    s: Option<u32>,
    /// 옮겨 온 칸의 XML. 값이 그대로면 이것을 적어 글자마다 다른 서식까지 지킨다.
    xml: Option<String>,
}
impl Put {
    fn new(v: V, f: Option<(String, bool)>, s: Option<u32>) -> Put { Put { v, f, s, xml: None } }
}

const ODD: &str = "고칠 수 없는 모양으로 저장된 파일입니다. Excel에서 다시 저장한 뒤 열어 주세요.";
/// 되돌릴 수 있는 횟수
const STEPS: usize = 100;
/// 한 번에 고칠 수 있는 칸 수
const MOST: usize = 1 << 20;

// ───────────────────────── XML ─────────────────────────

/// 여는 태그 하나
#[derive(Clone, Copy)]
struct Tag<'a> {
    attrs: &'a str,
    end: usize,
    empty: bool,
}

/// `i`에서 시작하는 태그. 따옴표 안의 `>`는 끝이 아니다.
fn tag(s: &str, i: usize) -> Option<Tag<'_>> {
    let (mut quote, b) = (0, s.as_bytes());
    let end = (i..b.len()).find(|k| match b[*k] {
        b'>' => quote == 0,
        q @ (b'"' | b'\'') => {
            quote = if quote == 0 { q } else if quote == q { 0 } else { quote };
            false
        }
        _ => false,
    })?;
    let name = b[i + 1..end].iter().position(|c| c.is_ascii_whitespace() || *c == b'/').map_or(end, |n| i + 1 + n);
    let empty = b[end - 1] == b'/';
    Some(Tag { attrs: s.get(name..end - empty as usize)?, end: end + 1, empty })
}

fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attrs;
    loop {
        let (k, v) = rest.split_once('=')?;
        let v = v.trim_start();
        let (val, next) = v.get(1..)?.split_once(v.chars().next()?)?;
        if k.trim() == name {
            return Some(val);
        }
        rest = next;
    }
}

/// 여는 태그의 속성을 바꾸거나 더한다.
fn with_attr(open: &str, name: &str, val: &str) -> String {
    let Some(t) = tag(open, 0) else { return open.into() };
    if let Some(v) = attr(t.attrs, name) {
        let at = v.as_ptr() as usize - open.as_ptr() as usize;
        return [&open[..at], val, &open[at + v.len()..]].concat();
    }
    let at = t.end - 1 - t.empty as usize;
    format!("{} {name}=\"{val}\"{}", open[..at].trim_end(), &open[at..])
}

fn plain(raw: &str) -> String {
    quick_xml::escape::unescape(raw).map_or_else(|_| raw.into(), |t| t.into_owned())
}

/// 칸에 적을 글. `_x000D_`처럼 읽힐 글은 밑줄을 감싸 적는다.
fn quote(s: &str) -> String {
    let t = esc(s);
    if unescape(&t) == t { t } else { t.replace("_x", "_x005F_x") }
}

/// 수를 되읽어도 같은 가장 짧은 글로 적는다.
fn number(n: f64) -> String {
    let t = json!(n).to_string();
    t.strip_suffix(".0").map_or(if n == 0.0 { "0".into() } else { t.clone() }, |t| if t == "-0" { "0".into() } else { t.into() })
}

struct Row<'a> {
    n: u32,
    at: usize,
    tag: Tag<'a>,
    /// 칸들이 적힌 자리
    body: (usize, usize),
    end: usize,
}

/// `</이름>`이 시작하는 자리와 끝난 자리
fn close(s: &str, from: usize, to: usize, end: &str) -> Res<(usize, usize)> {
    s[from..to].find(end).map(|n| (from + n, from + n + end.len())).ok_or_else(|| ODD.into())
}

fn rows(s: &str, (mut i, end): (usize, usize)) -> impl Iterator<Item = Res<Row<'_>>> {
    let mut next = 0;
    std::iter::from_fn(move || {
        let at = i + s[i..end].find("<row")?;
        let row = || {
            let tag = tag(s, at).ok_or(ODD)?;
            let n = match attr(tag.attrs, "r") {
                Some(r) => r.parse::<u32>().ok().filter(|r| (1..=MAX_ROW).contains(r)).ok_or(ODD)? - 1,
                None => next,
            };
            // 행이 차례대로 있지 않으면 끼울 자리를 정할 수 없다.
            if n < next {
                return Err(ODD.into());
            }
            let (to, end) = if tag.empty { (tag.end, tag.end) } else { close(s, tag.end, end, "</row>")? };
            Ok(Row { n, at, tag, body: (tag.end, to), end })
        };
        let r = row();
        (i, next) = r.as_ref().map_or((end, 0), |r: &Row| (r.end, r.n + 1));
        Some(r)
    })
}

/// 행 안의 칸들: (열, 시작, 끝)
fn cells(s: &str, (mut i, end): (usize, usize)) -> impl Iterator<Item = Res<(u32, usize, usize)>> + '_ {
    let mut next = 0;
    std::iter::from_fn(move || {
        let mut at = i + s[i..end].find("<c")?;
        while !matches!(s.as_bytes()[at + 2], b' ' | b'>' | b'/' | b'\n' | b'\r' | b'\t') {
            at += 2 + s[at + 2..end].find("<c")?;
        }
        let cell = || {
            let tag = tag(s, at).ok_or(ODD)?;
            let c = attr(tag.attrs, "r").map_or(Some(next), |r| parse_ref(r).map(|p| p.1)).ok_or(ODD)?;
            if c < next || c >= MAX_COL {
                return Err(ODD.into());
            }
            Ok((c, at, if tag.empty { tag.end } else { close(s, tag.end, end, "</c>")?.1 }))
        };
        let r = cell();
        (i, next) = r.as_ref().map_or((end, 0), |r| (r.2, r.0 + 1));
        Some(r)
    })
}

/// `<sheetData>` 안쪽의 자리. 시트가 아니면 None
fn body(s: &str) -> Res<Option<(usize, usize)>> {
    let Some(at) = s.find("<sheetData") else { return if s.contains(":sheetData") { Err(ODD.into()) } else { Ok(None) } };
    let t = tag(s, at).ok_or(ODD)?;
    let to = if t.empty { t.end } else { s.rfind("</sheetData>").filter(|e| *e >= t.end).ok_or(ODD)? };
    if s[t.end..to].contains("<!") { Err(ODD.into()) } else { Ok(Some((t.end, to))) }
}

/// 칸들을 갈아 끼운 글과 있던 칸들. `f`는 (자리, 있던 칸, 그 행의 서식)을 받아 새 칸을 준다.
fn patch(s: &str, keys: &BTreeSet<Pos>, f: &mut dyn FnMut(Pos, Option<&str>, Option<u32>) -> Option<String>) -> Res<(String, Vec<(Pos, Option<String>)>)> {
    let (from, to) = body(s)?.ok_or("칸이 없는 시트는 고칠 수 없습니다.")?;
    let mut o = String::with_capacity(s.len() + keys.len() * 48);
    let mut was = Vec::with_capacity(keys.len());
    // 여기까지 옮겨 적었다.
    let mut done = from;
    if s[..from].ends_with("/>") {
        o = [s[..from - 2].trim_end(), ">"].concat();
    } else {
        o += &s[..from];
    }
    let mut want = keys.iter().copied().peekable();
    let fresh = |o: &mut String, n: u32, want: &mut std::iter::Peekable<_>, was: &mut Vec<_>, f: &mut dyn FnMut(Pos, Option<&str>, Option<u32>) -> Option<String>| {
        let mut row = String::new();
        while let Some(k) = want.next_if(|k: &Pos| k.0 == n) {
            row += &f(k, None, None).unwrap_or_default();
            was.push((k, None));
        }
        if !row.is_empty() {
            let _ = write!(o, "<row r=\"{}\">{row}</row>", n + 1);
        }
    };
    for row in rows(s, (from, to)) {
        let row = row?;
        while let Some(k) = want.peek().filter(|k| k.0 < row.n).copied() {
            o += &s[done..row.at];
            done = row.at;
            fresh(&mut o, k.0, &mut want, &mut was, f);
        }
        if want.peek().is_none() {
            break;
        }
        if want.peek().is_some_and(|k| k.0 > row.n) {
            continue;
        }
        o += &s[done..row.at];
        let style = attr(row.tag.attrs, "s").filter(|_| is_true(attr(row.tag.attrs, "customFormat"))).and_then(|s| s.parse().ok());
        let open = &s[row.at..row.tag.end];
        // 어느 열까지 있는지 적어 둔 것은 없어도 된다.
        let open = match attr(row.tag.attrs, "spans") {
            Some(v) => open.replacen(&format!("spans=\"{v}\""), "", 1),
            None => open.into(),
        };
        o += &if row.tag.empty { [open[..open.len() - 2].trim_end(), ">"].concat() } else { open };
        done = row.body.0;
        for cell in cells(s, row.body) {
            let (c, at, end) = cell?;
            while let Some(k) = want.next_if(|k| k.0 == row.n && k.1 < c) {
                o += &s[done..at];
                done = at;
                o += &f(k, None, style).unwrap_or_default();
                was.push((k, None));
            }
            if let Some(k) = want.next_if(|k| *k == (row.n, c)) {
                o += &s[done..at];
                done = end;
                o += &f(k, Some(&s[at..end]), style).unwrap_or_default();
                was.push((k, Some(s[at..end].into())));
            }
        }
        // 칸 뒤에 다른 것이 있으면 새 칸은 그 앞에 놓여야 한다.
        let last = s[done..row.body.1].rfind("</c>").map(|n| done + n + 4);
        let last = last.or_else(|| s[done..row.body.1].find("<extLst").map(|n| done + n)).unwrap_or(if s[done..row.body.1].contains("<c") { row.body.1 } else { done });
        o += &s[done..last];
        done = last;
        while let Some(k) = want.next_if(|k| k.0 == row.n) {
            o += &f(k, None, style).unwrap_or_default();
            was.push((k, None));
        }
        o += &s[done..row.body.1];
        o += "</row>";
        done = row.end;
    }
    o += &s[done..to];
    while let Some(k) = want.peek().copied() {
        fresh(&mut o, k.0, &mut want, &mut was, f);
    }
    o += if s[..from].ends_with("/>") { "</sheetData>" } else { "" };
    o += &s[to..];
    // 쓴 범위를 넓힌다.
    if let Some((at, t, r)) = o.find("<dimension").and_then(|at| { let t = tag(&o, at)?; Some((at, t.end, parse_range(attr(t.attrs, "ref")?)?)) }) {
        let g = keys.iter().fold(r, |g, k| [g[0].min(k.0), g[1].min(k.1), g[2].max(k.0), g[3].max(k.1)]);
        if g != r {
            let new = with_attr(&o[at..t], "ref", &format!("{}:{}", name(g[0], g[1]), name(g[2], g[3])));
            o.replace_range(at..t, &new);
        }
    }
    Ok((o, was))
}

fn name(r: u32, c: u32) -> String {
    format!("{}{}", col_name(c), r + 1)
}

/// 번호가 빠진 행과 칸에 번호를 적는다. 그래야 사이에 끼워도 뒤쪽이 밀리지 않는다.
fn numbered(s: &str) -> Res<Option<String>> {
    let Some(b) = body(s)? else { return Ok(None) };
    let (mut o, mut done) = (String::new(), 0);
    for row in rows(s, b) {
        let row = row?;
        if attr(row.tag.attrs, "r").is_none() {
            o += &s[done..row.at];
            o += &with_attr(&s[row.at..row.tag.end], "r", &(row.n + 1).to_string());
            done = row.tag.end;
        }
        for cell in cells(s, row.body) {
            let (c, at, _) = cell?;
            let t = tag(s, at).ok_or(ODD)?;
            if attr(t.attrs, "r").is_none() {
                o += &s[done..at];
                o += &with_attr(&s[at..t.end], "r", &name(row.n, c));
                done = t.end;
            }
        }
    }
    Ok((done > 0).then(|| o + &s[done..]))
}

/// 칸의 수식
struct Formula {
    text: String,
    kind: String,
    si: Option<u32>,
    range: Option<[u32; 4]>,
}

/// 칸의 XML에서 `<f>`가 있는 자리
fn formula_at(xml: &str) -> Option<(usize, usize)> {
    let at = tag(xml, 0)?.end;
    let at = at + xml[at..].find("<f").filter(|n| matches!(xml.as_bytes()[at + n + 2], b' ' | b'>' | b'/'))?;
    let t = tag(xml, at)?;
    Some((at, if t.empty { t.end } else { t.end + xml[t.end..].find("</f>")? + 4 }))
}

fn formula_of(xml: &str) -> Option<Formula> {
    let (a, b) = formula_at(xml)?;
    let t = tag(xml, a)?;
    let range = attr(t.attrs, "ref").and_then(parse_range);
    Some(Formula { text: if t.empty { String::new() } else { plain(&xml[t.end..b - 4]) }, kind: attr(t.attrs, "t").unwrap_or("").into(), si: attr(t.attrs, "si").and_then(|s| s.parse().ok()), range })
}

fn style_of(xml: &str) -> u32 {
    tag(xml, 0).and_then(|t| attr(t.attrs, "s")?.parse().ok()).unwrap_or(0)
}

/// 칸 하나를 적는다. `f`는 `<f>` 그대로의 글이다. 아무것도 없는 칸은 적지 않는다.
fn cell_xml(k: Pos, s: u32, more: &str, v: &V, f: &str) -> Option<String> {
    if *v == V::None && f.is_empty() && s == 0 {
        return None;
    }
    let (t, body) = match v {
        V::None => ("", String::new()),
        V::N(n) => ("", format!("<v>{}</v>", number(*n))),
        V::B(b) => (" t=\"b\"", format!("<v>{}</v>", *b as u8)),
        V::E(e) => (" t=\"e\"", format!("<v>{}</v>", esc(e))),
        V::T(x) if f.is_empty() => (" t=\"inlineStr\"", format!("<is><t xml:space=\"preserve\">{}</t></is>", quote(x))),
        V::T(x) => (" t=\"str\"", format!("<v>{}</v>", quote(x))),
    };
    let s = if s > 0 { format!(" s=\"{s}\"") } else { String::new() };
    let tail = if f.is_empty() && body.is_empty() { "/>".into() } else { format!(">{f}{body}</c>") };
    Some(format!("<c r=\"{}\"{s}{more}{t}{tail}", name(k.0, k.1)))
}

fn formula_xml(f: &str, array: bool, k: Pos) -> String {
    let t = if array { format!(" t=\"array\" ref=\"{}\"", name(k.0, k.1)) } else { String::new() };
    format!("<f{t}>{}</f>", esc(f))
}

/// 다른 칸을 가리키는 이름이 `$` 없이 적혀 있는지. 어느 칸에서 쓰는지에 따라 뜻이 달라진다.
fn floats(f: &str) -> bool {
    shift(f, 1, 1) != f
}

fn grid(a: &[u32; 4]) -> impl Iterator<Item = Pos> {
    let [r0, c0, r1, c1] = *a;
    (r0..=r1).flat_map(move |r| (c0..=c1).map(move |c| (r, c)))
}

fn area(v: &Value) -> Res<[u32; 4]> {
    let n: Vec<u32> = v.as_array().into_iter().flatten().filter_map(|n| n.as_u64().map(|n| n as u32)).collect();
    match n[..] {
        [r0, c0, r1, c1] if r0 <= r1 && c0 <= c1 && r1 < MAX_ROW && c1 < MAX_COL => Ok([r0, c0, r1, c1]),
        _ => Err("고칠 칸이 잘못되었습니다.".into()),
    }
}

/// 옮겨 올 자리와 넣을 자리. 넣을 자리가 배수로 넓으면 되풀이해 채운다.
fn tiles(ask: &Value, cut: bool) -> Res<([u32; 4], [u32; 4])> {
    let (a, mut to) = (area(&ask["at"])?, area(&ask["to"])?);
    let times = |n: u32, k: u32| if n % k == 0 && !cut { n } else { k };
    for i in [0, 1] {
        to[i + 2] = to[i] + times(to[i + 2] - to[i] + 1, a[i + 2] - a[i] + 1) - 1;
    }
    if to[2] >= MAX_ROW || to[3] >= MAX_COL {
        return Err("시트의 끝을 넘어 넣을 수 없습니다.".into());
    }
    if (to[2] - to[0] + 1) as usize * (to[3] - to[1] + 1) as usize > MOST {
        return Err("한 번에 고치기에는 칸이 너무 많습니다.".into());
    }
    Ok((a, to))
}

impl Book {
    /// 고친 칸을 넣고 되돌릴 준비를 한다. `cells`: [[행, 열, 글]…], `clear`: 비울 자리, `copy`: { sheet, at, to }
    pub fn edit(&mut self, ask: &Value) -> Res<Value> {
        // 시트의 차례는 그사이에 바뀔 수 있어 `key`로도 가리킨다.
        let find = |v: &Value| v["key"].as_str().map_or(Some(v["sheet"].as_u64().unwrap_or(0) as usize), |k| self.sheets.iter().position(|s| s.path == k)).ok_or("시트가 지워졌습니다.");
        let i = find(ask)?;
        let mut ask = ask.clone();
        if ask["copy"].is_object() { ask["copy"]["sheet"] = json!(find(&ask["copy"])?) }
        let ask = &ask;
        let now = ask["now"].as_f64().unwrap_or(0.0);
        self.unsealed()?;
        // 행과 열, 시트를 옮기는 데는 값이 필요 없다.
        if !ask["lines"].is_object() && !ask["tab"].is_object() {
            self.wake(now)?;
        }
        let looks = self.styles.css.len();
        let done = if ask["look"].is_object() {
            self.dress_all(i, ask)
        } else if ask["merge"].is_boolean() {
            self.merge(i, ask)
        } else if ask["size"].is_object() {
            self.sizes(i, &ask["size"])
        } else if ask["lines"].is_object() {
            self.lines(i, &ask["lines"], now)
        } else if ask["tab"].is_object() {
            self.tab(i, &ask["tab"], now)
        } else if ask["sort"].is_object() {
            self.sort(i, &ask["sort"])
        } else {
            self.fill_in(i, ask, now)
        };
        if done.is_err() {
            // 셈하던 값이 파일과 어긋났을 수 있어 다시 읽게 한다.
            self.edit.model = None;
        }
        let mut o = done?;
        if self.styles.css.len() != looks {
            o["css"] = json!(self.styles.css);
            o["fmts"] = json!(self.styles.alike);
        }
        Ok(o)
    }

    fn fill_in(&mut self, i: usize, ask: &Value, now: f64) -> Res<Value> {
        let text = self.text(i)?;
        let puts = if let Some(l) = ask["cells"].as_array() {
            self.typed(i, &text, l, now)?
        } else if ask["copy"].is_object() {
            self.copied(i, &ask["copy"], ask["cut"] == true)?
        } else {
            let a = area(&ask["clear"])?;
            // 열 전체를 골라 지워도 있는 칸만 본다.
            let has = self.within(&text, &a)?;
            has.into_iter().map(|k| (k, Put::new(V::None, None, None))).collect()
        };
        if puts.len() > MOST {
            return Err("한 번에 고치기에는 칸이 너무 많습니다.".into());
        }
        self.change(i, &text, puts)
    }

    /// 되돌릴 것을 쌓는다.
    fn push(&mut self, step: Step) {
        let e = &mut self.edit;
        e.redo.clear();
        if e.saved.is_some_and(|s| s > e.undo.len()) {
            e.saved = None;
        }
        e.undo.push(step);
        if e.undo.len() > STEPS {
            e.undo.remove(0);
            e.saved = e.saved.and_then(|s| s.checked_sub(1));
        }
    }

    /// 칸만이 아니라 파트를 크게 바꾸는 일. `f`가 바꾼 파트를 모두 한 번에 되돌릴 수 있게 하고, 잘못되면 없던 일로 한다.
    fn whole(&mut self, i: usize, at: [u32; 4], f: impl FnOnce(&mut Book) -> Res<()>) -> Res<Value> {
        let was = self.pkg.parts.clone();
        let (undo, redo, saved) = (std::mem::take(&mut self.edit.undo), std::mem::take(&mut self.edit.redo), self.edit.saved);
        let done = f(self);
        (self.edit.undo, self.edit.redo, self.edit.saved) = (undo, redo, saved);
        self.edit.model = None;
        if let Err(e) = done {
            self.pkg.parts = was;
            self.relist()?;
            return Err(e);
        }
        // 스타일은 뒤에 더하기만 하므로 되돌리지 않는다. 다른 되돌리기가 그 번호를 쓴다.
        let skip = self.style_part().map(|s| s.0);
        let parts: Vec<_> = self.pkg.parts.iter().filter(|(k, v)| Some(*k) != skip.as_ref() && was.get(*k) != Some(v)).map(|(k, _)| (k.clone(), was.get(k).map(|t| Packed::new(t)))).collect();
        let list = self.listed(&parts);
        self.push(Step { sheet: i, at, cells: vec![], parts, moved: Value::Null });
        let mut o = self.state(i, at);
        if list { o["book"] = self.relist()? }
        Ok(o)
    }
    /// 시트 말고 다른 파트까지 바뀌었으면 시트와 이름, 메모의 목록도 바뀌었을 수 있다.
    fn listed(&self, parts: &[(String, Option<Packed>)]) -> bool {
        parts.iter().any(|p| !self.sheets.iter().any(|s| s.path == p.0))
    }

    fn unsealed(&self) -> Res<()> {
        if self.edit.sealed { Err("암호가 걸린 파일은 아직 고칠 수 없습니다.".into()) } else { Ok(()) }
    }

    pub fn dirty(&self) -> bool {
        self.edit.saved != Some(self.edit.undo.len())
    }

    fn state(&self, sheet: usize, at: [u32; 4]) -> Value {
        json!({ "sheet": sheet, "at": at, "dirty": self.dirty(), "undo": self.edit.undo.len(), "redo": self.edit.redo.len() })
    }

    fn text(&self, i: usize) -> Res<String> {
        let t = self.pkg.text(&self.sheets.get(i).ok_or("없는 시트입니다.")?.path).ok_or("시트를 읽을 수 없습니다.")?;
        // 우리는 늘 UTF-8로 적는다.
        let head = t.split_once("?>").filter(|h| h.0.starts_with("<?xml") && attr(h.0, "encoding").is_some_and(|e| !e.eq_ignore_ascii_case("utf-8")));
        Ok(head.map(|h| format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>{}", h.1)).unwrap_or(t))
    }

    /// 자리 안에 있는 칸들
    fn within(&self, text: &str, a: &[u32; 4]) -> Res<Vec<Pos>> {
        let mut o = vec![];
        for row in rows(text, body(text)?.ok_or("칸이 없는 시트는 고칠 수 없습니다.")?) {
            let row = row?;
            if row.n > a[2] {
                break;
            }
            if row.n >= a[0] {
                for c in cells(text, row.body) {
                    let c = c?.0;
                    if (a[1]..=a[3]).contains(&c) {
                        o.push((row.n, c));
                    }
                }
            }
        }
        Ok(o)
    }

    // ── 계산할 값과 수식 읽기 ──

    fn value(&self, xml: &str) -> V {
        let Some(t) = tag(xml, 0) else { return V::None };
        let kind = attr(t.attrs, "t").unwrap_or("n");
        if kind == "inlineStr" {
            let is = xml.find("<is").and_then(|a| parse_xml(&xml[a..xml.rfind("</is>")? + 5]).ok());
            return is.map_or(V::None, |i| V::T(rich(&i, &self.theme).plain.into()));
        }
        let raw = xml.find("<v").and_then(|a| {
            let t = tag(xml, a)?;
            xml.get(t.end..xml.rfind("</v>").filter(|_| !t.empty)?)
        });
        match (kind, raw) {
            ("str", raw) => V::T(unescape(&plain(raw.unwrap_or(""))).as_ref().into()),
            (_, None) => V::None,
            // 계산하지 않고 저장한 파일은 값 자리를 비워 둔다.
            (_, Some(v)) if v.trim().is_empty() => V::None,
            ("s", Some(v)) => v.trim().parse::<usize>().ok().and_then(|i| self.strings.get(i)).map_or(V::None, |t| V::T(t.plain.as_str().into())),
            ("b", Some(v)) => V::B(v.trim() == "1" || v.trim() == "true"),
            ("e", Some(v)) => V::E(calc::error(&plain(v.trim())).unwrap_or(calc::VALUE)),
            (_, Some(v)) => v.trim().parse().map_or_else(|_| V::T(plain(v).as_str().into()), V::N),
        }
    }

    /// 칸의 XML을 계산하는 쪽에 알린다.
    fn learn(&self, m: &mut Model, i: usize, k: Pos, xml: Option<&str>) {
        let at = (i, k.0, k.1);
        m.set(at, None, false);
        let Some(xml) = xml else { return m.put(at, V::None) };
        m.put(at, self.value(xml));
        if let Some(f) = formula_of(xml) {
            let text = match f.si.filter(|_| f.text.is_empty()) {
                Some(si) => match self.edit.masters.get(&(i, si)) {
                    Some((r, c, t)) => shift(t, k.0 as i64 - *r as i64, k.1 as i64 - *c as i64),
                    None => return,
                },
                None => f.text,
            };
            // 여러 칸에 걸친 배열 수식과 데이터 표는 계산하지 않는다.
            let many = f.kind == "dataTable" || f.kind == "array" && f.range.is_some_and(|r| r[0] != r[2] || r[1] != r[3]);
            m.set(at, Some(&text), f.kind == "array");
            m.hold(at, many);
        }
    }

    /// 처음 고칠 때 모든 시트의 값과 수식을 읽는다.
    fn wake(&mut self, now: f64) -> Res<()> {
        if let Some(m) = &mut self.edit.model {
            m.now = now;
            return Ok(());
        }
        let mut m = Model::default();
        (m.date1904, m.now) = (self.date1904, now);
        m.sheets = self.sheets.iter().map(|s| s.name.clone()).collect();
        m.names = self.names.iter().filter(|n| !floats(n.1)).map(|(k, v)| (k.clone(), v.clone())).collect();
        let texts = self.survey()?;
        for (i, (text, hidden)) in texts.iter().enumerate() {
            m.hidden.push((hidden.clone(), text.contains("<filterColumn")));
            for r in self.pkg.rels(&self.sheets[i].path).values().filter(|r| r.kind == "table") {
                let Some(t) = self.pkg.xml(&r.target) else { continue };
                let (Some(name), Some(at)) = (t.a("displayName").or(t.a("name")), t.a("ref").and_then(parse_range)) else { continue };
                let cols = t.c("tableColumns").iter().flat_map(|c| c.cs("tableColumn")).map(|c| unescape(c.a("name").unwrap_or("")).into_owned()).collect();
                let table = calc::Table { at: calc::Area(i, at), head: t.num("headerRowCount").unwrap_or(1.0) as u32, foot: t.num("totalsRowCount").unwrap_or(0.0) as u32, cols };
                m.tables.insert(name.to_lowercase(), table);
            }
        }
        for (i, (text, _)) in texts.into_iter().enumerate() {
            let Some(b) = body(&text)? else { continue };
            for row in rows(&text, b) {
                let row = row?;
                for c in cells(&text, row.body) {
                    let (c, a, b) = c?;
                    if !text[a..b].ends_with("/>") {
                        self.learn(&mut m, i, (row.n, c), Some(&text[a..b]));
                    }
                }
            }
        }
        self.edit.model = Some(m);
        Ok(())
    }

    /// 모든 시트의 글과 숨은 행. 나눠 쓰는 수식을 모으고, 빠진 번호를 채운다.
    fn survey(&mut self) -> Res<Vec<(String, BTreeSet<u32>)>> {
        self.edit.masters.clear();
        let mut texts = vec![];
        for i in 0..self.sheets.len() {
            let mut text = self.text(i)?;
            if let Some(t) = numbered(&text)? {
                self.pkg.parts.insert(self.sheets[i].path.clone(), t.clone());
                text = t;
            }
            let (mut hidden, b) = (BTreeSet::new(), body(&text)?);
            for row in b.into_iter().flat_map(|b| rows(&text, b)) {
                let row = row?;
                if is_true(attr(row.tag.attrs, "hidden")) {
                    hidden.insert(row.n);
                }
                // 묶음의 첫 칸은 어디에나 있을 수 있어 먼저 모은다.
                if text[row.body.0..row.body.1].contains("shared") {
                    for c in cells(&text, row.body) {
                        let (c, a, b) = c?;
                        if let Some((f, si)) = formula_of(&text[a..b]).and_then(|f| f.si.map(|si| (f, si))).filter(|f| !f.0.text.is_empty()) {
                            self.edit.masters.insert((i, si), (row.n, c, f.text));
                        }
                    }
                }
            }
            texts.push((text, hidden));
        }
        Ok(texts)
    }

    // ── 넣을 것 만들기 ──

    /// 사람이 적은 글의 뜻을 정한다.
    fn typed(&mut self, i: usize, text: &str, list: &[Value], now: f64) -> Res<BTreeMap<Pos, Put>> {
        let mut want: BTreeMap<Pos, String> = BTreeMap::new();
        for c in list {
            let (Some(r), Some(k), Some(t)) = (c[0].as_u64(), c[1].as_u64(), c[2].as_str()) else { return Err("고칠 칸이 잘못되었습니다.".into()) };
            if r >= MAX_ROW as u64 || k >= MAX_COL as u64 {
                return Err("시트의 끝을 넘어 넣을 수 없습니다.".into());
            }
            if t.encode_utf16().count() > 32_767 {
                return Err("칸 하나에는 32,767자까지만 넣을 수 있습니다.".into());
            }
            want.insert((r as u32, k as u32), t.replace("\r\n", "\n").replace('\r', "\n"));
        }
        let cols = self.col_styles(text)?;
        let mut style: BTreeMap<Pos, u32> = BTreeMap::new();
        patch(text, &want.keys().copied().collect(), &mut |k, old, row| {
            style.insert(k, old.map_or_else(|| row.unwrap_or_else(|| cols(k.1)), style_of));
            old.map(str::to_string)
        })?;
        let mut o = BTreeMap::new();
        for (k, t) in want {
            let s = style[&k];
            let code = self.styles.codes.get(s as usize).unwrap_or(&self.styles.codes[0]);
            let m = self.edit.model.as_ref().expect("wake 뒤에 부른다");
            let keep = |v| Put::new(v, None, Some(s));
            let put = if t.is_empty() {
                keep(V::None)
            } else if let Some(t) = t.strip_prefix('\'') {
                Put { s: Some(self.restyle(s, &[("quotePrefix", "1")])), ..keep(V::T(t.into())) }
            } else if code.src == "@" {
                keep(V::T(t.as_str().into()))
            } else if let Some(f) = t.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
                Put { f: Some(m.accept(f, (i, k.0, k.1))?), ..keep(V::None) }
            } else if matches!(t.to_uppercase().as_str(), "TRUE" | "FALSE") {
                keep(V::B(t.eq_ignore_ascii_case("true")))
            } else if let Some(e) = calc::error(&t) {
                keep(V::E(e))
            } else if let Some((n, shape)) = calc::typed(&t, now) {
                // 백분율 칸에 5를 적으면 5%다.
                let n = if code.percent() && !t.contains('%') && n.abs() >= 1.0 { n / 100.0 } else { n };
                // 형식이 정해진 칸은 그 형식대로 보이면 된다.
                let plain = code.is_general();
                // 1900년보다 앞선 기준으로 센 날을 1904년 기준으로 옮긴다.
                let n = if self.date1904 && n >= 1462.0 && shape.is_some_and(|s| s.contains('d') || s.contains("yyyy")) { n - 1462.0 } else { n };
                Put { s: Some(shape.filter(|_| plain).map_or(s, |c| self.formatted(s, c))), ..keep(V::N(n)) }
            } else {
                // `+A1`은 수식이지만 `- 할 일`은 글이다.
                let f = t.strip_prefix('+').map(|f| f.to_string()).or_else(|| t.starts_with('-').then(|| t.clone()));
                match f.and_then(|f| m.accept(&f, (i, k.0, k.1)).ok()) {
                    Some(f) => Put { f: Some(f), ..keep(V::None) },
                    None => keep(V::T(t.as_str().into())),
                }
            };
            o.insert(k, put);
        }
        Ok(o)
    }

    /// 칸들을 서식과 함께 옮긴다. 받는 자리가 더 넓으면 되풀이해 채운다.
    fn copied(&self, i: usize, ask: &Value, cut: bool) -> Res<BTreeMap<Pos, Put>> {
        let from = ask["sheet"].as_u64().unwrap_or(0) as usize;
        let (a, to) = tiles(ask, cut)?;
        let (h, w) = (a[2] - a[0] + 1, a[3] - a[1] + 1);
        let text = self.text(from)?;
        let (cols, mut src) = (self.col_styles(&text)?, BTreeMap::new());
        patch(&text, &grid(&a).collect(), &mut |k, old, row| {
            src.insert(k, old.map_or_else(|| row.unwrap_or_else(|| cols(k.1)), style_of));
            old.map(str::to_string)
        })?;
        let m = self.edit.model.as_ref().expect("wake 뒤에 부른다");
        let mut o = BTreeMap::new();
        if cut && from == i {
            o.extend(grid(&a).map(|k| (k, Put::new(V::None, None, Some(0)))));
        }
        for k in grid(&to) {
            let p = (a[0] + (k.0 - to[0]) % h, a[1] + (k.1 - to[1]) % w);
            let at = (from, p.0, p.1);
            let (dr, dc) = if cut { (0, 0) } else { (k.0 as i64 - p.0 as i64, k.1 as i64 - p.1 as i64) };
            let f = m.formula(at).map(|f| (shift(f, dr, dc), m.is_array(at)));
            o.insert(k, Put::new(m.get(at).clone(), f, Some(src[&p])));
        }
        Ok(o)
    }

    /// 열마다 정해 둔 서식
    fn col_styles(&self, text: &str) -> Res<impl Fn(u32) -> u32> {
        let x = text.find("<cols").and_then(|a| parse_xml(&text[a..text.find("</cols>")? + 7]).ok()).unwrap_or_default();
        let l: Vec<(u32, u32, u32)> = x.cs("col").filter_map(|c| Some((c.num("min")? as u32, c.num("max")? as u32, c.num("style")? as u32))).collect();
        Ok(move |c: u32| l.iter().find(|s| (s.0..=s.1).contains(&(c + 1))).map_or(0, |s| s.2))
    }

    // ── 서식 ──

    /// 서식 하나에 속성을 더한 새 서식의 번호. 만들 수 없으면 원래 번호를 돌려준다.
    fn restyle(&mut self, s: u32, set: &[(&str, &str)]) -> u32 {
        self.new_style(s, set).unwrap_or(s)
    }

    fn style_part(&self) -> Option<(String, String)> {
        let path = rel_of(&self.pkg.rels(&self.pkg.main_part()?), "styles")?.to_string();
        let text = self.pkg.text(&path)?;
        Some((path, text))
    }

    fn set_styles(&mut self, path: String, text: String) -> Option<()> {
        self.styles = Styles::load(parse_xml(&text).ok()?, &self.theme, &Size::default());
        self.pkg.parts.insert(path, text);
        Some(())
    }

    /// 표시 형식의 번호. 없으면 만든다.
    fn code_id(&mut self, code: &str) -> Option<String> {
        // 보통 날짜는 나라마다 다르게 보이는 기본 형식(14번)으로 적는다.
        let known = ["0", "0.00", "#,##0", "#,##0.00", "0%", "0.00%", "0.00E+00", "yyyy-mm-dd", "h:mm AM/PM", "h:mm:ss AM/PM", "h:mm", "h:mm:ss", "yyyy-mm-dd h:mm", "[h]:mm:ss", "@"];
        let ids = ["1", "2", "3", "4", "9", "10", "11", "14", "18", "19", "20", "21", "22", "46", "49"];
        if code == "General" { return Some("0".into()) }
        known.iter().position(|k| *k == code).map(|i| ids[i].to_string()).or_else(|| self.new_code(code))
    }

    /// 표시 형식만 바꾼 서식
    fn formatted(&mut self, s: u32, code: &str) -> u32 {
        self.code_id(code).map_or(s, |id| self.restyle(s, &[("numFmtId", &id), ("applyNumberFormat", "1")]))
    }

    fn new_code(&mut self, code: &str) -> Option<String> {
        let (path, text) = self.style_part()?;
        let root = tag(&text, text.find("<styleSheet")?)?.end;
        let mut next = 164;
        let mut i = text.find("<numFmts").unwrap_or(text.len());
        let list = i;
        while let Some(n) = text[i..].find("<numFmt ") {
            let t = tag(&text, i + n)?;
            let id = attr(t.attrs, "numFmtId")?;
            if plain(attr(t.attrs, "formatCode")?) == code {
                return Some(id.into());
            }
            next = next.max(id.parse::<u32>().ok()? + 1);
            i = t.end;
        }
        let new = format!("<numFmt numFmtId=\"{next}\" formatCode=\"{}\"/>", esc(code));
        let text = match text[list..].find("</numFmts>") {
            Some(n) => {
                let t = tag(&text, list)?;
                let count = attr(t.attrs, "count").and_then(|c| c.parse::<u32>().ok()).unwrap_or(0) + 1;
                [&text[..list], &with_attr(&text[list..t.end], "count", &count.to_string()), &text[t.end..list + n], &new, &text[list + n..]].concat()
            }
            None => [&text[..root], "<numFmts count=\"1\">", &new, "</numFmts>", &text[root..]].concat(),
        };
        self.set_styles(path, text)?;
        Some(next.to_string())
    }

    // ── 넣기 ──

    /// 고쳐도 되는 칸인지 본다.
    fn allowed(&self, i: usize, text: &str, puts: &BTreeMap<Pos, Put>) -> Res<()> {
        let (a, b) = body(text)?.ok_or("칸이 없는 시트는 고칠 수 없습니다.")?;
        let x = parse_xml(&[&text[..a], &text[b..]].concat())?;
        let hit = |g: &[u32; 4]| puts.keys().any(|k| (g[0]..=g[2]).contains(&k.0) && (g[1]..=g[3]).contains(&k.1));
        if x.c("sheetProtection").is_some_and(|p| is_true(p.a("sheet"))) {
            let mut locked = false;
            patch(text, &puts.keys().copied().collect(), &mut |_, old, row| {
                locked |= !self.styles.open.get(old.map_or(row.unwrap_or(0), style_of) as usize).copied().unwrap_or(false);
                old.map(str::to_string)
            })?;
            if locked {
                return Err("보호된 시트입니다. Excel에서 보호를 풀어야 고칠 수 있습니다.".into());
            }
        }
        for g in x.c("mergeCells").iter().flat_map(|m| m.cs("mergeCell")).filter_map(|m| parse_range(m.a("ref")?)).filter(hit) {
            if grid(&g).skip(1).any(|k| puts.get(&k).is_some_and(|p| p.v != V::None || p.f.is_some())) {
                return Err("합친 칸이 있어 넣을 수 없습니다.".into());
            }
        }
        let m = self.edit.model.as_ref().expect("wake 뒤에 부른다");
        for t in m.tables.values().filter(|t| t.at.0 == i) {
            let [r0, c0, r1, c1] = t.at.1;
            // 표의 제목은 표 정의에도 적혀 있어 칸만 고치면 Excel이 파일이 손상되었다고 한다.
            if t.head > 0 && hit(&[r0, c0, r0 + t.head - 1, c1]) || t.foot > 0 && hit(&[r1 + 1 - t.foot, c0, r1, c1]) {
                return Err("표의 제목과 요약 칸은 아직 고칠 수 없습니다.".into());
            }
        }
        if text[a..b].contains("\"array\"") || text[a..b].contains("\"dataTable\"") {
            for row in rows(text, (a, b)) {
                for c in cells(text, row?.body) {
                    let (_, a, b) = c?;
                    let Some((f, g)) = formula_of(&text[a..b]).and_then(|f| f.range.map(|g| (f, g))) else { continue };
                    if matches!(f.kind.as_str(), "array" | "dataTable") && hit(&g) && !grid(&g).all(|k| puts.contains_key(&k)) {
                        return Err("여러 칸에 걸친 배열 수식은 일부만 고칠 수 없습니다.".into());
                    }
                }
            }
        }
        Ok(())
    }

    /// 묶음 수식의 첫 칸을 고치면 나머지 칸은 제 수식을 따로 가져야 한다: 그런 칸들
    fn orphans(&self, i: usize, text: &str, puts: &BTreeMap<Pos, Put>) -> Res<BTreeSet<Pos>> {
        let gone: BTreeSet<u32> = self.edit.masters.iter().filter(|(k, m)| k.0 == i && puts.contains_key(&(m.0, m.1))).map(|m| m.0 .1).collect();
        let mut o = BTreeSet::new();
        if gone.is_empty() {
            return Ok(o);
        }
        for row in rows(text, body(text)?.ok_or(ODD)?) {
            let row = row?;
            for c in cells(text, row.body) {
                let (c, a, b) = c?;
                if formula_of(&text[a..b]).and_then(|f| f.si).is_some_and(|si| gone.contains(&si)) && !puts.contains_key(&(row.n, c)) {
                    o.insert((row.n, c));
                }
            }
        }
        Ok(o)
    }

    fn change(&mut self, i: usize, text: &str, puts: BTreeMap<Pos, Put>) -> Res<Value> {
        self.allowed(i, text, &puts)?;
        let Some(at) = puts.keys().map(|k| [k.0, k.1, k.0, k.1]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]) else {
            return Ok(self.state(i, [0; 4]));
        };
        let free = self.orphans(i, text, &puts)?;
        let mut m = self.edit.model.take().expect("wake 뒤에 부른다");
        for (k, p) in &puts {
            let at = (i, k.0, k.1);
            m.set(at, None, false);
            m.put(at, p.v.clone());
            if let Some((f, array)) = &p.f {
                m.set(at, Some(f), *array);
            }
        }
        let done = m.recalc(&puts.keys().map(|k| (i, k.0, k.1)).collect::<Vec<_>>());
        let mut keys: BTreeMap<usize, BTreeSet<Pos>> = BTreeMap::new();
        keys.entry(i).or_default().extend(puts.keys().chain(&free));
        for c in &done.changed {
            keys.entry(c.0).or_default().insert((c.1, c.2));
        }
        let (mut new, mut old) = (vec![], vec![]);
        for (s, set) in keys {
            let other;
            let text = if s == i { text } else { other = self.text(s)?; &other };
            let cols = self.col_styles(text)?;
            let (t, was) = patch(text, &set, &mut |k, old, row| {
                let v = m.get((s, k.0, k.1));
                let put = puts.get(&k).filter(|_| s == i);
                let style = put.and_then(|p| p.s).unwrap_or_else(|| old.map_or_else(|| row.unwrap_or_else(|| cols(k.1)), style_of));
                if let Some(p) = put {
                    if let Some(x) = p.xml.as_ref().filter(|_| *v == p.v) {
                        return Some(x.clone());
                    }
                    return cell_xml(k, style, "", v, &p.f.as_ref().map(|f| formula_xml(&f.0, f.1, k)).unwrap_or_default());
                }
                let raw = old.unwrap_or("");
                // 칸의 다른 속성 가운데 동적 배열 표시만 뜻이 있다.
                let cm = tag(raw, 0).and_then(|t| attr(t.attrs, "cm")).map(|c| format!(" cm=\"{c}\"")).unwrap_or_default();
                let f = if s == i && free.contains(&k) {
                    m.formula((s, k.0, k.1)).map(|f| formula_xml(f, false, k)).unwrap_or_default()
                } else {
                    formula_at(raw).map(|(a, b)| raw[a..b].to_string()).unwrap_or_default()
                };
                cell_xml(k, style, &cm, v, &f)
            })?;
            new.push((self.sheets[s].path.clone(), t));
            old.push((s, was));
        }
        self.pkg.parts.extend(new);
        self.edit.model = Some(m);
        self.push(Step { sheet: i, at, cells: old, parts: vec![], moved: Value::Null });
        let mut o = self.state(i, at);
        if let Some((_, why)) = done.left.first() {
            o["left"] = json!([done.left.len(), why]);
        }
        if let Some(l) = done.loops.first() {
            o["loop"] = json!(name(l.1, l.2));
        }
        Ok(o)
    }

    /// 되돌리거나 다시 한다.
    pub fn turn(&mut self, again: bool) -> Res<Value> {
        let from = if again { &mut self.edit.redo } else { &mut self.edit.undo };
        let Some(step) = from.pop() else { return Err(if again { "다시 할 것이 없습니다." } else { "되돌릴 것이 없습니다." }.into()) };
        let (mut new, mut old) = (vec![], vec![]);
        for (s, l) in &step.cells {
            let mut it = l.iter();
            let (t, was) = patch(&self.text(*s)?, &l.iter().map(|c| c.0).collect(), &mut |_, _, _| it.next().and_then(|c| c.1.clone()))?;
            new.push((self.sheets[*s].path.clone(), t));
            old.push((*s, was));
        }
        self.pkg.parts.extend(new);
        if let Some(mut m) = self.edit.model.take() {
            for (s, l) in &step.cells {
                for (k, xml) in l {
                    self.learn(&mut m, *s, *k, xml.as_deref());
                }
            }
            self.edit.model = Some(m);
        }
        let mut parts = vec![];
        for (path, text) in &step.parts {
            let new = text.as_ref().map(Packed::text).transpose()?;
            let was = match new { Some(t) => self.pkg.parts.insert(path.clone(), t), None => self.pkg.parts.remove(path) };
            parts.push((path.clone(), was.map(|t| Packed::new(&t))));
        }
        if !parts.is_empty() {
            self.edit.model = None;
        }
        let list = self.listed(&parts);
        let to = if again { &mut self.edit.undo } else { &mut self.edit.redo };
        to.push(Step { cells: old, parts, moved: step.moved.clone(), ..step });
        let mut o = self.state(step.sheet, step.at);
        if let [axis, del, runs] = &step.moved.as_array().map_or(&[][..], |m| m) { o["moved"] = json!([axis, if again { *del == true } else { *del != true }, runs]) }
        if list { o["book"] = self.relist()? }
        Ok(o)
    }

    // ── 저장 ──

    /// 고친 것을 담은 새 파일의 바이트
    pub fn bytes(&self) -> Res<Vec<u8>> {
        self.unsealed()?;
        let (mut new, mut drop) = (HashMap::new(), vec![]);
        if !self.pkg.parts.is_empty() {
            let main = self.pkg.main_part().ok_or(ODD)?;
            // 계산 차례를 적은 파트는 없으면 엑셀이 다시 만든다. 고친 수식과 어긋나면 파일이 손상되었다고 한다.
            if let Some(chain) = rel_of(&self.pkg.rels(&main), "calcChain") {
                for (path, mark) in [(rels_path(&main), "/calcChain\""), ("[Content_Types].xml".into(), "calcChain.xml\"")] {
                    let t = self.pkg.text(&path).ok_or(ODD)?;
                    let at = t.find(mark).ok_or(ODD)?;
                    let from = t[..at].rfind('<').ok_or(ODD)?;
                    new.insert(path, [&t[..from], &t[tag(&t, from).filter(|t| t.empty).ok_or(ODD)?.end..]].concat());
                }
                drop.push(chain.to_string());
            }
        }
        if !self.pkg.parts.is_empty() && self.edit.model.as_ref().is_none_or(Model::any) {
            let main = self.pkg.main_part().ok_or(ODD)?;
            // 엑셀이 열 때 모두 다시 계산하게 한다.
            let t = self.pkg.text(&main).ok_or(ODD)?;
            let set = |a: usize| tag(&t, a).map(|e| [&t[..a], &with_attr(&t[a..e.end], "fullCalcOnLoad", "1"), &t[e.end..]].concat());
            let add = || ["</definedNames>", "</externalReferences>", "</functionGroups>", "</sheets>"].iter().find_map(|m| t.find(m).map(|i| i + m.len())).map(|i| [&t[..i], "<calcPr fullCalcOnLoad=\"1\"/>", &t[i..]].concat());
            if let Some(t) = t.find("<calcPr").map_or_else(add, set) {
                new.insert(main, t);
            }
        }
        let out = self.pkg.pack(&new, &drop)?;
        // 쓰기 전에 다시 열어 본다. 망가진 파일로 원본을 덮지 않는다.
        let again = Package::open(0, out.clone())?;
        for path in self.pkg.parts.iter().filter(|p| !p.1.is_empty()).map(|p| p.0).chain(new.keys()) {
            let t = again.text(path).ok_or("만든 파일을 다시 읽지 못해 저장하지 않았습니다.")?;
            let mut rd = quick_xml::Reader::from_str(&t);
            loop {
                match rd.read_event() {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => return Err(format!("만든 파일에 잘못이 있어 저장하지 않았습니다: {e}")),
                }
            }
        }
        Ok(out)
    }

    pub fn saved(&mut self) {
        self.edit.saved = Some(self.edit.undo.len());
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{book, read};
    use super::*;

    const STYLES: &str = r#"<styleSheet><fonts><font/></fonts><fills><fill/></fills><borders><border/></borders><cellXfs count="4"><xf numFmtId="0" fontId="0"/><xf numFmtId="9"/><xf numFmtId="49"><protection locked="0"/></xf><xf numFmtId="3"/></cellXfs></styleSheet>"#;

    fn put(b: &mut Book, cells: Value) -> Res<Value> {
        b.edit(&json!({ "sheet": 0, "now": 46_384.5, "cells": cells }))
    }
    fn xml(b: &Book) -> String {
        b.pkg.text("s.xml").unwrap()
    }

    #[test]
    fn only_the_edited_cells_change() {
        let sheet = r#"<x:odd a="1>2"/><dimension ref="B2:C4"/><cols><col min="4" max="4" width="9" style="3"/></cols><sheetData><row r="2" spans="2:3" ht="20"><c r="B2" s="1"><v>0.5</v></c><c r="C2"><f>B2*2</f><v>1</v></c></row><!--no--><row r="4" s="3" customFormat="1"/></sheetData><tail>끝</tail>"#;
        let mut b = book(&sheet.replace("<!--no-->", ""), &[("st.xml", STYLES)]);
        let was = xml(&b);
        put(&mut b, json!([[1, 1, "25"], [0, 0, "가 & <나>"], [2, 3, "7"], [3, 0, "1"], [5, 5, "TRUE"]])).unwrap();
        let want = r#"<x:odd a="1>2"/><dimension ref="A1:F6"/><cols><col min="4" max="4" width="9" style="3"/></cols><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t xml:space="preserve">가 &amp; &lt;나&gt;</t></is></c></row><row r="2"  ht="20"><c r="B2" s="1"><v>0.25</v></c><c r="C2"><f>B2*2</f><v>0.5</v></c></row><row r="3"><c r="D3" s="3"><v>7</v></c></row><row r="4" s="3" customFormat="1"><c r="A4" s="3"><v>1</v></c></row><row r="6"><c r="F6" t="b"><v>1</v></c></row></sheetData><tail>끝</tail>"#;
        assert_eq!(xml(&b), format!("<worksheet>{want}</worksheet>"));
        assert!(b.dirty());
        b.turn(false).unwrap();
        // 새로 생겼던 행은 빈 채로 남는다.
        let bare = xml(&b).replace("<row r=\"1\"></row>", "").replace("<row r=\"3\"></row>", "").replace("<row r=\"6\"></row>", "");
        assert_eq!(bare.split_once("<sheetData>").unwrap().1, was.split_once("<sheetData>").unwrap().1.replace(" spans=\"2:3\"", " ").replace("customFormat=\"1\"/>", "customFormat=\"1\"></row>"));
        assert!(!b.dirty());
        b.turn(true).unwrap();
        assert_eq!(xml(&b), format!("<worksheet>{want}</worksheet>"));
        // 되돌린 값으로 다시 계산한다.
        b.turn(false).unwrap();
        put(&mut b, json!([[0, 5, "=C2+1"]])).unwrap();
        assert_eq!(read(&b).1["F1"][2], "2");
        assert!(b.turn(true).is_err());
    }

    #[test]
    fn filled_down_formulas_come_apart() {
        let sheet = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">A1*10</f><v>10</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>20</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><f t="shared" si="0"/><v>30</v></c></row></sheetData>"#;
        let mut b = book(sheet, &[]);
        // 첫 칸이 아닌 칸은 묶음에 그대로 있다.
        put(&mut b, json!([[1, 0, "5"]])).unwrap();
        assert!(xml(&b).contains(r#"<c r="B2"><f t="shared" si="0"/><v>50</v></c>"#));
        let was = xml(&b);
        put(&mut b, json!([[0, 1, "x"]])).unwrap();
        assert!(!xml(&b).contains("shared"));
        assert!(xml(&b).contains(r#"<c r="B3"><f>A3*10</f><v>30</v></c>"#));
        b.turn(false).unwrap();
        assert_eq!(xml(&b), was);
        put(&mut b, json!([[2, 0, "4"]])).unwrap();
        assert_eq!(read(&b).1["B3"][2], "40");
    }

    #[test]
    fn what_typed_text_means() {
        let mut b = book("<sheetData><row><c><v>1</v></c><c s=\"2\"/><c s=\"1\"/></row></sheetData>", &[("st.xml", STYLES)]);
        let r = put(&mut b, json!([[0, 1, "007"], [0, 2, "5"], [0, 3, "1,234"], [0, 4, "2026-12-28"], [0, 5, "'12"], [0, 6, "- 할 일"], [0, 7, "+A1+1"], [0, 8, "1/2"], [1, 0, "=ifs(a1=1,\"예\",TRUE,\"b\")"]])).unwrap();
        // 번호가 없던 칸도 제자리에 있다.
        let c = read(&b).1;
        let show = |n: &str| c[n][2].as_str().unwrap().to_string();
        assert_eq!(["A1", "B1", "C1", "D1", "E1", "F1", "G1", "H1", "I1", "A2"].map(show), ["1", "007", "5%", "1,234", "2026-12-28", "12", "- 할 일", "2", "1월 2일", "예"]);
        assert!(xml(&b).contains("_xlfn.IFS(A1=1,&quot;예&quot;,TRUE,&quot;b&quot;)"));
        assert_eq!(r["css"].as_array().unwrap().len(), b.styles.css.len());
        // 같은 형식은 다시 만들지 않는다.
        let n = b.styles.css.len();
        put(&mut b, json!([[0, 9, "4,321"], [0, 10, "3/4"]])).unwrap();
        assert_eq!(b.styles.css.len(), n);
        assert!(put(&mut b, json!([[0, 0, "=SUM("]])).is_err());
        assert!(put(&mut b, json!([[0, 0, "=없는이름+1"]])).is_err());
        assert_eq!(read(&b).1["A1"][2], "1");
    }

    #[test]
    fn copies_and_cuts() {
        let mut b = book(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><f>A1*2</f><v>2</v></c></row><row r="2"><c r="A2"><v>5</v></c></row></sheetData>"#, &[("st.xml", STYLES)]);
        let ask = |to: Value, cut: bool| json!({ "sheet": 0, "copy": { "sheet": 0, "at": [0, 1, 0, 1], "to": to }, "cut": cut });
        b.edit(&ask(json!([1, 1, 2, 1]), false)).unwrap();
        assert!(xml(&b).contains(r#"<c r="B2" s="1"><f>A2*2</f><v>10</v></c>"#) && xml(&b).contains(r#"<c r="B3" s="1"><f>A3*2</f><v>0</v></c>"#));
        b.edit(&ask(json!([4, 4, 4, 4]), true)).unwrap();
        assert!(xml(&b).contains(r#"<c r="E5" s="1"><f>A1*2</f><v>2</v></c>"#) && !xml(&b).contains("\"B1\""));
        b.edit(&json!({ "sheet": 0, "clear": [0, 0, 1_048_575, 16_383] })).unwrap();
        assert!(!xml(&b).contains("<v>"));
    }

    #[test]
    fn cells_that_must_not_change() {
        let mut b = book(r#"<sheetData><row r="1"><c r="A1"><f t="array" ref="A1:A2">B1:B2</f><v>1</v></c></row><row r="2"><c r="A2"><v>1</v></c></row></sheetData><mergeCells><mergeCell ref="C1:D2"/></mergeCells>"#, &[]);
        assert!(put(&mut b, json!([[1, 0, "3"]])).unwrap_err().contains("배열"));
        assert!(put(&mut b, json!([[1, 3, "3"]])).unwrap_err().contains("합친"));
        put(&mut b, json!([[0, 2, "3"]])).unwrap();
        put(&mut b, json!([[0, 0, ""], [1, 0, ""]])).unwrap();
        let mut b = book(r#"<sheetData/><sheetProtection sheet="1"/>"#, &[("st.xml", STYLES)]);
        assert!(put(&mut b, json!([[0, 0, "3"]])).unwrap_err().contains("보호"));
        let mut b = book(r#"<sheetData/>"#, &[]);
        b.edit.sealed = true;
        assert!(put(&mut b, json!([[0, 0, "3"]])).unwrap_err().contains("암호"));
        let mut b = book(r#"<sheetData><row r="3"/><row r="2"/></sheetData>"#, &[]);
        assert!(put(&mut b, json!([[0, 0, "3"]])).is_err());
        assert!(!b.dirty());
    }

    #[test]
    fn the_new_file() {
        let more = [("[Content_Types].xml", r#"<Types><Override PartName="/calcChain.xml" ContentType="c"/><Default Extension="xml" ContentType="x"/></Types>"#), ("calcChain.xml", "<calcChain/>"), ("odd.bin", "그대로")];
        let mut b = book(r#"<sheetData><row r="1"><c r="A1"><f>1+1</f><v>2</v></c></row></sheetData>"#, &more);
        // 도우미가 만든 관계에는 계산 차례가 없다.
        let rels = b.pkg.text("_rels/b.xml.rels").unwrap().replace("</R>", r#"<Relationship Id="c" Type="x/calcChain" Target="calcChain.xml"/></R>"#);
        b.pkg.parts.insert("_rels/b.xml.rels".into(), rels);
        put(&mut b, json!([[0, 1, "=A1*3"]])).unwrap();
        let new = Package::open(2, b.bytes().unwrap()).unwrap();
        assert!(new.read("calcChain.xml").is_none());
        assert!(!new.text("[Content_Types].xml").unwrap().contains("calcChain") && !new.text("_rels/b.xml.rels").unwrap().contains("calcChain"));
        assert_eq!(new.text("odd.bin").unwrap(), "그대로");
        assert!(new.text("b.xml").unwrap().contains(r#"</definedNames><calcPr fullCalcOnLoad="1"/>"#));
        assert_eq!(read(&Book::open(new).unwrap().0).1["B1"][2], "6");
        b.saved();
        assert!(!b.dirty());
        b.turn(false).unwrap();
        assert!(b.dirty());
    }
}
