//! OOXML 공통 기반: ZIP 패키지, XML 트리, 관계(rels), 테마, 색상.

use compact_str::CompactString;
use quick_xml::events::{BytesStart, Event};
use std::collections::HashMap;
use std::fmt::Write;
use std::io::{Cursor, Read};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

pub type Res<T> = Result<T, String>;

/// 압축 폭탄 방지: 파트 하나를 풀 수 있는 최대 크기.
const MAX_PART: u64 = 1 << 30;
/// 재귀 렌더러의 스택을 지키는 XML 최대 깊이.
const MAX_DEPTH: usize = 400;
/// 트리 하나에 담는 요소와 속성의 최대 수. 300쪽 문서가 4만쯤이고, 꽉 차면 메모리를 600MB쯤 쓴다.
const MAX_NODES: usize = if cfg!(test) { 40_000 } else { 1 << 22 };
/// 문서 하나를 화면에 보일 글로 펼친 최대 크기.
const MAX_OUT: usize = if cfg!(test) { 4 << 20 } else { 512 << 20 };

/// 지금까지 펼친 글의 크기. 작은 파일이 긴 글이나 파트 하나를 수만 번 가리키면 메모리가 모자라 앱이 통째로 꺼진다.
/// 그래서 글이 늘어나는 곳마다 세고, 넘으면 그리기를 멈춘 뒤 오류로 끝낸다.
#[derive(Default)]
pub struct Size(AtomicUsize);

impl Size {
    pub fn add(&self, n: usize) {
        self.0.fetch_add(n, Relaxed);
    }
    /// 아직 더하지 않은 `n`까지 치면 넘치는지.
    pub fn full(&self, n: usize) -> bool {
        self.0.load(Relaxed) + n > MAX_OUT
    }
    pub fn check(&self) -> Res<()> {
        if self.full(0) { Err("문서를 펼친 크기가 너무 커서 열 수 없습니다.".into()) } else { Ok(()) }
    }
    pub fn get(&self) -> usize {
        self.0.load(Relaxed)
    }
    pub fn set(&self, n: usize) {
        self.0.store(n, Relaxed);
    }
    pub fn reset(&self) {
        self.0.store(0, Relaxed);
    }
}

// ───────────────────────── XML ─────────────────────────

/// 네임스페이스 접두사를 뗀 XML 요소. `r:id` 같은 관계 속성만 `r:`를 유지한다.
#[derive(Clone, Debug, Default)]
pub struct El {
    /// 이름과 속성은 거의 다 짧아 따로 할당하지 않는 글로 둔다.
    pub name: CompactString,
    pub attrs: Vec<(CompactString, CompactString)>,
    pub text: String,
    pub kids: Vec<El>,
}

impl El {
    pub fn new(name: &str, attrs: &[(&str, &str)], kids: Vec<El>) -> El {
        El {
            name: name.into(),
            attrs: attrs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
            text: String::new(),
            kids,
        }
    }
    /// 다 읽은 자식을 붙인다. 자식이나 속성이 하나뿐인 요소가 많아 `Vec`이 미리 잡는 네 칸이 트리의 절반을 넘는다.
    pub fn add(&mut self, mut kid: El) {
        kid.kids.shrink_to_fit();
        if self.kids.is_empty() {
            self.kids.reserve_exact(1);
        }
        self.kids.push(kid);
    }
    pub fn a(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
    pub fn num(&self, name: &str) -> Option<f64> {
        self.a(name).and_then(num)
    }
    pub fn c(&self, name: &str) -> Option<&El> {
        self.kids.iter().find(|k| k.name == name)
    }
    pub fn cs<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a El> + 'a {
        self.kids.iter().filter(move |k| k.name == name)
    }
    /// `"a/b/c"` 경로의 첫 번째 요소.
    pub fn at(&self, path: &str) -> Option<&El> {
        path.split('/').try_fold(self, |e, n| e.c(n))
    }
    /// 자식 요소의 `val` 속성.
    pub fn val(&self, path: &str) -> Option<&str> {
        self.at(path).and_then(|e| e.a("val"))
    }
    /// 하위 전체에서 이름이 같은 첫 요소.
    pub fn find(&self, name: &str) -> Option<&El> {
        self.kids.iter().find_map(|k| if k.name == name { Some(k) } else { k.find(name) })
    }
    /// `<w:b/>` 처럼 존재만으로 참인 스위치 값.
    pub fn on(&self) -> bool {
        !matches!(self.a("val"), Some("0" | "false" | "off" | "none"))
    }
}

