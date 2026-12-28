//! 옛 이진 형식(.xls .doc .ppt). 메모리에서 새 형식(xlsx·docx·pptx)의 묶음으로 바꿔 지금 있는 읽기와 고치기에 넘긴다.
//! 어디가 잘리거나 틀렸어도 읽을 수 있는 데까지 읽는다. 범위를 벗어난 값은 0으로 본다.

pub mod art;
mod doc;
mod graph;
mod ppt;
mod ptg;
mod xls;

use crate::crypt;
use crate::ole::{self, Ole};
use crate::ooxml::{esc, Res};
use encoding_rs::Encoding;
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read, Write};

const TOP: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// 바꾼 결과의 최대 크기. 작은 파일이 같은 자리를 수만 번 가리켜도 메모리를 다 쓰지 못한다.
const MAX_OUT: usize = if cfg!(test) { 16 << 20 } else { 512 << 20 };
const BIG: &str = "문서를 펼친 크기가 너무 커서 열 수 없습니다.";

/// 옛 확장자와 짝이 되는 새 확장자
pub fn modern(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "xls" | "xlt" => "xlsx",
        "doc" | "dot" => "docx",
        "ppt" | "pps" | "pot" => "pptx",
        _ => return None,
    })
}

/// 새 형식의 파일 내용과, 암호가 걸려 있었는지
pub fn convert(bytes: Vec<u8>, ext: &str, password: Option<&str>) -> Res<(Vec<u8>, bool)> {
    let new = modern(ext).ok_or("지원하지 않는 형식입니다.")?;
    // 이름만 옛 형식인 파일
    if bytes.starts_with(b"PK") {
        return Ok((bytes, false));
    }
    if !bytes.starts_with(ole::MAGIC) {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_lowercase();
        let what = if head.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}').starts_with('<') { "웹 페이지(HTML)나 XML입니다. 웹 브라우저로" } else if head.starts_with("{\\rtf") { "서식 있는 텍스트(.rtf)입니다. Word로" } else if new == "xlsx" && matches!(bytes.get(..2), Some([9, 0 | 2 | 4])) { "Excel 4 이전 형식입니다. Excel로" } else { return Err(crypt::BROKEN.into()) };
        return Err(format!("이름은 .{ext}이지만 속은 {what} 열어 .{new}로 저장해 주세요."));
    }
    let o = Ole::open(bytes).ok_or(crypt::BROKEN)?;
    if o.has("EncryptedPackage") {
        let (info, data) = (o.read("EncryptionInfo").ok_or(crypt::UNKNOWN)?, o.read("EncryptedPackage").unwrap_or_default());
        return ask(password, |p| crypt::open(&info, &data, p)).map(|b| (b, true));
    }
    match new {
        "xlsx" => xls::convert(&o, password),
        "docx" => doc::convert(&o, password),
        _ => ppt::convert(&o, password),
    }
}

/// 암호를 받지 못했으면 Excel의 정해진 암호로 열어 보고, 안 되면 묻는다.
fn ask<T>(password: Option<&str>, open: impl Fn(&str) -> Res<T>) -> Res<T> {
    open(password.unwrap_or("VelvetSweatshop")).map_err(|e| if password.is_none() && e == crypt::WRONG { crate::LOCKED.into() } else { e })
}

// ───────────────────────── 읽기 ─────────────────────────

pub fn cut(b: &[u8], at: usize, len: usize) -> &[u8] {
    let from = at.min(b.len());
    &b[from..from.saturating_add(len).min(b.len())]
}
pub fn u8_at(b: &[u8], at: usize) -> u8 { b.get(at).copied().unwrap_or(0) }
pub fn u16_at(b: &[u8], at: usize) -> u16 { u16::from_le_bytes([u8_at(b, at), u8_at(b, at.saturating_add(1))]) }
pub fn u32_at(b: &[u8], at: usize) -> u32 { u16_at(b, at) as u32 | (u16_at(b, at.saturating_add(2)) as u32) << 16 }
pub fn i16_at(b: &[u8], at: usize) -> i16 { u16_at(b, at) as i16 }
pub fn i32_at(b: &[u8], at: usize) -> i32 { u32_at(b, at) as i32 }
pub fn f64_at(b: &[u8], at: usize) -> f64 { f64::from_bits(u32_at(b, at) as u64 | (u32_at(b, at.saturating_add(4)) as u64) << 32) }

/// UTF-16으로 적힌 글
pub fn wide(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&w)
}
/// 윗바이트를 뺀 UTF-16
pub fn thin(b: &[u8]) -> String { b.iter().map(|c| *c as char).collect() }

