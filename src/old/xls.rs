//! 옛 Excel(.xls): 97~2003(BIFF8)과 5·95(BIFF5)를 xlsx 묶음으로 바꾼다.

use super::art::{self, Album, Host, Ink, Shape};
use super::graph;
use super::ptg::{error, text, Names, Whose};
use super::*;
use crate::ooxml::{Package, Rgba, Theme};
use crate::xlsx::{col_name, indexed};
use std::collections::{HashMap, HashSet};

const X: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const DRAW: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const EMU: f64 = 9525.0;

/// 레코드 하나: 종류와 내용의 자리
#[derive(Clone, Copy)]
struct Line { kind: u16, at: usize, len: usize }

pub struct Font { pub size: f64, bold: bool, italic: bool, strike: bool, under: u8, lift: u16, color: Option<[u8; 3]>, name: String, set: u8 }

/// 중복을 하나로 모으는 목록
#[derive(Default)]
struct Pool { list: Vec<String>, at: HashMap<String, usize> }
impl Pool {
    fn put(&mut self, s: String) -> usize {
        *self.at.entry(s).or_insert_with_key(|s| { self.list.push(s.clone()); self.list.len() - 1 })
    }
    fn xml(&self, tag: &str) -> String { format!("<{tag} count=\"{}\">{}</{tag}>", self.list.len(), self.list.concat()) }
}

pub struct Book {
    data: Vec<u8>,
    lines: Vec<Line>,
    pub old: bool,
    code: &'static Encoding,
    pub names: Names,
    palette: Vec<[u8; 3]>,
    pub fonts: Vec<Font>,
    pub formats: HashMap<u16, String>,
    /// 그리기 전체가 함께 쓰는 것이 든 흐름
    art: Vec<u8>,
    dxfs: Pool,
    strings: String,
    count: usize,
    tabs: Vec<Tab>,
    /// 칸의 숫자 한 글자의 폭(px)
    digit: f64,
}
struct Tab { name: String, at: usize, hide: u8, chart: bool, defs: String }

fn hex(c: [u8; 3]) -> String { format!("FF{:02X}{:02X}{:02X}", c[0], c[1], c[2]) }
fn cell(r: u32, c: u32) -> String { format!("{}{}", col_name(c), r + 1) }
/// `[r1, r2, c1, c2]`
fn range(g: [u32; 4]) -> String { let (a, b) = (cell(g[0], g[2]), cell(g[1], g[3])); if a == b { a } else { format!("{a}:{b}") } }
fn four(b: &[u8]) -> [u32; 4] { let v = |i| u16_at(b, i) as u32; [v(0), v(2).max(v(0)), v(4).min(255), v(6).clamp(v(4).min(255), 255)] }
fn spaced(t: &str) -> String { format!("<t xml:space=\"preserve\">{}</t>", esc(&t.replace("_x", "_x005F_x"))) }
pub fn number(v: f64) -> String { if v != 0.0 && !(1e-6..1e18).contains(&v.abs()) { format!("{v:E}") } else { v.to_string() } }
fn rk(v: u32) -> f64 { let n = if v & 2 != 0 { (v as i32 >> 2) as f64 } else { f64::from_bits(((v & !3) as u64) << 32) }; if v & 1 != 0 { n / 100.0 } else { n } }

/// 여러 레코드에 나뉘어 적힌 것을 잇는다. 글이 끊기면 다음 조각 맨 앞에 글자 폭을 다시 적는다.
struct Wave<'a> { parts: Vec<&'a [u8]>, i: usize }
impl Wave<'_> {
    fn turn(&mut self) -> Option<()> { while self.parts.first()?.len() <= self.i { self.parts.remove(0); self.i = 0; } Some(()) }
    fn byte(&mut self) -> Option<u8> { self.turn()?; self.i += 1; Some(self.parts[0][self.i - 1]) }
    fn word(&mut self) -> Option<u16> { Some(self.byte()? as u16 | (self.byte()? as u16) << 8) }
    fn chars(&mut self, mut n: usize, mut w: bool) -> Option<String> {
        let mut o = vec![];
        while n > 0 {
            if self.parts.first()?.len() <= self.i { self.turn()?; w = self.byte()? & 1 != 0; continue }
            let rest = &self.parts[0][self.i..];
            let k = n.min(rest.len() / if w { 2 } else { 1 });
            if k == 0 { return None }
            if w { o.extend(rest[..k * 2].chunks_exact(2).map(|c| u16_at(c, 0))); self.i += k * 2 } else { o.extend(rest[..k].iter().map(|c| *c as u16)); self.i += k }
            n -= k;
        }
        Some(String::from_utf16_lossy(&o))
    }
    /// 서식이 바뀌는 자리(글자, 글꼴)와 함께
    fn rich(&mut self) -> Option<(String, Vec<(usize, usize)>)> {
        let (n, f) = (self.word()? as usize, self.byte()?);
        let runs = if f & 8 != 0 { self.word()? } else { 0 };
        let more = if f & 4 != 0 { self.word()? as u32 | (self.word()? as u32) << 16 } else { 0 };
        let t = self.chars(n, f & 1 != 0)?;
        let runs = (0..runs).map_while(|_| Some((self.word()? as usize, self.word()? as usize))).collect();
        let mut left = more as usize;
        while left > 0 { self.turn()?; let k = left.min(self.parts[0].len() - self.i); self.i += k; left -= k }
        Some((t, runs))
    }
}

impl Book {
    fn body(&self, l: Line) -> &[u8] { cut(&self.data, l.at, l.len) }
    /// `i`번째 레코드와 이어지는 조각들
    fn wave(&self, i: usize) -> Wave<'_> {
        let more = self.lines[i + 1..].iter().take_while(|l| l.kind == 0x3c);
        Wave { parts: std::iter::once(&self.lines[i]).chain(more).map(|l| self.body(*l)).collect(), i: 0 }
    }
    /// 글자 수(`size`바이트)가 앞에 적힌 글과 그것이 차지한 크기
    fn said(&self, b: &[u8], size: usize) -> (String, usize) {
        if !self.old { return text(b, size) }
        let n = if size == 1 { u8_at(b, 0) as usize } else { u16_at(b, 0) as usize };
        (self.code.decode_without_bom_handling(cut(b, size, n)).0.into_owned(), size + n)
    }
    pub fn color(&self, i: u32) -> Option<[u8; 3]> {
        match i {
            8..=63 => self.palette.get(i as usize - 8).copied(),
            0..=7 => indexed(i as usize).map(bytes),
            // 차트의 자동 색
            77 => Some([0; 3]), 78 => Some([255; 3]),
            _ => None,
        }
    }
    fn ink(&self, tag: &str, i: u32) -> String { self.color(i).map_or(format!("<{tag} indexed=\"{}\"/>", if i == 65 { 65 } else { 64 }), |c| format!("<{tag} rgb=\"{}\"/>", hex(c))) }
    /// 4번 글꼴은 없는 것으로 치고 건너뛴다.
    pub fn font(&self, i: usize) -> Option<&Font> { self.fonts.get(if i > 4 { i - 1 } else { i }) }
    fn font_xml(&self, f: &Font, name: &str, color: Option<&str>) -> String {
        let on = |b: bool, t: &'static str| if b { t } else { "" };
        let under = match f.under { 1 => "<u/>", 2 => "<u val=\"double\"/>", 0x21 => "<u val=\"singleAccounting\"/>", 0x22 => "<u val=\"doubleAccounting\"/>", _ => "" };
        let lift = match f.lift { 1 => "<vertAlign val=\"superscript\"/>", 2 => "<vertAlign val=\"subscript\"/>", _ => "" };
        let color = color.map(|c| format!("<color rgb=\"{c}\"/>")).or(f.color.map(|c| format!("<color rgb=\"{}\"/>", hex(c)))).unwrap_or_default();
        format!("{}{}{}{under}{lift}<sz val=\"{}\"/>{color}<{name} val=\"{}\"/><charset val=\"{}\"/>", on(f.bold, "<b/>"), on(f.italic, "<i/>"), on(f.strike, "<strike/>"), f.size, esc(&f.name), f.set)
    }
    /// 공유 문자열에 하나 넣는다.
    fn string(&mut self, t: &str, runs: &[(usize, usize)]) -> usize {
        let mut o = String::from("<si>");
        if runs.is_empty() { o += &spaced(t) } else {
            let w: Vec<u16> = t.encode_utf16().collect();
            let mut at = 0;
            let ends = runs.iter().skip(1).map(|r| r.0).chain([w.len()]);
            if runs[0].0 > 0 { at = runs[0].0.min(w.len()); let _ = write!(o, "<r>{}</r>", spaced(&String::from_utf16_lossy(&w[..at]))); }
            for (r, end) in runs.iter().zip(ends) {
                let end = end.clamp(at, w.len());
                if end == at { continue }
                let font = self.font(r.1).map(|f| format!("<rPr>{}</rPr>", self.font_xml(f, "rFont", None))).unwrap_or_default();
                let _ = write!(o, "<r>{font}{}</r>", spaced(&String::from_utf16_lossy(&w[at..end])));
                at = end;
            }
            if at == 0 { o += &spaced(t) }
        }
        self.strings += &o;
        self.strings += "</si>";
        self.count += 1;
        self.count - 1
    }
}
fn bytes(c: Rgba) -> [u8; 3] { [c.r, c.g, c.b].map(|v| v.round().clamp(0.0, 255.0) as u8) }