/// `12.5`, `50%`, `12pt` 모두 숫자로 읽는다. 무한대·NaN은 버린다.
pub fn num(s: &str) -> Option<f64> {
    let s = s.trim();
    let v = match s.strip_suffix('%') {
        Some(p) => p.parse::<f64>().ok()? * 1000.0,
        None => s.trim_end_matches("pt").parse().ok()?,
    };
    v.is_finite().then_some(v)
}

pub fn is_true(v: Option<&str>) -> bool {
    matches!(v, Some("1" | "true" | "on"))
}

pub fn parse_xml(xml: &str) -> Res<El> {
    parse_each(xml, "", |_| {})
}

/// 트리를 만들되 `each` 요소는 완성되는 즉시 콜백으로 넘기고 버린다. 큰 시트도 메모리를 적게 쓴다.
pub fn parse_each(xml: &str, each: &str, mut f: impl FnMut(El)) -> Res<El> {
    let mut rd = quick_xml::Reader::from_str(xml);
    let mut rel_prefix = String::from("r");
    // 열려 있는 요소와, 그것을 열기 전에 트리에 있던 요소·속성의 수
    let mut stack = vec![(El::default(), 0)];
    let mut kept = 0;
    let mut close = |stack: &mut Vec<(El, usize)>, kept: &mut usize| {
        if stack.len() > 1 {
            let (el, before) = stack.pop().unwrap();
            if !each.is_empty() && el.name == each {
                *kept = before;
                f(el)
            } else {
                stack.last_mut().unwrap().0.add(el)
            }
        }
    };
    loop {
        let ev = rd.read_event().map_err(|e| format!("XML 오류: {e}"))?;
        let empty = matches!(ev, Event::Empty(_));
        match ev {
            Event::Start(s) | Event::Empty(s) => {
                if stack.len() > MAX_DEPTH {
                    return Err("XML 구조가 비정상적으로 깊습니다".into());
                }
                let (el, before) = (open_el(&s, &mut rel_prefix), kept);
                kept += 1 + el.attrs.len();
                if kept > MAX_NODES {
                    return Err("XML 요소가 비정상적으로 많습니다".into());
                }
                stack.push((el, before));
                if empty {
                    close(&mut stack, &mut kept);
                }
            }
            Event::End(_) => close(&mut stack, &mut kept),
            Event::Text(t) => {
                stack.last_mut().unwrap().0.text.push_str(&t);
            }
            Event::CData(t) => {
                stack.last_mut().unwrap().0.text.push_str(&t);
            }
            Event::GeneralRef(r) => {
                let ent = format!("&{};", &*r);
                if let Ok(s) = quick_xml::escape::unescape(&ent) {
                    stack.last_mut().unwrap().0.text.push_str(&s);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    while stack.len() > 1 {
        close(&mut stack, &mut kept);
    }
    let mut root = stack.pop().unwrap().0;
    if root.kids.is_empty() {
        return Err("빈 XML 파트입니다".into());
    }
    Ok(root.kids.swap_remove(0))
}

fn open_el(s: &BytesStart, rel_prefix: &mut String) -> El {
    let name = s.local_name().as_ref().into();
    let mut attrs = Vec::new();
    for a in s.attributes().with_checks(false).flatten().take(MAX_NODES) {
        let key = a.key.as_ref();
        let val = CompactString::from(quick_xml::escape::unescape(&a.value).unwrap_or_else(|_| (&*a.value).into()));
        match key.split_once(':') {
            Some(("xmlns", p)) => {
                if val.ends_with("officeDocument/relationships") {
                    *rel_prefix = p.into();
                }
            }
            Some((p, k)) if p == rel_prefix => attrs.push((compact_str::format_compact!("r:{k}"), val)),
            Some((_, k)) => attrs.push((k.into(), val)),
            None => attrs.push((key.into(), val)),
        }
    }
    attrs.shrink_to_fit();
    El { name, attrs, ..El::default() }
}

/// HTML 텍스트·속성 이스케이프. 문서에서 온 문자열은 반드시 이걸 거친다.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c if (c as u32) < 32 && !matches!(c, '\n' | '\t') => {}
            c => o.push(c),
        }
    }
    o
}

// ───────────────────────── 패키지 ─────────────────────────

pub struct Package {
    /// 이미지 주소 `/m/{id}/…` 에 쓰는 문서 번호.
    pub id: u32,
    pub size: Size,
    zip: Mutex<zip::ZipArchive<Cursor<std::sync::Arc<[u8]>>>>,
    /// 고친 파트. 원본보다 먼저 읽는다. 비었으면 지운 파트다.
    pub parts: HashMap<String, String>,
    /// 새로 넣은 그림처럼 글이 아닌 파트. 넣기만 하고 바꾸지 않는다. 되돌려서 아무도 가리키지 않게 되면 저장할 때 빠진다.
    pub blobs: HashMap<String, std::sync::Arc<[u8]>>,
}

pub struct Rel {
    pub target: String,
    pub kind: String,
    pub external: bool,
}
pub type Rels = HashMap<String, Rel>;

impl Package {
    pub fn open(id: u32, bytes: Vec<u8>) -> Res<Package> {
        let zip = zip::ZipArchive::new(Cursor::new(bytes.into())).map_err(|_| "파일이 손상되어 열 수 없습니다.")?;
        Ok(Package { id, size: Size::default(), zip: Mutex::new(zip), parts: HashMap::new(), blobs: HashMap::new() })
    }

    /// 파일 없이 파트만 담는 묶음
    pub fn empty(id: u32) -> Package {
        let zip = [b"PK\x05\x06".as_slice(), &[0; 18]].concat();
        Package::open(id, zip).expect("빈 묶음")
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        if let Some(t) = self.parts.get(path) {
            return (!t.is_empty()).then(|| t.clone().into_bytes());
        }
        if let Some(b) = self.blobs.get(path) {
            return Some(b.to_vec());
        }
        let mut zip = self.zip.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        zip.by_name(path).ok()?.take(MAX_PART).read_to_end(&mut out).ok()?;
        Some(out)
    }

    /// 파일에 있던 글. 고친 것은 보지 않는다.
    pub fn original(&self, path: &str) -> Option<String> {
        let mut s = self.snap();
        s.parts.clear();
        s.text(path)
    }

    /// 들어 있는 파트의 이름들
    pub fn list(&self) -> Vec<String> {
        let zip = self.zip.lock().unwrap_or_else(|e| e.into_inner());
        let mut l: std::collections::BTreeSet<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.to_string())).chain(self.blobs.keys().cloned()).collect();
        for (k, t) in &self.parts { if t.is_empty() { l.remove(k); } else { l.insert(k.clone()); } }
        l.into_iter().collect()
    }

    /// 파트의 앞 `n`바이트만 푼다.
    pub fn head(&self, path: &str, n: u64) -> Option<String> {
        if let Some(t) = self.parts.get(path) {
            return (!t.is_empty()).then(|| t[..t.floor_char_boundary(n as usize)].into());
        }
        let mut zip = self.zip.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        zip.by_name(path).ok()?.take(n).read_to_end(&mut out).ok()?;
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    pub fn text(&self, path: &str) -> Option<String> {
        let b = self.read(path)?;
        // 올바른 UTF-8이면 복사하지 않는다.
        Some(match String::from_utf8(b) {
            Ok(s) => s.strip_prefix('\u{feff}').map(Into::into).unwrap_or(s),
            Err(e) => encoding_rs::UTF_8.decode(e.as_bytes()).0.into_owned(),
        })
    }

    pub fn xml(&self, path: &str) -> Option<El> {
        let t = self.text(path)?;
        self.size.add(t.len());
        if self.size.full(0) { None } else { parse_xml(&t).ok() }
    }

    pub fn rels(&self, part: &str) -> Rels {
        let dir = part.rsplit_once('/').map_or("", |p| p.0);
        let Some(x) = self.xml(&rels_path(part)) else { return Rels::new() };
        x.cs("Relationship")
            .filter_map(|r| {
                let external = r.a("TargetMode") == Some("External");
                let t = r.a("Target")?;
                Some((
                    r.a("Id")?.to_string(),
                    Rel {
                        target: if external { t.into() } else { resolve(dir, t) },
                        kind: r.a("Type")?.rsplit('/').next()?.into(),
                        external,
                    },
                ))
            })
            .collect()
    }

    /// 고친 파트만 바꾼 새 파일. 나머지는 압축된 바이트 그대로 옮기므로 모르는 내용도 남는다. `drop`에 든 파트는 뺀다.
    pub fn pack(&self, new: &HashMap<String, String>, drop: &[String]) -> Res<Vec<u8>> {
        let fail = |e: zip::result::ZipError| format!("파일을 만들지 못했습니다: {e}");
        let mut zip = self.zip.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = zip::ZipWriter::new(Cursor::new(vec![]));
        let mut left: HashMap<&String, &String> = self.parts.iter().chain(new).collect();
        for i in 0..zip.len() {
            let f = zip.by_index_raw(i).map_err(fail)?;
            let name = f.name().map_err(fail)?.into_owned();
            if drop.contains(&name) {
                continue;
            }
            match left.remove(&name) {
                Some(t) if t.is_empty() => {}
                Some(t) => {
                    out.start_file(&name, zip::write::SimpleFileOptions::default().large_file(t.len() > 1 << 31)).map_err(fail)?;
                    std::io::Write::write_all(&mut out, t.as_bytes()).map_err(|e| e.to_string())?;
                }
                None => out.raw_copy_file(f).map_err(fail)?,
            }
        }
        let fresh = self.blobs.iter().map(|(k, b)| (k, &b[..]));
        let mut left: Vec<_> = left.into_iter().map(|(k, t)| (k, t.as_bytes())).chain(fresh).filter(|l| !l.1.is_empty() && !drop.contains(l.0)).collect();
        left.sort_unstable();
        for (name, t) in left {
            out.start_file(name, zip::write::SimpleFileOptions::default().large_file(t.len() > 1 << 31)).map_err(fail)?;
            std::io::Write::write_all(&mut out, t).map_err(|e| e.to_string())?;
        }
        Ok(out.finish().map_err(fail)?.into_inner())
    }

    /// `pack`한 뒤 다시 열어 본다. 망가진 파일로 원본을 덮지 않는다.
    pub fn sure(&self, new: &HashMap<String, String>, drop: &[String]) -> Res<Vec<u8>> {
        let out = self.pack(new, drop)?;
        let again = Package::open(0, out.clone())?;
        for path in self.parts.iter().filter(|p| !p.1.is_empty()).map(|p| p.0).chain(new.keys()).filter(|p| !drop.contains(p)) {
            let t = again.text(path).ok_or("만든 파일을 다시 읽지 못해 저장하지 않았습니다.")?;
            let mut rd = quick_xml::Reader::from_str(&t);
            loop {
                match rd.read_event() {
                    Ok(Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => return Err(format!("만든 파일에 잘못이 있어 저장하지 않았습니다: {e}")),
                }
            }
        }
        Ok(out)
    }

    /// 지금 모습 그대로의 것. 이것을 읽는 동안에도 원래 것을 고칠 수 있다.
    pub fn snap(&self) -> Package {
        let zip = self.zip.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Package { id: self.id, size: Size::default(), zip: Mutex::new(zip), parts: self.parts.clone(), blobs: self.blobs.clone() }
    }

    /// 패키지의 본문 파트 경로 (`word/document.xml` 등).
    pub fn main_part(&self) -> Option<String> {
        self.rels("").into_values().find(|r| r.kind == "officeDocument").map(|r| r.target)
    }

    /// 브라우저가 그릴 수 있는 이미지의 주소.
    pub fn media_url(&self, path: &str) -> String {
        format!("/m/{}/{}", self.id, url_path(path))
    }
}

/// 이 파트가 가리키는 것들이 적힌 파트
pub fn rels_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

pub fn rel_of<'a>(rels: &'a Rels, kind: &str) -> Option<&'a str> {
    rels.values().find(|r| r.kind == kind).map(|r| r.target.as_str())
}