pub fn page(n: u32) -> &'static Encoding {
    use encoding_rs::*;
    match n {
        874 => WINDOWS_874, 932 => SHIFT_JIS, 936 => GBK, 949 | 1361 => EUC_KR, 950 => BIG5, 1200 => UTF_16LE,
        1250 => WINDOWS_1250, 1251 => WINDOWS_1251, 1253 => WINDOWS_1253, 1254 => WINDOWS_1254, 1255 => WINDOWS_1255, 1256 => WINDOWS_1256, 1257 => WINDOWS_1257, 1258 => WINDOWS_1258,
        10000 => MACINTOSH, 65001 => UTF_8, _ => WINDOWS_1252,
    }
}

/// OfficeArt와 PowerPoint가 함께 쓰는 레코드
#[derive(Clone, Copy)]
pub struct Rec<'a> {
    /// 0xF면 안에 다른 레코드가 들어 있다.
    pub ver: u8,
    pub inst: u16,
    pub kind: u16,
    pub body: &'a [u8],
}

pub fn recs(b: &[u8]) -> impl Iterator<Item = Rec<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at + 8 > b.len() { return None }
        let (v, kind, len) = (u16_at(b, at), u16_at(b, at + 2), u32_at(b, at + 4) as usize);
        let body = cut(b, at + 8, len);
        at += 8 + body.len();
        Some(Rec { ver: v as u8 & 15, inst: v >> 4, kind, body })
    })
}
impl<'a> Rec<'a> {
    pub fn kids(&self) -> impl Iterator<Item = Rec<'a>> + 'a { recs(self.body) }
    pub fn find(&self, kind: u16) -> Option<Rec<'a>> { self.kids().find(|r| r.kind == kind) }
}

/// zlib으로 눌린 것을 푼다. 끝이 잘렸으면 푼 데까지 돌려준다.
pub fn inflate(b: &[u8]) -> Vec<u8> {
    let mut o = vec![];
    let _ = flate2::read::ZlibDecoder::new(b).take(128 << 20).read_to_end(&mut o);
    o
}

// ───────────────────────── 새 묶음 쓰기 ─────────────────────────

