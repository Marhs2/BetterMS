//! 파일 안의 파트를 더하고 잇고 복사하기. 발표와 통합 문서가 함께 쓴다.

use crate::ooxml::*;
use crate::raw::{append, clean, tree, with_attr, Node, ODD};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// 이 파트가 가리키는 것들이 가리키는 것까지, 파일에서 닿을 수 있는 모든 파트
fn reach(pkg: &Package) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut left = vec![String::new()];
    while let Some(p) = left.pop() {
        if seen.insert(p.clone()) {
            left.extend(pkg.rels(&p).into_values().filter(|r| !r.external).map(|r| r.target));
        }
    }
    seen
}

/// 지운 슬라이드처럼 이제 아무도 가리키지 않는 파트들. 처음부터 그랬던 것은 그대로 둔다. (함께 바뀌는 파트, 뺄 파트)
pub fn orphans(pkg: &Package) -> Res<(HashMap<String, String>, Vec<String>)> {
    let now = reach(pkg);
    let mut first = pkg.snap();
    first.parts.clear();
    let old = reach(&first);
    let had: HashSet<String> = first.list().into_iter().filter(|p| !first.blobs.contains_key(p)).collect();
    let mut drop: Vec<String> = pkg.list().into_iter().filter(|p| !now.contains(p) && (old.contains(p) || !had.contains(p)) && !p.ends_with(".rels") && p != "[Content_Types].xml").collect();
    drop.extend(drop.clone().iter().map(|p| rels_path(p)));
    let mut new = HashMap::new();
    if !drop.is_empty() {
        let mut t = tree(&pkg.text("[Content_Types].xml").ok_or(ODD)?)?;
        for k in &mut t {
            k.kids.retain(|o| !(o.name() == "Override" && o.a("PartName").is_some_and(|n| drop.iter().any(|d| n.trim_start_matches('/').eq_ignore_ascii_case(d)))));
        }
        let mut o = String::new();
        t.iter().for_each(|n| n.write(&mut o));
        new.insert("[Content_Types].xml".into(), o);
    }
    Ok((new, drop))
}

/// 여는 태그에 적힌 이름 공간: (앞에 붙는 것, 주소)
pub fn names(open: &str) -> Vec<(String, String)> {
    let mut o = vec![];
    let mut rest = open;
    while let Some(i) = rest.find("xmlns") {
        rest = &rest[i + 5..];
        let Some((k, v)) = rest.split_once('=') else { break };
        let v = v.trim_start();
        let Some((val, next)) = v.chars().next().and_then(|q| v[1..].split_once(q)) else { break };
        o.push((k.trim().trim_start_matches(':').to_string(), val.to_string()));
        rest = next;
    }
    o
}

pub fn visit(n: &mut Node, f: &mut dyn FnMut(&mut Node)) {
    f(n);
    n.kids.iter_mut().for_each(|k| visit(k, f));
}
pub fn ids(n: &Node, o: &mut Vec<u64>) {
    if n.name() == "cNvPr" { o.extend(n.a("id").and_then(|v| v.parse::<u64>().ok())) }
    n.kids.iter().for_each(|k| ids(k, o));
}

/// 옮겨 갈 파트(`here`)에 없는 이름 공간은 요소에 적어 준다.
pub fn known(n: &mut Node, theirs: &[(String, String)], here: &[(String, String)]) {
    let own = names(&n.open);
    let mut o = String::new();
    for (k, v) in theirs.iter().filter(|t| !here.contains(t) && !own.iter().any(|o| o.0 == t.0)) {
        if o.is_empty() { n.write(&mut o) }
        if k.is_empty() || o.contains(&format!("{k}:")) { n.open = with_attr(&n.open, &if k.is_empty() { "xmlns".into() } else { format!("xmlns:{k}") }, v) }
    }
}