fn split(data: &[u8]) -> Vec<Line> {
    let (mut at, mut o) = (0, vec![]);
    while at + 4 <= data.len() {
        let l = Line { kind: u16_at(data, at), at: at + 4, len: (u16_at(data, at + 2) as usize).min(data.len() - at - 4) };
        // 0으로 채운 끝
        if l.kind == 0 && l.len == 0 { break }
        at = l.at + l.len;
        o.push(l);
    }
    o
}

pub fn convert(o: &Ole, password: Option<&str>) -> Res<(Vec<u8>, bool)> {
    let mut data = o.read("Workbook").or_else(|| o.read("Book")).ok_or("Excel 문서가 아니거나 손상된 파일입니다.")?;
    let lines = split(&data);
    let ver = lines.first().filter(|l| l.kind == 0x809).map(|l| u16_at(&data, l.at)).ok_or("Excel 문서가 아니거나 손상된 파일입니다.")?;
    let lock = lines.iter().take(20).find(|l| l.kind == 0x2f).copied();
    if let Some(l) = lock {
        let head = cut(&data, l.at, l.len);
        if ver != 0x600 || u16_at(head, 0) != 1 { return Err(crypt::UNKNOWN.into()) }
        let key = ask(password, |p| Cipher::new(cut(head, 2, usize::MAX), p))?;
        let mut open = data.clone();
        key.stream(&mut open, l.at + l.len, 1024);
        for r in &lines {
            // 시트의 자리와 몇몇 레코드는 잠그지 않는다.
            if r.at <= l.at { continue }
            let n = match r.kind { 0x809 | 0x2f | 0xe1 | 0x138 | 0x194 | 0x1b7 => r.len, 0x85 => 4.min(r.len), _ => 0 };
            open[r.at - 4..r.at + n].copy_from_slice(&data[r.at - 4..r.at + n]);
        }
        data = open;
    }
    let mut b = Book {
        old: ver < 0x600, code: page(1252), names: Names::new(ver < 0x600), palette: (8..64).filter_map(|i| indexed(i).map(bytes)).collect(), fonts: vec![], formats: HashMap::new(),
        art: vec![], dxfs: Pool::default(), strings: String::new(), count: 0, tabs: vec![], digit: 7.0, data, lines,
    };
    b.write(&Info::read(o)).map(|x| (x, lock.is_some()))
}

/// 통합 문서 전체에 걸친 것 가운데 다 읽은 뒤에 쓸 것
#[derive(Default)]
struct Globals { xfs: Vec<Line>, ext: HashMap<u16, Vec<(u16, [u8; 3])>>, names: Vec<Line>, date1904: bool, active: usize, theme: Vec<u8> }

impl Book {
    fn globals(&mut self) -> Res<Globals> {
        let mut g = Globals::default();
        let end = self.lines.iter().position(|l| l.kind == 0x0a).unwrap_or(self.lines.len());
        // 글을 읽는 데 필요한 것부터
        if let Some(l) = self.lines[..end].iter().find(|l| l.kind == 0x42) { self.code = page(u16_at(self.body(*l), 0) as u32) }
        self.names.code = Some(self.code);
        let (mut ext, mut list) = (vec![], None);
        for i in 0..end {
            let l = self.lines[i];
            let b = cut(&self.data, l.at, l.len);
            match l.kind {
                0x22 => g.date1904 = u16_at(b, 0) == 1,
                0x3d => g.active = u16_at(b, 10) as usize,
                0x31 => {
                    let (f, c) = (u16_at(b, 2), u16_at(b, 4) as u32);
                    let font = Font { size: u16_at(b, 0) as f64 / 20.0, bold: u16_at(b, 6) >= 600, italic: f & 2 != 0, strike: f & 8 != 0, under: u8_at(b, 10), lift: u16_at(b, 8), color: Some([c as u8, (c >> 8) as u8, 0]), name: self.said(cut(b, 14, usize::MAX), 1).0, set: u8_at(b, 12) };
                    self.fonts.push(font);
                }
                0x41e => { let t = self.said(cut(b, 2, usize::MAX), if self.old { 1 } else { 2 }).0; let id = u16_at(b, 0); self.formats.insert(id, t); }
                0xe0 => g.xfs.push(l),
                0x92 => self.palette = b.get(2..).unwrap_or(&[]).chunks_exact(4).take(56).map(|c| [c[0], c[1], c[2]]).collect(),
                0x85 => {
                    let t = self.said(cut(b, 6, usize::MAX), 1).0;
                    self.names.tabs.push(t.clone());
                    self.tabs.push(Tab { name: t, at: u32_at(b, 0) as usize, hide: u8_at(b, 4) & 3, chart: u8_at(b, 5) == 2, defs: if u8_at(b, 5) == 6 { "vb".into() } else { String::new() } });
                }
                0x18 => g.names.push(l),
                0x17 if !self.old => self.names.refs = b.get(2..).unwrap_or(&[]).chunks_exact(6).map(|c| (u16_at(c, 0) as usize, i16_at(c, 2), i16_at(c, 4))).collect(),
                0x1ae => self.names.books.push((match u16_at(b, 2) { 0x401 => Whose::Own, 0x3a01 => Whose::AddIn, _ => Whose::Other }, vec![])),
                0x23 if !self.old => { let t = text(cut(b, 6, usize::MAX), 1).0; if let Some(k) = self.names.books.last_mut() { k.1.push(t) } }
                0xeb => { let more = self.lines[i + 1..end].iter().take_while(|l| matches!(l.kind, 0x3c | 0xeb)); let all: Vec<u8> = std::iter::once(&l).chain(more).flat_map(|l| self.body(*l)).copied().collect(); if self.art.is_empty() { self.art = all } }
                0x896 => { let more = self.lines[i + 1..end].iter().take_while(|l| l.kind == 0x87f); g.theme = std::iter::once(cut(b, 16, usize::MAX)).chain(more.map(|l| cut(self.body(*l), 12, usize::MAX))).flatten().copied().collect() }
                0x87d => ext.push(l),
                0xfc => list = Some(i),
                _ => {}
            }
        }
        // 글꼴이 색표보다 앞에 있어 색은 나중에 정하고, 그 글꼴을 쓰는 글도 그 뒤에 읽는다.
        for i in 0..self.fonts.len() { let c = self.fonts[i].color.map_or(0, |c| c[0] as u32 | (c[1] as u32) << 8); self.fonts[i].color = self.color(c) }
        if let Some(i) = list {
            let mut w = self.wave(i);
            w.parts[0] = cut(w.parts[0], 8, usize::MAX);
            let all: Vec<_> = std::iter::from_fn(|| w.rich()).collect();
            for (t, runs) in &all { self.string(t, runs); if self.strings.len() > MAX_OUT { return Err(BIG.into()) } }
        }
        let base = self.fonts.first().map_or(("".into(), 10.0), |f| (f.name.clone(), f.size));
        self.digit = ((if base.0.contains("맑은") || base.0.to_lowercase().contains("malgun") { 0.55 } else { 0.507 }) * base.1 * 4.0 / 3.0).round().max(5.0);
        // Excel 2007부터는 색표에 없는 본디 색을 덧붙여 적는다.
        let theme = Package::open(0, std::mem::take(&mut g.theme)).ok().filter(|p| p.xml("theme/theme/theme1.xml").is_some()).map(|p| Theme::load(&p, Some("theme/theme/theme1.xml")));
        for l in ext {
            let b = self.body(l);
            let (mut at, mut o) = (20, vec![]);
            for _ in 0..u16_at(b, 18).min(32) {
                let (kind, n) = (u16_at(b, at), u16_at(b, at + 2) as usize);
                let v = cut(b, at + 4, n.saturating_sub(4));
                if matches!(kind, 4 | 5 | 7..=11 | 13) {
                    let (tint, c) = (i16_at(v, 2) as f64 / 32767.0, u32_at(v, 4));
                    const SEVEN: [&str; 12] = ["FFFFFF", "000000", "EEECE1", "1F497D", "4F81BD", "C0504D", "9BBB59", "8064A2", "4BACC6", "F79646", "0000FF", "800080"];
                    const SLOT: [&str; 12] = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
                    let base = match u16_at(v, 0) { 2 => Some(Rgba { r: c as u8 as f64, g: (c >> 8) as u8 as f64, b: (c >> 16) as u8 as f64, a: 1.0 }), 3 => SLOT.get(c as usize).and_then(|n| theme.as_ref().and_then(|t| t.scheme(n)).or_else(|| Rgba::hex(SEVEN[c as usize]))), _ => None };
                    if let Some(c) = base { o.push((kind, bytes(c.tint(tint)))) }
                }
                at += n.max(4);
            }
            g.ext.insert(u16_at(b, 14), o);
        }
        // 5·95 형식은 시트를 직접 가리킨다. 이름은 서로를 가리킬 수 있어 이름부터 모은다.
        for l in &g.names {
            let b = self.body(*l);
            let (f, n) = (u16_at(b, 0), u8_at(b, 3) as usize);
            let t = if self.old { self.code.decode_without_bom_handling(cut(b, 14, n)).0.into_owned() } else if u8_at(b, 14) & 1 != 0 { wide(cut(b, 15, n * 2)) } else { thin(cut(b, 15, n)) };
            let t = if f & 0x20 != 0 { format!("_xlnm.{}", ["Consolidate_Area", "Auto_Open", "Auto_Close", "Extract", "Database", "Criteria", "Print_Area", "Print_Titles", "Recorder", "Data_Form", "Auto_Activate", "Auto_Deactivate", "Sheet_Title", "_FilterDatabase"].get(t.chars().next().map_or(99, |c| c as usize)).copied().unwrap_or("Unknown")) } else { t };
            self.names.names.push(t);
        }
        Ok(g)
    }