fn resolve(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.into();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for s in target.split('/') {
        match s {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

fn url_path(p: &str) -> String {
    let mut o = String::new();
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"/._-".contains(&b) {
            o.push(b as char)
        } else {
            let _ = write!(o, "%{b:02X}");
        }
    }
    o
}

pub fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut o, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(h) => {
                o.push(h);
                i += 3
            }
            None => {
                o.push(b[i]);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}

// ───────────────────────── 색상 ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    pub fn hex(s: &str) -> Option<Rgba> {
        let s = s.trim_start_matches('#');
        // ARGB 8자리(엑셀)는 알파를 무시한다. 엑셀도 그렇게 한다.
        let s = if s.len() == 8 { s.get(2..)? } else { s };
        if s.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Rgba { r: (v >> 16 & 255) as f64, g: (v >> 8 & 255) as f64, b: (v & 255) as f64, a: 1.0 })
    }
    pub fn css(&self) -> String {
        let c = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        if self.a >= 0.999 {
            format!("#{:02x}{:02x}{:02x}", c(self.r), c(self.g), c(self.b))
        } else {
            format!("rgba({},{},{},{:.3})", c(self.r), c(self.g), c(self.b), self.a.max(0.0))
        }
    }
    fn hsl(&self) -> (f64, f64, f64) {
        let (r, g, b) = (self.r / 255.0, self.g / 255.0, self.b / 255.0);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d == 0.0 {
            return (0.0, 0.0, l);
        }
        let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
        let h = if mx == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if mx == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h / 6.0, s, l)
    }
    fn from_hsl(h: f64, s: f64, l: f64, a: f64) -> Rgba {
        let (h, s, l) = (h.rem_euclid(1.0), s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        let f = |t: f64| {
            let t = t.rem_euclid(1.0);
            255.0
                * if t < 1.0 / 6.0 {
                    p + (q - p) * 6.0 * t
                } else if t < 0.5 {
                    q
                } else if t < 2.0 / 3.0 {
                    p + (q - p) * (2.0 / 3.0 - t) * 6.0
                } else {
                    p
                }
        };
        Rgba { r: f(h + 1.0 / 3.0), g: f(h), b: f(h - 1.0 / 3.0), a }
    }
    /// 엑셀의 tint(-1..1): 음수는 어둡게, 양수는 밝게.
    pub fn tint(self, t: f64) -> Rgba {
        let (h, s, l) = self.hsl();
        Rgba::from_hsl(h, s, if t < 0.0 { l * (1.0 + t) } else { l * (1.0 - t) + t }, self.a)
    }
    pub fn mix(self, o: Rgba, t: f64) -> Rgba {
        let m = |a: f64, b: f64| a + (b - a) * t;
        Rgba { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luma(&self) -> f64 {
        (0.299 * self.r + 0.587 * self.g + 0.114 * self.b) / 255.0
    }
    fn modify(self, m: &El) -> Rgba {
        let v = m.num("val").unwrap_or(0.0) / 100_000.0;
        let lin = |c: f64| (c / 255.0).max(0.0).powf(2.2);
        let gam = |c: f64| c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0;
        let (h, s, l) = self.hsl();
        match m.name.as_str() {
            "alpha" => Rgba { a: v, ..self },
            "alphaMod" => Rgba { a: self.a * v, ..self },
            "lumMod" => Rgba::from_hsl(h, s, l * v, self.a),
            "lumOff" => Rgba::from_hsl(h, s, l + v, self.a),
            "satMod" => Rgba::from_hsl(h, s * v, l, self.a),
            "satOff" => Rgba::from_hsl(h, s + v, l, self.a),
            "hueOff" => Rgba::from_hsl(h + v * 100_000.0 / 21_600_000.0, s, l, self.a),
            "shade" => Rgba { r: gam(lin(self.r) * v), g: gam(lin(self.g) * v), b: gam(lin(self.b) * v), a: self.a },
            "tint" => {
                let t = |c: f64| gam(lin(c) * v + (1.0 - v));
                Rgba { r: t(self.r), g: t(self.g), b: t(self.b), a: self.a }
            }
            "inv" => Rgba { r: 255.0 - self.r, g: 255.0 - self.g, b: 255.0 - self.b, a: self.a },
            "gray" => {
                let y = self.luma() * 255.0;
                Rgba { r: y, g: y, b: y, a: self.a }
            }
            _ => self,
        }
    }
}

pub fn preset_color(n: &str) -> Option<Rgba> {
    // DrawingML은 CSS 색 이름과 dk/lt/med 축약형을 함께 쓴다. 실제 문서에 나오는 것만 둔다.
    Rgba::hex(match n {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "cyan" | "aqua" => "00FFFF",
        "magenta" | "fuchsia" => "FF00FF",
        "gray" | "grey" => "808080",
        "ltGray" | "lightGray" => "D3D3D3",
        "dkGray" | "darkGray" => "A9A9A9",
        "silver" => "C0C0C0",
        "orange" => "FFA500",
        "purple" => "800080",
        "navy" => "000080",
        "dkBlue" | "darkBlue" => "00008B",
        "dkGreen" | "darkGreen" => "006400",
        "dkRed" | "darkRed" => "8B0000",
        "lime" => "00FF00",
        "teal" => "008080",
        "maroon" => "800000",
        "olive" => "808000",
        "pink" => "FFC0CB",
        "gold" => "FFD700",
        "brown" => "A52A2A",
        "tomato" => "FF6347",
        "skyBlue" => "87CEEB",
        _ => return None,
    })
}

// ───────────────────────── 테마 ─────────────────────────

/// 본문/제목 글꼴 (라틴, 한글).
#[derive(Clone, Default)]
pub struct FontPair {
    pub latin: String,
    pub ea: String,
}

#[derive(Clone, Default)]
pub struct Theme {
    pub colors: HashMap<String, Rgba>,
    pub major: FontPair,
    pub minor: FontPair,
    /// 도형 스타일이 참조하는 채우기·선 목록.
    pub fmt: El,
    /// 마스터의 `clrMap` (bg1 → lt1 등).
    pub map: HashMap<String, String>,
}

impl Theme {
    pub fn load(pkg: &Package, path: Option<&str>) -> Theme {
        let mut t = Theme::default();
        for (k, v) in [
            ("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "44546A"), ("lt2", "E7E6E6"), ("accent1", "4472C4"),
            ("accent2", "ED7D31"), ("accent3", "A5A5A5"), ("accent4", "FFC000"), ("accent5", "5B9BD5"),
            ("accent6", "70AD47"), ("hlink", "0563C1"), ("folHlink", "954F72"),
        ] {
            t.colors.insert(k.into(), Rgba::hex(v).unwrap());
        }
        let Some(x) = path.and_then(|p| pkg.xml(p)) else { return t };
        let Some(els) = x.c("themeElements") else { return t };
        for c in els.c("clrScheme").iter().flat_map(|c| &c.kids) {
            if let Some(v) = t.color_in(c, None) {
                t.colors.insert(c.name.to_string(), v);
            }
        }
        let pair = |n: &str| {
            let f = els.at("fontScheme").and_then(|f| f.c(n));
            let face = |k: &str| f.and_then(|f| f.c(k)).and_then(|l| l.a("typeface")).unwrap_or("").to_string();
            let hang = f.and_then(|f| f.cs("font").find(|x| x.a("script") == Some("Hang"))).and_then(|x| x.a("typeface"));
            let ea = face("ea");
            FontPair { latin: face("latin"), ea: if ea.is_empty() { hang.unwrap_or("").into() } else { ea } }
        };
        t.major = pair("majorFont");
        t.minor = pair("minorFont");
        t.fmt = els.c("fmtScheme").cloned().unwrap_or_default();
        t
    }

    pub fn with_map(&self, map: Option<&El>) -> Theme {
        let mut t = self.clone();
        for (k, v) in map.iter().flat_map(|m| &m.attrs) {
            t.map.insert(k.to_string(), v.to_string());
        }
        t
    }

    pub fn scheme(&self, name: &str) -> Option<Rgba> {
        let n = self.map.get(name).map(String::as_str).unwrap_or(match name {
            "tx1" | "text1" | "dark1" => "dk1",
            "tx2" | "text2" | "dark2" => "dk2",
            "bg1" | "background1" | "light1" => "lt1",
            "bg2" | "background2" | "light2" => "lt2",
            "hyperlink" => "hlink",
            "followedHyperlink" => "folHlink",
            n => n,
        });
        self.colors.get(n).copied()
    }

    /// `el`이 색 요소이거나 색 요소를 자식으로 가질 때 최종 색. `ph`는 `phClr` 자리에 들어갈 색.
    pub fn color(&self, el: &El, ph: Option<Rgba>) -> Option<Rgba> {
        self.color_of(el, ph).or_else(|| self.color_in(el, ph))
    }
    fn color_in(&self, el: &El, ph: Option<Rgba>) -> Option<Rgba> {
        el.kids.iter().find_map(|k| self.color_of(k, ph))
    }
    fn color_of(&self, k: &El, ph: Option<Rgba>) -> Option<Rgba> {
        let v = k.a("val").unwrap_or("");
        let base = match k.name.as_str() {
            "srgbClr" => Rgba::hex(v),
            "schemeClr" if v == "phClr" => ph,
            "schemeClr" => self.scheme(v),
            "sysClr" => k.a("lastClr").and_then(Rgba::hex).or(Rgba::hex(if v == "window" { "FFFFFF" } else { "000000" })),
            "prstClr" => preset_color(v),
            "scrgbClr" => {
                let c = |n| k.num(n).map(|v| (v / 100_000.0f64).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0);
                Some(Rgba { r: c("r")?, g: c("g")?, b: c("b")?, a: 1.0 })
            }
            "hslClr" => {
                Some(Rgba::from_hsl(k.num("hue")? / 21_600_000.0, k.num("sat")? / 100_000.0, k.num("lum")? / 100_000.0, 1.0))
            }
            _ => None,
        }?;
        Some(k.kids.iter().fold(base, |c, m| c.modify(m)))
    }

    /// `+mj-lt` 같은 테마 글꼴 참조를 실제 이름으로 바꾼다.
    pub fn font<'a>(&'a self, face: &'a str) -> &'a str {
        match face {
            "+mj-lt" | "+mj-cs" => &self.major.latin,
            "+mn-lt" | "+mn-cs" => &self.minor.latin,
            "+mj-ea" => &self.major.ea,
            "+mn-ea" => &self.minor.ea,
            f => f,
        }
    }
}

/// CSS에 적을 글꼴 이름. 글자 조각마다 되풀이되므로 길이도 자른다.
pub fn font_name(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric() || " -_.".contains(*c)).take(100).collect()
}

/// 라틴 글꼴 → 한글 글꼴 → 시스템 순으로 글자 단위 대체되는 `font-family` 값.
pub fn font_css(faces: &[&str]) -> String {
    let mut o = String::new();
    for f in faces {
        let f = font_name(f);
        if !f.trim().is_empty() && !o.contains(&format!("'{f}'")) {
            let _ = write!(o, "'{f}',");
        }
    }
    o + "'Malgun Gothic',Pretendard,sans-serif"
}

// ───────────────────────── 번호·기호 ─────────────────────────

/// Word와 PowerPoint가 함께 쓰는 자동 번호 서식.
pub fn number(n: i64, kind: &str) -> String {
    let nth = |s: &str| {
        let v: Vec<char> = s.chars().collect();
        let i = n.saturating_sub(1).max(0) as usize;
        // Word처럼 같은 글자를 30번까지만 겹쳐 쓴다. 그 뒤로는 숫자로 적는다.
        if i / v.len() >= 30 { n.to_string() } else { v[i % v.len()].to_string().repeat(i / v.len() + 1) }
    };
    let k = kind.to_ascii_lowercase();
    if k.contains("roman") {
        let r = roman(n);
        return if k.contains("lc") || k.contains("lower") { r.to_lowercase() } else { r };
    }
    match k.as_str() {
        "none" => String::new(),
        "ganada" | "ea1korean" => nth("가나다라마바사아자차카타파하"),
        "chosung" => nth("ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ"),
        "koreandigital" | "koreancounting" => n.to_string().chars().map(|c| "영일이삼사오육칠팔구".chars().nth(c as usize - 48).unwrap_or(c)).collect(),
        "decimalzero" => format!("{n:02}"),
        "ordinal" => format!("{n}."),
        "numberindash" => format!("- {n} -"),
        _ if k.contains("circle") && (1..=20).contains(&n) => char::from_u32(0x2460 + n as u32 - 1).unwrap().into(),
        _ if k.contains("lowerletter") || k.contains("alphalc") => nth("abcdefghijklmnopqrstuvwxyz"),
        _ if k.contains("upperletter") || k.contains("alphauc") => nth("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        _ => n.to_string(),
    }
}

fn roman(mut n: i64) -> String {
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    let mut o = String::new();
    for (v, s) in [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"),
        (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
    ] {
        while n >= v {
            o.push_str(s);
            n -= v;
        }
    }
    o
}

/// Wingdings·Symbol 글머리표를 어느 글꼴에서나 보이는 유니코드로 바꾼다.
pub fn symbol(font: &str, ch: char) -> char {
    let code = ch as u32 & 0xff;
    let f = font.to_ascii_lowercase();
    if f.starts_with("wingdings") {
        match code {
            0x6c => '●',
            0x6d => '❍',
            0x6e => '■',
            0x6f | 0x71 | 0x72 => '❑',
            0x75 => '◆',
            0x76 => '❖',
            0x77 => '⬥',
            0xa7 => '▪',
            0xa8 => '◻',
            0xd8 => '➢',
            0xe0 | 0xe8 => '➔',
            0xf0 => '⇨',
            0xfb => '✗',
            0xfc => '✓',
            0xfe => '☑',
            0x9f => '•',
            0x4a => '☺',
            _ => '•',
        }
    } else if f == "symbol" {
        match code {
            0xb7 => '•',
            0xae => '→',
            0xb0 => '°',
            0xb1 => '±',
            0xb4 => '×',
            0x2d => '−',
            _ => '•',
        }
    } else if (0xf000..=0xf0ff).contains(&(ch as u32)) {
        '•'
    } else {
        ch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_keeps_entities_and_relationship_prefix() {
        let x = parse_xml(r#"<a xmlns:q="http://x/officeDocument/relationships" q:id="r1" id="2">A&amp;&#44032;<w:b val="0"/></a>"#).unwrap();
        assert_eq!((x.text.as_str(), x.a("r:id"), x.a("id")), ("A&가", Some("r1"), Some("2")));
        assert!(!x.c("b").unwrap().on());
        assert!(parse_xml(&"<a>".repeat(5000)).is_err());
    }

    #[test]
    fn huge_trees_stop_but_streamed_rows_do_not() {
        let many = |s: &str| format!("<x>{}</x>", s.repeat(MAX_NODES));
        assert!(parse_xml(&many("<a/>")).is_err());
        assert!(parse_xml(&format!("<x{}/>", " a=''".repeat(MAX_NODES))).is_err());
        // 하나씩 넘기고 버리는 요소는 몇 개든 읽는다.
        let mut n = 0;
        assert!(parse_each(&many("<row r='1'><c/></row>"), "row", |r| n += r.kids.len()).is_ok());
        assert_eq!(n, MAX_NODES);
    }

    #[test]
    fn colors_paths_and_numbers() {
        let t = Theme { colors: [("accent1".into(), Rgba::hex("4472C4").unwrap())].into(), ..Default::default() };
        let c = parse_xml(r#"<f><schemeClr val="accent1"><lumMod val="75000"/></schemeClr></f>"#).unwrap();
        assert_eq!(t.color(&c, None).unwrap().css(), "#2f5597");
        assert_eq!(resolve("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(url_decode(&url_path("a b/가.png")), "a b/가.png");
        assert_eq!((number(3, "ganada"), number(4, "lowerRoman"), number(28, "upperLetter")), ("다".into(), "iv".into(), "BB".into()));
        // 글자 번호는 Word처럼 30번 겹칠 때까지만 쓴다.
        assert_eq!((number(780, "upperLetter"), number(781, "upperLetter")), ("Z".repeat(30), "781".into()));
        assert_eq!((number(i64::MAX, "ganada"), number(i64::MIN, "alphaLcPeriod")), (i64::MAX.to_string(), "a".into()));
        assert_eq!(esc("<img onerror='x'>"), "&lt;img onerror=&#39;x&#39;&gt;");
    }
}