/// 관계를 가리키는 속성을 새 번호로 바꾼다.
pub fn rename(k: &mut Node, theirs: &[(String, String)], map: &HashMap<String, String>) {
    // 같은 접두사가 두 번 있으면 바꾼 번호를 또 바꾼다.
    let pres: std::collections::BTreeSet<&str> = theirs.iter().filter(|t| t.1.ends_with("/relationships")).map(|t| &*t.0).collect();
    for pre in pres {
        for a in ["id", "embed", "link", "pict", "dm", "lo", "qs", "cs"] {
            let full = format!("{pre}:{a}");
            let old = crate::raw::tag(&k.open, 0).filter(|_| k.open.starts_with('<')).and_then(|t| crate::raw::attr(t.attrs, &full).map(String::from));
            if let Some(n) = old.and_then(|o| map.get(&o)) { k.open = with_attr(&k.open, &full, n) }
        }
    }
}


/// 넣을 수 있는 그림 파일: (내용, 확장자, 종류)
pub fn photo(file: &str) -> Res<(Vec<u8>, &'static str, &'static str)> {
    drawn(std::fs::read(file).map_err(|_| "그림 파일을 읽지 못했습니다.")?)
}
pub fn drawn(b: Vec<u8>) -> Res<(Vec<u8>, &'static str, &'static str)> {
    let (ext, mime) = match &b[..] {
        [0x89, b'P', b'N', b'G', ..] => ("png", "image/png"),
        [0xff, 0xd8, ..] => ("jpeg", "image/jpeg"),
        [b'G', b'I', b'F', ..] => ("gif", "image/gif"),
        [b'B', b'M', ..] => ("bmp", "image/bmp"),
        _ => return Err("PNG, JPG, GIF, BMP 그림만 넣을 수 있습니다.".into()),
    };
    Ok((b, ext, mime))
}
/// 글 속에 놓을 그림의 크기. `ask`의 화소를 `unit`배 하고, 자리보다 크면 비율대로 줄인다.
pub fn fit(ask: &Value, unit: f64, room: [f64; 2]) -> Res<[f64; 2]> {
    let n = |i: usize| ask["size"][i].as_f64().filter(|n| n.is_finite() && *n >= 1.0).map(|n| n * unit).ok_or("그림의 크기가 잘못되었습니다.");
    let (w, h) = (n(0)?, n(1)?);
    let k = (room[0] / w).min(room[1] / h).min(1.0);
    Ok([w, h].map(|n| (n * k).round().max(1.0)))
}

/// 링크의 글자색. 여기서 입힌 색이나 흔한 링크 색이면 링크를 뺄 때 함께 벗긴다.
pub const BLUE: &str = "0563C1";
pub fn is_blue(c: &str) -> bool { [BLUE, "0000FF"].iter().any(|b| b.eq_ignore_ascii_case(c.trim_start_matches('#'))) }

/// 적은 것을 링크의 주소로 고친다. 열 수 없는 주소는 받지 않는다.
pub fn address(raw: &str) -> Res<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 2000 || s.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '<' | '>')) {
        return Err("주소에 빈칸이나 쓸 수 없는 글자가 있습니다.".into());
    }
    let low = s.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|p| low.strip_prefix(p).is_some_and(|r| !r.is_empty())) {
        return Ok(s.into());
    }
    // `localhost:8080`의 쌍점 뒤는 숫자다.
    let odd = s.starts_with(['#', '/', '\\', '.', '=', '+', '-', '@']) || low.contains("://") || low.split_once(':').is_some_and(|(_, r)| !r.starts_with(|c: char| c.is_ascii_digit()));
    if odd {
        return Err("http, https, 메일 주소만 링크로 걸 수 있습니다.".into());
    }
    Ok(if s.contains('@') && !s.contains('/') { format!("mailto:{s}") } else { format!("https://{s}") })
}
/// 링크를 걸 글이 없을 때 대신 적을 글
/// 메모에 적을 글
pub fn said(v: &Value) -> Res<String> {
    let t = clean(v.as_str().unwrap_or("")).replace('\u{c}', " ");
    if t.trim().is_empty() { return Err("메모에 적을 글이 없습니다.".into()) }
    if t.chars().count() > 30_000 { return Err("메모가 너무 깁니다.".into()) }
    Ok(t)
}