    fn write(&mut self, info: &Info) -> Res<Vec<u8>> {
        let g = self.globals()?;
        let mut p = Pack::new();
        let (mut top, mut sheets, mut places) = (Links::default(), String::new(), vec![]);
        // 그리기를 읽는 동안 문서를 고칠 수 있게 떼어 둔다.
        let store = std::mem::take(&mut self.art);
        let mut album = Album::new(&store, &[], "xl");
        let mut seen = HashSet::new();
        let mut n = 0;
        // 이름과 필터는 시트를 쓰기 전에 알아야 한다.
        let names: Vec<(u16, usize, String, Option<String>)> = g.names.iter().zip(&self.names.names).map(|(l, name)| {
            let b = self.body(*l);
            let len = u8_at(b, 3) as usize;
            let at = if self.old { 14 + len } else { 15 + len * (1 + (u8_at(b, 14) & 1) as usize) };
            let size = u16_at(b, 4) as usize;
            (u16_at(b, 0), u16_at(b, 8) as usize, name.clone(), self.names.formula(cut(b, at, size), cut(b, at + size, usize::MAX), (0, 0)))
        }).collect();
        for (_, tab, name, f) in &names {
            if let (Some(t), Some(f), true) = (tab.checked_sub(1).and_then(|i| self.tabs.get_mut(i)), f, name == "_xlnm._FilterDatabase") { t.defs = f.rsplit('!').next().unwrap_or("").replace('$', "") }
        }
        let count = self.tabs.len();
        for i in 0..count {
            let t = &self.tabs[i];
            let from = self.lines.binary_search_by_key(&(t.at + 4), |l| l.at).ok().filter(|f| self.lines[*f].kind == 0x809);
            // 매크로 모듈은 시트가 아니다.
            let Some(from) = from.filter(|f| t.defs != "vb" && seen.insert(*f)) else { places.push(None); continue };
            places.push(Some(n));
            n += 1;
            let chart = t.chart;
            let path = format!("{}/sheet{n}.xml", if chart { "chartsheets" } else { "worksheets" });
            let _ = write!(sheets, "<sheet name=\"{}\" sheetId=\"{n}\"{} r:id=\"{}\"/>", esc(&t.name), ["", " state=\"hidden\"", " state=\"veryHidden\"", ""][t.hide as usize], top.add(if chart { "chartsheet" } else { "worksheet" }, &path));
            let mut links = Links::default();
            let xml = self.sheet(from, i, n, g.xfs.len(), &mut links, &mut album, &mut p)?;
            p.part(&format!("xl/{path}"), if chart { "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml" } else { "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml" }, &xml, &links)?;
        }
        if n == 0 { return Err("표시할 시트가 없습니다.".into()) }
        let mut defs = String::new();
        for (f, tab, name, v) in &names {
            let Some(v) = v.as_ref().filter(|v| f & 0x0e == 0 && !name.is_empty() && !v.is_empty()) else { continue };
            let own = match tab.checked_sub(1) { None => String::new(), Some(i) => match places.get(i).copied().flatten() { Some(i) => format!(" localSheetId=\"{i}\""), None => continue } };
            let _ = write!(defs, "<definedName name=\"{}\"{own}{}>{}</definedName>", esc(name), if f & 1 != 0 || name.ends_with("_FilterDatabase") { " hidden=\"1\"" } else { "" }, esc(v));
        }
        let styles = self.styles(&g);
        p.part("xl/styles.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml", &styles, &Links::default())?;
        top.add("styles", "styles.xml");
        if self.count > 0 {
            p.part("xl/sharedStrings.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml", &format!("<sst {X} uniqueCount=\"{}\">{}</sst>", self.count, self.strings), &Links::default())?;
            top.add("sharedStrings", "sharedStrings.xml");
        }
        let front = places.get(g.active).copied().flatten().unwrap_or(0);
        let xml = format!("<workbook {X}><workbookPr{}/><bookViews><workbookView activeTab=\"{front}\"/></bookViews><sheets>{sheets}</sheets>{}<calcPr calcId=\"0\"/></workbook>", if g.date1904 { " date1904=\"1\"" } else { "" }, if defs.is_empty() { defs } else { format!("<definedNames>{defs}</definedNames>") });
        p.part("xl/workbook.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml", &xml, &top)?;
        p.finish("xl/workbook.xml", info)
    }

    fn styles(&self, g: &Globals) -> String {
        const FILL: [&str; 19] = ["none", "solid", "mediumGray", "darkGray", "lightGray", "darkHorizontal", "darkVertical", "darkDown", "darkUp", "darkGrid", "darkTrellis", "lightHorizontal", "lightVertical", "lightDown", "lightUp", "lightGrid", "lightTrellis", "gray125", "gray0625"];
        let (mut fonts, mut fills, mut borders, mut xfs) = (Pool::default(), Pool::default(), Pool::default(), String::new());
        let font = |f: Option<&Font>, c: Option<&str>| format!("<font>{}</font>", f.map_or("<sz val=\"10\"/><name val=\"Arial\"/>".into(), |f| self.font_xml(f, "name", c)));
        fonts.put(font(self.fonts.first(), None));
        fills.put("<fill><patternFill patternType=\"none\"/></fill>".into());
        fills.put("<fill><patternFill patternType=\"gray125\"/></fill>".into());
        borders.put("<border><left/><right/><top/><bottom/><diagonal/></border>".into());
        for (i, l) in g.xfs.iter().enumerate() {
            let b = self.body(*l);
            let own = g.ext.get(&(i as u16));
            let real = |k: u16| own.and_then(|l| l.iter().find(|e| e.0 == k)).map(|e| hex(e.1));
            let ink = |tag: &str, k: u16, c: u32| real(k).map_or_else(|| self.ink(tag, c), |c| format!("<{tag} rgb=\"{c}\"/>"));
            // 왼쪽, 오른쪽, 위, 아래, 대각선의 (선, 색, 덧붙인 색의 번호)
            let (line, fill, turn, more, dirs): ([(u32, u32, u16); 5], _, _, _, _) = if self.old {
                let (a, c, o) = (u32_at(b, 8), u32_at(b, 12), u8_at(b, 7));
                ([(c >> 3 & 7, c >> 16 & 127, 9), (c >> 6 & 7, c >> 23 & 127, 10), (c & 7, c >> 9 & 127, 7), (a >> 22 & 7, a >> 25 & 127, 8), (0, 0, 11)], (a >> 16 & 63, a & 127, a >> 7 & 127), [0, 255, 90, 180][o as usize & 3], 0, 0)
            } else {
                let (a, c, f) = (u32_at(b, 10), u32_at(b, 14), u16_at(b, 18) as u32);
                ([(a & 15, a >> 16 & 127, 9), (a >> 4 & 15, a >> 23 & 127, 10), (a >> 8 & 15, c & 127, 7), (a >> 12 & 15, c >> 7 & 127, 8), (c >> 21 & 15, c >> 14 & 127, 11)], (c >> 26, f & 127, f >> 7 & 127), u8_at(b, 7), u8_at(b, 8), a >> 30)
            };
            let fill = if fill.0 == 0 || fill.0 > 18 { 0 } else { fills.put(format!("<fill><patternFill patternType=\"{}\">{}{}</patternFill></fill>", FILL[fill.0 as usize], ink("fgColor", 4, fill.1), ink("bgColor", 5, fill.2))) };
            let one = |tag: &str, (kind, c, k): (u32, u32, u16)| if kind == 0 || kind > 13 { format!("<{tag}/>") } else { format!("<{tag} style=\"{}\">{}</{tag}>", EDGE[kind as usize], ink("color", k, c)) };
            let border = borders.put(format!("<border{}{}>{}{}{}{}{}</border>", if dirs & 2 != 0 { " diagonalUp=\"1\"" } else { "" }, if dirs & 1 != 0 { " diagonalDown=\"1\"" } else { "" }, one("left", line[0]), one("right", line[1]), one("top", line[2]), one("bottom", line[3]), one("diagonal", line[4])));
            let font = fonts.put(font(self.font(u16_at(b, 0) as usize), real(13).as_deref()));
            let (kind, al) = (u16_at(b, 4), u8_at(b, 6));
            let mut align = String::new();
            if let Some(h) = ["", "left", "center", "right", "fill", "justify", "centerContinuous", "distributed"].get(al as usize & 7).filter(|h| !h.is_empty()) { let _ = write!(align, " horizontal=\"{h}\""); }
            if let Some(v) = ["top", "center", "", "justify", "distributed"].get(al as usize >> 4 & 7).filter(|v| !v.is_empty()) { let _ = write!(align, " vertical=\"{v}\""); }
            if turn > 0 { let _ = write!(align, " textRotation=\"{turn}\""); }
            if al & 8 != 0 { align += " wrapText=\"1\"" }
            if more & 15 > 0 { let _ = write!(align, " indent=\"{}\"", more & 15); }
            if more & 16 != 0 { align += " shrinkToFit=\"1\"" }
            if more >> 6 > 0 { let _ = write!(align, " readingOrder=\"{}\"", more >> 6); }
            let align = if align.is_empty() { align } else { format!("<alignment{align}/>") };
            let lock = if kind & 3 == 1 { String::new() } else { format!("<protection locked=\"{}\" hidden=\"{}\"/>", kind & 1, kind >> 1 & 1) };
            let _ = write!(xfs, "<xf numFmtId=\"{}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\" applyProtection=\"1\"{}>{align}{lock}</xf>", u16_at(b, 2), if kind & 12 == 8 { " quotePrefix=\"1\"" } else { "" });
        }
        let n = g.xfs.len().max(1);
        if g.xfs.is_empty() { xfs = "<xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>".into() }
        let mut codes: Vec<_> = self.formats.iter().filter(|f| !f.1.is_empty() && *f.0 != 0).collect();
        codes.sort();
        let codes: String = codes.into_iter().map(|(i, t)| format!("<numFmt numFmtId=\"{i}\" formatCode=\"{}\"/>", esc(t))).collect();
        format!("<styleSheet {X}>{}{}{}{}<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"{n}\">{xfs}</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>{}</styleSheet>",
            if codes.is_empty() { codes } else { format!("<numFmts>{codes}</numFmts>") }, fonts.xml("fonts"), fills.xml("fills"), borders.xml("borders"), self.dxfs.xml("dxfs"))
    }
}
const EDGE: [&str; 14] = ["none", "thin", "medium", "dashed", "dotted", "thick", "double", "hair", "mediumDashed", "dashDot", "mediumDashDot", "dashDotDot", "mediumDashDotDot", "slantDashDot"];

