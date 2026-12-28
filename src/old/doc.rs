//! 옛 Word(97~2003) 문서를 docx의 파트로 바꾼다.
//! 글은 조각(piece)으로 흩어져 있고, 꾸밈은 글이 놓인 파일 자리마다 512바이트 쪽에 적혀 있다.

use super::art::{self, named, Album, Box4, Host, Ink, Shape};
use super::*;
use std::collections::HashMap;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup""#;
const COLORS: [&str; 17] = ["auto", "000000", "0000FF", "00FFFF", "00FF00", "FF00FF", "FF0000", "FFFF00", "FFFFFF", "000080", "008080", "008000", "800080", "800000", "808000", "808080", "C0C0C0"];
const PENS: [&str; 17] = ["none", "black", "blue", "cyan", "green", "magenta", "red", "yellow", "white", "darkBlue", "darkCyan", "darkGreen", "darkMagenta", "darkRed", "darkYellow", "darkGray", "lightGray"];
const FORMATS: &str = "decimal upperRoman lowerRoman upperLetter lowerLetter ordinal cardinalText ordinalText hex chicago ideographDigital japaneseCounting aiueo iroha decimalFullWidth decimalHalfWidth japaneseLegal japaneseDigitalTenThousand decimalEnclosedCircle decimalFullWidth2 aiueoFullWidth irohaFullWidth decimalZero bullet ganada chosung decimalEnclosedFullstop decimalEnclosedParen decimalEnclosedCircleChinese ideographEnclosedCircle ideographTraditional ideographZodiac ideographZodiacTraditional taiwaneseCounting ideographLegalTraditional taiwaneseCountingThousand taiwaneseDigital chineseCounting chineseLegalSimplified chineseCountingThousand koreanDigital koreanCounting koreanLegal koreanDigital2";
const EDGES: [&str; 5] = ["top", "left", "bottom", "right", "between"];
const DEEP: usize = 16;
/// 꾸밈을 풀어 보는 양(바이트)의 한계. 작은 파일이 긴 꾸밈을 수없이 가리킬 수 있다.
const WORK: usize = 1 << 31;

/// 꾸밈 명령의 (번호, 값). 길이가 정해지지 않은 것은 길이를 뗀 값이다.
fn sprms(b: &[u8]) -> impl Iterator<Item = (u16, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at + 2 >= b.len() { return None }
        let op = u16_at(b, at);
        let (skip, n) = match op >> 13 {
            0 | 1 => (0, 1), 2 | 4 | 5 => (0, 2), 3 => (0, 4), 7 => (0, 3),
            _ if op == 0xd608 => (2, (u16_at(b, at + 2) as usize).saturating_sub(1)),
            _ if op == 0xc615 && b[at + 2] == 255 => { let d = u8_at(b, at + 3) as usize; (1, 2 + d * 4 + u8_at(b, at + 4 + d * 4) as usize * 3) }
            _ => (1, b[at + 2] as usize),
        };
        let v = cut(b, at + 2 + skip, n);
        at += 2 + skip + n;
        Some((op, v))
    })
}
fn color(c: u32) -> String { if c >> 24 == 255 { "auto".into() } else { format!("{:02X}{:02X}{:02X}", c & 255, c >> 8 & 255, c >> 16 & 255) } }
fn ico(i: u8) -> &'static str { COLORS.get(i as usize).copied().unwrap_or("auto") }
/// 테두리 하나. 4바이트이면 97의 것, 8바이트이면 2000부터의 것이다.
fn brc(tag: &str, b: &[u8]) -> String {
    const KINDS: [&str; 28] = ["nil", "single", "thick", "double", "single", "single", "dotted", "dashed", "dotDash", "dotDotDash", "triple", "thinThickSmallGap", "thickThinSmallGap", "thinThickThinSmallGap", "thinThickMediumGap", "thickThinMediumGap", "thinThickThinMediumGap", "thinThickLargeGap", "thickThinLargeGap", "thinThickThinLargeGap", "wave", "doubleWave", "dashSmallGap", "dashDotStroked", "threeDEmboss", "threeDEngrave", "outset", "inset"];
    let (c, b, more) = if b.len() >= 8 { (color(u32_at(b, 0)), &b[4..], u8_at(b, 6)) } else { (ico(u8_at(b, 2)).into(), b, u8_at(b, 3)) };
    match KINDS.get(u8_at(b, 1) as usize) { Some(&"nil") | None => format!("<w:{tag} w:val=\"nil\"/>"), Some(k) => format!("<w:{tag} w:val=\"{k}\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{c}\"/>", u8_at(b, 0).max(2), more & 31) }
}
fn shd(fore: &str, back: &str, kind: u16) -> String {
    let k = match kind { 0 => "clear".into(), 1 => "solid".into(), 2..=13 => format!("pct{}", [5, 10, 20, 25, 30, 40, 50, 60, 70, 75, 80, 90][kind as usize - 2]), 14..=25 => ["horzStripe", "vertStripe", "reverseDiagStripe", "diagStripe", "horzCross", "diagCross", "thinHorzStripe", "thinVertStripe", "thinReverseDiagStripe", "thinDiagStripe", "thinHorzCross", "thinDiagCross"][kind as usize - 14].into(), _ => return String::new() };
    format!("<w:shd w:val=\"{k}\" w:color=\"{fore}\" w:fill=\"{back}\"/>")
}
fn shd80(v: u16) -> String { if v == 0xffff { String::new() } else { shd(ico(v as u8 & 31), ico((v >> 5) as u8 & 31), v >> 10) } }
fn shd_new(b: &[u8]) -> String { let (f, k) = (u32_at(b, 0), u32_at(b, 4)); if b.len() < 10 || f == u32::MAX && k == u32::MAX { String::new() } else { shd(&color(f), &color(k), u16_at(b, 8)) } }
/// 고친 때
fn date(v: u32) -> String { if v == 0 { String::new() } else { format!(" w:date=\"{:04}-{:02}-{:02}T{:02}:{:02}:00Z\"", 1900 + (v >> 20 & 511), (v >> 16 & 15).clamp(1, 12), (v >> 11 & 31).clamp(1, 31), (v >> 6 & 31).min(23), (v & 63).min(59)) } }

/// 글자 꾸밈. `slots`는 적을 차례대로 모은다.
#[derive(Default, Clone)]
struct Chp { slots: BTreeMap<u8, String>, fonts: [Option<u16>; 3], special: bool, pic: Option<u32>, data: bool, sym: Option<(u16, u16)>, edits: [(bool, u16, u32); 2] }
/// 문단 꾸밈
#[derive(Default, Clone)]
struct Pap<'a> { istd: u16, slots: BTreeMap<u8, String>, itap: usize, tabled: bool, row: bool, inner_cell: bool, inner_row: bool, num: [Option<u16>; 2], ind: BTreeMap<&'static str, i32>, gaps: BTreeMap<&'static str, i32>, line: Option<(i16, bool)>, edges: [Option<String>; 5], tabs: BTreeMap<i16, Option<u8>>, frame: BTreeMap<&'static str, String>, tap: Vec<(u16, &'a [u8])> }
#[derive(Clone, Copy)]
struct Letter { c: u16, prm: u16, fc: u32 }
struct Para<'a> { from: usize, to: usize, pap: Pap<'a>, mark: u16 }
#[derive(Default)]
struct Style<'a> { name: String, kind: u8, base: u16, next: u16, sti: u16, hidden: bool, pap: &'a [u8], chp: &'a [u8], toggles: [bool; 8] }
#[derive(Default)]
struct Cell { flags: u16, edges: [String; 4], shade: String }
#[derive(Default)]
struct Row { at: Vec<i32>, cells: Vec<Cell>, height: i16, head: bool, whole: bool, jc: u16, gap: i16, indent: Option<i16>, borders: Vec<String>, pad: String }

/// 문서 속 이야기 하나(본문, 머리글, 각주, …)를 쓰는 동안의 자리
struct Doc<'a> {
    main: &'a [u8], table: &'a [u8], data: &'a [u8],
    text: Vec<Letter>, prcs: Vec<&'a [u8]>, chps: Vec<(u32, u32, &'a [u8])>, paps: Vec<(u32, u32, &'a [u8])>,
    styles: Vec<Style<'a>>, fonts: Vec<String>, usual: [u16; 3], writers: Vec<String>,
    /// 구역이 끝나는 자리
    ends: Vec<usize>,
    /// 그 자리에서 적을 것(책갈피, 메모의 범위)과 각주·미주·메모의 번호
    marks: BTreeMap<usize, String>, notes: HashMap<usize, String>,
    /// 떠 있는 도형: 글 자리 → (번호, 자리, 깃발)
    spas: HashMap<usize, &'a [u8]>, shapes: HashMap<u32, Shape<'a>>, album: Album<'a>, boxes: [Vec<(usize, usize)>; 2],
    pack: Pack, links: Links, pics: HashMap<u32, Option<String>>, id: usize, header: bool, fields: Vec<bool>, deep: usize, work: usize, big: bool,
}
impl Host for Doc<'_> {
    fn scheme(&self, _: u8) -> Ink { Ink::Rgb([0; 3]) }
    fn pic(&mut self, i: u32) -> Option<String> { let n = self.album.get(i, &mut self.pack)?; Some(self.links.add("image", n.strip_prefix("word/")?)) }
}

