//! 본문의 레코드와, `hwpx`의 고치기가 다룰 수 있는 XML 사이를 옮긴다.
//! 레코드마다 원문을 `d`에 적어 두므로 손대지 않은 것은 그대로 돌아온다. 뜻이 있는 값은 따로 적고, 되돌릴 때 원문에 덮어쓴다.

use super::*;
use crate::ooxml::esc;
use crate::raw::{letters, plain, Node, ODD};
use std::fmt::Write;

const PEN: u32 = 2 << 24;
pub(super) const NEWER: &str = "옛 형식(.hwp)에서는 할 수 없습니다. 한글에서 .hwpx로 저장하면 할 수 있습니다.";

/// 되돌려 적을 때 알아야 할 것
#[derive(Default)]
pub(super) struct Kin {
    pub ver: u32,
    /// 그림의 이름 → 그림 번호
    pub pics: HashMap<String, u16>,
}

pub(super) fn hex(b: &[u8]) -> String {
    b.iter().fold(String::with_capacity(b.len() * 2), |mut o, b| { let _ = write!(o, "{b:02x}"); o })
}
pub(super) fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks_exact(2).filter_map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect()
}
pub(super) fn raw(n: &Node, name: &str) -> Option<Vec<u8>> { n.a(name).map(|d| unhex(&d)) }
pub(super) fn num(n: &Node, name: &str) -> Option<f64> { n.a(name)?.parse().ok() }
/// `at`에 값을 덮어쓴다. 짧은 레코드에는 없는 자리일 수 있다.
pub(super) fn put(d: &mut [u8], at: usize, v: &[u8]) { if let Some(s) = d.get_mut(at..at + v.len()) { s.copy_from_slice(v) } }
fn int(v: Option<f64>) -> Option<[u8; 4]> { v.map(|v| (v.round() as i64 as u32).to_le_bytes()) }
fn u16_at(d: &[u8], at: usize) -> u16 { Cur(d.get(at..).unwrap_or(&[])).u16() }
fn u32_at(d: &[u8], at: usize) -> u32 { Cur(d.get(at..).unwrap_or(&[])).u32() }

pub(super) fn push(out: &mut Vec<u8>, tag: u16, level: u16, data: &[u8]) {
    let n = data.len() as u32;
    out.extend((tag as u32 | (level as u32) << 10 | n.min(0xfff) << 20).to_le_bytes());
    if n >= 0xfff { out.extend(n.to_le_bytes()) }
    out.extend(data);
}

/// 컨트롤마다의 (제어 글자, 요소 이름, 글 사이에서 자리를 차지하는지)
fn kind(id: &[u8; 4]) -> (u16, &'static str, bool) {
    match id {
        b"secd" => (2, "secPr", false),
        b"cold" => (2, "colPr", false),
        b"head" => (16, "header", false),
        b"foot" => (16, "footer", false),
        b"fn  " => (17, "footNote", true),
        b"en  " => (17, "endNote", true),
        b"atno" => (18, "autoNum", true),
        b"nwno" | b"pgct" => (21, "newNum", false),
        b"pghd" => (21, "pageHiding", false),
        b"pgnp" => (21, "pageNum", false),
        b"bokm" => (22, "bookmark", false),
        b"tcmt" => (15, "hiddenComment", true),
        b"tdut" => (23, "dutmal", true),
        b"tcps" => (23, "compose", true),
        b"tbl " => (11, "tbl", true),
        b"gso " => (11, "obj", true),
        b"eqed" => (11, "equation", true),
        b"form" => (11, "form", true),
        [b'%', ..] => (3, "fieldBegin", true),
        _ => (0, "unknown", false),
    }
}
pub(super) fn takes(id: &[u8; 4]) -> bool { kind(id).2 }
fn id_of(d: &[u8]) -> [u8; 4] { let mut id = Cur(d).get::<4>(); id.reverse(); id }
fn units_of(code: u16, id: &[u8]) -> [u16; 8] {
    let c = |i: usize| u16_at(id, i);
    [code, c(0), c(2), 0, 0, 0, 0, code]
}
fn wide(u: u16) -> bool { matches!(u, 1..=9 | 11 | 12 | 14..=23) }

// ───────────── 레코드 → XML ─────────────

pub(super) fn xml(list: &[Rec]) -> String {
    let mut o = String::from("<sec xmlns:hc=\"http://www.hancom.co.kr/hwpml/2011/core\">");
    nest(list, &mut o);
    o + "</sec>"
}

fn nest(list: &[Rec], o: &mut String) { for (r, kids) in split(list) { one(r, kids, o) } }

