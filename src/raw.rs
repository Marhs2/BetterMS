//! XML을 원문 그대로 두고 고치는 도구. 손대지 않은 곳은 한 글자도 달라지지 않는다.

use crate::ooxml::{esc, rels_path, Package, Res};
use serde_json::Value;

pub const ODD: &str = "고칠 수 없는 모양으로 저장된 파일입니다. Office에서 다시 저장한 뒤 열어 주세요.";

/// 여는 태그 하나
#[derive(Clone, Copy)]
pub struct Tag<'a> {
    pub attrs: &'a str,
    pub end: usize,
    pub empty: bool,
}

/// `i`에서 시작하는 태그. 따옴표 안의 `>`는 끝이 아니다.
pub fn tag(s: &str, i: usize) -> Option<Tag<'_>> {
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

pub fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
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
pub fn with_attr(open: &str, name: &str, val: &str) -> String {
    let Some(t) = tag(open, 0) else { return open.into() };
    if let Some(v) = attr(t.attrs, name) {
        let at = v.as_ptr() as usize - open.as_ptr() as usize;
        return [&open[..at], val, &open[at + v.len()..]].concat();
    }
    let at = t.end - 1 - t.empty as usize;
    format!("{} {name}=\"{val}\"{}", open[..at].trim_end(), &open[at..])
}

/// 여는 태그에서 이름의 뒤쪽이 `name`인 속성을 뺀다.
pub fn without_attr(open: &str, name: &str) -> String {
    let Some(t) = tag(open, 0) else { return open.into() };
    let base = t.attrs.as_ptr() as usize - open.as_ptr() as usize;
    let mut rest = t.attrs;
    while let Some(i) = rest.find('=') {
        let from = rest.as_ptr() as usize - open.as_ptr() as usize;
        let v = rest[i + 1..].trim_start();
        let Some(end) = v.chars().next().and_then(|q| v[1..].find(q)) else { break };
        let to = v.as_ptr() as usize - open.as_ptr() as usize + end + 2;
        if rest[..i].trim().rsplit(':').next() == Some(name) {
            return without_attr(&[&open[..from.max(base)], &open[to..]].concat(), name);
        }
        rest = &open[to..base + t.attrs.len()];
    }
    open.into()
}

pub fn plain(raw: &str) -> String {
    quick_xml::escape::unescape(raw).map_or_else(|_| raw.into(), |t| t.into_owned())
}

/// 문단에 넣을 수 있는 글. 줄은 `\n`, 문단 안 줄바꿈은 `\u{b}`, 쪽 나누기는 `\u{c}`
pub fn clean(t: &str) -> String {
    t.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| matches!(c, '\n' | '\t' | '\u{b}' | '\u{c}') || !(c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}' | '\u{fffc}'))).collect()
}

/// 글자 하나를 적은 원문들. `&amp;`는 글자 하나다.
pub fn letters(raw: &str) -> Vec<&str> {
    let mut o = vec![];
    let mut i = 0;
    while let Some(c) = raw[i..].chars().next() {
        let mut n = c.len_utf8();
        if c == '&' {
            n = raw[i..].find(';').map_or(n, |e| e + 1);
        }
        o.push(&raw[i..i + n]);
        i += n;
    }
    o
}

/// 요소를 감싼 것의 끝에 하나 더한다. 이름 앞에 붙는 것은 감싼 것을 따른다.
pub fn append(text: &str, name: &str, attrs: &str) -> Res<String> {
    let at = text.rfind("</").ok_or(ODD)?;
    let pre = text[at + 2..].split_once('>').and_then(|t| t.0.split_once(':')).map_or(String::new(), |p| format!("{}:", p.0));
    Ok(format!("{}<{pre}{name} {attrs}/>{}", &text[..at], &text[at..]))
}

/// `from` 파트가 가리키는 새 파트를 목록에 올린다. (관계 번호, 바뀐 파트들)
pub fn linked(pkg: &Package, from: &str, part: &str, kind: &str, mime: &str) -> Res<(String, Vec<(String, String)>)> {
    let ids = pkg.rels(from);
    let id = (1..).map(|n| format!("rId{n}")).find(|n| !ids.contains_key(n)).unwrap();
    let base = from.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
    let target = part.strip_prefix(&base).map_or_else(|| format!("/{part}"), str::to_string);
    let rels = pkg.text(&rels_path(from)).unwrap_or_else(|| "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".into());
    let types = pkg.text("[Content_Types].xml").ok_or(ODD)?;
    Ok((id.clone(), vec![
        (rels_path(from), append(&rels, "Relationship", &format!("Id=\"{id}\" Type=\"{kind}\" Target=\"{}\"", esc(&target)))?),
        ("[Content_Types].xml".into(), append(&types, "Override", &format!("PartName=\"/{}\" ContentType=\"{mime}\"", esc(part)))?),
    ]))
}