/// FIB의 `n`번째 표
fn span<'a>(main: &[u8], table: &'a [u8], n: usize) -> &'a [u8] { cut(table, u32_at(main, 154 + n * 8) as usize, u32_at(main, 158 + n * 8) as usize) }
/// 자리들(n+1개)과 그 사이의 값들
fn plc(b: &[u8], size: usize) -> (Vec<usize>, Vec<&[u8]>) {
    if b.len() < 4 { return (vec![], vec![]) }
    let n = (b.len() - 4) / (4 + size);
    ((0..=n).map(|i| u32_at(b, i * 4) as usize).collect(), if size == 0 { vec![] } else { cut(b, n * 4 + 4, n * size).chunks_exact(size).collect() })
}
/// 글 목록. 낱낱의 뒤에 `extra`바이트가 붙는다.
fn sttb(b: &[u8]) -> Vec<(String, &[u8])> {
    let wide_ = u16_at(b, 0) == 0xffff;
    let at0 = if wide_ { 2 } else { 0 };
    let (n, extra) = (u16_at(b, at0) as usize, u16_at(b, at0 + 2) as usize);
    let mut at = at0 + 4;
    (0..n).map_while(|_| {
        if at >= b.len() { return None }
        let (t, len) = if wide_ { let n = u16_at(b, at) as usize; (wide(cut(b, at + 2, n * 2)), 2 + n * 2) } else { let n = b[at] as usize; (thin(cut(b, at + 1, n)), 1 + n) };
        let more = cut(b, at + len, extra);
        at += len + extra;
        Some((t, more))
    }).collect()
}
/// 512바이트 쪽들에 흩어진 꾸밈: (파일 자리의 처음, 끝, 명령들)
fn pages<'a>(main: &'a [u8], list: &[u8], para: bool) -> Vec<(u32, u32, &'a [u8])> {
    let mut o = vec![];
    for p in plc(list, 4).1 {
        let page = cut(main, (u32_at(p, 0) & 0x3f_ffff) as usize * 512, 512);
        let n = u8_at(page, 511) as usize;
        for i in 0..n {
            let at = u8_at(page, n * 4 + 4 + i * if para { 13 } else { 1 }) as usize * 2;
            let own = match u8_at(page, at) as usize { _ if at == 0 => &[][..], 0 if para => cut(page, at + 2, u8_at(page, at + 1) as usize * 2), n if para => cut(page, at + 1, n * 2 - 1), n => cut(page, at + 1, n) };
            o.push((u32_at(page, i * 4), u32_at(page, i * 4 + 4), own));
        }
        if o.len() > main.len() { break }
    }
    o.sort_by_key(|r| r.0);
    o
}
fn find<'a>(l: &[(u32, u32, &'a [u8])], fc: u32) -> (usize, &'a [u8]) {
    let i = l.partition_point(|r| r.0 <= fc);
    match i.checked_sub(1).map(|i| l[i]) { Some((_, to, b)) if fc < to => (i, b), _ => (0, &[]) }
}

pub fn convert(o: &Ole, password: Option<&str>) -> Res<(Vec<u8>, bool)> {
    let mut main = o.read("WordDocument").ok_or("Word 문서가 아니거나 손상된 파일입니다.")?;
    if u16_at(&main, 0) != 0xa5ec || main.len() < 512 { return Err(if matches!(u16_at(&main, 0), 0xa5dc | 0xa5db | 0xa59b | 0xa59c) { "Word 95 이전 형식은 열 수 없습니다. Word나 LibreOffice에서 .docx로 저장해 주세요.".into() } else { crypt::BROKEN.into() }) }
    let flags = u16_at(&main, 10);
    let mut table = o.read(if flags & 0x200 != 0 { "1Table" } else { "0Table" }).or_else(|| o.read(if flags & 0x200 != 0 { "0Table" } else { "1Table" })).ok_or(crypt::BROKEN)?;
    let mut data = o.read("Data").unwrap_or_default();
    let sealed = flags & 0x100 != 0;
    if sealed {
        if flags & 0x8000 != 0 { return Err(crypt::UNKNOWN.into()) }
        let head = cut(&table, 0, u32_at(&main, 14) as usize).to_vec();
        let key = ask(password, |p| Cipher::new(&head, p))?;
        // 앞의 68바이트와 암호 정보는 잠그지 않는다.
        key.stream(&mut main, 68, 512);
        key.stream(&mut table, head.len(), 512);
        key.stream(&mut data, 0, 512);
    }
    write(&main, &table, &data, &Info::read(o)).map(|b| (b, sealed))
}