fn one(r: &Rec, kids: &[Rec], o: &mut String) {
    match r.tag {
        PARA => return para(r, kids, o),
        PAGE => {
            let v = |i: usize| u32_at(r.data, i * 4) as i32;
            let _ = write!(o, "<pagePr d=\"{}\" width=\"{}\" height=\"{}\" landscape=\"{}\"><margin left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"{}\" footer=\"{}\" gutter=\"{}\"/>",
                hex(r.data), v(0), v(1), if v(9) & 1 != 0 { "NARROWLY" } else { "WIDELY" }, v(2), v(3), v(4), v(5), v(6), v(7), v(8));
            nest(kids, o);
            *o += "</pagePr>";
        }
        _ => {
            let _ = write!(o, "<o t=\"{}\" d=\"{}\"", r.tag, hex(r.data));
            if kids.is_empty() { return *o += "/>" }
            o.push('>');
            nest(kids, o);
            *o += "</o>";
        }
    }
}

/// 글과 그 사이의 표시를 적는 동안 열려 있는 요소
struct Pen<'a> { o: &'a mut String, run: bool, t: bool }

impl Pen<'_> {
    fn text(&mut self) -> &mut String {
        if !std::mem::replace(&mut self.t, true) { *self.o += "<t>" }
        self.o
    }
    fn end(&mut self) -> &mut String {
        if std::mem::take(&mut self.t) { *self.o += "</t>" }
        self.o
    }
    fn run(&mut self, id: u32) {
        self.shut();
        let _ = write!(self.o, "<run charPrIDRef=\"{id}\">");
        self.run = true;
    }
    fn shut(&mut self) {
        self.end();
        if std::mem::take(&mut self.run) { *self.o += "</run>" }
    }
}

fn para(r: &Rec, kids: &[Rec], o: &mut String) {
    let d = r.data;
    let brk = d.get(11).copied().unwrap_or(0);
    let _ = write!(o, "<p h=\"{}\" id=\"{}\" paraPrIDRef=\"{}\" styleIDRef=\"{}\" pageBreak=\"{}\" columnBreak=\"{}\">", hex(d), u32_at(d, 18), u16_at(d, 8), d.get(10).copied().unwrap_or(0), brk >> 2 & 1, brk >> 3 & 1);
    let (mut text, mut runs, mut marks, mut lines): (&[u8], &[u8], &[u8], Option<&[u8]>) = (&[], &[], &[], None);
    let (mut ctrls, mut rest) = (vec![], vec![]);
    for (k, sub) in split(kids) {
        match k.tag {
            TEXT => text = k.data,
            RUNS => runs = k.data,
            RANGES => marks = k.data,
            LINES => lines = Some(k.data),
            CTRL => ctrls.push((k, sub)),
            _ => rest.push((k, sub)),
        }
    }
    let mut text: Vec<u16> = units(text).collect();
    if text.last() == Some(&13) { text.pop(); }
    let mut runs = runs.chunks_exact(8).map(|b| (u32_at(b, 0) as usize, u32_at(b, 4))).peekable();
    // (시작, 끝, 표시). shortcut: 한 문단에 천 개까지. 넘으면 원문과 달라져 고치지 않는다.
    let marks: Vec<(usize, usize, u32)> = marks.chunks_exact(12).map(|b| (u32_at(b, 0) as usize, u32_at(b, 4) as usize, u32_at(b, 8))).take(1000).collect();
    let mut ctrls = ctrls.into_iter();
    let mut p = Pen { o, run: false, t: false };
    if runs.peek().is_none() { p.run(0) }
    let (mut i, mut word): (usize, Vec<u16>) = (0, vec![]);
    loop {
        let last = i >= text.len();
        let edge = runs.peek().is_some_and(|r| r.0 <= i || last) || marks.iter().any(|m| m.0 == i || m.1 == i || last && m.1 > i);
        if (edge || last || text[i] < 32) && !word.is_empty() {
            *p.text() += &esc(&String::from_utf16_lossy(&word));
            word.clear();
        }
        if edge {
            for m in marks.iter().rev().filter(|m| m.0 < i && (m.1 == i || last && m.1 > i)) {
                let past = if m.1 > i { format!(" e=\"{}\"", m.1 - i) } else { String::new() };
                let _ = write!(p.text(), "<{}End{past}/>", if m.2 >> 24 == 2 { "markpen" } else { "range" });
            }
            while let Some(r) = runs.next_if(|r| r.0 <= i || last) { p.run(r.1) }
            for m in marks.iter().filter(|m| m.0 == i) {
                let _ = if m.2 >> 24 == 2 { write!(p.text(), "<markpenBegin color=\"#{:06X}\"/>", rgb(m.2)) } else { write!(p.text(), "<rangeBegin v=\"{}\"/>", m.2) };
            }
        }
        if last { break }
        let u = text[i];
        if u >= 32 {
            word.push(u);
            i += 1;
            continue;
        }
        let n = if wide(u) { 8 } else { 1 };
        let mut all = [0u16; 8];
        for (a, b) in all.iter_mut().zip(&text[i..(i + n).min(text.len())]) { *a = *b }
        i += n;
        let bytes = || hex(&all.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>());
        let _ = match u {
            9 => write!(p.text(), "<tab d=\"{}\"/>", bytes()),
            10 => write!(p.text(), "<lineBreak/>"),
            24 => write!(p.text(), "<hyphen/>"),
            30 => write!(p.text(), "<nbSpace/>"),
            31 => write!(p.text(), "<fwSpace/>"),
            4 => write!(p.end(), "<ctrl><fieldEnd u=\"{}\"/></ctrl>", bytes()),
            5..=8 | 19 | 20 => write!(p.end(), "<ctrl><inline u=\"{}\"/></ctrl>", bytes()),
            _ if !wide(u) => write!(p.text(), "<c u=\"{u}\"/>"),
            _ => match ctrls.next() {
                None => write!(p.end(), "<ctrl><inline u=\"{}\"/></ctrl>", bytes()),
                Some((r, kids)) => {
                    let code = kind(&id_of(r.data)).0;
                    let odd = if all == units_of(code, r.data) { String::new() } else { format!(" u=\"{}\"", bytes()) };
                    ctrl(r, kids, &odd, p.end());
                    Ok(())
                }
            },
        };
    }
    p.shut();
    if let Some(l) = lines { let _ = write!(o, "<linesegarray d=\"{}\"/>", hex(l)); }
    for (r, kids) in ctrls.chain(rest) { one(r, kids, o) }
    *o += "</p>";
}

