//! Markdown을 `page.rs`가 아는 HTML로 바꾼다. 문서에서 온 글자는 모두 `esc`를 거치고, 태그는 여기서 만든 것만 나온다.
// shortcut: 참조 링크([글][이름]), 각주, HTML 태그는 적힌 그대로 보인다. 자주 쓰이면 여기에 더한다.

use std::collections::HashMap;

/// 글이 놓이는 폭과 글자 크기
pub const WIDE: f32 = 756.0;
const EM: f32 = 15.5;
const DEEP: usize = 12;
const BODY: &str = "font-family:Pretendard;color:#1a1f28;";
const MONO: &str = "font-family:Cascadia Mono,Consolas,D2Coding,Menlo,DejaVu Sans Mono;";

/// 그림의 주소를 받아 보여 줘도 되면 (주소, 폭, 높이)를 준다.
type Pic<'a> = &'a dyn Fn(&str) -> Option<(String, f32, f32)>;

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() { match c { '&' => o += "&amp;", '<' => o += "&lt;", '>' => o += "&gt;", '"' => o += "&quot;", c => o.push(c) } }
    o
}

struct Md<'a> { o: String, ids: HashMap<String, usize>, pic: Pic<'a>, /** 다음 문단 앞에 놓을 목록의 표시 */ mark: Option<String> }

/// 지금 놓이는 자리
#[derive(Clone, Copy)]
struct At { /** 목록을 들인 만큼 */ left: f32, /** 인용을 들인 만큼 */ bar: f32, deep: usize, tight: bool }

/// 밑줄 친 줄의 폭: 빈칸이 아닌 첫 글자까지
fn lead(l: &str) -> usize { l.len() - l.trim_start_matches(' ').len() }
/// 네 칸 넘게 들이지 않은 줄의 알맹이
fn near(l: &str) -> Option<&str> { let n = lead(l); (n < 4).then(|| &l[n..]) }

fn fence(l: &str) -> Option<(u8, usize)> {
    let t = near(l)?;
    let c = *t.as_bytes().first()?;
    let n = t.bytes().take_while(|b| *b == c).count();
    ((c == b'`' || c == b'~') && n >= 3 && !(c == b'`' && t[n..].contains('`'))).then_some((c, n))
}
fn rule(l: &str) -> bool {
    let Some(t) = near(l) else { return false };
    let c = t.chars().next().unwrap_or(' ');
    matches!(c, '-' | '*' | '_') && t.chars().all(|k| k == c || k.is_whitespace()) && t.chars().filter(|k| *k == c).count() >= 3
}
fn head(l: &str) -> Option<(usize, &str)> {
    let t = near(l)?;
    let n = t.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&n) && t[n..].chars().next().is_none_or(char::is_whitespace)).then(|| (n, t[n..].trim()))
}
fn quote(l: &str) -> Option<&str> { let t = near(l)?.strip_prefix('>')?; Some(t.strip_prefix(' ').unwrap_or(t)) }
/// 목록의 줄: (표시의 끝 글자, 번호, 글이 시작하는 칸)
fn item(l: &str) -> Option<(u8, Option<u32>, usize)> {
    let t = near(l)?;
    let b = t.as_bytes();
    let n = b.iter().take_while(|b| b.is_ascii_digit()).count();
    let (kind, no, end) = match b.get(n)? { k @ (b'-' | b'*' | b'+') if n == 0 => (*k, None, 1), k @ (b'.' | b')') if (1..10).contains(&n) => (*k, t[..n].parse().ok(), n + 1), _ => return None };
    let gap = lead(&t[end..]);
    if end < t.len() && gap == 0 { return None }
    Some((kind, no, lead(l) + end + if t[end..].trim().is_empty() || gap > 4 { gap.min(1) } else { gap }))
}
/// 문단을 끊고 새로 시작하는 줄인가
fn starts(l: &str) -> bool { fence(l).is_some() || head(l).is_some() || rule(l) || quote(l).is_some() || item(l).is_some_and(|i| i.1.is_none_or(|n| n == 1) && l.len() > i.2) }
/// 표의 머리글과 내용을 나누는 줄이면 칸마다의 맞춤
fn ruler(l: &str) -> Option<Vec<&'static str>> {
    if !l.contains('-') { return None }
    cells(l).iter().map(|c| { let t = c.trim_matches(':'); (!t.is_empty() && t.bytes().all(|b| b == b'-')).then(|| match (c.starts_with(':'), c.ends_with(':')) { (true, true) => "center", (_, true) => "right", _ => "left" }) }).collect()
}
fn cells(l: &str) -> Vec<String> {
    let t = l.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let (mut out, mut c, mut slash) = (vec![], String::new(), false);
    for k in t.chars() {
        if k == '|' && !slash { out.push(std::mem::take(&mut c)) } else { if k == '|' { c.pop(); } c.push(k) }
        slash = k == '\\' && !slash;
    }
    if !c.trim().is_empty() { out.push(c) }
    out.into_iter().map(|c| c.trim().to_string()).collect()
}
/// 제목을 주소에 쓰는 모양으로. GitHub와 같은 규칙이라 문서 안의 차례 링크가 맞는다.
fn slug(s: &str) -> String { s.to_lowercase().chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).collect::<String>().trim().replace(' ', "-") }