fn write(main: &[u8], table: &[u8], data: &[u8], info: &Info) -> Res<Vec<u8>> {
    let tab = |n| span(main, table, n);
    let count = |i: usize| u32_at(main, 76 + i * 4) as usize;
    // 조각 표: 꾸밈 명령 몇 개가 앞에 올 수 있다.
    let (mut clx, mut prcs) = (tab(33), vec![]);
    while u8_at(clx, 0) == 1 { let n = u16_at(clx, 1) as usize; prcs.push(cut(clx, 3, n)); clx = cut(clx, 3 + n, usize::MAX); }
    let (cps, pcds) = plc(cut(clx, 5, u32_at(clx, 1) as usize), 8);
    let mut text = vec![];
    for (i, p) in pcds.iter().enumerate() {
        let (n, fc) = (cps[i + 1].saturating_sub(cps[i]), u32_at(p, 2));
        let (thin_, at) = (fc & 0x4000_0000 != 0, (fc & 0x3fff_ffff) as usize);
        let (at, size) = if thin_ { (at / 2, 1) } else { (at, 2) };
        let b = cut(main, at, n.saturating_mul(size));
        // 조각이 같은 자리를 거듭 가리켜도 글이 파일보다 길어질 수는 없다.
        if text.len() + b.len() > main.len() { return Err(BIG.into()) }
        text.extend(b.chunks_exact(size).enumerate().map(|(k, c)| Letter { c: if size == 2 { u16_at(c, 0) } else if (0x80..0xa0).contains(&c[0]) { page(1252).decode_without_bom_handling(c).0.encode_utf16().next().unwrap_or(0) } else { c[0] as u16 }, prm: u16_at(p, 6), fc: (at + k * size) as u32 }));
    }
    if text.is_empty() { return Err("문서에서 글을 찾지 못했습니다. 손상된 파일일 수 있습니다.".into()) }
    // 본문, 각주, 머리글, (매크로), 메모, 미주, 글 상자, 머리글의 글 상자가 이어져 있다.
    let mut base = [0; 9];
    for i in 0..8 { base[i + 1] = (base[i] + count(i)).min(text.len()); }
    let body = if base[1] == 0 { text.len() } else { base[1] };
    let fonts = { let b = tab(15); let mut at = 4; (0..u16_at(b, 0)).map_while(|_| { let n = *b.get(at)? as usize + 1; let t = wide(cut(b, at + 40, n.saturating_sub(40))); at += n; Some(t.split('\0').next().unwrap_or("").to_string()) }).collect() };
    let (seds, sed) = plc(tab(6), 12);
    let mut ends: Vec<usize> = seds.iter().skip(1).map(|e| (*e).min(body)).collect();
    if ends.last() != Some(&body) { ends.pop(); ends.push(body) }
    let stories = |n: usize, from: usize, end: usize| { let c = plc(tab(n), 22).0; c.windows(2).map(|w| ((from + w[0]).min(end), (from + w[1]).min(end))).collect::<Vec<_>>() };
    let mut shapes = HashMap::new();
    let art = tab(50);
    let first = recs(art).next().map_or(0, |r| 8 + r.body.len());
    let mut at = first;
    while at + 9 < art.len() {
        let one = cut(art, at + 1, 8 + u32_at(art, at + 5) as usize);
        for s in art::drawing(one).1 { shapes.insert(s.id, s); }
        at += 1 + one.len();
    }
    let spas = [(40, 0, body), (41, base[2], base[3])].into_iter().flat_map(|(n, from, end)| { let (c, s) = plc(tab(n), 26); s.into_iter().zip(c).filter(move |(_, c)| from + c < end).map(move |(s, c)| (from + c, s)) }).collect();
    let mut d = Doc {
        main, table, data, text, prcs, chps: pages(main, tab(12), false), paps: pages(main, tab(13), true), styles: vec![], fonts, usual: [0; 3], writers: sttb(tab(51)).into_iter().map(|s| s.0).collect(), ends,
        marks: BTreeMap::new(), notes: HashMap::new(), spas, shapes, album: Album::new(art, main, "word"), boxes: [stories(56, base[6], base[7]), stories(58, base[7], base[8])],
        pack: Pack::new(), links: Links::default(), pics: HashMap::new(), id: 0, header: false, fields: vec![], deep: 0, work: 0, big: false,
    };
    d.read_styles(tab(1));
    let dop = tab(31);

    // 책갈피와 메모의 범위
    let (from, to) = (plc(tab(22), 4), plc(tab(23), 0).0);
    for (i, ((name, _), (at, f))) in sttb(tab(21)).iter().zip(from.0.iter().zip(&from.1)).enumerate() {
        let end = to.get(u16_at(f, 0) as usize).copied().unwrap_or(*at).max(*at);
        *d.marks.entry(end).or_default() += &format!("<w:bookmarkEnd w:id=\"{i}\"/>");
        let s = d.marks.entry(*at).or_default();
        let open = format!("<w:bookmarkStart w:id=\"{i}\" w:name=\"{}\"/>", esc(name));
        // 빈 책갈피는 여는 것이 먼저 와야 한다.
        if end == *at { *s = format!("{open}{s}") } else { *s += &open }
    }
    let owners: Vec<String> = { let b = tab(36); let mut at = 0; std::iter::from_fn(|| { if at + 2 > b.len() { return None } let n = u16_at(b, at) as usize; let t = wide(cut(b, at + 2, n * 2)); at += 2 + n * 2; Some(t) }).collect() };
    let mut parts: Vec<(&'static str, String, Links)> = vec![];
    let (tags, starts, stops) = (sttb(tab(37)), plc(tab(42), 4), plc(tab(43), 0).0);
    let (at, who) = plc(tab(4), 30);
    if !who.is_empty() {
        let texts = plc(tab(5), 0).0;
        let mut o = String::new();
        for (i, (at, w)) in at.iter().zip(&who).enumerate() {
            let tag = u32_at(w, 26);
            if let Some(k) = tags.iter().position(|t| tag != u32::MAX && u32_at(t.1, 2) == tag) {
                if let (Some(a), Some(b)) = (starts.0.get(k), starts.1.get(k).and_then(|f| stops.get(u16_at(f, 0) as usize))) {
                    *d.marks.entry(*a).or_default() += &format!("<w:commentRangeStart w:id=\"{i}\"/>");
                    *d.marks.entry(*b.max(a)).or_default() += &format!("<w:commentRangeEnd w:id=\"{i}\"/>");
                }
            }
            d.notes.insert(*at, format!("<w:commentReference w:id=\"{i}\"/>"));
            let (a, b) = (texts.get(i).copied().unwrap_or(0), texts.get(i + 1).copied().unwrap_or(0));
            let inner = d.story((base[4] + a).min(base[5]), (base[4] + b).min(base[5]));
            let _ = write!(o, "<w:comment w:id=\"{i}\" w:author=\"{}\" w:initials=\"{}\">{inner}</w:comment>", esc(owners.get(u16_at(w, 20) as usize).map_or("", |n| n)), esc(&wide(cut(w, 2, (u16_at(w, 0) as usize).min(9) * 2))));
        }
        parts.push(("comments", o, std::mem::take(&mut d.links)));
    }
    let mut noted = [false; 2];
    for (k, (tag, r, t, from, end)) in [("footnote", 2, 3, base[1], base[2]), ("endnote", 46, 47, base[5], base[6])].into_iter().enumerate() {
        let ((at, kinds), texts) = (plc(tab(r), 2), plc(tab(t), 0).0);
        if kinds.is_empty() { continue }
        noted[k] = true;
        let line = |i: i32, n: &str| format!("<w:{tag} w:type=\"{n}\" w:id=\"{i}\"><w:p><w:r><w:{n}/></w:r></w:p></w:{tag}>");
        let mut o = line(-1, "separator") + &line(0, "continuationSeparator");
        for (i, (at, kind)) in at.iter().zip(&kinds).enumerate() {
            d.notes.insert(*at, format!("<w:{tag}Reference{} w:id=\"{}\"/>", if u16_at(kind, 0) == 0 { " w:customMarkFollows=\"1\"" } else { "" }, i + 1));
            let (a, b) = (texts.get(i).copied().unwrap_or(0), texts.get(i + 1).copied().unwrap_or(0));
            let inner = d.story((from + a).min(end), (from + b).min(end));
            let _ = write!(o, "<w:{tag} w:id=\"{}\">{inner}</w:{tag}>", i + 1);
        }
        parts.push((if k == 0 { "footnotes" } else { "endnotes" }, o, std::mem::take(&mut d.links)));
    }

    // 구역마다 머리글과 바닥글이 여섯 개씩(짝수 쪽, 보통, 첫 쪽) 있다. 비었으면 앞 구역의 것을 쓴다.
    let heads = plc(tab(11), 0).0;
    let mut top = Links::default();
    let mut refs: Vec<String> = vec![];
    for s in 0..d.ends.len() {
        let mut l = String::new();
        for k in 0..6 {
            let (Some(a), Some(b)) = (heads.get(6 + s * 6 + k), heads.get(7 + s * 6 + k)) else { continue };
            let (a, b) = ((base[2] + a).min(base[3]), (base[2] + b).min(base[3]));
            // 이야기의 마지막 문단 끝은 자리만 지킨다.
            if b <= a + 1 { continue }
            d.header = true;
            let (o, tag) = (d.story(a, b - 1), if k == 2 || k == 3 || k == 5 { ("ftr", "footer") } else { ("hdr", "header") });
            d.header = false;
            let name = format!("{}{}.xml", tag.1, refs.len() * 6 + k + 1);
            let links = std::mem::take(&mut d.links);
            d.pack.part(&format!("word/{name}"), if tag.1 == "header" { "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml" } else { "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml" }, &format!("<w:{0} {NS} mc:Ignorable=\"\">{o}</w:{0}>", tag.0), &links)?;
            let _ = write!(l, "<w:{}Reference w:type=\"{}\" r:id=\"{}\"/>", tag.1, ["even", "default", "even", "default", "first", "first"][k], top.add(tag.1, &name));
        }
        refs.push(l);
    }

    // 본문
    d.links = top;
    let mut o = String::new();
    let mut from = 0;
    let ends = d.ends.clone();
    for (s, end) in ends.iter().enumerate() {
        let sect = section(cut(main, u32_at(sed.get(s).copied().unwrap_or(&[0xff; 12]), 2) as usize, usize::MAX), &refs[s]);
        if s + 1 < ends.len() {
            let mut inner = d.story(from, *end);
            // 구역은 마지막 문단에 적는다. 표로 끝났으면 빈 문단을 둔다.
            let at = inner.rfind("</w:p>").filter(|at| at + 6 == inner.len()).and_then(|_| inner.rfind("<w:p>"));
            match at {
                Some(at) if inner[at..].starts_with("<w:p><w:pPr>") => { let e = at + inner[at..].find("</w:pPr>").unwrap_or(5); inner.insert_str(e, &sect) }
                Some(at) => inner.insert_str(at + 5, &format!("<w:pPr>{sect}</w:pPr>")),
                None => { let _ = write!(inner, "<w:p><w:pPr>{sect}</w:pPr></w:p>"); }
            }
            o += &inner;
        } else { o += &d.story(from, *end); o += &sect }
        from = *end;
        if d.big || o.len() > MAX_OUT { return Err(BIG.into()) }
    }

    for (name, inner, links) in parts {
        d.links.add(name, &format!("{name}.xml"));
        let kind = match name { "comments" => "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml", "footnotes" => "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml", _ => "application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml" };
        d.pack.part(&format!("word/{name}.xml"), kind, &format!("<w:{name} {NS}>{inner}</w:{name}>"), &links)?;
    }
    let none = Links::default();
    let styles = d.styles_xml();
    d.pack.part("word/styles.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml", &styles, &none)?;
    d.links.add("styles", "styles.xml");
    if let Some(n) = d.numbering() {
        d.pack.part("word/numbering.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml", &n, &none)?;
        d.links.add("numbering", "numbering.xml");
    }
    let note = |on: bool, tag: &str| if on { format!("<w:{tag}Pr><w:{tag} w:id=\"-1\"/><w:{tag} w:id=\"0\"/></w:{tag}Pr>") } else { String::new() };
    let settings = format!("<w:settings {NS}>{}<w:defaultTabStop w:val=\"{}\"/>{}{}</w:settings>", if u8_at(dop, 0) & 1 != 0 { "<w:evenAndOddHeaders/>" } else { "" }, Some(u16_at(dop, 10)).filter(|v| *v > 0).unwrap_or(720), note(noted[0], "footnote"), note(noted[1], "endnote"));
    // 짝수 쪽 설정은 탭 뒤에 온다.
    let settings = if u8_at(dop, 0) & 1 != 0 { settings.replacen("<w:evenAndOddHeaders/>", "", 1).replacen("\"/>", "\"/><w:evenAndOddHeaders/>", 1) } else { settings };
    d.pack.part("word/settings.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml", &settings, &none)?;
    d.links.add("settings", "settings.xml");
    if d.big { return Err(BIG.into()) }
    d.pack.part("word/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml", &format!("<w:document {NS}><w:body>{o}</w:body></w:document>"), &d.links)?;
    d.pack.finish("word/document.xml", info)
}

/// 구역의 종이, 여백, 단, 쪽 번호
fn section(b: &[u8], refs: &str) -> String {
    let (mut size, mut mar, mut cols, mut wide_) = ([12240, 15840], [1440, 1800, 1440, 1800, 720, 720, 0i32], (1, 720, false, true), false);
    let (mut each, mut kind, mut num, mut start, mut again, mut title, mut mid, mut grid, mut flow) = (BTreeMap::<u8, [u16; 2]>::new(), 2, 0, None, false, false, 0, [0u32; 3], 0);
    let mut edges: [Option<String>; 4] = Default::default();
    for (op, v) in sprms(cut(b, 2, u16_at(b, 0) as usize)) {
        let n = u16_at(v, 0);
        match op {
            0x3009 => kind = v[0], 0x300a => title = v[0] != 0, 0x500b => cols.0 = n as u32 + 1, 0x900c => cols.1 = n, 0x3019 => cols.2 = v[0] != 0, 0x3005 => cols.3 = v[0] != 0,
            0xf203 | 0xf204 => each.entry(v[0]).or_default()[(op & 1 == 0) as usize] = u16_at(v, 1),
            0x301d => wide_ = v[0] == 2, 0xb01f => size[0] = n, 0xb020 => size[1] = n,
            0xb021 => mar[3] = n as i32, 0xb022 => mar[1] = n as i32, 0x9023 => mar[0] = n as i16 as i32, 0x9024 => mar[2] = n as i16 as i32, 0xb025 => mar[6] = n as i32, 0xb017 => mar[4] = n as i32, 0xb018 => mar[5] = n as i32,
            0x300e => num = v[0], 0x501c => start = Some(n as u32), 0x7044 => start = Some(u32_at(v, 0)), 0x3011 => again = v[0] != 0, 0x301a => mid = v[0],
            0x9031 => grid[1] = n as u32, 0x5032 => grid[0] = n as u32, 0x7030 => grid[2] = u32_at(v, 0), 0x5033 => flow = n,
            0x702b..=0x702e if u32_at(v, 0) != 0 => { let i = (op - 0x702b) as usize; edges[i] = Some(brc(EDGES[i], v)) }
            0xd234..=0xd237 if u8_at(v, 5) != 0 => { let i = (op - 0xd234) as usize; edges[i] = Some(brc(EDGES[i], v)) }
            _ => {}
        }
    }
    let mut o = format!("<w:sectPr>{refs}<w:type w:val=\"{}\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"{}/>", ["continuous", "nextColumn", "nextPage", "evenPage", "oddPage"].get(kind as usize).unwrap_or(&"nextPage"), size[0].max(144), size[1].max(144), if wide_ { " w:orient=\"landscape\"" } else { "" });
    let _ = write!(o, "<w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"{}\"/>", mar[0], mar[1], mar[2], mar[3], mar[4], mar[5], mar[6]);
    if edges.iter().any(|e| e.is_some()) { let _ = write!(o, "<w:pgBorders w:offsetFrom=\"text\">{}</w:pgBorders>", edges.into_iter().flatten().collect::<String>()); }
    if start.is_some() || num > 0 { let _ = write!(o, "<w:pgNumType w:fmt=\"{}\"{}/>", FORMATS.split(' ').nth(num as usize).unwrap_or("decimal"), start.filter(|_| again).map_or(String::new(), |s| format!(" w:start=\"{s}\""))); }
    let _ = write!(o, "<w:cols w:num=\"{}\" w:space=\"{}\"{}{}", cols.0.min(45), cols.1, if cols.2 { " w:sep=\"1\"" } else { "" }, if cols.3 || cols.0 < 2 || each.is_empty() { "/>".into() } else { format!(" w:equalWidth=\"0\">{}</w:cols>", each.values().take(cols.0 as usize).map(|c| format!("<w:col w:w=\"{}\" w:space=\"{}\"/>", c[0], c[1])).collect::<String>()) });
    if mid > 0 { let _ = write!(o, "<w:vAlign w:val=\"{}\"/>", ["top", "center", "both", "bottom"].get(mid as usize).unwrap_or(&"top")); }
    if title { o += "<w:titlePg/>" }
    if flow > 0 { let _ = write!(o, "<w:textDirection w:val=\"{}\"/>", if flow == 1 || flow == 5 { "tbRl" } else { "lrTb" }); }
    if grid[1] > 0 { let _ = write!(o, "<w:docGrid w:type=\"{}\" w:linePitch=\"{}\"{}/>", ["default", "linesAndChars", "lines", "snapToChars"].get(grid[0] as usize).unwrap_or(&"default"), grid[1], if grid[2] != 0 { format!(" w:charSpace=\"{}\"", grid[2] as i32) } else { String::new() }); }
    o + "</w:sectPr>"
}