/// 원문을 간직한 요소. 이어 붙이면 처음 글과 똑같다.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Node {
    /// 여는 태그. 요소가 아니면(글, 주석) 그 원문
    pub open: String,
    pub kids: Vec<Node>,
    pub end: String,
}

impl Node {
    /// 앞에 붙은 이름 공간을 뺀 이름. 요소가 아니면 비었다.
    pub fn name(&self) -> &str {
        let full = self.full();
        full.split_once(':').map_or(full, |n| n.1)
    }
    fn full(&self) -> &str {
        match self.open.strip_prefix('<') {
            Some(s) if !s.starts_with(['!', '?']) => &s[..s.find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>').unwrap_or(s.len())],
            _ => "",
        }
    }
    /// 이름 앞에 붙은 것: `w:p`이면 `w:`
    pub fn pre(&self) -> String {
        self.full().split_once(':').map_or(String::new(), |n| format!("{}:", n.0))
    }
    /// 이름의 뒤쪽으로 찾은 속성
    pub fn a(&self, name: &str) -> Option<String> {
        let mut rest = tag(&self.open, 0).filter(|_| self.open.starts_with('<'))?.attrs;
        loop {
            let (k, v) = rest.split_once('=')?;
            let v = v.trim_start();
            let (val, next) = v.get(1..)?.split_once(v.chars().next()?)?;
            if k.trim().rsplit(':').next() == Some(name) {
                return Some(plain(val));
            }
            rest = next;
        }
    }
    pub fn c(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name() == name)
    }
    pub fn c_mut(&mut self, name: &str) -> Option<&mut Node> {
        self.kids.iter_mut().find(|k| k.name() == name)
    }
    /// 아래 것의 `val`
    pub fn val(&self, name: &str) -> Option<String> {
        self.c(name)?.a("val")
    }
    /// 아래에 무엇을 넣을 수 있게 `<a/>`를 `<a></a>`로 바꾼다.
    pub fn hold(&mut self) -> &mut Vec<Node> {
        if let Some(s) = self.open.strip_suffix("/>") {
            self.end = format!("</{}>", self.full());
            self.open = format!("{}>", s.trim_end());
        }
        &mut self.kids
    }
    pub fn write(&self, o: &mut String) {
        *o += &self.open;
        for k in &self.kids {
            k.write(o);
        }
        *o += &self.end;
    }
    /// 정해진 차례(`order`)에 맞춰 아래 것 하나를 바꾸거나 넣거나(`Some`) 뺀다.
    pub fn set(&mut self, order: &[&str], name: &str, new: Option<Node>) {
        let rank = |n: &str| order.iter().position(|o| *o == n).unwrap_or(order.len());
        let old = self.kids.iter().position(|k| k.name() == name);
        self.kids.retain(|k| k.name() != name);
        if let Some(n) = new {
            let at = old.unwrap_or_else(|| self.kids.iter().position(|k| !k.name().is_empty() && rank(k.name()) > rank(name)).unwrap_or(self.kids.len()));
            self.hold().insert(at, n);
        }
    }
}

/// XML 조각을 나무로 읽는다.
pub fn tree(s: &str) -> Res<Vec<Node>> {
    let mut open = vec![Node::default()];
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let to = |mark: &str| rest.find(mark).map(|n| n + mark.len()).ok_or(ODD);
        let leaf = |open: &mut Vec<Node>, t: String| if let Some(l) = open.last_mut() { l.kids.push(Node { open: t, ..Node::default() }) };
        if !rest.starts_with('<') {
            let n = rest.find('<').unwrap_or(rest.len());
            leaf(&mut open, rest[..n].into());
            i += n;
        } else if rest.starts_with("<!--") || rest.starts_with("<?") {
            let n = to(if rest.starts_with("<?") { "?>" } else { "-->" })?;
            leaf(&mut open, rest[..n].into());
            i += n;
        } else if let Some(t) = rest.strip_prefix("<![CDATA[") {
            let n = to("]]>")?;
            leaf(&mut open, esc(&t[..n - 12]));
            i += n;
        } else if rest.starts_with("</") {
            let n = to(">")?;
            let mut t = open.pop().filter(|_| !open.is_empty()).ok_or(ODD)?;
            t.end = rest[..n].into();
            open.last_mut().ok_or(ODD)?.kids.push(t);
            i += n;
        } else {
            let t = tag(rest, 0).ok_or(ODD)?;
            let one = Node { open: rest[..t.end].into(), ..Node::default() };
            if t.empty { open.last_mut().ok_or(ODD)?.kids.push(one) } else { open.push(one) }
            i += t.end;
        }
    }
    if open.len() != 1 { return Err(ODD.into()) }
    Ok(open.pop().unwrap().kids)
}

/// 잘 짜인 조각 하나를 요소로
pub fn node(s: &str) -> Node {
    tree(s).ok().and_then(|t| t.into_iter().next()).unwrap_or_default()
}