fn ctrl(r: &Rec, kids: &[Rec], odd: &str, o: &mut String) {
    let (d, id) = (r.data, id_of(r.data));
    let (_, name, seat) = kind(&id);
    let done = match &id {
        b"tbl " => table(r, kids, odd, o),
        b"gso " => picture(r, kids, odd, o),
        _ => None,
    };
    if done.is_some() { return }
    let bare = matches!(name, "secPr" | "tbl" | "obj" | "equation" | "form" | "dutmal" | "compose");
    if !bare { *o += "<ctrl>" }
    let _ = write!(o, "<{name}{odd} d=\"{}\"", hex(d));
    let _ = match name {
        "fieldBegin" => {
            let n = u16_at(d, 9) as usize;
            write!(o, " id=\"{}\" type=\"{}\"", u32_at(d, 11 + n * 2), match &id { b"%hlk" => "HYPERLINK", b"%%me" => "MEMO", _ => "OTHER" })
        }
        "header" | "footer" => write!(o, " applyPageType=\"{}\"", ["BOTH", "EVEN", "ODD", "BOTH"][(u32_at(d, 4) & 3) as usize]),
        "colPr" => {
            let a = u16_at(d, 4);
            write!(o, " colCount=\"{}\" sameGap=\"{}\"", (a >> 2 & 255).max(1), if a & 1 << 12 != 0 { u16_at(d, 6) } else { 0 })
        }
        _ => Ok(()),
    };
    o.push('>');
    nest(kids, o);
    let _ = write!(o, "</{name}>");
    if !bare { *o += "</ctrl>" }
    debug_assert!(seat == (bare && name != "secPr" || matches!(name, "fieldBegin" | "footNote" | "endNote" | "autoNum" | "hiddenComment")));
}

fn sides(name: &str, d: &[u8], at: usize) -> String {
    let v = |i: usize| u16_at(d, at + i * 2) as i16;
    format!("<{name} left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\"/>", v(0), v(1), v(2), v(3))
}