/// 여는 표시 뒤에서 닫는 표시를 찾는다. 코드와 벗어난 글자는 건너뛴다.
fn close(s: &str, mark: &str) -> Option<usize> {
    let (b, mut i, mut prev) = (s.as_bytes(), 0, b' ');
    if s.chars().next().is_none_or(char::is_whitespace) { return None }
    while i < b.len().min(2000) {
        if b[i] == b'\\' { prev = b'\\'; i += 2; continue }
        if b[i] == b'`' {
            let n = s[i..].bytes().take_while(|b| *b == b'`').count();
            i += s[i + n..].find(&s[i..i + n]).map_or(n, |k| k + n * 2);
            prev = b'`';
            continue;
        }
        if i > 0 && b[i..].starts_with(mark.as_bytes()) && !prev.is_ascii_whitespace() {
            let n = s[i..].bytes().take_while(|c| *c == mark.as_bytes()[0]).count();
            // 더 긴 표시는 안쪽 것과 바깥 것이 함께 닫히는 곳이다.
            if n == mark.len() || n == 3 { return Some(i + n - mark.len()) }
            i += n;
            continue;
        }
        prev = b[i];
        i += 1;
    }
    None
}

impl Md<'_> {
    fn link(&self, to: &str, html: &str) -> String {
        let scheme = to.split_once(':').is_some_and(|(a, _)| !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
        let ok = ["http:", "https:", "mailto:"].iter().any(|s| to.to_ascii_lowercase().starts_with(s)) || !scheme && !to.starts_with(['/', '\\']);
        if ok { format!("<a href=\"{}\" style=\"color:#1a56b8\">{html}</a>", esc(to)) } else { html.into() }
    }

    fn inline(&self, s: &str, deep: usize) -> String {
        let mut o = String::new();
        let mut i = 0;
        while let Some(c) = s[i..].chars().next() {
            let rest = &s[i..];
            let next = rest[c.len_utf8()..].chars().next();
            let before = s[..i].chars().next_back();
            let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
            let took = match c {
                '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => { o += &esc(&rest[1..2]); 2 }
                '\x01' => { o += "<br>"; 1 }
                '\n' => { o.push(' '); 1 }
                '`' => {
                    let n = rest.bytes().take_while(|b| *b == b'`').count();
                    let mark = &rest[..n];
                    let end = rest[n..].match_indices(mark).map(|m| m.0).find(|k| { let e = &rest[n + k + n..]; !e.starts_with('`') && !rest[..n + k].ends_with('`') });
                    match end { Some(k) => {
                        let t = rest[n..n + k].replace('\n', " ");
                        let t = t.strip_prefix(' ').and_then(|t| t.strip_suffix(' ')).filter(|t| !t.trim().is_empty()).unwrap_or(&t);
                        o += &format!("<span style=\"{MONO}font-size:0.9em;background:#eff0f3\">\u{2006}{}\u{2006}</span>", esc(t));
                        n * 2 + k
                    } None => { o += mark; n } }
                }
                '<' => {
                    let end = rest.find('>').unwrap_or(0);
                    let t = rest.get(1..end).unwrap_or("");
                    if matches!(t.to_ascii_lowercase().as_str(), "br" | "br/" | "br /") { o += "<br>"; end + 1 }
                    else if ["http://", "https://", "mailto:"].iter().any(|p| t.starts_with(p)) && !t.contains(char::is_whitespace) { o += &self.link(t, &esc(t)); end + 1 }
                    else { o += "&lt;"; 1 }
                }
                '&' => {
                    let end = rest.find(';').filter(|e| *e < 9).unwrap_or(0);
                    let t = rest.get(1..end).unwrap_or("");
                    let known = match t { "nbsp" => Some("\u{a0}"), "copy" => Some("©"), "middot" => Some("·"), "amp" | "lt" | "gt" | "quot" => Some(""), t if t.len() > 1 && t.starts_with('#') && t[1..].bytes().all(|b| b.is_ascii_digit()) => Some(""), _ => None };
                    match known { Some("") => { o += &rest[..=end]; end + 1 } Some(k) => { o += k; end + 1 } None => { o += "&amp;"; 1 } }
                }
                '!' | '[' if deep < DEEP => match address(&rest[(c == '!') as usize..]) {
                    Some((label, to, n)) if c == '[' => { let t = self.inline(label, deep + 1); o += &self.link(to, if t.is_empty() { to } else { &t }); n }
                    Some((label, to, n)) => {
                        match (self.pic)(to) {
                            Some((at, w, h)) => { let k = (WIDE / w).min(1.0); o += &format!("<span class=\"im\" style=\"width:{}px;height:{}px\"><img src=\"{}\"></span>", w * k, h * k, esc(&at)) }
                            None => o += &self.link(to, &esc(&format!("[그림: {}]", if label.is_empty() { to } else { label }))),
                        }
                        n + 1
                    }
                    None => { o.push(c); 1 }
                },
                'h' if (rest.starts_with("http://") || rest.starts_with("https://")) && !word(before) => {
                    let n = rest.find(|c: char| c.is_whitespace() || !c.is_ascii() || matches!(c, '<' | '>' | '"' | '\'' | '`')).unwrap_or(rest.len());
                    let u = rest[..n].trim_end_matches(|c| ".,;:!?*_~)]".contains(c));
                    o += &self.link(u, &esc(u));
                    u.len()
                }
                '*' | '_' | '~' if deep < DEEP => {
                    let n = rest.bytes().take_while(|b| *b == c as u8).count();
                    let mark = &rest[..n];
                    let css = match (c, n) { ('~', 2) => "text-decoration:line-through", ('~', _) => "", (_, 1) => "font-style:italic", (_, 2) => "font-weight:700", (_, 3) => "font-weight:700;font-style:italic", _ => "" };
                    let end = if css.is_empty() || c == '_' && word(before) { None } else { close(&rest[n..], mark).filter(|k| c != '_' || !word(rest[n + k + n..].chars().next())) };
                    match end { Some(k) => { o += &format!("<span style=\"{css}\">{}</span>", self.inline(&rest[n..n + k], deep + 1)); n * 2 + k } None => { o += mark; n } }
                }
                c => { match c { '>' => o += "&gt;", '"' => o += "&quot;", c => o.push(c) } c.len_utf8() }
            };
            i += took;
        }
        o
    }

    /// 문단 하나. 목록의 첫 문단이면 앞에 표시를 단다.
    fn p(&mut self, at: At, css: &str, attrs: &str, html: &str, gap: f32) {
        let mark = self.mark.take();
        let (bar, pad) = if at.bar > 0.0 { (format!("margin-left:{}px;border-left:3px solid #d5d9df;", at.bar - 16.0), 16.0) } else { (String::new(), 0.0) };
        let dim = if at.bar > 0.0 { "color:#4b5462;" } else { "" };
        let (below, inside) = if at.bar > 0.0 { (0.0, gap) } else { (gap, 0.0) };
        let (hang, sign) = mark.map_or(Default::default(), |m| ("text-indent:-26px;", format!("<span class=\"bu\" style=\"min-width:26px\">{m}</span>")));
        self.o += &format!("<div class=\"p\"{attrs} style=\"{BODY}font-size:{EM}px;line-height:1.75;margin:0px 0px {below}px 0px;{bar}padding:0px 0px {inside}px {}px;{dim}{hang}{css}\">{sign}{html}</div>", pad + at.left);
    }

    fn heading(&mut self, at: At, n: usize, s: &str) {
        let html = self.inline(s, 0);
        // 태그를 뺀 글로 이름을 짓는다.
        let (mut t, mut tag) = (String::new(), false);
        for c in html.chars() { match c { '<' => tag = true, '>' => tag = false, c if !tag => t.push(c), _ => {} } }
        let id = slug(&t);
        let k = self.ids.entry(id.clone()).or_insert(0);
        let id = if *k > 0 { format!("{id}-{k}") } else { id };
        *k += 1;
        let size = EM * [1.85, 1.42, 1.18, 1.0, 1.0, 1.0][n - 1];
        let top = if self.o.is_empty() { 0.0 } else { size * 1.5 };
        let line = if n == 2 { format!("padding-bottom:{}px;border-bottom:1px solid #d5d9df;", size * 0.3) } else { String::new() };
        self.p(at, &format!("font-size:{size}px;font-weight:700;line-height:1.35;margin-top:{top}px;margin-bottom:{}px;break-after:avoid;{line}", size * 0.5), &format!(" data-id=\"{}\" data-h=\"{n}\"", esc(&id)), &html, 0.0);
    }

    fn code(&mut self, at: At, text: &str) {
        if self.mark.is_some() { self.p(at, "", "", "", 0.0) }
        let html = esc(text).replace('\t', "    ").replace('\n', "<br>");
        self.o += &format!("<div class=\"p\" style=\"{BODY}{MONO}font-size:{}px;line-height:1.6;background:#eff0f3;margin:0px 0px {}px {}px;padding:12px 16px 12px 16px\">{html}</div>", EM * 0.9, EM * 0.95, at.left + at.bar);
    }

    fn table(&mut self, at: At, rows: &[Vec<String>], sides: &[&str]) {
        if self.mark.is_some() { self.p(at, "", "", "", 0.0) }
        let room = WIDE - at.left - at.bar;
        let html: Vec<Vec<String>> = rows.iter().map(|r| r.iter().take(sides.len()).map(|c| self.inline(c, 0)).collect()).collect();
        // 글자 수로 폭을 어림잡는다. 넘치면 좁은 칸은 두고 넓은 칸을 줄인다.
        let guess = |c: &String| c.chars().map(|c| if c > '\u{1100}' { EM * 0.92 } else { EM * 0.6 }).sum::<f32>() + 27.0;
        let mut w: Vec<f32> = (0..sides.len()).map(|i| rows.iter().filter_map(|r| r.get(i)).map(guess).fold(40.0, f32::max)).collect();
        let mut cap = room;
        for _ in 0..20 { if w.iter().map(|w| w.min(cap)).sum::<f32>() > room { cap *= 0.85 } }
        for w in &mut w { *w = w.min(cap) }
        self.o += &format!("<table style=\"margin:0px 0px {}px {}px\"><colgroup>", EM * 0.95, at.left + at.bar);
        for w in &w { self.o += &format!("<col style=\"width:{w}px\">") }
        self.o += "</colgroup>";
        for (n, r) in html.iter().enumerate() {
            self.o += if n == 0 { "<thead><tr>" } else { "<tr>" };
            for (i, side) in sides.iter().enumerate() {
                let edge = ["top", "right", "bottom", "left"].map(|s| format!("border-{s}:1px solid #d5d9df;")).concat();
                let head = if n == 0 { ("background:#eff0f3;", "font-weight:700;") } else { ("", "") };
                self.o += &format!("<td style=\"{edge}{}padding:6px 12px 6px 12px\"><div class=\"p\" style=\"{BODY}font-size:{EM}px;line-height:1.6;margin:0px;text-align:{side};{}\">{}</div></td>", head.0, head.1, r.get(i).map_or("", |s| s));
            }
            self.o += if n == 0 { "</tr></thead>" } else { "</tr>" };
        }
        self.o += "</table>";
    }

    fn blocks(&mut self, lines: &[String], at: At) {
        let gap = if at.tight { 3.0 } else { EM * 0.95 };
        let mut i = 0;
        while i < lines.len() {
            let l = &lines[i];
            if l.trim().is_empty() { i += 1 }
            else if let Some((c, n)) = fence(l) {
                let from = i + 1;
                let end = (from..lines.len()).find(|k| { let t = lines[*k].trim(); t.len() >= n && t.bytes().all(|b| b == c) }).unwrap_or(lines.len());
                self.code(at, &lines[from..end].join("\n"));
                i = end + 1;
            }
            else if lead(l) >= 4 {
                let end = (i..lines.len()).find(|k| lead(&lines[*k]) < 4 && !lines[*k].trim().is_empty()).unwrap_or(lines.len());
                self.code(at, lines[i..end].iter().map(|t| t.get(4..).unwrap_or("")).collect::<Vec<_>>().join("\n").trim_end());
                i = end;
            }
            else if let Some((n, t)) = head(l) {
                let cut = t.trim_end_matches('#');
                self.heading(at, n, if cut.is_empty() || cut.ends_with(' ') { cut.trim() } else { t });
                i += 1;
            }
            else if rule(l) { self.p(at, "font-size:1px;line-height:1px;border-top:1px solid #d5d9df;margin-top:28px;margin-bottom:28px;", "", "", 0.0); i += 1 }
            else if quote(l).is_some() && at.deep < DEEP {
                if self.mark.is_some() { self.p(at, "", "", "", 0.0) }
                let mut body = vec![];
                while i < lines.len() && (quote(&lines[i]).is_some() || !lines[i].trim().is_empty() && !starts(&lines[i])) { body.push(quote(&lines[i]).unwrap_or(&lines[i]).to_string()); i += 1 }
                self.blocks(&body, At { bar: at.bar + 18.0 + at.left, left: 0.0, deep: at.deep + 1, tight: false });
                // 왼쪽 줄이 글에서 끝나도록 마지막 문단의 아래 틈은 줄 밖에 둔다.
                if at.bar == 0.0 {
                    if let Some(k) = self.o.rfind("<div class=\"p\"") {
                        let last = self.o.split_off(k);
                        self.o += &last.replacen("margin:0px 0px 0px 0px;", &format!("margin:0px 0px {gap}px 0px;"), 1).replacen(&format!("padding:0px 0px {gap}px"), "padding:0px 0px 0px", 1);
                    }
                }
            }
            else if let Some((kind, ..)) = item(l).filter(|_| at.deep < DEEP) { i = self.items(lines, i, kind, at) }
            else if let Some(sides) = lines.get(i + 1).filter(|_| l.contains('|')).and_then(|n| ruler(n)).filter(|s| s.len() == cells(l).len()) {
                let mut rows = vec![cells(l)];
                i += 2;
                while i < lines.len() && !lines[i].trim().is_empty() && lines[i].contains('|') { rows.push(cells(&lines[i])); i += 1 }
                self.table(at, &rows, &sides);
            }
            else {
                let (mut text, mut under) = (String::new(), None);
                let from = i;
                while i < lines.len() && !lines[i].trim().is_empty() && (i == from || !starts(&lines[i]) || near(&lines[i]).is_some_and(|t| t.trim_end().bytes().all(|b| b == b'-'))) {
                    let t = near(&lines[i]).unwrap_or("").trim_end();
                    if i > from && !t.is_empty() && (t.bytes().all(|b| b == b'=') || t.bytes().all(|b| b == b'-')) { under = Some(if t.starts_with('=') { 1 } else { 2 }); i += 1; break }
                    // 줄 끝의 빈칸 두 개나 \는 줄바꿈이다.
                    let hard = lines[i].ends_with("  ") || lines[i].ends_with('\\');
                    text += lines[i].trim().trim_end_matches(if hard { '\\' } else { '\0' });
                    text.push(if hard { '\x01' } else { '\n' });
                    i += 1;
                }
                let text = text.trim_end_matches(['\n', '\x01']);
                match under { Some(n) => self.heading(at, n, text), None => { let html = self.inline(text, 0); self.p(at, "", "", &html, gap) } }
            }
        }
    }

    /// 목록 하나. 다음 줄을 돌려준다.
    fn items(&mut self, lines: &[String], mut i: usize, kind: u8, at: At) -> usize {
        let (mut list, mut loose): (Vec<Vec<String>>, bool) = (vec![], false);
        let first = item(&lines[i]).and_then(|k| k.1);
        while let Some((k, _, pad)) = lines.get(i).filter(|l| !rule(l)).and_then(|l| item(l)) {
            if k != kind { break }
            let mut body = vec![lines[i].get(pad..).unwrap_or("").to_string()];
            i += 1;
            while i < lines.len() {
                let (t, n) = (&lines[i], lead(&lines[i]));
                if t.trim().is_empty() {
                    while i < lines.len() && lines[i].trim().is_empty() { i += 1 }
                    let deeper = lines.get(i).is_some_and(|l| lead(l) >= 2);
                    if deeper || lines.get(i).and_then(|l| item(l)).is_some_and(|k| k.0 == kind) { loose = true }
                    if !deeper { break }
                    body.push(String::new());
                } else if n >= pad.min(2) { body.push(t[n.min(pad)..].to_string()); i += 1 }
                else if starts(t) || item(t).is_some() { break }
                else { body.push(t.clone()); i += 1 }
            }
            list.push(body);
        }
        let dots = ["•", "◦", "▪"];
        for (n, mut b) in list.into_iter().enumerate() {
            let sign = first.map_or_else(|| dots[at.deep.min(2)].to_string(), |f| format!("{}{}", f as usize + n, kind as char));
            let task = [("[ ] ", "☐"), ("[x] ", "☑"), ("[X] ", "☑")].iter().find(|t| b[0].starts_with(t.0));
            if task.is_some() { b[0].drain(..4); }
            self.mark = Some(task.map_or(sign, |t| t.1.into()));
            self.blocks(&b, At { left: at.left + 26.0, deep: at.deep + 1, tight: !loose, ..at });
            // 글이 없는 항목도 표시는 보인다.
            if self.mark.is_some() { self.p(At { left: at.left + 26.0, ..at }, "", "", "", 3.0) }
        }
        // 빈 줄 없이 이어진 목록도 다음 문단과는 떨어진다.
        if at.deep == 0 && !loose { self.o += &format!("<div class=\"p\" style=\"font-size:1px;line-height:{}px;margin:0px\"></div>", EM * 0.7) }
        i
    }
}