/// 요소 하나가 놓인 곳
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub a: usize,
    pub b: usize,
    /// 바로 바깥 요소가 시작하는 자리
    pub home: usize,
    /// 자기를 품은 같은 이름의 요소
    pub inside: Option<usize>,
}

/// `at`의 길이가 `by`만큼 바뀐 뒤의 끝 자리. 뒤에서부터 고칠 때 쓰므로 `at`을 품은 것만 맞춘다.
pub fn stretch(l: &mut [Place], at: Place, by: isize) {
    for p in l.iter_mut().filter(|p| p.a <= at.a && p.b >= at.b) {
        p.b = p.b.wrapping_add_signed(by);
    }
}

/// 한꺼번에 바꿀 곳 [문단, 처음, 끝]을 뒤에 있는 것부터 준다.
pub fn hits(l: &Value) -> Res<Vec<[u32; 3]>> {
    let mut l: Vec<[u32; 3]> = serde_json::from_value(l.clone()).map_err(|_| ODD)?;
    l.sort_unstable_by(|a, b| b.cmp(a));
    // 겹친 곳을 두 번 바꾸면 글이 깨진다.
    if l.is_empty() || l.iter().any(|h| h[1] >= h[2]) || l.windows(2).any(|w| w[0][0] == w[1][0] && w[1][2] > w[0][1]) {
        return Err(ODD.into());
    }
    Ok(l)
}

/// 이름의 뒤쪽이 `name`인 요소를 문서 차례대로 모두 찾는다.
pub fn places(s: &str, name: &str) -> Res<Vec<Place>> {
    let mut o: Vec<Place> = vec![];
    // (시작한 자리, 찾는 것이면 그 번호)
    let mut open: Vec<(usize, Option<usize>)> = vec![];
    let (mut i, b) = (0, s.as_bytes());
    while let Some(at) = s[i..].find('<').map(|n| i + n) {
        let skip = |mark: &str| s[at..].find(mark).map(|n| at + n + mark.len()).ok_or(ODD);
        match b.get(at + 1) {
            Some(b'!') if s[at..].starts_with("<![CDATA[") => i = skip("]]>")?,
            Some(b'!') => i = skip("-->")?,
            Some(b'?') => i = skip("?>")?,
            Some(b'/') => {
                i = skip(">")?;
                if let (_, Some(n)) = open.pop().ok_or(ODD)? { o[n].b = i }
            }
            _ => {
                let t = tag(s, at).ok_or(ODD)?;
                let full = &s[at + 1..t.attrs.as_ptr() as usize - s.as_ptr() as usize];
                let hit = full.strip_suffix(name).is_some_and(|p| p.is_empty() || p.ends_with(':'));
                if hit { o.push(Place { a: at, b: t.end, home: open.last().map_or(0, |o| o.0), inside: open.iter().rev().find_map(|o| o.1) }) }
                if !t.empty { open.push((at, hit.then(|| o.len() - 1))) }
                i = t.end;
            }
        }
    }
    if open.is_empty() { Ok(o) } else { Err(ODD.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trees_write_back_the_same_text() {
        let s = "<?xml version='1.0'?>\r\n<w:p a=\"1>\"  b='2'><!-- <x> --><w:r><w:t>a &amp; b</w:t><w:tab /></w:r></w:p >";
        let (t, mut o) = (tree(s).unwrap(), String::new());
        t.iter().for_each(|n| n.write(&mut o));
        assert_eq!(o, s);
        let p = &t[2];
        assert_eq!((p.name(), p.pre().as_str(), p.a("b").as_deref(), p.a("c")), ("p", "w:", Some("2"), None));
        assert!(tree("<a><b></a>").is_err() && tree("<a>").is_err() && tree("</a>").is_err());
    }

    #[test]
    fn attributes_and_order() {
        assert_eq!(without_attr("<w:p w14:paraId=\"1\" w:x=\"2\" w14:textId='3'/>", "paraId"), "<w:p w:x=\"2\" w14:textId='3'/>");
        let mut n = node("<w:rPr/>");
        for k in ["sz", "b", "i"] { n.set(&["b", "i", "sz"], k, Some(node(&format!("<w:{k}/>")))) }
        n.set(&["b", "i", "sz"], "i", None);
        let mut o = String::new();
        n.write(&mut o);
        assert_eq!(o, "<w:rPr><w:b/><w:sz/></w:rPr>");
    }

    #[test]
    fn finds_nested_elements() {
        let s = "<d><p/><t><c><p>1<x><p>2</p></x></p></c></t><pPr/></d>";
        let l = places(s, "p").unwrap();
        assert_eq!(l.iter().map(|p| (&s[p.a..p.b], p.inside)).collect::<Vec<_>>(), [("<p/>", None), ("<p>1<x><p>2</p></x></p>", None), ("<p>2</p>", Some(1))]);
        assert_eq!((l[0].home, &s[l[1].home..l[1].home + 3]), (0, "<c>"));
    }
}