/// 여러 칸이 함께 쓰는 수식
struct Shared { at: [u32; 4], f: Line, array: bool, si: Option<usize> }

/// 시트를 읽으며 모은 것
#[derive(Default)]
struct Page {
    cells: Vec<(u32, u32)>,
    rows: BTreeMap<u16, Line>,
    cols: String,
    ranges: HashMap<(u16, u16), Shared>,
    merges: String,
    rules: String,
    picks: Vec<String>,
    webs: String,
    filters: String,
    filtered: bool,
    art: Vec<u8>,
    objs: Vec<Thing>,
    texts: Vec<usize>,
    notes: Vec<(u32, u32, String, String, u16)>,
    margins: [Option<f64>; 4],
    breaks: [String; 2],
    widths: HashMap<u32, f64>,
}
/// 그리기 하나에 딸린 것: 종류, 번호, 차트의 레코드들
struct Thing { kind: u16, id: u16, chart: Option<std::ops::Range<usize>> }

impl Book {
    #[allow(clippy::too_many_arguments)]
    fn sheet(&mut self, from: usize, tab: usize, no: usize, xfs: usize, links: &mut Links, album: &mut Album, p: &mut Pack) -> Res<String> {
        let mut s = Page::default();
        let (mut view, mut pane, mut format, mut print, mut setup, mut heads, mut lock, mut tint, mut fit, mut zoom) = (String::new(), None, String::new(), [false; 3], String::new(), [String::new(), String::new()], (false, 0), String::new(), false, 100);
        let (mut deep, mut begun, mut i, mut last) = (0, 0, from, (0, 0));
        let (mut base, mut std, mut dvs) = (8, None, 0);
        while let Some(&l) = self.lines.get(i) {
            i += 1;
            // 시트에 담긴 차트는 시트 안의 시트로 적혀 있다.
            if l.kind == 0x809 { deep += 1; if deep == 2 { begun = i } continue }
            if l.kind == 0x0a { deep -= 1; if deep == 1 { if let Some(o) = s.objs.last_mut() { o.chart = Some(begun..i - 1) } } if deep <= 0 { break } continue }
            if deep != 1 { continue }
            let b = cut(&self.data, l.at, l.len);
            let (r, c) = (u16_at(b, 0) as u32, u16_at(b, 2) as u32);
            let at = i as u32 - 1;
            match l.kind {
                0x201 | 0x203 | 0x204 | 0x205 | 0x27e | 0xfd | 0xd6 | 0x06 | 0x206 | 0x406 => {
                    s.cells.push((r << 16 | c & 0xffff, at));
                    last = (u16_at(b, 0), u16_at(b, 2));
                    // 묶음의 자리는 수식이 가리키는 칸이다.
                    if matches!(l.kind, 0x06 | 0x206 | 0x406) && matches!(u8_at(b, 22), 1 | 2) { last = (u16_at(b, 23), u16_at(b, 25)) }
                }
                0xbd | 0xbe => { let size = if l.kind == 0xbd { 6 } else { 2 }; for k in 0..(l.len.saturating_sub(6) / size) as u32 { if c + k < 256 { s.cells.push((r << 16 | c + k, at)) } } }
                0x4bc | 0xbc | 0x221 | 0x21 => {
                    let array = matches!(l.kind, 0x221 | 0x21);
                    let skip = if !array { 8 } else if self.old { 10 } else { 12 };
                    let f = Line { kind: u16_at(b, skip), at: l.at + (skip + 2).min(l.len), len: l.len.saturating_sub(skip + 2) };
                    s.ranges.insert(last, Shared { at: [r, c, u8_at(b, 4) as u32, u8_at(b, 5) as u32], f, array, si: None });
                }
                0x208 => { s.rows.insert(r as u16, l); }
                0x7d => {
                    let (a, z, w, x, f) = (r.min(255), c.min(255), u16_at(b, 4) as f64 / 256.0, u16_at(b, 6) as usize, u16_at(b, 8));
                    if z < a { continue }
                    for k in a..=z { s.widths.insert(k, if f & 1 != 0 { 0.0 } else { w }); }
                    let _ = write!(s.cols, "<col min=\"{}\" max=\"{}\" width=\"{w}\"{} customWidth=\"1\"{}{}/>", a + 1, z + 1, if x > 0 && x < xfs { format!(" style=\"{x}\"") } else { String::new() }, if f & 1 != 0 { " hidden=\"1\"" } else { "" }, level(f as u32 >> 8 & 7, f & 0x1000 != 0));
                }
                0x55 => base = u16_at(b, 0),
                0x99 => std = Some(u16_at(b, 0) as f64 / 256.0),
                0x225 => format = format!(" defaultRowHeight=\"{}\"{}{}", u16_at(b, 2) as f64 / 20.0, if u16_at(b, 0) & 1 != 0 { " customHeight=\"1\"" } else { "" }, if u16_at(b, 0) & 2 != 0 { " zeroHeight=\"1\"" } else { "" }),
                0xe5 => for g in cut(b, 2, usize::MAX).chunks_exact(8) { let g = four(g); if g[0] != g[1] || g[2] != g[3] { let _ = write!(s.merges, "<mergeCell ref=\"{}\"/>", range(g)); } },
                0x23e => {
                    let f = u16_at(b, 0);
                    pane = (f & 8 != 0).then(String::new);
                    let off = |bit: u16, n: &str| if f & bit == 0 { format!(" {n}=\"0\"") } else { String::new() };
                    view = format!("{}{}{}{}{}{}", if f & 1 != 0 { " showFormulas=\"1\"" } else { "" }, off(2, "showGridLines"), off(4, "showRowColHeaders"), off(16, "showZeros"), if f & 0x40 != 0 { " rightToLeft=\"1\"" } else { "" }, format_args!(" topLeftCell=\"{}\"", cell(u16_at(b, 2) as u32, (u16_at(b, 4) as u32).min(255))));
                }
                0x41 => if let Some(p) = &mut pane {
                    let (x, y) = (r, c);
                    let name = match (x > 0, y > 0) { (true, true) => "bottomRight", (true, false) => "topRight", _ => "bottomLeft" };
                    if x > 0 || y > 0 { *p = format!("<pane xSplit=\"{x}\" ySplit=\"{y}\" topLeftCell=\"{}\" activePane=\"{name}\" state=\"frozen\"/>", cell(u16_at(b, 4) as u32, (u16_at(b, 6) as u32).min(255))); }
                },
                0xa0 => zoom = u16_at(b, 0) as u32 * 100 / (u16_at(b, 2) as u32).max(1),
                0x1b0 => self.rule(i - 1, &mut s.rules),
                0x1be => { dvs += 1; self.pick(b, &mut s.picks) }
                0x1b8 => web(b, links, &mut s.webs),
                0x9d => s.filtered = true,
                0x9e => filter(b, &mut s.filters, |b, n| self.brief(b, n)),
                0xec => { let part = b.to_vec(); s.art.extend(part) }
                // 그림이 길면 이어 적는다. 글 상자와 개체에 이어진 것은 그것들의 몫이다.
                0x3c => if self.lines.get(i.wrapping_sub(2)).is_some_and(|l| l.kind == 0xec) || s.art.len() > 8 && self.lines[..i - 1].iter().rev().find(|l| l.kind != 0x3c).is_some_and(|l| l.kind == 0xec) { s.art.extend(b.to_vec()) },
                0x5d => s.objs.push(Thing { kind: u16_at(b, 4), id: u16_at(b, 6), chart: None }),
                0x1b6 => s.texts.push(i - 1),
                0x1c => {
                    let (who, text) = if !self.old { (text(cut(b, 8, usize::MAX), 2).0, String::new()) } else if r == 0xffff { if let Some(n) = s.notes.last_mut() { n.3 += &self.code.decode_without_bom_handling(cut(b, 6, usize::MAX)).0 } continue } else { (String::new(), self.code.decode_without_bom_handling(cut(b, 6, usize::MAX)).0.into_owned()) };
                    s.notes.push((r, c.min(255), who, text, u16_at(b, 6)));
                }
                0x26..=0x29 => s.margins[l.kind as usize - 0x26] = Some(f64_at(b, 0)).filter(|v| (0.0..49.0).contains(v)),
                0x2b => print[0] = r == 1,
                0x83 => print[1] = r == 1,
                0x84 => print[2] = r == 1,
                0x14 | 0x15 if !b.is_empty() => heads[l.kind as usize - 0x14] = self.said(b, if self.old { 1 } else { 2 }).0,
                0x1b | 0x1a => for e in cut(b, 2, usize::MAX).chunks_exact(if self.old { 2 } else { 6 }).take(1024) { let _ = write!(s.breaks[(l.kind == 0x1a) as usize], "<brk id=\"{}\" max=\"{}\" man=\"1\"/>", u16_at(e, 0), if l.kind == 0x1b { 16383 } else { 1_048_575 }); },
                0x81 => fit = u16_at(b, 0) & 0x100 != 0,
                0x12 => lock.0 = r == 1,
                0x13 => lock.1 = r,
                0x862 => { let c = u32_at(b, 16) & 127; if c != 127 { tint = self.color(c).map_or(String::new(), |c| format!("<tabColor rgb=\"{}\"/>", hex(c))) } }
                0xa1 => {
                    let f = u16_at(b, 10);
                    setup = if f & 4 != 0 { String::new() } else { format!("<pageSetup paperSize=\"{}\" scale=\"{}\" fitToWidth=\"{}\" fitToHeight=\"{}\" pageOrder=\"{}\" orientation=\"{}\"/>", r.max(1), if (10..=400).contains(&c) { c } else { 100 }, u16_at(b, 6), u16_at(b, 8), if f & 1 != 0 { "overThenDown" } else { "downThenOver" }, if f & 2 != 0 { "portrait" } else { "landscape" }) };
                }
                _ => {}
            }
        }
        let end = i;
        let chart_sheet = self.tabs[tab].chart;
        if chart_sheet { s.objs = vec![Thing { kind: 5, id: 0, chart: Some(from + 1..end.saturating_sub(1)) }] }

        let data = if chart_sheet { String::new() } else { self.cells(&mut s, xfs)? };
        if zoom != 100 && (10..=400).contains(&zoom) { let _ = write!(view, " zoomScale=\"{zoom}\""); }
        let view = format!("<sheetView{view} workbookViewId=\"0\">{}</sheetView>", pane.unwrap_or_default());
        let mut o = if chart_sheet { format!("<chartsheet {X}><sheetPr>{tint}</sheetPr><sheetViews><sheetView workbookViewId=\"0\"/></sheetViews>") } else {
            let mut o = format!("<worksheet {X}><sheetPr>{tint}{}</sheetPr><sheetViews>{view}</sheetViews><sheetFormatPr baseColWidth=\"{base}\"{}{}/>", if fit { "<pageSetUpPr fitToPage=\"1\"/>" } else { "" }, std.map_or(if base != 8 { format!(" defaultColWidth=\"{}\"", base as f64 + 0.71) } else { String::new() }, |w: f64| format!(" defaultColWidth=\"{w}\"")), if format.is_empty() { " defaultRowHeight=\"12.75\"" } else { &format });
            if !s.cols.is_empty() { let _ = write!(o, "<cols>{}</cols>", s.cols); }
            let _ = write!(o, "<sheetData>{data}</sheetData>");
            o
        };
        drop(data);
        if lock.0 { let _ = write!(o, "<sheetProtection{} sheet=\"1\" objects=\"1\" scenarios=\"1\"/>", if lock.1 != 0 { format!(" password=\"{:04X}\"", lock.1) } else { String::new() }); }
        if !chart_sheet {
            if s.filtered && !self.tabs[tab].defs.is_empty() { let _ = write!(o, "<autoFilter ref=\"{}\">{}</autoFilter>", esc(&self.tabs[tab].defs), s.filters); }
            if !s.merges.is_empty() { let _ = write!(o, "<mergeCells>{}</mergeCells>", s.merges); }
            o += &s.rules;
            if !s.picks.is_empty() && dvs > 0 { let _ = write!(o, "<dataValidations count=\"{}\">{}</dataValidations>", s.picks.len(), s.picks.concat()); }
            if !s.webs.is_empty() { let _ = write!(o, "<hyperlinks>{}</hyperlinks>", s.webs); }
            if print != [false; 3] { let _ = write!(o, "<printOptions{}{}{}/>", ["", " horizontalCentered=\"1\""][print[1] as usize], ["", " verticalCentered=\"1\""][print[2] as usize], ["", " gridLines=\"1\""][print[0] as usize]); }
        }
        let [l, r, t, b] = s.margins;
        let _ = write!(o, "<pageMargins left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"0.5\" footer=\"0.5\"/>{setup}", l.unwrap_or(0.75), r.unwrap_or(0.75), t.unwrap_or(1.0), b.unwrap_or(1.0));
        if heads != ["", ""] { let _ = write!(o, "<headerFooter>{}</headerFooter>", ["oddHeader", "oddFooter"].iter().zip(&heads).filter(|h| !h.1.is_empty()).map(|(n, t)| format!("<{n}>{}</{n}>", esc(t))).collect::<String>()); }
        if !chart_sheet { for (n, t) in ["rowBreaks", "colBreaks"].iter().zip(&s.breaks) { if !t.is_empty() { let k = t.matches("<brk").count(); let _ = write!(o, "<{n} count=\"{k}\" manualBreakCount=\"{k}\">{t}</{n}>"); } } }
        self.drawings(&s, no, chart_sheet, links, album, p, &mut o)?;
        Ok(o + if chart_sheet { "</chartsheet>" } else { "</worksheet>" })
    }