/// 다시 적었을 때 원문과 달라질 표는 속을 풀지 않는다.
fn table(r: &Rec, kids: &[Rec], odd: &str, o: &mut String) -> Option<()> {
    let at = kids.iter().position(|k| k.tag == TABLE && k.level == r.level + 1)?;
    let (d, t) = (r.data, kids[at].data);
    let rows = u16_at(t, 4) as usize;
    let tail = 18 + rows * 2;
    let mut cells: Vec<(u16, u16, u16)> = vec![];
    for (k, sub) in split(&kids[at + 1..]) {
        match k.tag {
            LIST if sub.is_empty() && k.data.len() >= 34 => cells.push((u16_at(k.data, 10), u16_at(k.data, 0), 0)),
            PARA => cells.last_mut()?.2 += 1,
            _ => return None,
        }
    }
    let count = |r: usize| cells.iter().filter(|c| c.0 as usize == r).count();
    let whole = t.len() == tail + 2 || t.len() >= tail + 4 + u16_at(t, tail + 2) as usize * 10;
    if d.len() < 24 || !whole || rows > cells.len().max(1) * 100 || !cells.is_sorted_by_key(|c| c.0) || cells.iter().any(|c| c.0 as usize >= rows || c.1 != c.2) || (0..rows).any(|r| count(r) != u16_at(t, 18 + r * 2) as usize) { return None }
    let _ = write!(o, "<tbl{odd} d=\"{}\" b=\"{}\" rowCnt=\"{rows}\" colCnt=\"{}\" borderFillIDRef=\"{}\"><sz width=\"{}\" height=\"{}\"/>", hex(d), hex(t), u16_at(t, 6), u16_at(t, tail), u32_at(d, 16), u32_at(d, 20));
    if at > 0 {
        *o += "<caption>";
        nest(&kids[..at], o);
        *o += "</caption>";
    }
    let zones = u16_at(t, tail + 2) as usize;
    if zones > 0 {
        *o += "<cellzoneList>";
        for i in 0..zones {
            let v = |k: usize| u16_at(t, tail + 4 + i * 10 + k * 2);
            let _ = write!(o, "<cellzone startRowAddr=\"{}\" startColAddr=\"{}\" endRowAddr=\"{}\" endColAddr=\"{}\" borderFillIDRef=\"{}\"/>", v(1), v(0), v(3), v(2), v(4));
        }
        *o += "</cellzoneList>";
    }
    let mut row = 0;
    *o += "<tr>";
    let mut open = false;
    for (k, sub) in split(&kids[at + 1..]) {
        if k.tag != LIST { one(k, sub, o); continue }
        if open { *o += "</subList></tc>" }
        let d = k.data;
        let to = u16_at(d, 10) as usize;
        while row < to { *o += "</tr><tr>"; row += 1 }
        open = true;
        let flags = u16_at(d, 6);
        let _ = write!(o, "<tc d=\"{}\" header=\"{}\" borderFillIDRef=\"{}\"{}><cellAddr rowAddr=\"{to}\" colAddr=\"{}\"/><cellSpan rowSpan=\"{}\" colSpan=\"{}\"/><cellSz height=\"{}\" width=\"{}\"/>{}<subList>",
            hex(d), flags >> 2 & 1, u16_at(d, 32), if d.len() > 47 { " name=\"?\"" } else { "" }, u16_at(d, 8), u16_at(d, 14), u16_at(d, 12), u32_at(d, 20) as i32, u32_at(d, 16) as i32,
            if flags & 1 != 0 { sides("cellMargin", d, 24) } else { sides("cellMargin", t, 10) });
    }
    if open { *o += "</subList></tc>" }
    while row + 1 < rows { *o += "</tr><tr>"; row += 1 }
    *o += "</tr></tbl>";
    Some(())
}

/// 개체가 그림 하나면 크기를 고칠 수 있게 값을 적는다.
fn picture(r: &Rec, kids: &[Rec], odd: &str, o: &mut String) -> Option<()> {
    let at = kids.iter().position(|k| k.tag == SHAPE && k.level == r.level + 1)?;
    kids[at..].iter().find(|k| k.tag == PICTURE && k.level == r.level + 2)?;
    let (d, s) = (r.data, kids[at].data);
    if d.len() < 24 || s.len() < 52 || s.get(..4) != s.get(4..8) || kids.iter().any(|k| k.level == r.level + 1 && k.tag != LIST && k.tag != PARA && k.tag != SHAPE) { return None }
    let a = u32_at(d, 4);
    let v = |i: usize| u32_at(s, i);
    let _ = write!(o, "<pic{odd} d=\"{}\"><sz width=\"{}\" widthRelTo=\"{}\" height=\"{}\" heightRelTo=\"{}\"/><orgSz width=\"{}\" height=\"{}\"/><curSz width=\"{}\" height=\"{}\"/><rotationInfo angle=\"{}\" centerX=\"{}\" centerY=\"{}\"/>",
        hex(d), u32_at(d, 16), a >> 15 & 7, u32_at(d, 20), a >> 18 & 3, v(20), v(24), v(28), v(32), u16_at(s, 40) as i16, v(42) as i32, v(46) as i32);
    if u16_at(s, 50) > 0 {
        let m = Cur(s.get(100..148).unwrap_or(&[])).matrix();
        let _ = write!(o, "<renderingInfo><scaMatrix e1=\"{}\" e5=\"{}\"/></renderingInfo>", m[0], m[4]);
    }
    nest(kids, o);
    *o += "</pic>";
    Some(())
}

// ───────────── XML → 레코드 ─────────────

pub(super) fn bytes(text: &str, kin: &Kin) -> Res<Vec<u8>> {
    let sec = crate::raw::tree(text)?.pop().ok_or(ODD)?;
    let mut out = vec![];
    put_all(&sec.kids, 0, kin, &mut out)?;
    Ok(out)
}

