//! 엔진이 쪽 문서로 내보내는 HTML을 나무로 읽는다. 브라우저용이 아니라 우리 엔진이 쓰는 모양만 안다.

use std::borrow::Cow;

#[derive(Clone)]
pub enum Node<'a> { Text(Cow<'a, str>), Tag(Tag<'a>) }

#[derive(Clone, Default)]
pub struct Tag<'a> {
    pub name: &'a str,
    attrs: &'a str,
    /// 가장 많이 묻는 두 속성은 읽을 때 찾아 둔다.
    class: &'a str,
    style: &'a str,
    pub kids: Vec<Node<'a>>,
    /// svg는 풀지 않고 통째로 둔다.
    pub raw: &'a str,
    /// 1이면 새 단에서, 2면 새 쪽에서 시작한다.
    pub turn: u8,
    /// 쪽을 나누고 남은 빈 문단. 자리를 차지하지 않는다.
    pub nil: bool,
    /// 앞 쪽에서 이어지는 문단. 첫 줄을 들이지 않는다.
    pub rest: bool,
    /// 문서에서 몇 번째 문단인지. 바뀐 곳을 보이거나 감춰도 같은 문단은 같은 번호다.
    pub no: u32,
}

pub fn plain(s: &str) -> Cow<'_, str> {
    if !s.contains('&') { return s.into() }
    let (mut o, mut s) = (String::with_capacity(s.len()), s);
    while let Some(i) = s.find('&') {
        o += &s[..i];
        s = &s[i..];
        let end = s.find(';').filter(|n| *n < 10);
        let c = end.and_then(|n| match &s[1..n] {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "nbsp" => Some('\u{a0}'),
            e => char::from_u32(match e.strip_prefix("#x") { Some(h) => u32::from_str_radix(h, 16).ok()?, None => e.strip_prefix('#')?.parse().ok()? }),
        });
        o.push(c.unwrap_or('&'));
        s = &s[c.and(end).map_or(1, |n| n + 1)..];
    }
    (o + s).into()
}

pub fn parse(mut s: &str) -> Vec<Node<'_>> {
    let mut open = vec![Tag::default()];
    while !s.is_empty() {
        let Some(body) = s.strip_prefix('<') else {
            let (text, rest) = s.split_at(s.find('<').unwrap_or(s.len()));
            open.last_mut().unwrap().kids.push(Node::Text(plain(text)));
            s = rest;
            continue;
        };
        // 따옴표 안의 >는 끝이 아니다.
        let mut quoted = false;
        let end = body.bytes().position(|b| { quoted ^= b == b'"'; b == b'>' && !quoted }).unwrap_or(body.len());
        let (body, rest) = (&body[..end], body.get(end + 1..).unwrap_or(""));
        let whole = s;
        s = rest;
        if let Some(name) = body.strip_prefix('/') {
            if let Some(i) = open.iter().skip(1).rposition(|t| t.name == name) {
                while open.len() > i + 1 {
                    let t = open.pop().unwrap();
                    open.last_mut().unwrap().kids.push(Node::Tag(t));
                }
            }
            continue;
        }
        let (name, attrs) = body.trim_end_matches('/').split_at(body.find([' ', '/']).unwrap_or(body.len()).min(body.trim_end_matches('/').len()));
        let mut t = Tag { name, ..Tag::of(attrs, vec![]) };
        if name == "svg" {
            let n = rest.find("</svg>").map_or(rest.len(), |n| n + 6);
            t.raw = &whole[..whole.len() - rest.len() + n];
            s = &rest[n..];
        } else if !matches!(name, "br" | "img" | "col") && !body.ends_with('/') {
            open.push(t);
            continue;
        }
        open.last_mut().unwrap().kids.push(Node::Tag(t));
    }
    while open.len() > 1 {
        let t = open.pop().unwrap();
        open.last_mut().unwrap().kids.push(Node::Tag(t));
    }
    open.pop().unwrap().kids
}