    fn cells(&mut self, s: &mut Page, xfs: usize) -> Res<String> {
        // 같은 칸이 두 번 적혔으면 뒤의 것이 이긴다.
        s.cells.sort_by_key(|c| c.0);
        let mut o = String::new();
        let mut rows: Vec<u16> = s.rows.keys().copied().chain(s.cells.iter().map(|c| (c.0 >> 16) as u16)).collect();
        rows.sort_unstable();
        rows.dedup();
        let (mut k, mut groups) = (0, 0);
        for r in rows {
            let _ = write!(o, "<row r=\"{}\"", r as u32 + 1);
            if let Some(l) = s.rows.get(&r) {
                let b = self.body(*l);
                let (h, f) = (u16_at(b, 6), u32_at(b, 12));
                if h & 0x8000 == 0 || f & 0x40 != 0 { let _ = write!(o, " ht=\"{}\"", (h & 0x7fff) as f64 / 20.0); }
                if f & 0x40 != 0 { o += " customHeight=\"1\"" }
                if f & 0x20 != 0 { o += " hidden=\"1\"" }
                if f & 0x80 != 0 && ((f >> 16 & 0xfff) as usize) < xfs { let _ = write!(o, " s=\"{}\" customFormat=\"1\"", f >> 16 & 0xfff); }
                o += &level(f & 7, f & 0x10 != 0);
            }
            o.push('>');
            while let Some(&(key, i)) = s.cells.get(k).filter(|c| c.0 >> 16 == r as u32) {
                k += 1;
                if s.cells.get(k).is_some_and(|n| n.0 == key) { continue }
                self.cell_xml(key & 0xffff, i as usize, s, &mut groups, xfs, &mut o);
                if o.len() > MAX_OUT || self.strings.len() > MAX_OUT { return Err(BIG.into()) }
            }
            o += "</row>";
        }
        Ok(o)
    }