fn put_all(list: &[Node], level: u16, kin: &Kin, out: &mut Vec<u8>) -> Res<()> {
    for (i, n) in list.iter().enumerate() {
        match n.name() {
            "p" => put_para(n, level, list.get(i + 1).is_none_or(|k| k.name() != "p"), kin, out)?,
            "o" => {
                let (tag, mut d) = (num(n, "t").ok_or(ODD)? as u16, raw(n, "d").ok_or(ODD)?);
                // 목록 머리에는 뒤따르는 문단의 수가 있다.
                if tag == LIST { put(&mut d, 0, &(list[i + 1..].iter().take_while(|k| k.name() == "p").count() as u16).to_le_bytes()) }
                push(out, tag, level, &d);
                put_all(&n.kids, level + 1, kin, out)?;
            }
            "pagePr" => {
                let mut d = raw(n, "d").ok_or(ODD)?;
                let edge = |k: &str| n.c("margin").and_then(|m| num(m, k));
                for (i, v) in [num(n, "width"), num(n, "height")].into_iter().chain(["left", "right", "top", "bottom", "header", "footer", "gutter"].map(edge)).enumerate() { if let Some(v) = int(v) { put(&mut d, i * 4, &v) } }
                let wide = u32_at(&d, 36) & !1 | (n.a("landscape").as_deref() == Some("NARROWLY")) as u32;
                put(&mut d, 36, &wide.to_le_bytes());
                push(out, PAGE, level, &d);
                put_all(&n.kids, level + 1, kin, out)?
            }
            // 원문에 이미 있는 값을 읽기 좋게 적어 둔 것
            _ => {}
        }
    }
    Ok(())
}

fn put_para(n: &Node, level: u16, last: bool, kin: &Kin, out: &mut Vec<u8>) -> Res<()> {
    const MANY: &str = "한 문단에 서식이 너무 많아 고칠 수 없습니다.";
    let (mut text, mut mask): (Vec<u16>, u32) = (vec![], 0);
    let (mut runs, mut marks, mut open): (Vec<(u32, u32)>, Vec<[u32; 3]>, Vec<usize>) = Default::default();
    let mut ctrls = vec![];
    let mut add = |text: &mut Vec<u16>, u: &[u16]| { if u[0] < 32 { mask |= 1 << u[0] } text.extend(u) };
    for r in n.kids.iter().filter(|k| k.name() == "run") {
        let now = (text.len() as u32, num(r, "charPrIDRef").unwrap_or(0.0) as u32);
        // 비어 버린 run은 적지 않는다. 같은 것을 거듭 적은 것은 한글이 적은 문서에도 있다.
        runs.pop_if(|r| r.0 == now.0 && r.1 != now.1);
        runs.push(now);
        for k in &r.kids {
            if k.name() != "t" {
                let k = if k.name() == "ctrl" { k.kids.first().ok_or(ODD)? } else { k };
                let own = k.a("u").map(|u| units(&unhex(&u)).collect::<Vec<_>>()).filter(|u| u.len() == 8);
                let u = match (own, k.name()) {
                    (Some(u), "inline" | "fieldEnd") => u,
                    (None, "fieldEnd") => units_of(4, b"klh\0").to_vec(),
                    (own, _) => {
                        let at = ctrls.len();
                        put_ctrl(k, level + 1, kin, &mut ctrls)?;
                        let id = next(&ctrls[at..]).ok_or(ODD)?.0.data;
                        own.unwrap_or_else(|| units_of(kind(&id_of(id)).0, id).to_vec())
                    }
                };
                add(&mut text, &u);
                continue;
            }
            for m in &k.kids {
                match m.name() {
                    "" if m.open.starts_with('<') => {}
                    "" => for l in letters(&m.open) { text.extend(plain(l).encode_utf16().filter(|u| *u >= 32)) },
                    "tab" => add(&mut text, &m.a("d").map(|d| units(&unhex(&d)).collect::<Vec<_>>()).filter(|u| u.len() == 8).unwrap_or(vec![9, 4000, 0, 256, 0, 0, 0, 9])),
                    "lineBreak" => add(&mut text, &[10]),
                    "hyphen" => add(&mut text, &[24]),
                    "nbSpace" => add(&mut text, &[30]),
                    "fwSpace" => add(&mut text, &[31]),
                    "c" => add(&mut text, &[num(m, "u").unwrap_or(0.0) as u16]),
                    "markpenBegin" | "rangeBegin" => {
                        let v = m.a("color").and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()).map(|c| PEN | rgb(c)).or(num(m, "v").map(|v| v as u32)).ok_or(ODD)?;
                        open.push(marks.len());
                        marks.push([text.len() as u32, u32::MAX, v]);
                    }
                    e @ ("markpenEnd" | "rangeEnd") => {
                        let Some(i) = open.iter().rposition(|i| (marks[*i][2] >> 24 == 2) == (e == "markpenEnd")) else { continue };
                        marks[open.remove(i)][1] = text.len() as u32 + num(m, "e").unwrap_or(0.0) as u32;
                    }
                    _ => return Err(ODD.into()),
                }
            }
        }
    }
    let end = text.len() as u32 + 1;
    marks.iter_mut().for_each(|m| m[1] = m[1].min(end));
    marks.retain(|m| m[0] < m[1]);
    let long = if kin.ver >= 0x05000302 { 24 } else { 22 };
    let mut h = raw(n, "h").unwrap_or(vec![0; long]);
    if h.len() < 22 { return Err(ODD.into()) }
    let lines = n.c("linesegarray").and_then(|l| raw(l, "d"));
    let count = |n: usize| u16::try_from(n).map(u16::to_le_bytes).map_err(|_| MANY);
    put(&mut h, 0, &(end | (last as u32) << 31).to_le_bytes());
    put(&mut h, 4, &mask.to_le_bytes());
    put(&mut h, 8, &(num(n, "paraPrIDRef").unwrap_or(0.0) as u16).to_le_bytes());
    let on = |k: &str, bit: u8| if n.a(k).is_some_and(|v| v != "0") { bit } else { 0 };
    // 구역과 단을 나눈 표시는 그 설정이 든 문단에만 남는다.
    let brk = h[11] & if mask & 4 != 0 { 0xf3 } else { 0xf0 } | on("pageBreak", 4) | on("columnBreak", 8);
    put(&mut h, 10, &[num(n, "styleIDRef").unwrap_or(0.0) as u8, brk]);
    put(&mut h, 12, &count(runs.len())?);
    put(&mut h, 14, &count(marks.len())?);
    put(&mut h, 16, &count(lines.as_ref().map_or(0, |l| l.len() / 36))?);
    if let Some(id) = num(n, "id") { put(&mut h, 18, &(id as u32).to_le_bytes()) }
    push(out, PARA, level, &h);
    if end > 1 {
        text.push(13);
        push(out, TEXT, level + 1, &text.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>());
    }
    push(out, RUNS, level + 1, &runs.iter().flat_map(|r| [r.0, r.1]).flat_map(u32::to_le_bytes).collect::<Vec<_>>());
    if let Some(l) = lines { push(out, LINES, level + 1, &l) }
    if !marks.is_empty() { push(out, RANGES, level + 1, &marks.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()) }
    out.extend(ctrls);
    let rest: Vec<Node> = n.kids.iter().filter(|k| !matches!(k.name(), "run" | "linesegarray")).cloned().collect();
    put_all(&rest, level + 1, kin, out)
}

