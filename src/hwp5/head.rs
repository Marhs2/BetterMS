//! 글자·문단 모양(DocInfo)과 XML 사이. 고치기는 모양을 더하기만 하므로 원래 레코드는 그대로 두고 새것만 뒤에 끼운다.

use super::body::{hex, num, push, put, raw};
use super::*;
use crate::ooxml::esc;
use crate::raw::{node, plain, Node, ODD};
use std::fmt::Write;

const LANGS: [&str; 7] = ["hangul", "latin", "hanja", "japanese", "other", "symbol", "user"];
const ALIGN: [&str; 6] = ["JUSTIFY", "LEFT", "RIGHT", "CENTER", "DISTRIBUTE", "DISTRIBUTE_SPACE"];
const HEADS: [&str; 4] = ["NONE", "OUTLINE", "NUMBER", "BULLET"];
/// (목록, 레코드 종류, 개수가 적힌 자리, 첫 번호)
const LISTS: [(&str, u16, usize, u32); 7] = [("borderFills", BORDER, 8, 1), ("charProperties", CHAR, 9, 0), ("tabProperties", TABS, 10, 0), ("numberings", NUMBERS, 11, 1), ("bullets", BULLET, 12, 1), ("paraProperties", PARA_PR, 13, 0), ("styles", STYLE, 14, 0)];

fn at32(d: &[u8], at: usize) -> u32 { Cur(d.get(at..).unwrap_or(&[])).u32() }
fn at16(d: &[u8], at: usize) -> u16 { Cur(d.get(at..).unwrap_or(&[])).u16() }
fn ink(v: u32) -> String { if v == u32::MAX { "none".into() } else { format!("#{:06X}", rgb(v)) } }
fn color(v: Option<String>) -> Option<[u8; 4]> {
    let v = v?;
    if v == "none" { return Some([0xff; 4]) }
    u32::from_str_radix(v.strip_prefix('#')?, 16).ok().map(|c| rgb(c).to_le_bytes())
}
/// `at`에서 시작하는 32비트 값의 `n`비트를 바꾼다.
fn bits(d: &mut [u8], at: usize, from: u32, n: u32, v: u32) {
    let m = ((1 << n) - 1) << from;
    let v = at32(d, at) & !m | v << from & m;
    put(d, at, &v.to_le_bytes());
}

fn char_xml(id: u32, d: &[u8]) -> String {
    let a = at32(d, 46);
    let mut o = format!("<charPr id=\"{id}\" height=\"{}\" textColor=\"{}\" shadeColor=\"{}\" d=\"{}\"><fontRef", at32(d, 42) as i32, ink(at32(d, 52)), ink(at32(d, 60)), hex(d));
    for (i, l) in LANGS.iter().enumerate() { let _ = write!(o, " {l}=\"{}\"", at16(d, i * 2)); }
    o += "/>";
    if a & 1 != 0 { o += "<italic/>" }
    if a & 2 != 0 { o += "<bold/>" }
    let line = |n: u32| if n == 0 { "SOLID".to_string() } else { n.to_string() };
    let _ = write!(o, "<underline type=\"{}\" shape=\"{}\" color=\"{}\"/><strikeout shape=\"{}\" color=\"{}\"/>", ["NONE", "BOTTOM", "MIDDLE", "TOP"][(a >> 2 & 3) as usize], line(a >> 4 & 15), ink(at32(d, 56)),
        if a >> 18 & 7 == 0 { "NONE".into() } else { line(a >> 26 & 15) }, ink(at32(d, 70)));
    if a & 1 << 15 != 0 { o += "<supscript/>" }
    if a & 1 << 16 != 0 { o += "<subscript/>" }
    o + "</charPr>"
}

fn char_rec(n: &Node) -> Res<Vec<u8>> {
    let mut d = raw(n, "d").ok_or(ODD)?;
    let was = node(&char_xml(0, &d));
    if let Some(v) = num(n, "height") { put(&mut d, 42, &(v as i32).to_le_bytes()) }
    for (k, at) in [("textColor", 52), ("shadeColor", 60)] { if let Some(c) = color(n.a(k)) { put(&mut d, at, &c) } }
    if let Some(f) = n.c("fontRef") { for (i, l) in LANGS.iter().enumerate() { if let Some(v) = num(f, l) { put(&mut d, i * 2, &(v as u16).to_le_bytes()) } } }
    for (k, bit) in [("italic", 0), ("bold", 1), ("supscript", 15), ("subscript", 16)] { bits(&mut d, 46, bit, 1, n.c(k).is_some() as u32) }
    if n.c("underline") != was.c("underline") {
        let u = n.c("underline").ok_or(ODD)?;
        let on = u.a("type").as_deref() == Some("BOTTOM");
        bits(&mut d, 46, 2, 2, on as u32);
        if on { bits(&mut d, 46, 4, 4, 0); put(&mut d, 56, &color(u.a("color")).unwrap_or_default()) }
    }
    if n.c("strikeout") != was.c("strikeout") {
        let s = n.c("strikeout").ok_or(ODD)?;
        let on = s.a("shape").as_deref() == Some("SOLID");
        bits(&mut d, 46, 18, 3, on as u32);
        if on { bits(&mut d, 46, 26, 4, 0); put(&mut d, 70, &color(s.a("color")).unwrap_or_default()) }
    }
    Ok(d)
}