/// 1970년부터 센 지금의 초
pub fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs() as i64) }
/// 컴퓨터의 시간대가 세계 시각보다 앞선 초. Word와 한글은 적은 사람의 시각을 그대로 적는다.
pub fn zone() -> i64 {
    #[cfg(unix)]
    {
        extern "C" { fn localtime_r(t: *const i64, tm: *mut [i64; 8]) -> *mut u8; }
        // `struct tm`은 int 아홉 개 뒤에 시간대의 차이를 long으로 둔다.
        let mut tm = [0i64; 8];
        // SAFETY: 64비트의 리눅스와 macOS에서 `struct tm`은 56바이트라 넘치지 않는다.
        if unsafe { localtime_r(&now(), &mut tm) }.is_null() { 0 } else { tm[5] }
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" { fn GetTimeZoneInformation(z: *mut [i32; 43]) -> u32; }
        // 차이가 0번째, 표준 시간과 여름 시간에 더할 것이 21번째와 42번째에 있다. 모두 분이다.
        let mut z = [0i32; 43];
        // SAFETY: `TIME_ZONE_INFORMATION`은 172바이트다.
        match unsafe { GetTimeZoneInformation(&mut z) } { 1 => -60 * (z[0] + z[21]) as i64, 2 => -60 * (z[0] + z[42]) as i64, 0 => -60 * z[0] as i64, _ => 0 }
    }
}
/// 1970년부터 센 초 → `2026-01-02T03:04:05Z`
pub fn utc(s: i64) -> String {
    // 3월에 시작하는 해로 세면 윤일이 해의 끝에 온다.
    let day = s.div_euclid(86_400) + 719_468;
    let (era, d) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let doy = d - (365 * y + y / 4 - y / 100);
    let m = (5 * doy + 2) / 153;
    let (dd, mm) = (doy - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    format!("{:04}-{mm:02}-{dd:02}T{:02}:{:02}:{:02}Z", y + era * 400 + (mm < 3) as i64, s.rem_euclid(86_400) / 3600, s.rem_euclid(3600) / 60, s.rem_euclid(60))
}
pub fn shown(url: &str) -> &str { url.strip_prefix("mailto:").unwrap_or(url) }

impl Package {
    /// 이제 쓰지 않는 링크의 주소를 파일에 남기지 않는다.
    pub fn unlinked(&mut self, part: &str) -> Res<()> {
        let t = self.text(part).ok_or(ODD)?;
        let gone: Vec<String> = self.rels_of(part).into_iter().filter(|r| r.3 && r.2.ends_with("/hyperlink") && !t.contains(&format!("\"{}\"", r.0)) && !t.contains(&format!("'{}'", r.0))).map(|r| r.0).collect();
        if gone.is_empty() { return Ok(()) }
        let path = rels_path(part);
        let mut l = tree(&self.text(&path).ok_or(ODD)?)?;
        for n in &mut l { n.kids.retain(|k| !k.a("Id").is_some_and(|i| gone.contains(&i))) }
        let mut o = String::new();
        l.iter().for_each(|n| n.write(&mut o));
        self.parts.insert(path, o);
        Ok(())
    }
    /// 아직 없는 이름
    pub fn fresh(&self, stem: &str, ext: &str) -> String {
        let all: HashSet<String> = self.list().into_iter().map(|p| p.to_lowercase()).collect();
        // 지운 파트의 이름도 되돌리면 다시 쓰이므로 피한다.
        (1..).map(|n| format!("{stem}{n}.{ext}")).find(|p| !all.contains(&p.to_lowercase()) && !self.parts.contains_key(p)).unwrap()
    }

    /// 확장자의 종류를 적어 둔다.
    pub fn typed(&mut self, ext: &str, mime: &str) -> Res<()> {
        const TYPES: &str = "[Content_Types].xml";
        let t = self.text(TYPES).ok_or(ODD)?;
        let had = parse_xml(&t)?.cs("Default").any(|d| d.a("Extension").is_some_and(|e| e.eq_ignore_ascii_case(ext)));
        if !had {
            self.parts.insert(TYPES.into(), append(&t, "Default", &format!("Extension=\"{ext}\" ContentType=\"{mime}\""))?);
        }
        Ok(())
    }

    /// (번호, 가리키는 것, 종류의 온 이름, 바깥 주소인지)
    pub fn rels_of(&self, part: &str) -> Vec<(String, String, String, bool)> {
        let map = self.rels(part);
        let x = self.xml(&rels_path(part)).unwrap_or_default();
        let mut l: Vec<_> = map.into_iter().filter_map(|(k, r)| {
            let kind = x.cs("Relationship").find(|e| e.a("Id") == Some(&k))?.a("Type")?.to_string();
            Some((k, r.target, kind, r.external))
        }).collect();
        l.sort();
        l
    }

    /// `from`이 `to`를 가리키게 하고 그 번호를 돌려준다. 이미 가리키면 그것을 쓴다.
    pub fn link(&mut self, from: &str, to: &str, kind: &str, outer: bool) -> Res<String> {
        let had = self.rels_of(from);
        if let Some(r) = had.iter().find(|r| r.1 == to && r.2 == kind && r.3 == outer) {
            return Ok(r.0.clone());
        }
        let id = (1..).map(|n| format!("rId{n}")).find(|n| !had.iter().any(|h| h.0 == *n)).unwrap();
        let rels = self.text(&rels_path(from)).unwrap_or_else(|| format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"{}\"></Relationships>", "http://schemas.openxmlformats.org/package/2006/relationships"));
        let target = if outer { format!("{}\" TargetMode=\"External", esc(to)) } else { format!("/{}", esc(to)) };
        self.parts.insert(rels_path(from), append(&rels, "Relationship", &format!("Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\""))?);
        Ok(id)
    }

    /// 새 파트를 넣고 종류를 `like`와 같게 적는다.
    pub fn born(&mut self, path: &str, text: String, mime: &str) -> Res<()> {
        let t = self.text("[Content_Types].xml").ok_or(ODD)?;
        self.parts.insert("[Content_Types].xml".into(), append(&t, "Override", &format!("PartName=\"/{}\" ContentType=\"{mime}\"", esc(path)))?);
        self.parts.insert(path.into(), text);
        Ok(())
    }

    /// 도형이 가리키는 파트를 하나 더 만든다. 차트는 저마다 제 파트가 있어야 하고, 그림처럼 바뀌지 않는 것은 같이 쓴다.
    pub fn copied(&mut self, part: &str) -> Res<String> {
        let kind = self.rels_kind(part);
        if !matches!(kind.as_str(), "chart" | "chartEx" | "package" | "oleObject" | "diagramData" | "diagramDrawing" | "chartStyle" | "chartColorStyle" | "chartUserShapes") {
            return Ok(part.into());
        }
        let (stem, ext) = part.rsplit_once('.').ok_or(ODD)?;
        let path = self.fresh(&format!("{}_", stem.trim_end_matches(|c: char| c.is_ascii_digit())), ext);
        if ext != "xml" {
            let b = self.read(part).ok_or(ODD)?;
            self.blobs.insert(path.clone(), b.into());
            let types = parse_xml(&self.text("[Content_Types].xml").ok_or(ODD)?)?;
            let own = types.cs("Override").find(|o| o.a("PartName").is_some_and(|n| n.trim_start_matches('/') == part)).and_then(|o| o.a("ContentType")).map(String::from);
            if let Some(m) = own {
                let t = self.text("[Content_Types].xml").ok_or(ODD)?;
                self.parts.insert("[Content_Types].xml".into(), append(&t, "Override", &format!("PartName=\"/{}\" ContentType=\"{m}\"", esc(&path)))?);
            }
            return Ok(path);
        }
        let (text, mime) = (self.text(part).ok_or(ODD)?, self.mime(part)?);
        self.born(&path, text, &mime)?;
        self.follow(part, &path, &[])?;
        Ok(path)
    }
    /// 이 파트를 가리키는 관계의 종류
    fn rels_kind(&self, part: &str) -> String {
        // 파트가 놓인 폴더와 종류로 안다. 가리키는 쪽을 다 뒤지지 않아도 된다.
        let types = self.mime(part).unwrap_or_default();
        let ends = [("drawingml.chart+xml", "chart"), ("chartex+xml", "chartEx"), ("diagramData+xml", "diagramData"), ("diagramDrawing+xml", "diagramDrawing"), ("chartstyle+xml", "chartStyle"), ("chartcolorstyle+xml", "chartColorStyle"), ("chartshapes+xml", "chartUserShapes")];
        if let Some(k) = ends.iter().find(|e| types.ends_with(e.0)) { return k.1.into() }
        if part.contains("/embeddings/") { "package".into() } else { String::new() }
    }
    pub fn mime(&self, part: &str) -> Res<String> {
        let x = parse_xml(&self.text("[Content_Types].xml").ok_or(ODD)?)?;
        let own = x.cs("Override").find(|o| o.a("PartName").is_some_and(|n| n.trim_start_matches('/').eq_ignore_ascii_case(part)));
        let ext = part.rsplit('.').next().unwrap_or("");
        let own = own.or_else(|| x.cs("Default").find(|d| d.a("Extension").is_some_and(|e| e.eq_ignore_ascii_case(ext))));
        own.and_then(|o| o.a("ContentType")).map(String::from).ok_or(ODD.into())
    }
    /// `part`의 관계를 새 파트 `path`에 옮겨 적는다. `swap`에 든 것은 다른 파트를 가리키게 하고, 빈 이름이면 뺀다.
    pub fn follow(&mut self, part: &str, path: &str, swap: &[(String, String)]) -> Res<()> {
        let mut l = String::new();
        for (id, target, kind, outer) in self.rels_of(part) {
            let to = match swap.iter().find(|s| s.0 == target) {
                Some(s) if s.1.is_empty() => continue,
                Some(s) => s.1.clone(),
                None if outer => target.clone(),
                None => self.copied(&target)?,
            };
            l += &if outer { format!("<Relationship Id=\"{id}\" Type=\"{}\" Target=\"{}\" TargetMode=\"External\"/>", esc(&kind), esc(&to)) } else { format!("<Relationship Id=\"{id}\" Type=\"{}\" Target=\"/{}\"/>", esc(&kind), esc(&to)) };
        }
        if !l.is_empty() {
            self.parts.insert(rels_path(path), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{l}</Relationships>"));
        }
        Ok(())
    }

    /// 그림 파일을 `stem`으로 시작하는 이름으로 넣고 `from`이 가리키게 한 뒤 관계 번호를 돌려준다.
    pub fn picture(&mut self, from: &str, stem: &str, file: &str) -> Res<String> {
        self.pictured(from, stem, photo(file)?)
    }
    pub fn pictured(&mut self, from: &str, stem: &str, (b, ext, mime): (Vec<u8>, &str, &str)) -> Res<String> {
        let path = self.fresh(stem, ext);
        self.typed(ext, mime)?;
        self.blobs.insert(path.clone(), b.into());
        self.link(from, &path, &format!("{REL}/image"), false)
    }

    /// 다른 파일의 파트를 그것이 가리키는 것까지 가져온다. 똑같은 그림이 이미 있으면 그것을 쓴다.
    pub fn brought(&mut self, from: &Package, part: &str, seen: &mut HashMap<String, String>) -> Res<String> {
        if let Some(p) = seen.get(part) { return Ok(p.clone()) }
        let (b, mime, rels) = (from.read(part).ok_or(ODD)?, from.mime(part)?, from.rels_of(part));
        if mime.starts_with("image/") && self.read(part).is_some_and(|had| had == b) { return Ok(part.into()) }
        let (stem, ext) = part.rsplit_once('.').ok_or(ODD)?;
        let path = self.fresh(stem.trim_end_matches(|c: char| c.is_ascii_digit()), ext);
        seen.insert(part.into(), path.clone());
        match String::from_utf8(b) {
            Ok(t) if ext == "xml" => { self.parts.insert(path.clone(), t); }
            Ok(t) => { self.blobs.insert(path.clone(), t.into_bytes().into()); }
            Err(e) => { self.blobs.insert(path.clone(), e.into_bytes().into()); }
        }
        if mime.starts_with("image/") { self.typed(ext, &mime)? }
        if self.mime(&path).ok().as_ref() != Some(&mime) {
            let t = self.text("[Content_Types].xml").ok_or(ODD)?;
            self.parts.insert("[Content_Types].xml".into(), append(&t, "Override", &format!("PartName=\"/{}\" ContentType=\"{mime}\"", esc(&path)))?);
        }
        let mut l = String::new();
        for (id, target, kind, outer) in rels {
            let to = if outer { format!("{}\" TargetMode=\"External", esc(&target)) } else { format!("/{}", esc(&self.brought(from, &target, seen)?)) };
            l += &format!("<Relationship Id=\"{id}\" Type=\"{}\" Target=\"{to}\"/>", esc(&kind));
        }
        if !l.is_empty() {
            self.parts.insert(rels_path(&path), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{l}</Relationships>"));
        }
        Ok(path)
    }

    /// 다른 자리에 붙일 수 있게 떠 둔다. `root`는 요소가 든 파트의 맨 위 태그다.
    pub fn clip(&self, part: &str, root: &str, xml: String) -> Value {
        let rels: Vec<Value> = self.rels_of(part).into_iter().filter(|r| xml.contains(&format!("\"{}\"", r.0))).map(|r| json!({ "id": r.0, "target": r.1, "type": r.2, "out": r.3 })).collect();
        json!({ "root": root, "xml": xml, "rels": rels })
    }
    /// `clip`이 떠 둔 것을 `path`에 넣을 수 있게 고친다. 번호는 `next`부터 새로 매기고, 차트 같은 파트는 따로 만들어 가리킨다.
    pub fn graft(&mut self, path: &str, clip: &Value, root: &str, mut next: u64) -> Res<Vec<Node>> {
        let mut new = tree(clip["xml"].as_str().ok_or(ODD)?)?;
        let mut map = HashMap::new();
        for r in clip["rels"].as_array().into_iter().flatten() {
            let (id, target, kind) = (r["id"].as_str().ok_or(ODD)?, r["target"].as_str().ok_or(ODD)?, r["type"].as_str().ok_or(ODD)?);
            let outer = r["out"] == true;
            // 붙인 차트를 복사한 뒤 되돌리면 그 차트의 파트가 없다.
            if !outer && !self.list().iter().any(|p| p == target) { return Err("복사한 것이 문서에서 사라져 붙일 수 없습니다. 다시 복사해 주세요.".into()) }
            let target = if outer { target.to_string() } else { self.copied(target)? };
            map.insert(id.to_string(), self.link(path, &target, kind, outer)?);
        }
        let (here, theirs) = (names(root), names(clip["root"].as_str().unwrap_or("")));
        let mut all = theirs.clone();
        for n in &mut new { visit(n, &mut |k| all.extend(names(&k.open))) }
        let mut swapped = HashMap::new();
        for n in &mut new {
            visit(n, &mut |k| {
                if k.name() == "cNvPr" {
                    if let Some(i) = k.a("id") { swapped.insert(i, next); }
                    k.open = with_attr(&k.open, "id", &next.to_string());
                    next += 1;
                }
                // 새 그림이 같은 고유 번호를 갖지 않게 한다.
                if k.name() == "extLst" { k.kids.retain(|e| !e.kids.iter().any(|c| c.name() == "creationId")) }
                rename(k, &all, &map);
            });
            visit(n, &mut |k| if matches!(k.name(), "stCxn" | "endCxn") {
                if let Some(i) = k.a("id").and_then(|i| swapped.get(&i)) { k.open = with_attr(&k.open, "id", &i.to_string()) }
            });
            known(n, &theirs, &here);
        }
        Ok(new)
    }
}