/// 컨트롤 하나. 원문이 없으면 새로 넣은 표, 그림, 링크다.
fn put_ctrl(k: &Node, level: u16, kin: &Kin, out: &mut Vec<u8>) -> Res<()> {
    match k.name() {
        "tbl" if k.a("b").is_some() || k.a("d").is_none() => return put_table(k, level, kin, out),
        "pic" => return put_picture(k, level, kin, out),
        "fieldBegin" => {
            let mut d = match raw(k, "d") { Some(d) => d, None => {
                let code = k.c("parameters").and_then(|p| p.kids.iter().find(|s| s.a("name").as_deref() == Some("Command"))).map(|s| plain(&s.kids.iter().map(|t| t.open.as_str()).collect::<String>())).ok_or(ODD)?;
                let w: Vec<u16> = code.encode_utf16().collect();
                let n = u16::try_from(w.len()).map_err(|_| "주소가 너무 깁니다.")?;
                [&b"klh%"[..], &0x8800u32.to_le_bytes(), &[0], &n.to_le_bytes(), &w.iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>(), &[0; 8]].concat()
            } };
            let at = 11 + u16_at(&d, 9) as usize * 2;
            if let Some(id) = num(k, "id") { put(&mut d, at, &(id as u32).to_le_bytes()) }
            push(out, CTRL, level, &d);
        }
        _ => push(out, CTRL, level, &raw(k, "d").ok_or(NEWER)?),
    }
    put_all(&k.kids, level + 1, kin, out)
}

/// 개체 공통 속성. 새로 넣는 것은 글자처럼 다룬다.
fn frame(k: &Node, id: &[u8; 4], sort: u32, out: u16) -> Vec<u8> {
    let mut d = raw(k, "d").unwrap_or_else(|| {
        let mut d = [&id[..], &(0x002a_2311 | sort << 26).to_le_bytes(), &[0; 38]].concat();
        for i in 0..4 { put(&mut d, 28 + i * 2, &out.to_le_bytes()) }
        put(&mut d, 36, &(num(k, "id").unwrap_or(0.0) as u32).to_le_bytes());
        d
    });
    if let Some(s) = k.c("sz") {
        for (name, at) in [("width", 16), ("height", 20)] { if let Some(v) = int(num(s, name)) { put(&mut d, at, &v) } }
        let mut a = u32_at(&d, 4);
        if s.a("widthRelTo").as_deref() == Some("ABSOLUTE") { a = a & !(7 << 15) | 4 << 15 }
        if s.a("heightRelTo").as_deref() == Some("ABSOLUTE") { a = a & !(3 << 18) | 2 << 18 }
        put(&mut d, 4, &a.to_le_bytes());
    }
    d
}