fn para_xml(id: u32, d: &[u8]) -> String {
    let a = at32(d, 0);
    let v = |i: usize| at32(d, 4 + i * 4) as i32;
    let (kind, line) = if d.len() >= 54 { (at32(d, 46) & 31, at32(d, 50)) } else { (a & 3, at32(d, 24)) };
    format!("<paraPr id=\"{id}\" d=\"{}\"><align horizontal=\"{}\"/><heading type=\"{}\" idRef=\"{}\" level=\"{}\"/><margin><intent value=\"{}\"/><left value=\"{}\"/><right value=\"{}\"/><prev value=\"{}\"/><next value=\"{}\"/></margin><lineSpacing type=\"{}\" value=\"{}\"/></paraPr>",
        hex(d), ALIGN[(a >> 2 & 7).min(5) as usize], HEADS[(a >> 23 & 3) as usize], at16(d, 30), a >> 25 & 7, v(2), v(0), v(1), v(3), v(4), if kind == 0 { "PERCENT".into() } else { kind.to_string() }, line as i32)
}

fn para_rec(n: &Node) -> Res<Vec<u8>> {
    let mut d = raw(n, "d").ok_or(ODD)?;
    let was = node(&para_xml(0, &d));
    let new = |k: &str| n.c(k).filter(|x| Some(*x) != was.c(k));
    let find = |l: &[&str], v: Option<String>| l.iter().position(|n| Some(*n) == v.as_deref()).map(|i| i as u32);
    if let Some(v) = new("align").and_then(|a| find(&ALIGN, a.a("horizontal"))) { bits(&mut d, 0, 2, 3, v) }
    if let Some(h) = new("heading") {
        bits(&mut d, 0, 23, 2, find(&HEADS, h.a("type")).unwrap_or(0));
        bits(&mut d, 0, 25, 3, num(h, "level").unwrap_or(0.0) as u32);
        put(&mut d, 30, &(num(h, "idRef").unwrap_or(0.0) as u16).to_le_bytes());
        if d.len() >= 58 { put(&mut d, 54, &(num(h, "level").unwrap_or(0.0) as u32).to_le_bytes()) }
    }
    if let Some(m) = new("margin") {
        for (i, k) in ["left", "right", "intent", "prev", "next"].iter().enumerate() { if let Some(v) = m.c(k).and_then(|v| num(v, "value")) { put(&mut d, 4 + i * 4, &(v as i32).to_le_bytes()) } }
    }
    if let Some(l) = new("lineSpacing").filter(|l| l.a("type").as_deref() == Some("PERCENT")) {
        let v = (num(l, "value").unwrap_or(160.0) as i32).to_le_bytes();
        bits(&mut d, 0, 0, 2, 0);
        put(&mut d, 24, &v);
        bits(&mut d, 46, 0, 5, 0);
        put(&mut d, 50, &v);
    }
    Ok(d)
}

fn border_xml(id: u32, d: &[u8]) -> String {
    let mut o = format!("<borderFill id=\"{id}\" d=\"{}\">", hex(d));
    for (i, n) in ["left", "right", "top", "bottom"].iter().enumerate() {
        let at = 2 + i * 6;
        let kind = d.get(at).copied().unwrap_or(0);
        let _ = write!(o, "<{n}Border type=\"{}\" width=\"{} mm\" color=\"{}\"/>", match kind { 0 => "NONE".into(), 1 => "SOLID".into(), k => k.to_string() }, WIDTHS[d.get(at + 1).copied().unwrap_or(0).min(15) as usize], ink(at32(d, at + 2)));
    }
    let _ = write!(o, "<fillBrush d=\"{}\"/>", hex(d.get(32..).unwrap_or(&[])));
    o + "</borderFill>"
}