const TOGGLES: [(u16, u8, &str); 8] = [(0x835, 2, "b"), (0x836, 4, "i"), (0x837, 8, "strike"), (0x838, 10, "outline"), (0x839, 11, "shadow"), (0x83a, 7, "smallCaps"), (0x83b, 6, "caps"), (0x83c, 16, "vanish")];

impl<'a> Doc<'a> {
    // ───────────── 꾸밈 ─────────────

    /// 글자 꾸밈 명령을 더한다. `under`: 스타일에서 켜져 있는 것
    fn chp(&mut self, c: &mut Chp, b: &'a [u8], under: &[bool; 8]) {
        self.spend(b.len());
        for (op, v) in sprms(b) {
            let (n, one) = (u16_at(v, 0), u8_at(v, 0));
            let mut put = |i: u8, s: String| { c.slots.insert(i, s); };
            if let Some(k) = TOGGLES.iter().position(|t| t.0 == op) {
                let (_, at, tag) = TOGGLES[k];
                match one { 0x80 => { c.slots.remove(&at); } _ => put(at, if (one == 0x81) != (one == 0x81 && under[k]) || one == 1 { format!("<w:{tag}/>") } else { format!("<w:{tag} w:val=\"0\"/>") }) }
                continue;
            }
            match op {
                0x4a30 => if self.styles.get(n as usize).is_some_and(|s| s.kind == 2) && n != 10 { put(0, format!("<w:rStyle w:val=\"s{n}\"/>")) },
                0x2a33 => { let keep = c.slots.remove(&0); c.slots.clear(); c.slots.extend(keep.map(|k| (0, k))); c.fonts = [None; 3] }
                0x4a4f..=0x4a51 => c.fonts[(op - 0x4a4f) as usize] = Some(n),
                0x2a53 => put(9, format!("<w:dstrike w:val=\"{}\"/>", (one != 0) as u8)),
                0x858 => put(12, format!("<w:emboss w:val=\"{}\"/>", (one != 0) as u8)), 0x854 => put(13, format!("<w:imprint w:val=\"{}\"/>", (one != 0) as u8)),
                0x2a42 => put(18, format!("<w:color w:val=\"{}\"/>", ico(one))),
                0x6870 => put(18, format!("<w:color w:val=\"{}\"/>", color(u32_at(v, 0)))),
                0x8840 => put(19, format!("<w:spacing w:val=\"{}\"/>", n as i16)),
                0x4852 => if (1..=600).contains(&n) { put(20, format!("<w:w w:val=\"{n}\"/>")) },
                0x484b => put(21, format!("<w:kern w:val=\"{n}\"/>")),
                0x4845 => put(22, format!("<w:position w:val=\"{}\"/>", n as i16)),
                0x4a43 => if (2..=3276).contains(&n) { put(23, format!("<w:sz w:val=\"{n}\"/><w:szCs w:val=\"{n}\"/>")) },
                0x2a0c => put(25, format!("<w:highlight w:val=\"{}\"/>", PENS.get(one as usize).unwrap_or(&"none"))),
                0x2a3e => put(26, format!("<w:u w:val=\"{}\"{}/>", match one { 0 => "none", 2 => "words", 3 => "double", 4 => "dotted", 6 => "thick", 7 => "dash", 9 => "dotDash", 10 => "dotDotDash", 11 => "wave", 20 => "dottedHeavy", 23 => "dashedHeavy", 25 => "dashDotHeavy", 26 => "dashDotDotHeavy", 27 => "wavyHeavy", 39 => "dashLong", 43 => "wavyDouble", 55 => "dashLongHeavy", _ => "single" }, "")),
                0x6865 => put(28, if u8_at(v, 1) == 0 { String::new() } else { brc("bdr", v) }), 0xca72 => put(28, if u8_at(v, 5) == 0 { String::new() } else { brc("bdr", v) }),
                0x4866 => put(29, shd80(n)), 0xca71 => put(29, shd_new(v)),
                0x2a48 => put(31, format!("<w:vertAlign w:val=\"{}\"/>", ["baseline", "superscript", "subscript"].get(one as usize).unwrap_or(&"baseline"))),
                0x2a34 => put(34, format!("<w:em w:val=\"{}\"/>", ["none", "dot", "comma", "circle", "underDot"].get(one as usize).unwrap_or(&"none"))),
                0x855 => c.special = one != 0, 0x806 => c.data = one != 0, 0x6a03 => c.pic = Some(u32_at(v, 0)), 0x6a09 => c.sym = Some((n, u16_at(v, 2))),
                0x801 => c.edits[0].0 = one != 0, 0x4804 => c.edits[0].1 = n, 0x6805 => c.edits[0].2 = u32_at(v, 0),
                0x800 => c.edits[1].0 = one != 0, 0x4863 => c.edits[1].1 = n, 0x6864 => c.edits[1].2 = u32_at(v, 0),
                _ => {}
            }
        }
    }
    fn chp_xml(&self, c: &Chp) -> String {
        let mut o = c.slots.get(&0).cloned().unwrap_or_default();
        if c.fonts.iter().any(|f| f.is_some()) {
            o += "<w:rFonts";
            for (f, tag) in c.fonts.iter().zip(["ascii", "eastAsia", "hAnsi"]) { if let Some(n) = f.and_then(|f| self.fonts.get(f as usize)).filter(|n| !n.is_empty()) { let _ = write!(o, " w:{tag}=\"{}\"", esc(n)); } }
            o += "/>";
        }
        c.slots.range(1..).for_each(|(_, s)| o += s);
        o
    }
    fn pap(&mut self, p: &mut Pap<'a>, b: &'a [u8], deep: usize) {
        self.spend(b.len());
        for (op, v) in sprms(b) {
            let (n, one) = (u16_at(v, 0), u8_at(v, 0));
            let short = n as i16 as i32;
            let mut on = |i: u8, tag: &str| { p.slots.insert(i, if one != 0 { format!("<w:{tag}/>") } else { format!("<w:{tag} w:val=\"0\"/>") }); };
            match op {
                0x4600 => p.istd = n,
                0x2405 => on(2, "keepLines"), 0x2406 => on(1, "keepNext"), 0x2407 => on(3, "pageBreakBefore"), 0x2431 => on(5, "widowControl"), 0x240c => on(7, "suppressLineNumbers"), 0x242a => on(11, "suppressAutoHyphens"),
                0x2433 => on(12, "kinsoku"), 0x2434 => on(13, "wordWrap"), 0x2435 => on(14, "overflowPunct"), 0x2436 => on(15, "topLinePunct"), 0x2437 => on(16, "autoSpaceDE"), 0x2438 => on(17, "autoSpaceDN"), 0x2441 => on(18, "bidi"), 0x2448 => on(19, "adjustRightInd"), 0x2447 => on(20, "snapToGrid"), 0x246d => on(23, "contextualSpacing"),
                0x2403 | 0x2461 => { p.slots.insert(26, format!("<w:jc w:val=\"{}\"/>", ["left", "center", "right", "both", "distribute"].get(one as usize).unwrap_or(&"left"))); }
                0x4439 => { p.slots.insert(28, format!("<w:textAlignment w:val=\"{}\"/>", ["top", "center", "baseline", "bottom", "auto"].get(n as usize).unwrap_or(&"auto"))); }
                0x2640 => { p.slots.insert(30, if one < 9 { format!("<w:outlineLvl w:val=\"{one}\"/>") } else { String::new() }); }
                0x442d => { p.slots.insert(9, shd80(n)); } 0xc64d => { p.slots.insert(9, shd_new(v)); }
                0x260a => p.num[0] = Some(one.min(8) as u16), 0x460b => p.num[1] = Some(n),
                0x840f | 0x845e => { p.ind.insert("left", short); } 0x840e | 0x845d => { p.ind.insert("right", short); }
                0x8411 | 0x8460 => { p.ind.remove("firstLine"); p.ind.remove("hanging"); p.ind.insert(if short < 0 { "hanging" } else { "firstLine" }, short.abs()); }
                0x4456 => { p.ind.insert("leftChars", short); } 0x4455 => { p.ind.insert("rightChars", short); } 0x4457 => { p.ind.insert(if short < 0 { "hangingChars" } else { "firstLineChars" }, short.abs()); }
                0xa413 => { p.gaps.insert("before", n as i32); } 0xa414 => { p.gaps.insert("after", n as i32); } 0x4458 => { p.gaps.insert("beforeLines", short); } 0x4459 => { p.gaps.insert("afterLines", short); }
                0x245b => { p.gaps.insert("beforeAutospacing", (one != 0) as i32); } 0x245c => { p.gaps.insert("afterAutospacing", (one != 0) as i32); }
                0x6412 => p.line = Some((n as i16, u16_at(v, 2) != 0)),
                0x6424..=0x6428 => p.edges[(op - 0x6424) as usize] = Some(brc(EDGES[(op - 0x6424) as usize], v)),
                0xc64e..=0xc652 => p.edges[(op - 0xc64e) as usize] = Some(brc(EDGES[(op - 0xc64e) as usize], v)),
                0xc60d | 0xc615 => {
                    let gone = one as usize;
                    for k in 0..gone { p.tabs.insert(i16_at(v, 1 + k * 2), None); }
                    let at = 1 + gone * if op == 0xc615 { 4 } else { 2 };
                    let more = u8_at(v, at) as usize;
                    for k in 0..more { p.tabs.insert(i16_at(v, at + 1 + k * 2), Some(u8_at(v, at + 1 + more * 2 + k))); }
                }
                0x2416 => p.tabled = one != 0, 0x2417 => p.row = one != 0, 0x6649 => p.itap = u32_at(v, 0).min(64) as usize, 0x244b => p.inner_cell = one != 0, 0x244c => p.inner_row = one != 0,
                // 틀(움직이는 문단)
                0x841a => { p.frame.insert("w", n.to_string()); } 0x442b => { p.frame.insert("h", (n & 0x7fff).to_string()); p.frame.insert("hRule", if n & 0x8000 != 0 { "atLeast" } else { "exact" }.into()); }
                0x8418 => { match short { 0 => p.frame.insert("xAlign", "left".into()), -4 => p.frame.insert("xAlign", "center".into()), -8 => p.frame.insert("xAlign", "right".into()), -12 => p.frame.insert("xAlign", "inside".into()), -16 => p.frame.insert("xAlign", "outside".into()), v => p.frame.insert("x", v.to_string()) }; }
                0x8419 => { match short { 0 => None, -4 => p.frame.insert("yAlign", "top".into()), -8 => p.frame.insert("yAlign", "center".into()), -12 => p.frame.insert("yAlign", "bottom".into()), v => p.frame.insert("y", v.to_string()) }; }
                0x261b => { p.frame.insert("vAnchor", ["margin", "page", "text", "text"][(one >> 4 & 3) as usize].into()); p.frame.insert("hAnchor", ["text", "margin", "page", "text"][(one >> 6 & 3) as usize].into()); }
                0x2423 => { p.frame.insert("wrap", ["auto", "notBeside", "around", "none", "tight", "through"].get(one as usize).unwrap_or(&"auto").to_string()); }
                0x842f => { p.frame.insert("hSpace", n.to_string()); } 0x842e => { p.frame.insert("vSpace", n.to_string()); }
                // 긴 꾸밈은 따로 적혀 있다.
                0x6645 | 0x6646 if deep == 0 => { let b = cut(self.data, u32_at(v, 0) as usize, usize::MAX); self.pap(p, cut(b, 2, u16_at(b, 0) as usize), 1) }
                _ if op >> 10 & 7 == 5 => p.tap.push((op, v)),
                _ => {}
            }
        }
        if p.tabled && p.itap == 0 { p.itap = 1 }
    }
    fn pap_xml(&self, p: &Pap, style: bool) -> String {
        let mut s = p.slots.clone();
        if !style && p.istd != 0 && self.styles.get(p.istd as usize).is_some_and(|s| s.kind == 1) { s.insert(0, format!("<w:pStyle w:val=\"s{}\"/>", p.istd)); }
        if !p.frame.is_empty() && p.itap == 0 && p.frame.keys().any(|k| !matches!(*k, "hSpace" | "vSpace" | "wrap")) { s.insert(4, format!("<w:framePr{}/>", p.frame.iter().map(|(k, v)| format!(" w:{k}=\"{v}\"")).collect::<String>())); }
        if p.num[1].is_some() { s.insert(6, format!("<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>", p.num[0].unwrap_or(0), p.num[1].filter(|n| *n < 0xf800).unwrap_or(0))); }
        if p.edges.iter().any(|e| e.is_some()) { s.insert(8, format!("<w:pBdr>{}</w:pBdr>", p.edges.iter().flatten().map(|e| e.as_str()).collect::<String>())); }
        if !p.tabs.is_empty() {
            let l = p.tabs.iter().map(|(at, t)| match t { None => format!("<w:tab w:val=\"clear\" w:pos=\"{at}\"/>"), Some(t) => format!("<w:tab w:val=\"{}\"{} w:pos=\"{at}\"/>", ["left", "center", "right", "decimal", "bar", "left", "num", "left"][(t & 7) as usize], [" ", " w:leader=\"dot\"", " w:leader=\"hyphen\"", " w:leader=\"underscore\"", " w:leader=\"heavy\"", " w:leader=\"middleDot\"", "", ""][(t >> 3 & 7) as usize].trim_end()) }).collect::<String>();
            s.insert(10, format!("<w:tabs>{l}</w:tabs>"));
        }
        if !p.gaps.is_empty() || p.line.is_some() {
            let line = p.line.map_or(String::new(), |(v, many)| format!(" w:line=\"{}\" w:lineRule=\"{}\"", (v as i32).abs(), if many { "auto" } else if v < 0 { "exact" } else { "atLeast" }));
            s.insert(21, format!("<w:spacing{}{line}/>", p.gaps.iter().map(|(k, v)| format!(" w:{k}=\"{v}\"")).collect::<String>()));
        }
        if !p.ind.is_empty() { s.insert(22, format!("<w:ind{}/>", p.ind.iter().map(|(k, v)| format!(" w:{k}=\"{v}\"")).collect::<String>())); }
        s.into_values().collect()
    }
    fn spend(&mut self, n: usize) { self.work += n + 8; if self.work > WORK { self.big = true } }