fn put_table(k: &Node, level: u16, kin: &Kin, out: &mut Vec<u8>) -> Res<()> {
    const MANY: &str = "표가 너무 큽니다.";
    push(out, CTRL, level, &frame(k, b" lbt", 2, 283));
    if let Some(c) = k.c("caption") { put_all(&c.kids, level + 1, kin, out)? }
    let rows: Vec<Vec<&Node>> = k.kids.iter().filter(|r| r.name() == "tr").map(|r| r.kids.iter().filter(|c| c.name() == "tc").collect()).collect();
    let two = |v: Option<f64>| (v.unwrap_or(0.0) as u16).to_le_bytes();
    // 쪽에서 셀 단위로 나누고 제목 줄을 되풀이한다.
    let was = raw(k, "b").unwrap_or_else(|| [&6u32.to_le_bytes()[..], &[0; 4], &[0; 2], &510u16.to_le_bytes(), &510u16.to_le_bytes(), &141u16.to_le_bytes(), &141u16.to_le_bytes()].concat());
    let tail = 18 + u16_at(&was, 4) as usize * 2;
    let old = u16_at(&was, tail + 2) as usize;
    let zoned = if k.a("b").is_some() { was.len() >= tail + 4 } else { kin.ver > 0x05000000 };
    let mut t = was[..18.min(was.len())].to_vec();
    put(&mut t, 4, &u16::try_from(rows.len()).map_err(|_| MANY)?.to_le_bytes());
    put(&mut t, 6, &two(num(k, "colCnt")));
    for r in &rows { t.extend(u16::try_from(r.len()).map_err(|_| MANY)?.to_le_bytes()) }
    t.extend(two(num(k, "borderFillIDRef")));
    if zoned {
        let zones: Vec<&Node> = k.c("cellzoneList").into_iter().flat_map(|l| &l.kids).filter(|z| z.name() == "cellzone").collect();
        t.extend((zones.len() as u16).to_le_bytes());
        for z in zones { for n in ["startColAddr", "startRowAddr", "endColAddr", "endRowAddr", "borderFillIDRef"] { t.extend(two(num(z, n))) } }
        t.extend(was.get(tail + 4 + old * 10..).unwrap_or(&[]));
    }
    push(out, TABLE, level + 1, &t);
    for c in rows.into_iter().flatten() {
        let paras = c.c("subList").map_or(&[][..], |s| &s.kids[..]);
        let long = if kin.ver >= 0x05000302 { 47 } else { 46 };
        let mut d = raw(c, "d").unwrap_or_else(|| {
            let mut d = vec![0; long];
            put(&mut d, 2, &(1u32 << 21).to_le_bytes());
            for (i, v) in [510u16, 510, 141, 141].iter().enumerate() { put(&mut d, 24 + i * 2, &v.to_le_bytes()) }
            d
        });
        // 이름이 있는 칸을 본뜬 새 칸에는 이름이 없다.
        if d.len() > 47 && c.a("name").as_deref() == Some("") { d.truncate(long); d[38..].fill(0) }
        let wide = u32_at(&d, 16);
        put(&mut d, 0, &(paras.iter().filter(|p| p.name() == "p").count() as u16).to_le_bytes());
        let flags = u16_at(&d, 6) & !4 | if c.a("header").as_deref() == Some("1") { 4 } else { 0 };
        put(&mut d, 6, &flags.to_le_bytes());
        let get = |of: &str, name: &str| c.c(of).and_then(|n| num(n, name));
        for (at, v) in [(8, get("cellAddr", "colAddr")), (10, get("cellAddr", "rowAddr")), (12, get("cellSpan", "colSpan")), (14, get("cellSpan", "rowSpan")), (32, num(c, "borderFillIDRef"))] { put(&mut d, at, &two(v)) }
        for (at, v) in [(16, get("cellSz", "width")), (20, get("cellSz", "height"))] { put(&mut d, at, &int(v).unwrap_or_default()) }
        if u32_at(&d, 34) == wide { let w = u32_at(&d, 16); put(&mut d, 34, &w.to_le_bytes()) }
        push(out, LIST, level + 1, &d);
        put_all(paras, level + 1, kin, out)?;
    }
    Ok(())
}