fn border_rec(n: &Node) -> Res<Vec<u8>> {
    // 처음 만드는 것은 대각선만 `0.1mm 실선`이라고 적고 쓰지는 않는다.
    let mut d = raw(n, "d").unwrap_or_else(|| { let mut d = vec![0; 40]; d[26] = 1; d });
    let was = node(&border_xml(0, &d));
    for (i, k) in ["leftBorder", "rightBorder", "topBorder", "bottomBorder"].iter().enumerate() {
        let Some(l) = n.c(k).filter(|l| Some(*l) != was.c(k)) else { continue };
        let wide = l.a("width").and_then(|w| w.trim_end_matches(" mm").parse::<f64>().ok()).and_then(|w| WIDTHS.iter().position(|v| *v == w)).unwrap_or(0) as u8;
        let kind = match l.a("type").as_deref() { Some("NONE") => 0, Some("SOLID") => 1, _ => d[2 + i * 6] };
        put(&mut d, 2 + i * 6, &[kind, wide]);
        put(&mut d, 4 + i * 6, &color(l.a("color")).unwrap_or_default());
    }
    if n.c("fillBrush") != was.c("fillBrush") {
        d.truncate(32);
        match n.c("fillBrush").and_then(|f| f.c("winBrush")).and_then(|w| color(w.a("faceColor"))) {
            Some(c) => for b in [&1u32.to_le_bytes()[..], &c, &0x0099_9999u32.to_le_bytes(), &[0xff; 4], &[0; 5]] { d.extend(b) },
            None => d.extend([0; 8]),
        }
    }
    Ok(d)
}

/// 번호나 글머리 기호의 머리. 번호는 글자 너비를 따르고, 둘 다 자동으로 들여 쓴다.
fn level_rec(h: &Node, bullet: bool) -> Vec<u8> {
    let form = match h.a("numFormat").as_deref() { Some("HANGUL_SYLLABLE") => 8, Some("CIRCLED_DIGIT") => 1, _ => 0u32 };
    [&(form << 5 | if bullet { 8 } else { 12 }).to_le_bytes()[..], &[0; 2], &50u16.to_le_bytes(), &[0xff; 4]].concat()
}
fn string(s: &str) -> Vec<u8> {
    let w: Vec<u16> = s.encode_utf16().take(1000).collect();
    std::iter::once(w.len() as u16).chain(w.iter().copied()).flat_map(u16::to_le_bytes).collect()
}

fn number_rec(n: &Node, ver: u32) -> Vec<u8> {
    let mut d = vec![];
    let l: Vec<&Node> = n.kids.iter().filter(|k| k.name() == "paraHead").collect();
    for h in &l { d.extend(level_rec(h, false)); d.extend(string(&plain(&h.kids.iter().map(|t| t.open.as_str()).collect::<String>()))) }
    d.extend([0; 2]);
    let ones = |d: &mut Vec<u8>, n: usize| for _ in 0..n { d.extend(1u32.to_le_bytes()) };
    if ver >= 0x05000205 { ones(&mut d, 7) }
    if ver >= 0x05010000 {
        for _ in 0..3 { d.extend(level_rec(&Node::default(), true)); d.extend([0; 2]) }
        ones(&mut d, 3);
    }
    d
}
fn bullet_rec(n: &Node, ver: u32) -> Vec<u8> {
    let c = n.a("char").and_then(|c| c.encode_utf16().next()).unwrap_or(0x25cf);
    [&level_rec(n, true)[..], &c.to_le_bytes(), &[0; 9][..if ver >= 0x05000204 { 9 } else { 0 }], &[0; 2][..if ver >= 0x05010000 { 2 } else { 0 }]].concat()
}

pub(super) fn xml(info: &[u8]) -> String {
    let list = records(info).0;
    let mut o = String::from("<head xmlns:hc=\"http://www.hancom.co.kr/hwpml/2011/core\"><refList><fontfaces>");
    let of = |t: u16| list.iter().filter(move |r| r.tag == t).map(|r| r.data);
    let counts = of(COUNTS).next().unwrap_or(&[]);
    let mut faces = of(FACE);
    for (i, l) in LANGS.iter().enumerate() {
        let _ = write!(o, "<fontface lang=\"{}\">", l.to_uppercase());
        for (k, d) in faces.by_ref().take(at32(counts, 4 + i * 4) as usize).enumerate() { let _ = write!(o, "<font id=\"{k}\" face=\"{}\"/>", esc(&Cur(&d[1.min(d.len())..]).string())); }
        o += "</fontface>";
    }
    o += "</fontfaces>";
    for (name, tag, _, first) in LISTS {
        let _ = write!(o, "<{name}>");
        for (i, d) in of(tag).enumerate() {
            let id = i as u32 + first;
            let _ = match tag {
                BORDER => write!(o, "{}", border_xml(id, d)),
                CHAR => write!(o, "{}", char_xml(id, d)),
                PARA_PR => write!(o, "{}", para_xml(id, d)),
                TABS => write!(o, "<tabPr id=\"{id}\"/>"),
                NUMBERS => write!(o, "<numbering id=\"{id}\"/>"),
                BULLET => write!(o, "<bullet id=\"{id}\" char=\"{}\" useImage=\"{}\"/>", esc(&Cur(d.get(12..).unwrap_or(&[])).letter()), (at32(d.get(14..18).unwrap_or(&[]), 0) != 0) as u8),
                _ => {
                    let mut c = Cur(d);
                    let (n, _, kind, next, _) = (c.string(), c.string(), c.u8(), c.u8(), c.u16());
                    write!(o, "<style id=\"{id}\" type=\"{}\" name=\"{}\" nextStyleIDRef=\"{next}\" paraPrIDRef=\"{}\" charPrIDRef=\"{}\"/>", if kind & 7 == 1 { "CHAR" } else { "PARA" }, esc(&n), c.u16(), c.u16())
                }
            };
        }
        let _ = write!(o, "</{name}>");
    }
    o + "</refList></head>"
}