    fn cell_xml(&mut self, col: u32, i: usize, s: &mut Page, groups: &mut usize, xfs: usize, o: &mut String) {
        let l = self.lines[i];
        let b = cut(&self.data, l.at, l.len);
        let (r, c) = (u16_at(b, 0) as u32, u16_at(b, 2) as u32);
        let k = (col - c.min(col)) as usize;
        let xf = match l.kind { 0xbd => u16_at(b, 4 + k * 6), 0xbe => u16_at(b, 4 + k * 2), _ => u16_at(b, 4) } as usize;
        let _ = write!(o, "<c r=\"{}\"", cell(r, col));
        if xf > 0 && xf < xfs { let _ = write!(o, " s=\"{xf}\""); }
        let num = |v: f64| if v.is_finite() { format!("><v>{}</v></c>", number(v)) } else { " t=\"e\"><v>#NUM!</v></c>".into() };
        let end = match l.kind {
            0x203 => num(f64_at(b, 6)),
            0x27e => num(rk(u32_at(b, 6))),
            0xbd => num(rk(u32_at(b, 6 + k * 6))),
            0xfd => format!(" t=\"s\"><v>{}</v></c>", u32_at(b, 6)),
            0x205 => truth(u8_at(b, 6), u8_at(b, 7) != 0),
            0x204 | 0xd6 => {
                let (t, n) = self.said(cut(b, 6, usize::MAX), 2);
                let more = cut(b, 6 + n, usize::MAX);
                let runs: Vec<_> = if l.kind == 0x204 { vec![] } else if self.old { more.get(1..).unwrap_or(&[]).chunks_exact(2).map(|c| (c[0] as usize, c[1] as usize)).collect() } else { more.get(2..).unwrap_or(&[]).chunks_exact(4).map(|c| (u16_at(c, 0) as usize, u16_at(c, 2) as usize)).collect() };
                format!(" t=\"s\"><v>{}</v></c>", self.string(&t, &runs))
            }
            0x06 | 0x206 | 0x406 => {
                let (n, f) = (u16_at(b, 20) as usize, cut(b, 22, usize::MAX));
                let f = if u8_at(f, 0) == 1 || u8_at(f, 0) == 2 { self.group(s, (u16_at(f, 1), u16_at(f, 3)), (r, col), groups) } else { self.names.formula(cut(f, 0, n), cut(f, n, usize::MAX), (r, col)).map(|t| format!("<f>{}</f>", esc(&t))) }.unwrap_or_default();
                if u16_at(b, 12) != 0xffff { let v = f64_at(b, 6); if v.is_finite() { format!(">{f}<v>{}</v></c>", number(v)) } else { format!(" t=\"e\">{f}<v>#NUM!</v></c>") } } else {
                    match u8_at(b, 6) {
                        // 계산한 글은 바로 뒤에 따로 적혀 있다. 묶음 수식이 사이에 낄 수 있다.
                        0 => {
                            let at = (i + 1..(i + 4).min(self.lines.len())).find(|k| self.lines[*k].kind == 0x207);
                            let t = at.map(|k| if self.old { self.said(self.body(self.lines[k]), 2).0 } else { let mut w = self.wave(k); (|| { let (n, f) = (w.word()?, w.byte()?); w.chars(n as usize, f & 1 != 0) })().unwrap_or_default() }).unwrap_or_default();
                            format!(" t=\"str\">{f}<v>{}</v></c>", esc(&t.replace("_x", "_x005F_x")))
                        }
                        1 => truth(u8_at(b, 8), false).replacen('>', &format!(">{f}"), 1),
                        2 => truth(u8_at(b, 8), true).replacen('>', &format!(">{f}"), 1),
                        _ => format!(" t=\"str\">{f}<v></v></c>"),
                    }
                }
            }
            _ => "/>".into(),
        };
        *o += &end;
    }
    /// 여러 칸이 함께 쓰는 수식. 처음 만난 칸에만 글을 적는다.
    fn group(&self, s: &mut Page, key: (u16, u16), at: (u32, u32), groups: &mut usize) -> Option<String> {
        let g = s.ranges.get_mut(&key)?;
        if g.array && g.si.is_some() { return None }
        if let Some(i) = g.si { return Some(format!("<f t=\"shared\" si=\"{i}\"/>")) }
        let b = cut(&self.data, g.f.at, g.f.len);
        let t = self.names.formula(cut(b, 0, g.f.kind as usize), cut(b, g.f.kind as usize, usize::MAX), at)?;
        g.si = Some(*groups);
        *groups += 1;
        Some(if g.array { format!("<f t=\"array\" ref=\"{}\">{}</f>", range(g.at_box()), esc(&t)) } else { format!("<f t=\"shared\" ref=\"{}\" si=\"{}\">{}</f>", range(g.at_box()), *groups - 1, esc(&t)) })
    }

    /// 조건부 서식 한 묶음
    fn rule(&mut self, i: usize, o: &mut String) {
        let head = self.body(self.lines[i]).to_vec();
        let refs: Vec<String> = cut(&head, 14, u16_at(&head, 12) as usize * 8).chunks_exact(8).map(|g| range(four(g))).collect();
        let first = four(cut(&head, 14, 8));
        if refs.is_empty() { return }
        let mut l = String::new();
        for (k, line) in self.lines[i + 1..].iter().take(u16_at(&head, 0).min(8) as usize).take_while(|l| l.kind == 0x1b1).enumerate() {
            let b = self.body(*line);
            let (kind, op, n1, n2, f) = (u8_at(b, 0), u8_at(b, 1), u16_at(b, 2) as usize, u16_at(b, 4) as usize, u32_at(b, 6));
            let mut at = 12;
            let mut dxf = String::from("<dxf>");
            let color = |c: u32, tag: &str| self.color(c).map_or(String::new(), |c| format!("<{tag} rgb=\"{}\"/>", hex(c)));
            if f & 1 << 25 != 0 { at += if f >> 16 & 0x10 == 0 && u16_at(b, 10) & 1 != 0 { u16_at(b, at) as usize } else { 2 } }
            if f & 1 << 26 != 0 {
                let b = cut(b, at, 118);
                let keep = u32_at(b, 88);
                dxf += "<font>";
                if keep & 2 == 0 && u32_at(b, 68) != u32::MAX { dxf += if u16_at(b, 72) >= 600 { "<b/>" } else { "<b val=\"0\"/>" }; dxf += if u32_at(b, 68) & 2 != 0 { "<i/>" } else { "<i val=\"0\"/>" } }
                if keep & 0x80 == 0 && u32_at(b, 68) & 0x80 != 0 { dxf += "<strike/>" }
                if u32_at(b, 96) == 0 && matches!(u8_at(b, 76), 1 | 2) { dxf += "<u/>" }
                if u32_at(b, 80) != u32::MAX { dxf += &color(u32_at(b, 80), "color") }
                dxf += "</font>";
                at += 118;
            }
            if f & 1 << 27 != 0 { at += 8 }
            let mut edge = String::new();
            if f & 1 << 28 != 0 {
                let (k, c) = (u16_at(b, at) as u32, u32_at(b, at + 2));
                edge += "<border>";
                for (n, (tag, c)) in [("left", c), ("right", c >> 7), ("top", c >> 16), ("bottom", c >> 23)].into_iter().enumerate() {
                    let kind = (k >> (n * 4) & 15) as usize;
                    if f >> (10 + n) & 1 == 0 && kind > 0 && kind < 14 { let _ = write!(edge, "<{tag} style=\"{}\">{}</{tag}>", EDGE[kind], color(c & 127, "color")); }
                }
                edge += "</border>";
                at += 8;
            }
            if f & 1 << 29 != 0 {
                let c = u16_at(b, at + 2) as u32;
                let _ = write!(dxf, "<fill><patternFill>{}{}</patternFill></fill>", if f & 1 << 17 == 0 { color(c & 127, "fgColor") } else { String::new() }, if f & 1 << 18 == 0 { color(c >> 7 & 127, "bgColor") } else { String::new() });
                at += 4;
            }
            if f & 1 << 30 != 0 { at += 2 }
            let fs: Vec<String> = [(at, n1), (at + n1, n2)].iter().filter(|p| p.1 > 0).filter_map(|p| self.names.formula(cut(b, p.0, p.1), &[], (first[0], first[2]))).map(|t| format!("<formula>{}</formula>", esc(&t))).collect();
            if fs.is_empty() { continue }
            let id = self.dxfs.put(dxf + &edge + "</dxf>");
            let _ = write!(l, "<cfRule type=\"{}\" dxfId=\"{id}\" priority=\"{}\"{}>{}</cfRule>", if kind == 1 { "cellIs" } else { "expression" }, k + 1 + o.matches("<cfRule").count(), if kind == 1 { format!(" operator=\"{}\"", COMPARE.get((op as usize).wrapping_sub(1)).unwrap_or(&"equal")) } else { String::new() }, fs.concat());
        }
        if !l.is_empty() { let _ = write!(o, "<conditionalFormatting sqref=\"{}\">{l}</conditionalFormatting>", refs.join(" ")); }
    }
    /// 넣을 수 있는 값을 정한 칸
    fn pick(&self, b: &[u8], out: &mut Vec<String>) {
        let f = u32_at(b, 0);
        let mut at = 4;
        let says: Vec<String> = (0..4).map(|_| { let (t, n) = text(cut(b, at, usize::MAX), 2); at = at.saturating_add(n); t.trim_matches('\0').to_string() }).collect();
        let mut parts = vec![];
        for _ in 0..2 { let n = u16_at(b, at) as usize; parts.push(cut(b, at.saturating_add(4), n)); at = at.saturating_add(4 + n); }
        let refs: Vec<[u32; 4]> = cut(b, at.saturating_add(2), u16_at(b, at) as usize * 8).chunks_exact(8).map(four).collect();
        let Some(first) = refs.first() else { return };
        let kind = ["none", "whole", "decimal", "list", "date", "time", "textLength", "custom"][(f & 7) as usize];
        let fs: String = parts.iter().enumerate().filter(|p| !p.1.is_empty()).filter_map(|(i, p)| { let t = self.names.formula(p, &[], (first[0], first[2]))?; Some(format!("<formula{}>{}</formula{0}>", i + 1, esc(&if f & 0x80 != 0 { t.replace('\0', ",") } else { t }))) }).collect();
        let on = |bit: u32, n: &str| if f & bit != 0 { format!(" {n}=\"1\"") } else { String::new() };
        let said = |i: usize, n: &str| if says[i].is_empty() { String::new() } else { format!(" {n}=\"{}\"", esc(&says[i])) };
        out.push(format!("<dataValidation type=\"{kind}\" errorStyle=\"{}\" operator=\"{}\"{}{}{}{}{}{}{}{} sqref=\"{}\">{fs}</dataValidation>", ["stop", "warning", "information"].get((f >> 4 & 7) as usize).unwrap_or(&"stop"), COMPARE.get((f >> 20 & 15) as usize).unwrap_or(&"between"),
            on(0x100, "allowBlank"), on(0x200, "showDropDown"), on(0x4_0000, "showInputMessage"), on(0x8_0000, "showErrorMessage"), said(1, "errorTitle"), said(3, "error"), said(0, "promptTitle"), said(2, "prompt"), refs.iter().map(|g| range(*g)).collect::<Vec<_>>().join(" ")));
    }
    /// 길이를 따로 아는 글
    fn brief(&self, b: &[u8], n: usize) -> (String, usize) {
        if self.old { (self.code.decode_without_bom_handling(cut(b, 0, n)).0.into_owned(), n) } else if u8_at(b, 0) & 1 != 0 { (wide(cut(b, 1, n * 2)), 1 + n * 2) } else { (thin(cut(b, 1, n)), 1 + n) }
    }