fn put_picture(k: &Node, level: u16, kin: &Kin, out: &mut Vec<u8>) -> Res<()> {
    push(out, CTRL, level, &frame(k, b" osg", 1, 0));
    let old = k.a("d").is_some();
    let size = |of: &str, at: usize, d: &mut Vec<u8>, names: [&str; 2]| if let Some(n) = k.c(of) { for (i, name) in names.iter().enumerate() { if let Some(v) = int(num(n, name)) { put(d, at + i * 4, &v) } } };
    let fix = |d: &mut Vec<u8>| {
        if !old { size("orgSz", 20, d, ["width", "height"]) }
        size("curSz", 28, d, ["width", "height"]);
        size("rotationInfo", 42, d, ["centerX", "centerY"]);
        if let Some(m) = k.c("renderingInfo").and_then(|r| r.c("scaMatrix")) { for (name, at) in [("e1", 100), ("e5", 132)] { if let Some(v) = num(m, name) { put(d, at, &v.to_le_bytes()) } } }
    };
    if old {
        for (i, n) in k.kids.iter().enumerate() {
            if n.name() == "o" && num(n, "t") == Some(SHAPE as f64) {
                let mut d = raw(n, "d").ok_or(ODD)?;
                fix(&mut d);
                push(out, SHAPE, level + 1, &d);
                put_all(&n.kids, level + 2, kin, out)?;
            } else if matches!(n.name(), "o" | "p") {
                // 캡션의 문단 수를 세려면 뒤따르는 것까지 보아야 한다.
                let run = if n.name() == "o" { 1 + k.kids[i + 1..].iter().take_while(|p| p.name() == "p").count() } else { continue };
                put_all(&k.kids[i..i + run], level + 1, kin, out)?;
            }
        }
        return Ok(());
    }
    let one = [1f64, 0.0, 0.0, 0.0, 1.0, 0.0].map(f64::to_le_bytes).concat();
    let mut s = [&b"cip$cip$"[..], &[0; 10], &[1, 0], &[0; 16], &0x2408_0000u32.to_le_bytes(), &[0; 10], &[1, 0], &one, &one, &one].concat();
    fix(&mut s);
    push(out, SHAPE, level + 1, &s);
    let (w, h) = (int(num(k.c("sz").ok_or(ODD)?, "width")).ok_or(ODD)?, int(num(k.c("sz").ok_or(ODD)?, "height")).ok_or(ODD)?);
    let full = |n: &str, a: &str| k.c(n).and_then(|c| int(num(c, a))).unwrap_or_default();
    let (fw, fh) = (full("imgDim", "dimwidth"), full("imgDim", "dimheight"));
    let pic = k.c("img").and_then(|i| i.a("binaryItemIDRef")).and_then(|n| kin.pics.get(&n)).ok_or(ODD)?;
    let o = [0u8; 4];
    let mut p = [&[0; 12][..], &o, &o, &w, &o, &w, &h, &o, &h, &o, &o, &fw, &fh, &[0; 8], &[0; 3], &pic.to_le_bytes(), &[0], &int(num(k, "instid")).unwrap_or_default(), &o, &fw, &fh, &[0]].concat();
    p.truncate(match kin.ver { ..0x05000300 => 78, ..0x05000500 => 82, ..0x05010000 => 90, _ => 91 });
    push(out, PICTURE, level + 2, &p);
    Ok(())
}

/// 미리 보기에 적을 글. 표의 칸과 글상자는 꺾쇠로 싼다.
pub(super) fn text(list: &[Rec], o: &mut Vec<u16>) {
    for (r, kids) in split(list).filter(|r| r.0.tag == PARA) {
        if o.len() > 1022 { return }
        words(r, kids, o);
        o.extend([13, 10]);
    }
}
fn words(r: &Rec, kids: &[Rec], o: &mut Vec<u16>) {
    let t: Vec<u16> = units(kids.iter().find(|k| k.tag == TEXT && k.level == r.level + 1).map_or(&[], |k| k.data)).collect();
    let mut boxes = split(kids).filter(|k| k.0.tag == CTRL && kind(&id_of(k.0.data)).0 == 11);
    let mut i = 0;
    while let Some(&u) = t.get(i) {
        i += if wide(u) { 8 } else { 1 };
        match u {
            9 => o.push(9),
            30 | 31 => o.push(32),
            32.. => o.push(u),
            11 => if let Some((c, kids)) = boxes.next() {
                // 표의 제목은 빼고, 줄마다 줄을 바꾼다.
                let table = kids.iter().position(|k| k.tag == TABLE).filter(|_| id_of(c.data) == *b"tbl ");
                cells(&kids[table.unwrap_or(0)..], table.is_some(), o);
            }
            _ => {}
        }
    }
}
fn cells(list: &[Rec], table: bool, o: &mut Vec<u16>) {
    let (mut row, mut first) = (None, true);
    for (k, sub) in split(list) {
        if o.len() > 1022 { return }
        match k.tag {
            LIST => {
                let now = if table { u16_at(k.data, 10) } else { 0 };
                if row.is_some() { o.push('>' as u16) }
                if row.is_some_and(|r| r != now) { o.extend([13, 10]) }
                o.push('<' as u16);
                (row, first) = (Some(now), true);
            }
            PARA => {
                if !std::mem::take(&mut first) { o.push(32) }
                words(k, sub, o);
            }
            _ => cells(sub, table, o),
        }
    }
    if row.is_some() { o.push('>' as u16) }
}