    // ───────────── 스타일과 목록 ─────────────

    fn read_styles(&mut self, b: &'a [u8]) {
        let head = cut(b, 2, u16_at(b, 0) as usize);
        let (n, base) = (u16_at(head, 0) as usize, u16_at(head, 2) as usize);
        self.usual = [u16_at(head, 12), u16_at(head, 14), u16_at(head, 16)];
        let mut at = 2 + head.len();
        for _ in 0..n.min(4095) {
            if at + 2 > b.len() { break }
            let s = cut(b, at + 2, u16_at(b, at) as usize);
            at += 2 + s.len();
            let mut t = Style { base: 0xfff, ..Style::default() };
            if s.len() > base {
                let (w1, w2) = (u16_at(s, 2), u16_at(s, 4));
                (t.sti, t.kind, t.base, t.next, t.hidden) = (u16_at(s, 0) & 0xfff, w1 as u8 & 15, w1 >> 4, w2 >> 4, u16_at(s, 8) & 2 != 0);
                let len = u16_at(s, base) as usize;
                t.name = wide(cut(s, base + 2, len * 2));
                let mut k = base + 4 + len * 2;
                let mut upx = || { k += k & 1; let v = cut(s, k + 2, u16_at(s, k) as usize); k += 2 + v.len(); v };
                match t.kind { 1 => { t.pap = cut(upx(), 2, usize::MAX); t.chp = upx() } 2 => t.chp = upx(), _ => {} }
                // 바탕 스타일은 앞에 있지 않을 수도 있어 켜진 것은 나중에 센다.
            }
            self.styles.push(t);
        }
        for i in 0..self.styles.len() {
            let mut chain = vec![];
            let mut k = i;
            while let Some(s) = self.styles.get(k).filter(|_| chain.len() < DEEP) { chain.push(s.chp); k = s.base as usize }
            let mut on = [false; 8];
            for b in chain.into_iter().rev() { for (op, v) in sprms(b) { if let Some(k) = TOGGLES.iter().position(|t| t.0 == op) { on[k] = match v[0] { 0x80 => on[k], 0x81 => !on[k], v => v != 0 } } } }
            self.styles[i].toggles = on;
        }
    }
    fn styles_xml(&mut self) -> String {
        let usual = self.usual.map(Some);
        let mut o = format!("<w:styles {NS}><w:docDefaults><w:rPrDefault><w:rPr>{}<w:sz w:val=\"20\"/><w:szCs w:val=\"20\"/><w:lang w:val=\"en-US\" w:eastAsia=\"ko-KR\"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>", self.chp_xml(&Chp { fonts: usual, ..Chp::default() }));
        for i in 0..self.styles.len() {
            let s = &self.styles[i];
            if !matches!(s.kind, 1 | 2) { continue }
            let (pap, chp, kind) = (s.pap, s.chp, s.kind);
            let name = match s.sti { 0 => "Normal".into(), n @ 1..=9 => format!("heading {n}"), 65 => "Default Paragraph Font".into(), _ => s.name.split(',').next().unwrap_or("").to_string() };
            let base = self.styles.get(s.base as usize).filter(|b| b.kind == kind && s.base as usize != i).map_or(String::new(), |_| format!("<w:basedOn w:val=\"s{}\"/>", s.base));
            let next = self.styles.get(s.next as usize).filter(|n| n.kind == kind && s.next as usize != i).map_or(String::new(), |_| format!("<w:next w:val=\"s{}\"/>", s.next));
            let _ = write!(o, "<w:style w:type=\"{}\"{}{} w:styleId=\"s{i}\"><w:name w:val=\"{}\"/>{base}{next}{}{}", if kind == 1 { "paragraph" } else { "character" }, if s.sti == 0 || s.sti == 65 { " w:default=\"1\"" } else { "" }, if s.sti == 0xffe { " w:customStyle=\"1\"" } else { "" }, esc(&name), if s.hidden { "<w:semiHidden/>" } else { "" }, if matches!(s.sti, 0..=9) || s.sti == 0xffe { "<w:qFormat/>" } else { "" });
            let under = self.styles.get(self.styles[i].base as usize).map_or([false; 8], |b| b.toggles);
            if kind == 1 { let mut p = Pap::default(); self.pap(&mut p, pap, 0); let x = self.pap_xml(&p, true); if !x.is_empty() { let _ = write!(o, "<w:pPr>{x}</w:pPr>"); } }
            let mut c = Chp::default();
            self.chp(&mut c, chp, &under);
            c.slots.remove(&0);
            let x = self.chp_xml(&c);
            if !x.is_empty() { let _ = write!(o, "<w:rPr>{x}</w:rPr>"); }
            o += "</w:style>";
            if o.len() > MAX_OUT { self.big = true; break }
        }
        o + "</w:styles>"
    }