/// 원래 레코드에 새 모양과 새 그림(번호, 확장자)을 끼운다.
pub(super) fn bytes(info: &[u8], head: &str, pics: &[(u16, String)], ver: u32) -> Res<Vec<u8>> {
    let list = records(info).0;
    let tree = crate::raw::tree(head)?.pop().ok_or(ODD)?;
    let refs = tree.c("refList").ok_or(ODD)?;
    let mut counts = list.iter().find(|r| r.tag == COUNTS).ok_or(ODD)?.data.to_vec();
    // (끼울 자리의 앞 레코드, 종류, 내용)
    let mut more: Vec<(usize, u16, Vec<u8>)> = vec![];
    let after = |tag: u16| list.iter().rposition(|r| r.tag >= BIN_DATA && r.tag <= tag).or(list.iter().position(|r| r.tag == COUNTS)).unwrap_or(0);
    let bump = |counts: &mut Vec<u8>, i: usize, n: usize| { let v = at32(counts, i * 4) + n as u32; put(counts, i * 4, &v.to_le_bytes()) };
    for (id, ext) in pics { more.push((after(BIN_DATA), BIN_DATA, [&1u16.to_le_bytes()[..], &id.to_le_bytes(), &string(ext)].concat())) }
    bump(&mut counts, 0, pics.len());
    let mut last = after(BIN_DATA);
    let faces: Vec<usize> = (0..list.len()).filter(|i| list[*i].tag == FACE).collect();
    let mut seen = 0;
    for (i, l) in refs.c("fontfaces").ok_or(ODD)?.kids.iter().filter(|l| l.name() == "fontface").enumerate() {
        let had = at32(&counts, 4 + i * 4) as usize;
        seen += had;
        if let Some(at) = seen.checked_sub(1).and_then(|n| faces.get(n)) { last = *at }
        let new: Vec<&Node> = l.kids.iter().filter(|f| f.name() == "font").skip(had).collect();
        // 1은 트루타입이라는 뜻이다.
        for f in &new { more.push((last, FACE, [&[1u8][..], &string(&f.a("face").unwrap_or_default())].concat())) }
        bump(&mut counts, 1 + i, new.len());
    }
    for (name, tag, at, _) in LISTS {
        let had = list.iter().filter(|r| r.tag == tag).count();
        let new: Vec<&Node> = refs.c(name).into_iter().flat_map(|l| &l.kids).filter(|k| !k.name().is_empty()).skip(had).collect();
        for n in &new {
            let d = match tag { BORDER => border_rec(n)?, CHAR => char_rec(n)?, PARA_PR => para_rec(n)?, NUMBERS => number_rec(n, ver), BULLET => bullet_rec(n, ver), _ => return Err(ODD.into()) };
            more.push((after(tag), tag, d));
        }
        bump(&mut counts, at, new.len());
    }
    if more.iter().any(|m| m.2.len() > u32::MAX as usize) || (0..counts.len() / 4).any(|i| at32(&counts, i * 4) > 0xffff) { return Err("문서에 모양이 너무 많아 더할 수 없습니다.".into()) }
    // 같은 자리에는 넣은 차례대로 온다.
    more.sort_by_key(|m| m.0);
    let deep = list.iter().find(|r| r.tag == CHAR).map_or(1, |r| r.level);
    let (mut out, mut more) = (vec![], more.into_iter().peekable());
    for (i, r) in list.iter().enumerate() {
        push(&mut out, r.tag, r.level, if r.tag == COUNTS { &counts } else { r.data });
        while let Some(m) = more.next_if(|m| m.0 == i) { push(&mut out, m.1, deep, &m.2) }
    }
    Ok(out)
}