impl<'a> Tag<'a> {
    pub fn of(attrs: &'a str, kids: Vec<Node<'a>>) -> Tag<'a> {
        let mut t = Tag { attrs, kids, ..Tag::default() };
        (t.class, t.style) = (t.a("class").unwrap_or(""), t.a("style").unwrap_or(""));
        t
    }
    pub fn a(&self, name: &str) -> Option<&'a str> {
        let mut s = self.attrs;
        while let Some((k, v)) = s.split_once('"') {
            let (v, rest) = v.split_once('"')?;
            if k.trim_start().strip_suffix('=') == Some(name) { return Some(v) }
            s = rest;
        }
        None
    }
    /// 통째로 둔 svg의 여닫는 표시를 뺀 속
    pub fn inner(&self) -> &'a str {
        let s = self.raw.get(self.name.len() + self.attrs.len() + 2..).unwrap_or("");
        s.strip_suffix("</svg>").unwrap_or(s)
    }
    pub fn is(&self, class: &str) -> bool { self.class.split(' ').any(|c| c == class) }
    pub fn css(&self) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.style.split(';').filter_map(|d| d.split_once(':')).map(|(k, v)| (k.trim(), v.trim()))
    }
    /// 뒤에 적힌 것이 이긴다.
    pub fn get(&self, key: &str) -> Option<&'a str> { self.css().filter(|d| d.0 == key).last().map(|d| d.1) }
    pub fn px(&self, key: &str) -> Option<f32> { px(self.get(key)?) }
    /// 위, 오른쪽, 아래, 왼쪽
    /// 엔진이 내주는 그림 파일의 주소
    pub fn media(&self) -> Option<String> {
        let own = |s: &str| s.find("\"/m/").map(|i| s[i + 1..].split('"').next().unwrap_or("").replace("&amp;", "&"));
        own(self.attrs).or_else(|| own(self.raw)).or_else(|| self.tags().find_map(Tag::media))
    }
    pub fn four(&self, key: &str) -> [f32; 4] {
        let mut o = [0.0; 4];
        for (k, v) in self.css() {
            if k == key {
                let n: Vec<f32> = v.split(' ').map(|v| px(v).unwrap_or(0.0)).collect();
                let at = |i: usize| n.get(i).copied();
                let top = at(0).unwrap_or(0.0);
                let right = at(1).unwrap_or(top);
                o = [top, right, at(2).unwrap_or(top), at(3).unwrap_or(right)];
            } else if let Some(i) = k.strip_prefix(key).and_then(|k| ["-top", "-right", "-bottom", "-left"].iter().position(|s| *s == k)) {
                o[i] = px(v).unwrap_or(0.0);
            }
        }
        o
    }
    /// 남는 폭을 나눠 갖는 옆 여백: 오른쪽, 왼쪽
    pub fn auto(&self) -> [bool; 2] {
        let mut o = [false; 2];
        for (k, v) in self.css() {
            match k {
                "margin" => { let v: Vec<&str> = v.split(' ').collect(); let r = v.get(1).unwrap_or(&v[0]); o = [r, v.get(3).unwrap_or(r)].map(|v| *v == "auto") }
                "margin-right" => o[0] = v == "auto",
                "margin-left" => o[1] = v == "auto",
                _ => {}
            }
        }
        o
    }
    pub fn tags(&self) -> impl Iterator<Item = &Tag<'a>> { tags(&self.kids) }
    /// 보이는 것이 하나도 없다.
    pub fn blank(&self) -> bool {
        !matches!(self.name, "svg" | "img") && !self.is("im") && !self.is("pn") && !self.is("np") && !self.is("sn")
            && self.kids.iter().all(|k| match k { Node::Text(t) => t.trim().is_empty(), Node::Tag(t) => t.blank() })
    }
    /// `br.pb`나 `br.cb`에서 둘로 가른다. 뒤쪽을 돌려준다.
    fn split(&mut self) -> Option<Tag<'a>> {
        for i in 0..self.kids.len() {
            let Node::Tag(k) = &mut self.kids[i] else { continue };
            if k.is("im") { continue }
            let own = if k.name == "br" { if k.is("pb") { 2 } else { k.is("cb") as u8 } } else { 0 };
            let head = if own > 0 { None } else {
                let Some(h) = k.split() else { continue };
                Some(h)
            };
            let turn = head.as_ref().map_or(own, |h| h.turn);
            let mut kids: Vec<Node> = self.kids.drain(i + 1..).collect();
            match head { Some(h) => kids.insert(0, Node::Tag(h)), None => { self.kids.pop(); } }
            return Some(Tag { name: self.name, attrs: self.attrs, class: self.class, style: self.style, kids, rest: true, turn, no: self.no, ..Tag::default() });
        }
        None
    }
}

pub fn tags<'a, 'b>(n: &'b [Node<'a>]) -> impl Iterator<Item = &'b Tag<'a>> {
    n.iter().filter_map(|n| match n { Node::Tag(t) => Some(t), _ => None })
}

pub fn px(v: &str) -> Option<f32> { v.trim().trim_end_matches("px").parse().ok().filter(|n: &f32| n.is_finite()) }