    /// 목록의 한 단계와 그 길이
    fn level(&mut self, b: &'a [u8], i: usize, link: u16) -> (String, usize) {
        let (chp, pap) = (u8_at(b, 24) as usize, u8_at(b, 25) as usize);
        let at = 28 + pap + chp;
        let n = u16_at(b, at) as usize;
        let (kind, flags) = (u8_at(b, 4), u8_at(b, 5));
        let text: String = wide(cut(b, at + 2, n * 2)).chars().map(|c| if (c as u32) < 9 { format!("%{}", c as u32 + 1) } else { c.to_string() }).collect();
        let (mut p, mut c) = (Pap::default(), Chp::default());
        self.pap(&mut p, cut(b, 28, pap), 0);
        self.chp(&mut c, cut(b, 28 + pap, chp), &[false; 8]);
        c.slots.remove(&0);
        let style = if link != 0xfff && self.styles.get(link as usize).is_some_and(|s| s.kind == 1) { format!("<w:pStyle w:val=\"s{link}\"/>") } else { String::new() };
        let name = if kind == 255 { "none" } else { FORMATS.split(' ').nth(kind as usize).unwrap_or("decimal") };
        (format!("<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"{}\"/><w:numFmt w:val=\"{name}\"/>{}{style}{}{}<w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"{}\"/><w:pPr>{}</w:pPr><w:rPr>{}</w:rPr></w:lvl>", i32_at(b, 0).clamp(0, 32767), if flags & 8 != 0 { "<w:lvlRestart w:val=\"0\"/>" } else { "" }, if flags & 4 != 0 { "<w:isLgl/>" } else { "" }, match u8_at(b, 15) { 1 => "<w:suff w:val=\"space\"/>", 2 => "<w:suff w:val=\"nothing\"/>", _ => "" }, esc(&text), ["left", "center", "right", "left"][(flags & 3) as usize], self.pap_xml(&p, true), self.chp_xml(&c)), at + 2 + n * 2)
    }
    fn numbering(&mut self) -> Option<String> {
        let (table, at) = (self.table, u32_at(self.main, 154 + 73 * 8) as usize);
        let (list, lfo) = (span(self.main, table, 73), span(self.main, table, 74));
        let n = u16_at(list, 0) as usize;
        if n == 0 { return None }
        let mut b = cut(table, at + 2 + n * 28, usize::MAX);
        let (mut o, mut ids) = (format!("<w:numbering {NS}>"), HashMap::new());
        for (i, l) in cut(list, 2, n * 28).chunks_exact(28).enumerate() {
            ids.insert(u32_at(l, 0), i);
            let simple = u8_at(l, 26) & 1 != 0;
            let _ = write!(o, "<w:abstractNum w:abstractNumId=\"{i}\"><w:multiLevelType w:val=\"{}\"/>", if simple { "singleLevel" } else { "multilevel" });
            for k in 0..if simple { 1 } else { 9 } {
                if b.is_empty() || self.big { break }
                let (x, n) = self.level(b, k, u16_at(l, 8 + k * 2) & 0xfff);
                o += &x;
                b = cut(b, n, usize::MAX);
            }
            o += "</w:abstractNum>";
        }
        let count = (u32_at(lfo, 0) as usize).min(lfo.len() / 16);
        let mut more = cut(lfo, 4 + count * 16, usize::MAX);
        // 바꾼 단계는 표의 끝을 넘어 적혀 있을 수 있다.
        if more.is_empty() { more = cut(table, (u32_at(self.main, 154 + 74 * 8) as usize).saturating_add(4 + count * 16), usize::MAX) }
        for (i, l) in cut(lfo, 4, count * 16).chunks_exact(16).enumerate() {
            let own = u8_at(l, 12) as usize;
            more = cut(more, 4, usize::MAX);
            let mut over = String::new();
            for _ in 0..own.min(9) {
                let (start, f) = (i32_at(more, 0), u32_at(more, 4));
                more = cut(more, 8, usize::MAX);
                let k = (f & 15).min(8);
                let new = if f & 0x20 != 0 { let (x, n) = self.level(more, k as usize, 0xfff); more = cut(more, n, usize::MAX); x } else { String::new() };
                let _ = write!(over, "<w:lvlOverride w:ilvl=\"{k}\">{}{new}</w:lvlOverride>", if f & 0x10 != 0 { format!("<w:startOverride w:val=\"{}\"/>", start.clamp(0, 32767)) } else { String::new() });
            }
            if let Some(a) = ids.get(&u32_at(l, 0)) { let _ = write!(o, "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{a}\"/>{over}</w:num>", i + 1); }
        }
        Some(o + "</w:numbering>")
    }
}

impl<'a> Doc<'a> {
    // ───────────── 글 ─────────────