/// `[글](주소 "설명")`: (글, 주소, 길이)
fn address(s: &str) -> Option<(&str, &str, usize)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'[') { return None }
    let (mut deep, mut i) = (0, 0);
    let end = loop {
        match b.get(i).filter(|_| i < 800)? { b'\\' => i += 1, b'[' => deep += 1, b']' => { deep -= 1; if deep == 0 { break i } } _ => {} }
        i += 1;
    };
    let r = s.get(end + 1..)?.strip_prefix('(')?;
    let t = r.trim_start();
    let skip = r.len() - t.len();
    let (to, n) = if let Some(u) = t.strip_prefix('<') { let e = u.find(['>', '\n']).filter(|e| u.as_bytes()[*e] == b'>')?; (&u[..e], e + 2) } else {
        let mut deep = 0;
        let e = t.char_indices().find(|(_, c)| { match c { '(' => deep += 1, ')' => deep -= 1, _ => {} } deep < 0 || c.is_whitespace() })?.0;
        (&t[..e], e)
    };
    let mut rest = t[n..].trim_start();
    if let Some(q) = rest.chars().next().filter(|q| matches!(q, '"' | '\'')) { rest = rest[1..].split_once(q)?.1.trim_start() }
    let _ = skip;
    rest.starts_with(')').then(|| (&s[1..end], to, s.len() - rest.len() + 1))
}