/// 바뀐 곳을 모두 반영한 글로 만들고, 쪽 나누기 표시에서 문단을 가른다. 지금 앱의 `settle`과 `breaks`가 하는 일이다.
/// `cell`이면 표 칸 안이라 쪽을 나누지 않는다. `marks`이면 바뀐 곳을 그대로 남긴다.
pub fn settle(kids: &mut Vec<Node>, cell: bool, marks: bool) {
    if !marks { kids.retain(|n| !matches!(n, Node::Tag(t) if t.is("rv") && (t.name == "del" || t.name == "tr" && t.is("del")) || t.is("pm") || t.is("cr"))) }
    // shortcut: 지운 줄에서 시작한 세로 병합은 다음 줄로 넘기지 않는다. 그런 문서가 나오면 rowspan을 옮긴다.
    let mut i = 0;
    while i < kids.len() {
        let Node::Tag(t) = &mut kids[i] else { i += 1; continue };
        if let Some(f) = t.a("data-f").filter(|_| t.is("bu") && !marks) { t.kids = vec![Node::Text(plain(f))] }
        let had = !t.kids.is_empty();
        if t.is("p") && t.is("break") && !cell { t.turn = 2 }
        // 한글의 단 나누기. 쪽 나누기는 `page.rs`가 먼저 갈라 두었다.
        if t.name == "div" && t.is("break") && !t.is("p") { t.turn = 1 }
        let cell = cell || t.name == "td" || t.is("im");
        settle(&mut t.kids, cell, marks);
        // 글이 다 지워진 문단도 한 줄을 차지한다.
        if had && t.kids.is_empty() && t.is("p") { t.kids.push(Node::Tag(Tag { name: "br", ..Tag::default() })) }
        if t.is("p") && (marks || !t.is("gone")) {
            if let Some(rest) = (!cell).then(|| t.split()).flatten() {
                t.nil = t.blank();
                if rest.blank() {
                    match kids[i + 1..].iter_mut().find_map(|n| match n { Node::Tag(t) => Some(t), _ => None }) { Some(n) => n.turn = n.turn.max(rest.turn), None => kids.push(Node::Tag(rest)) }
                } else { kids.insert(i + 1, Node::Tag(rest)) }
            }
        } else if t.is("gone") {
            // 문단 끝을 지웠으므로 다음 문단과 잇는다.
            let mut mine: Vec<Node> = std::mem::take(&mut t.kids);
            mine.retain(|n| !matches!(n, Node::Tag(t) if t.is("bu") || t.name == "br"));
            if let Some(Node::Tag(next)) = kids.get_mut(i + 1).filter(|n| matches!(n, Node::Tag(t) if t.is("p"))) {
                let at = matches!(next.kids.first(), Some(Node::Tag(t)) if t.is("bu")) as usize;
                next.kids.splice(at..at, mine);
                kids.remove(i);
                continue;
            }
            let Node::Tag(t) = &mut kids[i] else { unreachable!() };
            t.kids = mine;
            if t.blank() { kids.remove(i); continue }
        }
        i += 1;
    }
}

/// 문단에 차례대로 번호를 매긴다.
pub fn count(kids: &mut [Node], n: &mut u32) {
    for k in kids { if let Node::Tag(t) = k { if t.is("p") { *n += 1; t.no = *n } count(&mut t.kids, n) } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(n: &[Node]) -> String { n.iter().map(|n| match n { Node::Text(t) => t.to_string(), Node::Tag(t) => format!("<{}>", text(&t.kids)) }).collect() }

    #[test]
    fn reads_what_the_engine_writes() {
        let n = parse("<div class=\"p a\" style=\"margin:1px 2px;margin-left:3px\">가 &amp; &#45;<br class=\"pb\"><span title=\"1>0\">나</span></div><svg viewBox=\"0 0 1 1\"><g><path/></g></svg><td/>");
        let Node::Tag(p) = &n[0] else { panic!() };
        assert_eq!((text(&n).as_str(), p.is("a"), p.four("margin")), ("<가 & -<><나>><><>", true, [1.0, 2.0, 1.0, 3.0]));
        assert!(tags(&n).nth(1).unwrap().raw.ends_with("</g></svg>"));
    }

    #[test]
    fn accepts_changes_and_splits_pages() {
        let mut n = parse("<div class=\"p\">가<del class=\"rv del\">나</del><ins class=\"rv ins\">다</ins></div><div class=\"p gone\"><span class=\"bu\">2.</span>라</div><div class=\"p\"><span class=\"bu\" data-f=\"2.\">3.</span>마<span><br class=\"pb\">바</span></div><div class=\"p\"><br class=\"pb\"></div><div class=\"p\">사</div>");
        let mut kept = parse("<div class=\"p gone\">가<del class=\"rv del\">나</del><br class=\"pb\">다</div>");
        count(&mut kept, &mut 4);
        settle(&mut kept, false, true);
        assert_eq!((text(&kept).as_str(), tags(&kept).map(|t| t.no).collect::<Vec<_>>()), ("<가<나>><다>", vec![5, 5]));
        settle(&mut n, false, false);
        assert_eq!(text(&n), "<가<다>><<2.>라마<>><<바>><><사>");
        let flags: Vec<_> = tags(&n).map(|t| (t.turn, t.nil)).collect();
        assert_eq!(flags, [(0, false), (0, false), (2, false), (0, true), (2, false)]);
    }
}