    /// 이야기 하나를 문단과 표로 적는다. 적어도 문단 하나는 있다.
    fn story(&mut self, from: usize, to: usize) -> String {
        let fields = std::mem::take(&mut self.fields);
        let mut l = vec![];
        let mut start = from;
        for at in from..to {
            let c = self.text[at].c;
            // 쪽 나누기(0x0C)는 구역의 끝일 때만 문단을 끝낸다.
            if !(matches!(c, 13 | 7) || c == 12 && self.ends.contains(&(at + 1)) || at + 1 == to) { continue }
            let mut pap = Pap::default();
            let t = self.text[at];
            let b = find(&self.paps, t.fc).1;
            pap.istd = u16_at(b, 0);
            self.pap(&mut pap, cut(b, 2, usize::MAX), 0);
            if t.prm & 1 != 0 { if let Some(b) = self.prcs.get(t.prm as usize >> 1).copied() { self.pap(&mut pap, b, 0) } }
            l.push(Para { from: start, to: at + 1, pap, mark: c });
            start = at + 1;
            if self.big { break }
        }
        let o = self.blocks(&l, 0);
        self.fields = fields;
        if o.is_empty() || o.ends_with("</w:tbl>") { o + "<w:p></w:p>" } else { o }
    }
    fn blocks(&mut self, l: &[Para<'a>], deep: usize) -> String {
        let (mut o, mut i) = (String::new(), 0);
        while i < l.len() && !self.big {
            if l[i].pap.itap <= deep || deep >= DEEP { if !(l[i].pap.row && l[i].to - l[i].from == 1) { o += &self.para(&l[i]) } i += 1; continue }
            let end = i + l[i..].iter().position(|p| p.pap.itap <= deep).unwrap_or(l.len() - i);
            o += &self.grid(&l[i..end], deep + 1);
            i = end;
        }
        if o.len() > MAX_OUT { self.big = true }
        o
    }
    fn grid(&mut self, l: &[Para<'a>], deep: usize) -> String {
        let (mut rows, mut cells, mut start) = (vec![], vec![], 0);
        for (i, p) in l.iter().enumerate() {
            if p.pap.itap != deep { continue }
            let (cell, row) = if deep == 1 { (p.mark == 7 && !p.pap.row, p.pap.row) } else { (p.pap.inner_cell && !p.pap.inner_row, p.pap.inner_row) };
            if row { rows.push((tap(&p.pap.tap), std::mem::take(&mut cells))); start = i + 1 } else if cell { cells.push(start..i + 1); start = i + 1 }
        }
        rows.retain(|r| !r.1.is_empty());
        // 행의 끝을 찾지 못한 글은 그냥 적는다.
        let mut left = cells.first().map_or(start, |c| c.start)..l.len();
        if rows.is_empty() { left = 0..l.len() }
        let tail = l[left].iter().map(|p| self.para(p)).collect::<String>();
        if rows.is_empty() { return tail }
        for (r, c) in &mut rows {
            // 칸의 자리가 모자라면 고르게 나눈다.
            if r.at.len() < 2 { r.at = (0..=c.len()).map(|i| (i * 9000 / c.len()) as i32).collect() }
            while r.at.len() <= c.len() { let e = r.at[r.at.len() - 1]; r.at.push(e + 500) }
        }
        let mut edges: Vec<i32> = rows.iter().flat_map(|(r, c)| &r.at[..=c.len()]).copied().collect();
        edges.sort_unstable();
        // 거의 같은 자리는 하나로 본다.
        edges.dedup_by(|a, b| *a - *b < 12);
        let slot = |v: i32| edges.partition_point(|e| *e <= v).saturating_sub(1);
        let first = &rows[0].0;
        let mut o = String::from("<w:tbl><w:tblPr>");
        let width: i32 = edges[edges.len() - 1].saturating_sub(edges[0]);
        let _ = write!(o, "<w:tblW w:w=\"{width}\" w:type=\"dxa\"/>");
        if first.jc > 0 { let _ = write!(o, "<w:jc w:val=\"{}\"/>", if first.jc == 1 { "center" } else { "right" }); }
        let _ = write!(o, "<w:tblInd w:w=\"{}\" w:type=\"dxa\"/>", first.indent.map_or(edges[0] + first.gap as i32, |i| i as i32));
        if first.borders.len() == 6 { let _ = write!(o, "<w:tblBorders>{}</w:tblBorders>", first.borders.concat()); }
        let _ = write!(o, "<w:tblLayout w:type=\"fixed\"/><w:tblCellMar>{}</w:tblCellMar></w:tblPr><w:tblGrid>{}</w:tblGrid>", if first.pad.is_empty() { format!("<w:left w:w=\"{0}\" w:type=\"dxa\"/><w:right w:w=\"{0}\" w:type=\"dxa\"/>", first.gap.max(0)) } else { first.pad.clone() }, edges.windows(2).map(|w| format!("<w:gridCol w:w=\"{}\"/>", w[1] - w[0])).collect::<String>());
        for (r, cells) in &rows {
            let (from, to) = (slot(r.at[0]), slot(r.at[cells.len()]));
            let mut pr = String::new();
            if from > 0 { let _ = write!(pr, "<w:gridBefore w:val=\"{from}\"/>"); }
            if to + 1 < edges.len() { let _ = write!(pr, "<w:gridAfter w:val=\"{}\"/>", edges.len() - 1 - to); }
            if r.whole { pr += "<w:cantSplit/>" }
            if r.height != 0 { let _ = write!(pr, "<w:trHeight w:val=\"{}\" w:hRule=\"{}\"/>", (r.height as i32).abs(), if r.height < 0 { "exact" } else { "atLeast" }); }
            if r.head { pr += "<w:tblHeader/>" }
            o += "<w:tr>";
            if !pr.is_empty() { let _ = write!(o, "<w:trPr>{pr}</w:trPr>"); }
            let mut i = 0;
            let none = Cell::default();
            while i < cells.len() {
                let c = r.cells.get(i).unwrap_or(&none);
                let mut end = i + 1;
                if c.flags & 1 != 0 { while end < cells.len() && r.cells.get(end).is_some_and(|c| c.flags & 2 != 0) { end += 1 } }
                let (a, b) = (slot(r.at[i]), slot(r.at[end]));
                let _ = write!(o, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", (r.at[end] - r.at[i]).max(0));
                if b > a + 1 { let _ = write!(o, "<w:gridSpan w:val=\"{}\"/>", b - a); }
                match c.flags >> 5 & 3 { 0 => {} 1 => o += "<w:vMerge/>", _ => o += "<w:vMerge w:val=\"restart\"/>" }
                let last = r.cells.get(end - 1).unwrap_or(&none);
                let lines = [&c.edges[0], &c.edges[1], &c.edges[2], &last.edges[3]].into_iter().map(|e| e.as_str()).collect::<String>();
                if !lines.is_empty() { let _ = write!(o, "<w:tcBorders>{lines}</w:tcBorders>"); }
                o += &c.shade;
                if c.flags & 0x2000 != 0 { o += "<w:noWrap/>" }
                match c.flags >> 2 & 7 { 1 | 5 => o += "<w:textDirection w:val=\"tbRl\"/>", 3 => o += "<w:textDirection w:val=\"btLr\"/>", 4 => o += "<w:textDirection w:val=\"lrTbV\"/>", _ => {} }
                match c.flags >> 7 & 3 { 1 => o += "<w:vAlign w:val=\"center\"/>", 2 => o += "<w:vAlign w:val=\"bottom\"/>", _ => {} }
                o += "</w:tcPr>";
                for c in &cells[i..end] { let x = self.blocks(&l[c.clone()], deep); if c.start == cells[i].start || x.contains("<w:t") { o += &x } }
                if !o.ends_with("</w:p>") { o += "<w:p></w:p>" }
                o += "</w:tc>";
                i = end;
            }
            o += "</w:tr>";
            if o.len() > MAX_OUT || self.big { self.big = true; break }
        }
        o + "</w:tbl>" + &tail
    }

    /// 자리에 있는 글자의 꾸밈. 앞의 것은 바뀌었는지 보는 데 쓴다.
    fn look(&mut self, at: usize, istd: u16) -> Chp {
        let t = self.text[at];
        let b = find(&self.chps, t.fc).1;
        let own = sprms(b).find(|s| s.0 == 0x4a30).map(|s| u16_at(s.1, 0));
        let (a, k) = (self.styles.get(istd as usize).map_or([false; 8], |s| s.toggles), own.and_then(|i| self.styles.get(i as usize)).map_or([false; 8], |s| s.toggles));
        let under: [bool; 8] = std::array::from_fn(|i| a[i] != k[i]);
        let mut c = Chp::default();
        self.chp(&mut c, b, &under);
        if t.prm & 1 != 0 { if let Some(b) = self.prcs.get(t.prm as usize >> 1).copied() { self.chp(&mut c, b, &under) } } else if let Some(k) = (t.prm as usize >> 1 & 127).checked_sub(0x55).filter(|k| *k < 8) {
            // 짧게 적은 꾸밈: 굵게, 기울임, 취소선, 윤곽선, 그림자, 작은 대문자, 대문자, 숨김
            let (_, at, tag) = TOGGLES[k];
            let on = match t.prm >> 8 { 0x80 => under[k], 0x81 => !under[k], v => v != 0 };
            c.slots.insert(at, format!("<w:{tag} w:val=\"{}\"/>", on as u8));
        }
        c
    }
    fn para(&mut self, p: &Para<'a>) -> String {
        let end = if matches!(p.mark, 13 | 7) || p.mark == 12 && self.ends.contains(&p.to) { p.to - 1 } else { p.to };
        let mut o = String::from("<w:p>");
        let mut pr = self.pap_xml(&p.pap, false);
        if end < p.to {
            let c = self.look(end, p.pap.istd);
            let edits = c.edits.iter().zip(["ins", "del"]).filter(|e| e.0.0).map(|(e, tag)| format!("<w:{tag}{}/>", self.by(e))).collect::<String>();
            let x = edits + &self.chp_xml(&c);
            if !x.is_empty() { let _ = write!(pr, "<w:rPr>{x}</w:rPr>"); }
        }
        if !pr.is_empty() { let _ = write!(o, "<w:pPr>{pr}</w:pPr>"); }
        let (mut key, mut c, mut close, mut rpr) = (None, Chp::default(), "", String::new());
        // 모아 둔 글과, 그것이 든 run이 열렸는지
        let (mut said, mut open) = (vec![], false);
        for at in p.from..end {
            let t = self.text[at];
            let mark = self.marks.get(&at).cloned();
            let now = (find(&self.chps, t.fc).0, t.prm);
            if key != Some(now) || mark.is_some() {
                self.flush(&mut said, &c, &mut o);
                if std::mem::take(&mut open) { o += "</w:r>" }
                o += std::mem::take(&mut close);
                if let Some(m) = mark { o += &m }
                key = Some(now);
                c = self.look(at, p.pap.istd);
                for (e, tag, end) in [(c.edits[0], "ins", "</w:ins>"), (c.edits[1], "del", "</w:del>")] { if e.0 && close.is_empty() { self.id += 1; let _ = write!(o, "<w:{tag}{}>", self.by(&e)); close = end } }
                rpr = self.chp_xml(&c);
            }
            if !open { o += "<w:r>"; if !rpr.is_empty() { let _ = write!(o, "<w:rPr>{rpr}</w:rPr>"); } open = true }
            let note = self.notes.get(&at).cloned();
            let thing = match t.c {
                _ if note.is_some() => Some(note.unwrap_or_default() + if c.special || t.c < 32 { "" } else { said.push(t.c); "" }),
                1 if c.special && !c.data => Some(c.pic.map_or(String::new(), |p| self.picture(p))),
                8 if c.special => Some(self.floating(at)),
                2 if c.special => Some(if self.deep == 0 && at >= self.ends[self.ends.len() - 1] { "<w:footnoteRef/>".into() } else { String::new() }),
                5 if c.special => Some("<w:annotationRef/>".into()),
                3 if c.special => Some("<w:separator/>".into()), 4 if c.special => Some("<w:continuationSeparator/>".into()),
                0x13 => { self.fields.push(true); Some("<w:fldChar w:fldCharType=\"begin\"/>".into()) }
                0x14 => { if let Some(f) = self.fields.last_mut() { *f = false; Some("<w:fldChar w:fldCharType=\"separate\"/>".into()) } else { Some(String::new()) } }
                0x15 => Some(if self.fields.pop().is_some() { "<w:fldChar w:fldCharType=\"end\"/>".into() } else { String::new() }),
                0x28 if c.special && c.sym.is_some() => c.sym.map(|(f, v)| format!("<w:sym w:font=\"{}\" w:char=\"{v:04X}\"/>", esc(self.fonts.get(f as usize).map_or("Symbol", |f| f)))),
                9 => Some("<w:tab/>".into()), 11 => Some("<w:br/>".into()), 12 => Some("<w:br w:type=\"page\"/>".into()), 14 => Some("<w:br w:type=\"column\"/>".into()),
                30 => Some("<w:noBreakHyphen/>".into()), 31 => Some("<w:softHyphen/>".into()),
                0..=31 => Some(String::new()),
                v => { said.push(v); None }
            };
            if let Some(x) = thing { let own = t.c >= 32 && x.contains("customMark"); if own { said.pop(); } self.flush(&mut said, &c, &mut o); o += &x; if own { said.push(t.c) } }
            if o.len() > MAX_OUT { self.big = true }
            if self.big { break }
        }
        self.flush(&mut said, &c, &mut o);
        if open { o += "</w:r>" }
        o += close;
        if let Some(m) = self.marks.get(&end).filter(|_| end < p.to) { o += m }
        o + "</w:p>"
    }
    fn by(&self, e: &(bool, u16, u32)) -> String { format!(" w:id=\"{}\" w:author=\"{}\"{}", 10_000 + self.id, esc(self.writers.get(e.1 as usize).map_or("", |w| w)), date(e.2)) }
    fn flush(&self, said: &mut Vec<u16>, c: &Chp, o: &mut String) {
        if said.is_empty() { return }
        let tag = match (self.fields.last(), c.edits[1].0) { (Some(true), false) => "instrText", (Some(true), true) => "delInstrText", (_, true) => "delText", _ => "t" };
        let _ = write!(o, "<w:{tag} xml:space=\"preserve\">{}</w:{tag}>", esc(&String::from_utf16_lossy(said)));
        said.clear();
    }

    // ───────────── 그림 ─────────────

    /// 글자처럼 놓인 그림
    fn picture(&mut self, at: u32) -> String {
        let b = cut(self.data, at as usize, usize::MAX);
        let b = cut(b, 0, u32_at(b, 0) as usize);
        let (w, h) = (u16_at(b, 28) as i64 * u16_at(b, 32) as i64 * 635 / 1000, u16_at(b, 30) as i64 * u16_at(b, 34) as i64 * 635 / 1000);
        let kind = u16_at(b, 6);
        let b = cut(b, u16_at(b, 4) as usize + if kind == 0x66 { 1 + u8_at(b, u16_at(b, 4) as usize) as usize } else { 0 }, usize::MAX);
        if !matches!(kind, 0x64 | 0x66) || w == 0 || h == 0 { return String::new() }
        let mut sh = recs(b).find(|r| r.kind == 0xf004).map(|r| art::shape(r.body)).unwrap_or_default();
        if !self.pics.contains_key(&at) {
            let r = recs(b).find(|r| matches!(r.kind, 0xf007 | 0xf018..=0xf117));
            let name = r.and_then(|r| if r.kind == 0xf007 { recs(cut(r.body, 36 + u8_at(r.body, 33) as usize, usize::MAX)).next() } else { Some(r) }).and_then(|r| self.album.store(&format!("inline{at}"), &r, &mut self.pack));
            self.pics.insert(at, name);
        }
        self.id += 1;
        let id = self.id;
        let inner = match self.pics.get(&at).cloned().flatten() {
            Some(n) => { sh.kind = 75; sh.kids.clear(); let r = self.links.add("image", n.trim_start_matches("word/")); self.photo(&sh, &r, [0, 0, w, h], id) }
            None if sh.is_pic() || sh.kind == 0 || sh.kind == 75 => return String::new(),
            None => self.draw(&sh, [0, 0, w, h], 0),
        };
        inline(&sh, id, w, h, &inner)
    }
    fn photo(&self, sh: &Shape, r: &str, b: Box4, id: usize) -> String {
        let [_, _, w, h] = sh.upright(b);
        format!("<pic:pic>{}<pic:nvPicPr>{}/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{r}\"/>{}<a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{}</pic:spPr></pic:pic>", "", named(sh, "pic:cNvPr", id, "그림"), sh.crop(), if w > 0 && h > 0 { sh.xfrm("a:xfrm", b) } else { String::new() }, if sh.lined() && sh.on(0x1ff, 8).is_some() { sh.line(self) } else { String::new() })
    }
    /// 떠 있는 도형. 자리는 글자가 아니라 따로 적혀 있다.
    fn floating(&mut self, at: usize) -> String {
        let Some(&spa) = self.spas.get(&at) else { return String::new() };
        let Some(sh) = self.shapes.remove(&u32_at(spa, 0)) else { return String::new() };
        let v = |i| i32_at(spa, i) as i64 * 635;
        let (x, y, w, h, f) = (v(4), v(8), (v(12) - v(4)).max(0), (v(16) - v(8)).max(0), u16_at(spa, 20));
        self.id += 1;
        let id = self.id;
        let inner = self.draw(&sh, [0, 0, w, h], 0);
        let (px, py) = (sh.num(0x38f).unwrap_or(0), sh.num(0x391).unwrap_or(0));
        let (rx, ry) = (sh.num(0x390).unwrap_or((f >> 1 & 3) as u32), sh.num(0x392).unwrap_or((f >> 3 & 3) as u32));
        let place = |tag: &str, from: &str, side: &str, off: i64| format!("<wp:{tag} relativeFrom=\"{from}\">{}</wp:{tag}>", if side.is_empty() { format!("<wp:posOffset>{off}</wp:posOffset>") } else { format!("<wp:align>{side}</wp:align>") });
        // 글자와 줄에 맞춘 것은 글자처럼 놓인 것이다.
        if (rx, ry) == (3, 3) { let o = inline(&sh, id, w, h, &inner); self.shapes.insert(sh.id, sh); return o }
        let far = |id: u16, usual: u32| sh.num(id).unwrap_or(usual).min(20_116_800);
        let wrap_ = match f >> 5 & 15 { 1 => "<wp:wrapTopAndBottom/>", 3 => "<wp:wrapNone/>", _ => "<wp:wrapSquare wrapText=\"bothSides\"/>" };
        let (a, z) = wrap(&inner);
        let o = format!("{a}<w:drawing><wp:anchor distT=\"{}\" distB=\"{}\" distL=\"{}\" distR=\"{}\" simplePos=\"0\" relativeHeight=\"{}\" behindDoc=\"{}\" locked=\"0\" layoutInCell=\"1\" allowOverlap=\"1\"><wp:simplePos x=\"0\" y=\"0\"/>{}{}<wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>{wrap_}{}/><wp:cNvGraphicFramePr/>{}</wp:anchor></w:drawing>{z}",
            far(0x385, 0), far(0x387, 0), far(0x384, 114_300), far(0x386, 114_300), 251_658_240 + id, (f >> 14 & 1),
            place("positionH", ["margin", "page", "column", "character"][(rx & 3) as usize], ["", "left", "center", "right", "inside", "outside"].get(px as usize).unwrap_or(&""), x),
            place("positionV", ["margin", "page", "paragraph", "line"][(ry & 3) as usize], ["", "top", "center", "bottom", "inside", "outside"].get(py as usize).unwrap_or(&""), y),
            named(&sh, "wp:docPr", id, "도형"), graphic(&inner));
        self.shapes.insert(sh.id, sh);
        o
    }
    fn draw(&mut self, sh: &Shape<'a>, b: Box4, deep: usize) -> String {
        self.id += 1;
        let id = self.id;
        if !sh.kids.is_empty() {
            let kids: String = sh.kids.iter().filter(|k| !k.gone()).map(|k| self.draw(k, k.child.unwrap_or(b), deep + 1)).collect();
            let (a, z) = if deep == 0 { ("<wpg:wgp>".into(), "</wpg:wgp>") } else { (format!("<wpg:grpSp>{}/>", named(sh, "wpg:cNvPr", id, "묶음")), "</wpg:grpSp>") };
            return format!("{a}<wpg:cNvGrpSpPr/><wpg:grpSpPr>{}</wpg:grpSpPr>{kids}{z}", sh.xfrm("a:xfrm", b));
        }
        if let Some(r) = sh.num(0x104).filter(|i| *i > 0).and_then(|i| Host::pic(self, i)) { return self.photo(sh, &r, b, id) }
        let look = sh.look(b, self);
        let n = (sh.num(0x80).unwrap_or(0) >> 16) as usize;
        let text = n.checked_sub(1).and_then(|i| self.boxes[self.header as usize].get(i).copied()).filter(|_| self.deep < 4);
        let inner = match (text, sh.art_text()) {
            (Some((a, z)), _) if z > a => { self.deep += 1; let t = self.story(a, z); self.deep -= 1; Some(t) }
            (_, Some((t, f))) => Some(format!("<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:rPr>{}</w:rPr><w:t>{}</w:t></w:r></w:p>", f.map_or(String::new(), |f| format!("<w:rFonts w:ascii=\"{0}\" w:eastAsia=\"{0}\" w:hAnsi=\"{0}\"/>", esc(&f))), esc(&t))),
            _ => None,
        };
        let body = sh.body(true).replace("<a:bodyPr", "<wps:bodyPr").replace("</a:bodyPr>", "</wps:bodyPr>");
        format!("<wps:wsp>{}/><wps:cNvSpPr/><wps:spPr>{look}</wps:spPr>{}{body}</wps:wsp>", named(sh, "wps:cNvPr", id, "도형"), inner.map_or(String::new(), |t| format!("<wps:txbx><w:txbxContent>{t}</w:txbxContent></wps:txbx>")))
    }
}
/// 도형은 2010부터의 것이라 알아보는 프로그램만 읽게 감싼다.
fn wrap(inner: &str) -> (String, &'static str) {
    if inner.starts_with("<pic:") { return (String::new(), "") }
    (format!("<mc:AlternateContent><mc:Choice Requires=\"{}\">", if inner.starts_with("<wpg:") { "wpg" } else { "wps" }), "</mc:Choice></mc:AlternateContent>")
}
fn inline(sh: &Shape, id: usize, w: i64, h: i64, inner: &str) -> String {
    let (a, z) = wrap(inner);
    format!("{a}<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/>{}/><wp:cNvGraphicFramePr/>{}</wp:inline></w:drawing>{z}", named(sh, "wp:docPr", id, "그림"), graphic(inner))
}
fn graphic(inner: &str) -> String {
    let uri = if inner.starts_with("<pic:") { "http://schemas.openxmlformats.org/drawingml/2006/picture" } else if inner.starts_with("<wpg:") { "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" } else { "http://schemas.microsoft.com/office/word/2010/wordprocessingShape" };
    format!("<a:graphic><a:graphicData uri=\"{uri}\">{inner}</a:graphicData></a:graphic>")
}

/// 표 한 행의 모양
fn tap(l: &[(u16, &[u8])]) -> Row {
    let mut r = Row { gap: 108, ..Row::default() };
    let sides = |v: u8| (0..4).filter(move |i| v >> i & 1 != 0);
    for &(op, v) in l {
        let (n, one) = (u16_at(v, 0), u8_at(v, 0));
        match op {
            0xd608 => {
                let n = one.min(64) as usize;
                r.at = (0..=n).map(|i| i16_at(v, 1 + i * 2) as i32).collect();
                for i in 1..=n { if r.at[i] < r.at[i - 1] { r.at[i] = r.at[i - 1] } }
                r.cells = (0..n).map(|i| {
                    let c = cut(v, 3 + n * 2 + i * 20, 20);
                    // 네 변은 위, 왼쪽, 아래, 오른쪽 차례다. 0이면 표의 것을 따른다.
                    let edge = |k: usize| { let b = cut(c, 4 + k * 4, 4); if u32_at(b, 0) == 0 { String::new() } else { brc(EDGES[k], if u32_at(b, 0) == u32::MAX { &[] } else { b }) } };
                    Cell { flags: u16_at(c, 0), edges: std::array::from_fn(edge), shade: String::new() }
                }).collect();
            }
            0x5400 | 0x548a => r.jc = n, 0x9602 => r.gap = n as i16, 0x9407 => r.height = n as i16, 0x3404 => r.head = one != 0, 0x3403 | 0x3466 => r.whole = one != 0,
            0xf661 if one == 3 => r.indent = Some(i16_at(v, 1)),
            0xd605 | 0xd613 => { let size = if op == 0xd605 { 4 } else { 8 }; r.borders = v.chunks_exact(size).zip(["top", "left", "bottom", "right", "insideH", "insideV"]).map(|(b, t)| brc(t, b)).collect() }
            0xd609 => for (c, s) in r.cells.iter_mut().zip(v.chunks_exact(2)) { c.shade = shd80(u16_at(s, 0)) },
            0xd612 | 0xd616 | 0xd60c => { let from = match op { 0xd612 => 0, 0xd616 => 22, _ => 44 }; for (c, s) in r.cells.iter_mut().skip(from).zip(v.chunks_exact(10)) { let x = shd_new(s); if !x.is_empty() { c.shade = x } } }
            0xd62b => if let Some(c) = r.cells.get_mut(one as usize) { c.flags = c.flags & !0x60 | match u8_at(v, 1) { 1 => 0x20, 3 => 0x60, _ => 0 } },
            0xd62c => for c in r.cells.iter_mut().take(u8_at(v, 1) as usize).skip(one as usize) { c.flags = c.flags & !0x180 | (u8_at(v, 2) as u16 & 3) << 7 },
            0xd620 | 0xd62f => for c in r.cells.iter_mut().take(u8_at(v, 1) as usize).skip(one as usize) { for k in sides(u8_at(v, 2)) { c.edges[k] = brc(EDGES[k], cut(v, 3, 8)) } },
            // 칸마다 테두리의 색만 새로 정한다.
            0xd61a..=0xd61d => for (c, s) in r.cells.iter_mut().zip(v.chunks_exact(4)) { let e = &mut c.edges[(op - 0xd61a) as usize]; if let Some(at) = e.find("w:color=\"") { e.truncate(at + 9); *e += &format!("{}\"/>", color(u32_at(s, 0))) } },
            0x5624 => for (i, c) in r.cells.iter_mut().enumerate().take((n >> 8) as usize).skip(one as usize) { c.flags = c.flags & !3 | if i == one as usize { 1 } else { 2 } },
            0x7623 => { let (a, z, w) = (one as usize, u8_at(v, 1) as usize, i16_at(v, 2) as i32); for i in a..z.min(r.at.len().saturating_sub(1)) { let by = w - (r.at[i + 1] - r.at[i]); for e in &mut r.at[i + 1..] { *e += by } } }
            0xd634 if u8_at(v, 3) == 3 => { let w = u16_at(v, 4); for k in sides(u8_at(v, 2)) { let _ = write!(r.pad, "<w:{} w:w=\"{w}\" w:type=\"dxa\"/>", EDGES[k]); } }
            _ => {}
        }
    }
    // 여백은 한 변씩 나뉘어 적히므로 차례를 맞춘다.
    r.pad = EDGES[..4].iter().filter_map(|e| { let from = r.pad.rfind(&format!("<w:{e} "))?; Some(r.pad[from..].split_inclusive("/>").next()?.to_string()) }).collect();
    r
}