pub fn html(src: &str, pic: Pic) -> String {
    let mut lines: Vec<String> = src.replace(['\0', '\x01'], "").split('\n').map(|l| { let l = l.trim_end_matches('\r'); let n = l.len() - l.trim_start_matches([' ', '\t']).len(); l[..n].replace('\t', "    ") + &l[n..] }).collect();
    let mut m = Md { o: String::new(), ids: HashMap::new(), pic, mark: None };
    let at = At { left: 0.0, bar: 0.0, deep: 0, tight: false };
    // 맨 앞의 --- 사이는 문서 정보다.
    if lines[0].trim_end() == "---" {
        if let Some(e) = lines.iter().take(200).skip(1).position(|l| l.trim_end() == "---").filter(|e| *e > 0) {
            let head: Vec<String> = lines.drain(..e + 2).collect();
            m.code(at, &head[1..e + 1].join("\n"));
        }
    }
    m.blocks(&lines, at);
    if m.o.is_empty() { m.p(at, "color:#4b5462;", "", "빈 파일입니다.", 0.0) }
    m.o
}

#[cfg(test)]
mod tests {
    /// 꾸밈을 뺀 뼈대만 본다.
    fn bare(src: &str) -> String {
        let h = super::html(src, &|u| (u == "a.png").then(|| ("/m/1/a.png".into(), 1512.0, 100.0)));
        let (mut o, mut s) = (String::new(), h.as_str());
        while let Some((a, b)) = s.split_once(" style=\"") {
            let (css, rest) = b.split_once('"').unwrap();
            o += a;
            for (k, v) in [("font-weight:700", "굵게"), ("font-style:italic", "기울임"), ("line-through", "지움"), ("text-indent", "목록"), ("border-left:3px", "인용"), ("width:756px", "반")] { if css.contains(k) { o += &format!(" {v}") } }
            s = rest;
        }
        (o + s).replace("</div>", "\n").replace("<div class=\"p\"", "<p")
    }