/// 파트 하나가 가리키는 것들. 차례대로 rId1, rId2, …
#[derive(Default, Clone)]
pub struct Links(Vec<(&'static str, String, bool)>);

impl Links {
    pub fn add(&mut self, kind: &'static str, to: &str) -> String { self.put(kind, to, false) }
    pub fn web(&mut self, to: &str) -> String { self.put("hyperlink", to, true) }
    fn put(&mut self, kind: &'static str, to: &str, out: bool) -> String {
        let i = self.0.iter().position(|l| l.0 == kind && l.1 == to).unwrap_or_else(|| { self.0.push((kind, to.into(), out)); self.0.len() - 1 });
        format!("rId{}", i + 1)
    }
    fn xml(&self) -> String {
        let mut o = format!(r#"{TOP}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
        for (i, (kind, to, out)) in self.0.iter().enumerate() {
            let base = if *kind == "core-properties" { "http://schemas.openxmlformats.org/package/2006/relationships/metadata" } else { OFFICE };
            let _ = write!(o, r#"<Relationship Id="rId{}" Type="{base}/{kind}" Target="{}"{}/>"#, i + 1, esc(to), if *out { r#" TargetMode="External""# } else { "" });
        }
        o + "</Relationships>"
    }
}

pub struct Pack {
    zip: zip::ZipWriter<Cursor<Vec<u8>>>,
    types: Vec<(String, &'static str)>,
    exts: BTreeMap<&'static str, &'static str>,
    size: usize,
}

impl Pack {
    pub fn new() -> Pack {
        let exts = BTreeMap::from([("rels", "application/vnd.openxmlformats-package.relationships+xml"), ("xml", "application/xml")]);
        Pack { zip: zip::ZipWriter::new(Cursor::new(vec![])), types: vec![], exts, size: 0 }
    }
    fn write(&mut self, name: &str, b: &[u8], squeeze: bool) -> Res<()> {
        self.size += b.len();
        if self.size > MAX_OUT { return Err(BIG.into()) }
        let how = if squeeze { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
        self.zip.start_file(name, zip::write::SimpleFileOptions::default().compression_method(how).compression_level(squeeze.then_some(1))).map_err(|e| e.to_string())?;
        self.zip.write_all(b).map_err(|e| e.to_string())
    }
    /// `kind`: 종류의 뒤쪽. `links`가 비었으면 관계 파트를 만들지 않는다.
    pub fn part(&mut self, name: &str, kind: &'static str, xml: &str, links: &Links) -> Res<()> {
        self.write(name, format!("{TOP}{xml}").as_bytes(), true)?;
        self.types.push((name.into(), kind));
        if !links.0.is_empty() { self.write(&crate::ooxml::rels_path(name), links.xml().as_bytes(), true)? }
        Ok(())
    }
    /// 그림처럼 글이 아닌 파트
    pub fn blob(&mut self, name: &str, b: &[u8]) -> Res<()> {
        let (ext, mime) = match name.rsplit('.').next().unwrap_or("") {
            "png" => ("png", "image/png"), "jpg" => ("jpg", "image/jpeg"), "gif" => ("gif", "image/gif"), "bmp" => ("bmp", "image/bmp"), "tif" => ("tif", "image/tiff"),
            "emf" => ("emf", "image/x-emf"), "wmf" => ("wmf", "image/x-wmf"), "vml" => ("vml", "application/vnd.openxmlformats-officedocument.vmlDrawing"),
            _ => ("bin", "application/octet-stream"),
        };
        self.exts.insert(ext, mime);
        self.write(name, b, matches!(ext, "bmp" | "emf" | "wmf" | "vml"))
    }
    /// 문서 정보와 목록을 적고 마친다.
    pub fn finish(mut self, main: &str, info: &Info) -> Res<Vec<u8>> {
        let mut top = Links::default();
        top.add("officeDocument", main);
        top.add("core-properties", "docProps/core.xml");
        top.add("extended-properties", "docProps/app.xml");
        self.part("docProps/core.xml", "application/vnd.openxmlformats-package.core-properties+xml", &info.core(), &Links::default())?;
        self.part("docProps/app.xml", "application/vnd.openxmlformats-officedocument.extended-properties+xml", &format!(r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>{}</Application></Properties>"#, esc(&info.app)), &Links::default())?;
        let mut t = format!(r#"{TOP}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#);
        for (e, m) in &self.exts { let _ = write!(t, r#"<Default Extension="{e}" ContentType="{m}"/>"#); }
        for (p, k) in &self.types { let _ = write!(t, r#"<Override PartName="/{p}" ContentType="{k}"/>"#); }
        self.write("_rels/.rels", top.xml().as_bytes(), true)?;
        self.write("[Content_Types].xml", (t + "</Types>").as_bytes(), true)?;
        Ok(self.zip.finish().map_err(|e| e.to_string())?.into_inner())
    }
}

/// 파일에 적힌 제목, 쓴 사람, 때
#[derive(Default)]
pub struct Info { app: String, list: Vec<(&'static str, String)> }

impl Info {
    pub fn read(o: &Ole) -> Info {
        let b = o.read("\u{5}SummaryInformation").unwrap_or_default();
        let s = cut(&b, u32_at(&b, 44) as usize, usize::MAX);
        let props: BTreeMap<u32, usize> = (0..u32_at(s, 4).min(64) as usize).map(|i| (u32_at(s, 8 + i * 8), u32_at(s, 12 + i * 8) as usize)).collect();
        let code = page(props.get(&1).map_or(1252, |p| u16_at(s, p.saturating_add(4)) as u32));
        let text = |id: u32| {
            let v = cut(s, *props.get(&id)?, usize::MAX);
            let n = u32_at(v, 4) as usize;
            let t = match u32_at(v, 0) { 30 => code.decode_without_bom_handling(cut(v, 8, n)).0.into_owned(), 31 => wide(cut(v, 8, n.saturating_mul(2))), _ => return None };
            Some(t.trim_end_matches('\0').trim().to_string()).filter(|t| !t.is_empty())
        };
        let time = |id: u32| {
            let v = cut(s, *props.get(&id)?, 12);
            let t = (u32_at(v, 4) as u64 | (u32_at(v, 8) as u64) << 32) / 10_000_000;
            // 1601년부터 센 초. Excel의 날짜는 1899-12-30부터 센다.
            let (day, sec) = ((t / 86400) as i64 - 109_205, t % 86400);
            let (y, m, d) = crate::numfmt::civil(day, false);
            (u32_at(v, 0) == 64 && (61..2_958_466).contains(&day)).then(|| format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", sec / 3600, sec / 60 % 60, sec % 60))
        };
        let list = [("dc:title", text(2)), ("dc:subject", text(3)), ("dc:creator", text(4)), ("cp:keywords", text(5)), ("dc:description", text(6)), ("cp:lastModifiedBy", text(8)), ("dcterms:created", time(12)), ("dcterms:modified", time(13))];
        Info { app: text(18).unwrap_or_default(), list: list.into_iter().filter_map(|(k, v)| Some((k, v?))).collect() }
    }
    fn core(&self) -> String {
        let mut o = String::from(r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">"#);
        for (k, v) in &self.list { let _ = write!(o, "<{k}{}>{}</{k}>", if k.starts_with("dcterms") { r#" xsi:type="dcterms:W3CDTF""# } else { "" }, esc(v)); }
        o + "</cp:coreProperties>"
    }
}

// ───────────────────────── 암호 ─────────────────────────

fn md5(b: &[u8]) -> [u8; 16] {
    const TURN: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let mut h = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut m = b.to_vec();
    m.push(0x80);
    m.resize((m.len() + 8).next_multiple_of(64) - 8, 0);
    m.extend((b.len() as u64 * 8).to_le_bytes());
    for block in m.chunks_exact(64) {
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 { 0 => (b & c | !b & d, i), 1 => (d & b | !d & c, (5 * i + 1) % 16), 2 => (b ^ c ^ d, (3 * i + 5) % 16), _ => (c ^ (b | !d), 7 * i % 16) };
            let k = (((i + 1) as f64).sin().abs() * 4_294_967_296.0) as u32;
            let t = a.wrapping_add(f).wrapping_add(k).wrapping_add(u32_at(block, g * 4));
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(t.rotate_left(TURN[i / 16][i % 4]));
        }
        for (h, v) in h.iter_mut().zip([a, b, c, d]) { *h = h.wrapping_add(v) }
    }
    let mut o = [0; 16];
    o.chunks_exact_mut(4).zip(h).for_each(|(o, h)| o.copy_from_slice(&h.to_le_bytes()));
    o
}

fn rc4(key: &[u8], skip: usize, data: &mut [u8]) {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut j = 0u8;
    for i in 0..256 { j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]); s.swap(i, j as usize) }
    let (mut i, mut j) = (0u8, 0u8);
    let mut next = || { i = i.wrapping_add(1); j = j.wrapping_add(s[i as usize]); s.swap(i as usize, j as usize); s[s[i as usize].wrapping_add(s[j as usize]) as usize] };
    for _ in 0..skip { next(); }
    for d in data { *d ^= next() }
}

/// 97~2003 형식의 암호(RC4). 덩이마다 열쇠를 새로 만든다.
pub struct Cipher { base: Vec<u8>, len: usize }

impl Cipher {
    /// `b`: 판 번호부터 적힌 암호 정보
    pub fn new(b: &[u8], password: &str) -> Res<Cipher> {
        let pass: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let (c, check, n) = match (u16_at(b, 0), u16_at(b, 2)) {
            (1, 1) => {
                let part = [&md5(&pass)[..5], cut(b, 4, 16)].concat();
                (Cipher { base: md5(&part.repeat(16))[..5].to_vec(), len: 0 }, cut(b, 20, 32), 16)
            }
            (2..=4, 2) => {
                let (head, rest) = (cut(b, 12, u32_at(b, 8) as usize), cut(b, 12usize.saturating_add(u32_at(b, 8) as usize), 60));
                let len = match u32_at(head, 16) { 0 => 5, n if n % 8 == 0 && (40..=128).contains(&n) => n as usize / 8, _ => return Err(crypt::UNKNOWN.into()) };
                if u32_at(head, 8) != 0x6801 { return Err(crypt::UNKNOWN.into()) }
                (Cipher { base: Sha1::new().chain_update(cut(rest, 4, 16)).chain_update(&pass).finalize().to_vec(), len }, cut(rest, 20, 40), 20)
            }
            _ => return Err(crypt::UNKNOWN.into()),
        };
        // 검증 값(16)과 그 해시. CryptoAPI 방식은 사이에 해시 길이(4)가 있다.
        let mut v = [cut(check, 0, 16), cut(check, check.len().saturating_sub(n), n)].concat();
        if v.len() != 16 + n { return Err(crypt::BROKEN.into()) }
        c.turn(0, 0, &mut v);
        let sum = if n == 16 { md5(&v[..16]).to_vec() } else { Sha1::digest(&v[..16]).to_vec() };
        if v[16..] == sum[..] { Ok(c) } else { Err(crypt::WRONG.into()) }
    }
    /// 덩이 하나를 푼다.
    pub fn turn(&self, block: u32, skip: usize, data: &mut [u8]) {
        let key = if self.len == 0 { md5(&[&self.base[..], &block.to_le_bytes()].concat()).to_vec() } else {
            let mut k = Sha1::new().chain_update(&self.base).chain_update(block.to_le_bytes()).finalize()[..self.len].to_vec();
            if self.len == 5 { k.resize(16, 0) }
            k
        };
        rc4(&key, skip, data);
    }
    /// `from`부터 끝까지. 열쇠는 흐름의 처음부터 `size`바이트마다 바뀐다.
    pub fn stream(&self, data: &mut [u8], from: usize, size: usize) {
        let mut at = from;
        while at < data.len() {
            let end = (at / size + 1) * size;
            let end = end.min(data.len());
            self.turn((at / size) as u32, at % size, &mut data[at..end]);
            at = end;
        }
    }
}

#[cfg(test)]
#[path = "old/tests.rs"]
mod tests;