    // ── 그리기 ──

    #[allow(clippy::too_many_arguments)]
    fn drawings(&self, s: &Page, no: usize, alone: bool, links: &mut Links, album: &mut Album, p: &mut Pack, o: &mut String) -> Res<()> {
        let mut d = Drawer { b: self, s, album, pack: p, links: Links::default(), id: 1, obj: 0, text: 0, note: HashMap::new(), out: String::new(), no };
        if alone {
            if let Some(f) = d.chart(0) { d.out = format!("<xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"9300000\" cy=\"6070000\"/>{f}<xdr:clientData/></xdr:absoluteAnchor>") }
        } else {
            for sh in art::drawing(&s.art).1 { d.top(&sh); if d.pack.size + d.out.len() > MAX_OUT { return Err(BIG.into()) } }
        }
        let (out, mine, note) = (std::mem::take(&mut d.out), std::mem::take(&mut d.links), std::mem::take(&mut d.note));
        if !out.is_empty() {
            p.part(&format!("xl/drawings/drawing{no}.xml"), DRAW, &format!("<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{OFFICE}\">{out}</xdr:wsDr>"), &mine)?;
            let _ = write!(o, "<drawing r:id=\"{}\"/>", links.add("drawing", &format!("../drawings/drawing{no}.xml")));
        }
        if s.notes.is_empty() { return Ok(()) }
        let mut who = Pool::default();
        let (mut list, mut boxes) = (String::new(), String::new());
        let mut seen = HashSet::new();
        for (k, (r, c, name, said, id)) in s.notes.iter().enumerate() {
            if !seen.insert((*r, *c)) { continue }
            let said = if self.old { said.as_str() } else { note.get(id).map_or("", String::as_str) };
            let _ = write!(list, "<comment ref=\"{}\" authorId=\"{}\"><text>{}</text></comment>", cell(*r, *c), who.put(format!("<author>{}</author>", esc(name))), spaced(said));
            let tall = said.lines().map(|l| 1 + l.chars().count() / 18).sum::<usize>().clamp(4, 20) as u32;
            let _ = write!(boxes, "<v:shape id=\"_x0000_s{}\" type=\"#_x0000_t202\" style=\"position:absolute;margin-left:60pt;margin-top:1.5pt;width:144pt;height:79pt;z-index:{};visibility:hidden\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\"><v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/><v:textbox style=\"mso-direction-alt:auto\"><div style=\"text-align:left\"></div></v:textbox><x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}, 15, {}, 2, {}, 15, {}, 4</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{r}</x:Row><x:Column>{c}</x:Column></x:ClientData></v:shape>", no * 1024 + k + 1, k + 1, c + 1, r.saturating_sub(1), c + 3, r.saturating_sub(1) + tall);
        }
        p.part(&format!("xl/comments{no}.xml"), "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml", &format!("<comments {X}><authors>{}</authors><commentList>{list}</commentList></comments>", who.list.concat()), &Links::default())?;
        links.add("comments", &format!("../comments{no}.xml"));
        p.blob(&format!("xl/drawings/vmlDrawing{no}.vml"), format!("<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{no}\"/></o:shapelayout><v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>{boxes}</xml>").as_bytes())?;
        let _ = write!(o, "<legacyDrawing r:id=\"{}\"/>", links.add("vmlDrawing", &format!("../drawings/vmlDrawing{no}.vml")));
        Ok(())
    }
}
const COMPARE: [&str; 8] = ["between", "notBetween", "equal", "notEqual", "greaterThan", "lessThan", "greaterThanOrEqual", "lessThanOrEqual"];

impl Shared { fn at_box(&self) -> [u32; 4] { [self.at[0], self.at[1].max(self.at[0]), self.at[2], self.at[3].max(self.at[2])] } }
fn level(n: u32, shut: bool) -> String { format!("{}{}", if n > 0 { format!(" outlineLevel=\"{n}\"") } else { String::new() }, if shut { " collapsed=\"1\"" } else { "" }) }
fn truth(v: u8, bad: bool) -> String { if bad { format!(" t=\"e\"><v>{}</v></c>", error(v)) } else { format!(" t=\"b\"><v>{}</v></c>", (v != 0) as u8) } }

/// 자동 필터에서 열 하나의 조건
fn filter(b: &[u8], o: &mut String, brief: impl Fn(&[u8], usize) -> (String, usize)) {
    let f = u16_at(b, 2);
    let mut at = 24;
    let mut l = vec![];
    // 위에서 몇 개를 고른 것은 조건이 다르다. 숨은 행은 그대로 숨어 있다.
    if f & 0x10 != 0 { let _ = write!(o, "<filterColumn colId=\"{}\"><top10 top=\"{}\" percent=\"{}\" val=\"{}\"/></filterColumn>", u16_at(b, 0), f >> 5 & 1, f >> 6 & 1, f >> 7); return }
    for d in [cut(b, 4, 10), cut(b, 14, 10)] {
        let op = ["", "lessThan", "equal", "lessThanOrEqual", "greaterThan", "notEqual", "greaterThanOrEqual"].get(u8_at(d, 1) as usize).copied().unwrap_or("equal");
        let v = match u8_at(d, 0) {
            2 => number(rk(u32_at(d, 2))),
            4 => number(f64_at(d, 2)),
            6 => { let (t, n) = brief(cut(b, at, usize::MAX), u8_at(d, 6) as usize); at += n; t }
            8 => if u8_at(d, 3) != 0 { error(u8_at(d, 2)).into() } else { ["FALSE", "TRUE"][(u8_at(d, 2) != 0) as usize].into() },
            12 => { l.push(("blank", String::new())); continue }
            14 => { l.push(("notEqual", " ".into())); continue }
            _ => continue,
        };
        l.push((op, v));
    }
    let body = match &l[..] {
        [] => return,
        [("blank", _)] => "<filters blank=\"1\"/>".into(),
        [("equal", v)] if !v.contains(['*', '?']) => format!("<filters><filter val=\"{}\"/></filters>", esc(v)),
        l => format!("<customFilters{}>{}</customFilters>", if f & 3 == 0 && l.len() > 1 { " and=\"1\"" } else { "" }, l.iter().map(|(op, v)| format!("<customFilter operator=\"{}\" val=\"{}\"/>", if *op == "blank" { "equal" } else { op }, esc(v))).collect::<String>()),
    };
    let _ = write!(o, "<filterColumn colId=\"{}\">{body}</filterColumn>", u16_at(b, 0));
}

/// 칸에 걸린 링크
fn web(b: &[u8], links: &mut Links, o: &mut String) {
    let (to, part) = link(cut(b, 24, usize::MAX));
    if to.is_empty() && part.is_empty() { return }
    let _ = write!(o, "<hyperlink ref=\"{}\"{}{}/>", range(four(b)), if to.is_empty() { String::new() } else { format!(" r:id=\"{}\"", links.web(&to)) }, if part.is_empty() { String::new() } else { format!(" location=\"{}\"", esc(&part)) });
}
/// Office가 함께 쓰는 링크: (주소, 문서 안의 자리)
pub fn link(b: &[u8]) -> (String, String) {
    let f = u32_at(b, 4);
    let mut at = 8usize;
    let said = |at: &mut usize| { let n = u32_at(b, *at) as usize; let t = wide(cut(b, *at + 4, n.saturating_mul(2))); *at = at.saturating_add(4).saturating_add(n.saturating_mul(2)).min(b.len()); t.split('\0').next().unwrap_or("").to_string() };
    if f & 0x10 != 0 { said(&mut at); }
    if f & 0x80 != 0 { said(&mut at); }
    let mut to = String::new();
    if f & 0x101 == 0x101 { to = said(&mut at) } else if f & 1 != 0 {
        let id = u32_at(b, at);
        at += 16;
        if id == 0x79ea_c9e0 {
            let n = u32_at(b, at) as usize;
            to = wide(cut(b, at + 4, n)).split('\0').next().unwrap_or("").into();
            at = at.saturating_add(4).saturating_add(n).min(b.len());
        } else if id == 0x303 {
            let (up, n) = (u16_at(b, at) as usize, u32_at(b, at + 2) as usize);
            to = "../".repeat(up.min(32)) + &encoding_rs::EUC_KR.decode_without_bom_handling(cut(b, at + 6, n)).0.trim_end_matches('\0').replace('\\', "/");
            at = at.saturating_add(6 + 24).saturating_add(n).min(b.len());
            let size = u32_at(b, at) as usize;
            if size > 6 { to = "../".repeat(up.min(32)) + &wide(cut(b, at + 10, size - 6)).trim_end_matches('\0').replace('\\', "/") }
            at = at.saturating_add(4).saturating_add(size).min(b.len());
        }
    }
    let part = if f & 8 != 0 { said(&mut at) } else { String::new() };
    (to, part)
}