    #[test]
    fn text_marks_and_links() {
        assert_eq!(bare("**굵은** *글* ~~끝~~ a_b_c **`x*`**"), "<p><span 굵게>굵은</span> <span 기울임>글</span> <span 지움>끝</span> a_b_c <span 굵게><span>\u{2006}x*\u{2006}</span></span>\n");
        assert_eq!(bare("[가](https://a.b/c_(d) \"설명\") <script> https://x.y/z."), "<p><a href=\"https://a.b/c_(d)\">가</a> &lt;script&gt; <a href=\"https://x.y/z\">https://x.y/z</a>.\n");
        assert_eq!(bare("[나쁨](javascript:alert) ![그림](a.png) ![없음](http://x/y.png)"), "<p>나쁨 <span class=\"im\" 반><img src=\"/m/1/a.png\"></span> <a href=\"http://x/y.png\">[그림: 없음]</a>\n");
        assert_eq!(bare("***둘*** 1 * 2 * 3 \\*그대로\\* &copy; 줄  \n바꿈"), "<p><span 굵게 기울임>둘</span> 1 * 2 * 3 *그대로* © 줄<br>바꿈\n");
    }

    #[test]
    fn blocks_and_lists() {
        assert_eq!(bare("# 제목\n## 제목\n아래\n---"), "<p data-id=\"제목\" data-h=\"1\" 굵게>제목\n<p data-id=\"제목-1\" data-h=\"2\" 굵게>제목\n<p data-id=\"아래\" data-h=\"2\" 굵게>아래\n");
        let l = bare("3. 하나\n4. 둘\n   - [x] 안\n\n> 말\n이어짐\n\n```c\na<b\n```");
        let want = ["min-width", "<p 목록><span class=\"bu\">3.</span>하나", "<p 목록><span class=\"bu\">4.</span>둘", "<p 목록><span class=\"bu\">☑</span>안", "<p 인용>말 이어짐", "<p>a&lt;b"];
        assert!(want[1..].iter().all(|w| l.contains(w)), "{l}");
        assert!(super::html("|가|나|\n|:-:|--|\n|1|2 \\| 3|\n끝", &|_| None).matches("<td").count() == 4);
        assert!(bare("---\na: 1\n---\n글").starts_with("<p>a: 1\n<p>글"));
    }

    #[test]
    fn odd_input_ends() {
        for s in ["*".repeat(9000), "[".repeat(9000), "> ".repeat(3000), "- ".repeat(3000), "`".repeat(999), "가".into(), "|".into(), "\\".into(), "![".into(), "- \n-\n1.\n".into(), "`가".repeat(3000)] { super::html(&s, &|_| None); }
    }
}