/// 시트 하나의 그리기를 쓰는 자리
struct Drawer<'a, 'b> {
    b: &'a Book, s: &'a Page, album: &'a mut Album<'b>, pack: &'a mut Pack, links: Links, id: usize,
    /// 다음에 쓸 개체와 글의 차례
    obj: usize, text: usize,
    note: HashMap<u16, String>, out: String, no: usize,
}
impl Host for Drawer<'_, '_> {
    fn scheme(&self, i: u8) -> Ink { Ink::Rgb(self.b.color(i as u32).unwrap_or(if i == 65 { [255; 3] } else { [0; 3] })) }
    fn pic(&mut self, i: u32) -> Option<String> { let n = self.album.get(i, self.pack)?; Some(self.links.add("image", &format!("../media/{}", n.rsplit('/').next()?))) }
}
impl Drawer<'_, '_> {
    fn top(&mut self, sh: &Shape) {
        let a = sh.anchor;
        let v = |i: usize| u16_at(a, 2 + i * 2) as u32;
        let ends = [(v(0).min(255), v(1), v(2), v(3)), (v(4).min(255), v(5), v(6), v(7))];
        let mark = |tag: &str, (c, x, r, y): (u32, u32, u32, u32)| {
            let w = (self.s.widths.get(&c).copied().unwrap_or(8.43 + 5.0 / self.b.digit) * self.b.digit + 0.5).floor() * EMU;
            let h = self.s.rows.get(&(r as u16)).map_or(12.75, |l| (u16_at(self.b.body(*l), 6) & 0x7fff) as f64 / 20.0) * 12700.0;
            (format!("<xdr:{tag}><xdr:col>{c}</xdr:col><xdr:colOff>{:.0}</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>{:.0}</xdr:rowOff></xdr:{tag}>", w * x.min(1024) as f64 / 1024.0, h * y.min(256) as f64 / 256.0), (w, h))
        };
        let (from, to) = (mark("from", ends[0]), mark("to", ends[1]));
        // 크기는 눈대중이다. 자리는 위의 칸으로 정해진다.
        let size = [((ends[1].0.saturating_sub(ends[0].0)) as f64 * from.1.0).max(1.0) as i64, ((ends[1].2.saturating_sub(ends[0].2)) as f64 * from.1.1).max(1.0) as i64];
        if let Some(x) = self.node(sh, [0, 0, size[0], size[1]], 0) { if !a.is_empty() { let _ = write!(self.out, "<xdr:twoCellAnchor>{}{}{x}<xdr:clientData/></xdr:twoCellAnchor>", from.0, to.0); } }
    }
    fn node(&mut self, sh: &Shape, at: [i64; 4], deep: usize) -> Option<String> {
        let me = sh.data.map(|_| { self.obj += 1; self.obj - 1 });
        let text = sh.text.map(|_| { self.text += 1; self.text - 1 }).and_then(|t| self.s.texts.get(t).copied());
        let obj = me.and_then(|i| self.s.objs.get(i));
        self.id += 1;
        let id = self.id;
        if !sh.kids.is_empty() {
            let inner: String = sh.kids.iter().filter_map(|k| self.node(k, k.child.unwrap_or(at), deep + 1)).collect();
            return Some(format!("<xdr:grpSp><xdr:nvGrpSpPr>{}/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr>{}</xdr:grpSpPr>{inner}</xdr:grpSp>", art::named(sh, "xdr:cNvPr", id, "그룹"), sh.xfrm("a:xfrm", at)));
        }
        if sh.gone() { return None }
        match obj.map(|o| o.kind) {
            Some(5) => return self.chart(me?),
            Some(0x19) => { let t = text.map(|t| self.words(t).0).unwrap_or_default(); self.note.insert(obj?.id, t); return None }
            // 단추와 목록 상자는 누를 수 없으므로 모양만 남긴다. 필터 단추는 화면이 그린다.
            Some(0x14) => return None,
            _ => {}
        }
        if let (true, Some(r)) = (sh.is_pic(), sh.num(0x104).and_then(|i| self.pic(i))) {
            return Some(format!("<xdr:pic><xdr:nvPicPr>{}/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed=\"{r}\"/>{}<a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr>{}</xdr:spPr></xdr:pic>", art::named(sh, "xdr:cNvPr", id, "그림"), sh.crop(), if sh.kind == 75 { sh.look(at, self) } else { sh.look(at, self).replace("<a:solidFill><a:srgbClr val=\"FFFFFF\"></a:srgbClr></a:solidFill><a:ln", "<a:ln") }));
        }
        let look = sh.look(at, self);
        let said = text.map(|t| self.words(t).1).or_else(|| sh.art_text().map(|(t, f)| format!("<a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"ko-KR\" sz=\"2400\"><a:latin typeface=\"{0}\"/><a:ea typeface=\"{0}\"/></a:rPr><a:t>{1}</a:t></a:r></a:p>", esc(&f.unwrap_or_default()), esc(&t))));
        let body = said.map_or(String::new(), |t| {
            let v = text.map_or(0, |i| u16_at(self.b.body(self.b.lines[i]), 0) >> 4 & 7);
            let body = sh.body(true);
            let body = body.replacen(&format!("anchor=\"{}\"", if body.contains("anchor=\"ctr\"") { "ctr" } else if body.contains("anchor=\"b\"") { "b" } else { "t" }), &format!("anchor=\"{}\"", match v { 2 => "ctr", 3 => "b", _ => "t" }), 1);
            format!("<xdr:txBody>{}<a:lstStyle/>{t}</xdr:txBody>", if text.is_some() { body } else { sh.body(true) })
        });
        Some(format!("<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr>{}/><xdr:cNvSpPr{}/></xdr:nvSpPr><xdr:spPr>{look}</xdr:spPr>{body}</xdr:sp>", art::named(sh, "xdr:cNvPr", id, "도형"), if sh.kind == 202 { " txBox=\"1\"" } else { "" }))
    }
    /// 글 상자의 글: (글만, 서식까지)
    fn words(&self, i: usize) -> (String, String) {
        let b = self.b.body(self.b.lines[i]);
        let n = u16_at(b, 10) as usize;
        let mut w = self.b.wave(i);
        w.parts.remove(0);
        let t = if n == 0 || w.parts.is_empty() { String::new() } else { w.byte().and_then(|f| w.chars(n, f & 1 != 0)).unwrap_or_default() };
        if w.i > 0 && !w.parts.is_empty() { w.parts.remove(0); w.i = 0 }
        let runs: Vec<(usize, usize)> = w.parts.iter().flat_map(|p| p.chunks_exact(8)).map(|c| (u16_at(c, 0) as usize, u16_at(c, 2) as usize)).collect();
        let align = match u16_at(b, 0) >> 1 & 7 { 2 => "ctr", 3 => "r", 4 => "just", _ => "l" };
        let u: Vec<u16> = t.encode_utf16().collect();
        let mut o = format!("<a:p><a:pPr algn=\"{align}\"/>");
        let mut cuts: Vec<usize> = runs.iter().map(|r| r.0.min(u.len())).chain([0, u.len()]).collect();
        cuts.sort_unstable();
        cuts.dedup();
        for c in cuts.windows(2) {
            let font = runs.iter().rev().find(|r| r.0 <= c[0]).and_then(|r| self.b.font(r.1)).map(run_pr).unwrap_or_default();
            for (k, line) in String::from_utf16_lossy(&u[c[0]..c[1]]).split('\n').enumerate() {
                if k > 0 { let _ = write!(o, "</a:p><a:p><a:pPr algn=\"{align}\"/>"); }
                if !line.is_empty() { let _ = write!(o, "<a:r><a:rPr lang=\"ko-KR\"{font}</a:rPr><a:t>{}</a:t></a:r>", esc(line.trim_end_matches('\r'))); }
            }
        }
        (t, o + "</a:p>")
    }
    fn chart(&mut self, i: usize) -> Option<String> {
        let r = self.s.objs.get(i)?.chart.clone()?;
        let l: Vec<(u16, &[u8])> = self.b.lines.get(r)?.iter().map(|l| (l.kind, self.b.body(*l))).collect();
        let xml = graph::chart(self.b, &l)?;
        let name = format!("chart{}_{}.xml", self.no, i + 1);
        self.pack.part(&format!("xl/charts/{name}"), "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", &xml, &Links::default()).ok()?;
        let id = self.links.add("chart", &format!("../charts/{name}"));
        self.id += 1;
        Some(format!("<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{}\" name=\"차트 {}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{id}\"/></a:graphicData></a:graphic></xdr:graphicFrame>", self.id, i + 1))
    }
}
/// 여는 태그의 나머지와 색, 글꼴
pub fn run_pr(f: &Font) -> String {
    let n = esc(&f.name);
    format!(" sz=\"{:.0}\" b=\"{}\" i=\"{}\"{}{}>{}<a:latin typeface=\"{n}\"/><a:ea typeface=\"{n}\"/>", (f.size * 100.0).clamp(100.0, 400_000.0), f.bold as u8, f.italic as u8, if f.under != 0 { " u=\"sng\"" } else { "" }, if f.strike { " strike=\"sngStrike\"" } else { "" }, f.color.map_or(String::new(), |c| Ink::Rgb(c).fill()))
}
