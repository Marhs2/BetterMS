//! 행과 열을 넣고 빼기. 그 자리를 가리키던 것(수식, 이름, 합친 칸, 조건부 서식, 표, 차트, 메모, 그림)을 함께 옮긴다.

use super::look::kids;
use super::*;

/// 어느 줄에서 몇 줄을 넣거나 빼는지. 0부터 센다.
#[derive(Clone)]
pub(super) struct Move {
    /// 0이면 행, 1이면 열
    axis: usize,
    pub(super) at: u32,
    pub(super) n: u32,
    pub(super) del: bool,
    /// 뺄 묶음마다 (첫 줄, 끝 줄 다음, 그 앞에서 뺀 수). 차례대로 있고 겹치지 않는다.
    cut: Vec<(u32, u32, u32)>,
    /// 줄이 아니라 시트의 이름을 바꾸거나 시트를 없앤 것
    sheet: Option<Other>,
}
/// 시트에 생긴 일
#[derive(Clone)]
pub(super) enum Other {
    Named(String),
    /// 앞과 뒤의 시트. 여러 시트에 걸친 자리(`1월:3월!A1`)의 끝이 사라지면 이웃으로 줄어든다.
    Gone(Option<String>, Option<String>),
}

impl Move {
    pub(super) fn sheet(to: Other) -> Move { Move { axis: 0, at: MAX_ROW, n: 0, del: matches!(to, Other::Gone(..)), cut: vec![], sheet: Some(to) } }
    /// `runs`: [첫 줄, 줄 수]들. 넣는 것은 한 곳뿐이다.
    pub(super) fn new(axis: usize, del: bool, mut runs: Vec<[u32; 2]>) -> Option<Move> {
        runs.sort_unstable();
        let (mut gone, mut cut) = (0, vec![]);
        for [a, n] in &runs {
            if *n == 0 || a.checked_add(*n)? > [MAX_ROW, MAX_COL][axis] || cut.last().is_some_and(|c: &(u32, u32, u32)| c.1 > *a) {
                return None;
            }
            cut.push((*a, a + n, gone));
            gone += n;
        }
        let [at, n] = *runs.first()?;
        (del || runs.len() == 1 && n <= 10_000).then_some(Move { axis, at, n, del, cut, sheet: None })
    }
    /// 고친 뒤 고를 자리
    pub(super) fn area(&self) -> [u32; 4] {
        let end = if self.del { self.at } else { self.at + self.n - 1 };
        if self.axis == 0 { [self.at, 0, end, MAX_COL - 1] } else { [0, self.at, MAX_ROW - 1, end] }
    }
    /// 화면에 알릴 것: [축, 뺐는지, 묶음들]
    pub(super) fn said(&self) -> Value {
        json!([self.axis, self.del, self.cut.iter().map(|c| [c.0, c.1 - c.0, c.2]).collect::<Vec<_>>()])
    }
    fn max(&self) -> u32 {
        [MAX_ROW, MAX_COL][self.axis]
    }
    /// 한 줄이 옮겨 간 자리. 지워졌으면 None
    pub(super) fn one(&self, x: u32) -> Option<u32> {
        if !self.del {
            return Some(if x < self.at { x } else { x + self.n }).filter(|x| *x < self.max());
        }
        match self.cut[..self.cut.partition_point(|c| c.0 <= x)].last() {
            Some(c) if x < c.1 => None,
            Some(c) => Some(x - c.2 - (c.1 - c.0)),
            None => Some(x),
        }
    }
    /// 줄이 옮겨 간 자리. 지워졌으면 그 뒤에 남은 줄의 자리
    fn near(&self, x: u32) -> u32 {
        self.one(x).unwrap_or_else(|| self.cut.iter().rev().find(|c| self.del && c.0 <= x).map_or(self.max() - 1, |c| c.0 - c.2))
    }
    /// 줄 x의 바로 앞 경계가 옮겨 간 자리. 앞에 넣은 줄은 경계 뒤로 간다.
    fn edge(&self, x: u32) -> u32 {
        if !self.del && self.at >= x { x } else { self.near(x) }
    }
    /// 이어진 줄들이 옮겨 간 자리. 모두 지워졌으면 None
    fn span(&self, a: u32, b: u32) -> Option<(u32, u32)> {
        let end = self.max() - 1;
        if a == 0 && b == end {
            return Some((a, b));
        }
        if !self.del {
            return Some((self.one(a)?, self.one(b).unwrap_or(end)));
        }
        let b = self.one(b).map_or_else(|| self.near(b).checked_sub(1), Some)?;
        Some((self.near(a), b)).filter(|s| s.0 <= s.1)
    }
    fn range(&self, g: [u32; 4]) -> Option<[u32; 4]> {
        let k = self.axis;
        let (a, b) = self.span(g[k], g[k + 2])?;
        let mut g = g;
        (g[k], g[k + 2]) = (a, b);
        Some(g)
    }
    fn pos(&self, k: Pos) -> Option<Pos> {
        Some(if self.axis == 0 { (self.one(k.0)?, k.1) } else { (k.0, self.one(k.1)?) })
    }
    /// 빈칸으로 나눠 적은 자리들
    fn list(&self, s: &str) -> Option<String> {
        let l: Vec<String> = s.split_whitespace().filter_map(|r| parse_range(r).map_or(Some(r.into()), |g| self.range(g).map(spell))).collect();
        (!l.is_empty()).then(|| l.join(" "))
    }
}

fn spell(g: [u32; 4]) -> String {
    let a = name(g[0], g[1]);
    if g[0] == g[2] && g[1] == g[3] { a } else { format!("{a}:{}", name(g[2], g[3])) }
}

/// 수식 속의 자리를 옮긴다. `home`은 시트 이름 없이 적은 자리가 그 시트의 것인지다. 바뀐 것이 없으면 None
pub(super) fn refs(f: &str, home: bool, sheet: &str, mv: &Move) -> Option<String> {
    refs_felt(f, home, sheet, mv).0
}
/// 두 번째는 범위의 크기가 달라졌거나 칸이 사라져 값이 바뀔 수 있는지다.
fn refs_felt(f: &str, home: bool, sheet: &str, mv: &Move) -> (Option<String>, bool) {
    // "$B$12" → ("$B", "$12")
    let split = |s: &str| {
        let i = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
        i - (i < s.len() && s[..i].ends_with('$')) as usize
    };
    // 0 칸, 1 열 전체, 2 행 전체
    let kind = |s: &str| if split(s) == s.len() { 1 } else { 2 * (split(s) == 0) as u8 };
    let read = |s: &str| -> Option<Pos> {
        let (c, r) = s.split_at(split(s));
        parse_ref(&[if c.is_empty() { "A" } else { c }, if r.is_empty() { "1" } else { r }].concat()).map(|p| (p.0 - 1, p.1))
    };
    let write = |s: &str, k: Pos| {
        let (c, r) = s.split_at(split(s));
        let cash = |t: &str| if t.starts_with('$') { "$" } else { "" };
        let c = if c.is_empty() { String::new() } else { format!("{}{}", cash(c), col_name(k.1)) };
        if r.is_empty() { c } else { format!("{c}{}{}", cash(r), k.0 + 1) }
    };
    let word = |c: char| c.is_alphanumeric() || "$_.\\?:".contains(c);
    // 시트 이름 뒤에 적은 자리(`held`)는 `시트!A1:시트!B2`나 `시트!A1:INDEX(…)`의 앞쪽에서 끝난다.
    let reach = |s: &str, held: bool| {
        let n = s.find(|c| !word(c)).unwrap_or(s.len());
        if held && s[n..].starts_with(['!', '(']) { s[..n].rfind(':').map_or(n, |i| i + 1) } else { n }
    };
    let (mut o, mut rest, mut hit, mut felt) = (String::with_capacity(f.len() + 8), f, false, false);
    // 앞에 적힌 시트가 그 시트인지
    let mut on: Option<bool> = None;
    while let Some(c) = rest.chars().next() {
        let n = match c {
            '\'' => {
                let mut i = 1;
                loop {
                    i += rest[i..].find('\'').map_or(rest.len() - i, |n| n + 1);
                    if !rest[i..].starts_with('\'') { break i }
                    i += 1;
                }
            }
            '"' => rest[1..].find('"').map_or(rest.len(), |n| n + 2),
            '[' => {
                let mut deep = 0;
                let end = rest.find(|c| {
                    deep += (c == '[') as i32 - (c == ']') as i32;
                    deep == 0
                });
                end.map_or(rest.len(), |n| n + 1)
            }
            c if word(c) => reach(rest, on.is_some()),
            c => c.len_utf8(),
        };
        let (run, next) = rest.split_at(n);
        rest = next;
        if next.starts_with('!') && (c == '\'' || word(c)) {
            let named = if c == '\'' { run[1..run.len() - 1].replace("''", "'") } else { run.into() };
            if let Some(to) = mv.sheet.as_ref().filter(|_| !o.ends_with(']')) {
                let same = |n: &str| n.to_lowercase() == sheet.to_lowercase();
                let ends: Vec<&str> = named.split(':').collect();
                if ends.iter().any(|n| same(n)) {
                    hit = true;
                    let l: Option<Vec<String>> = ends.iter().enumerate().map(|(k, n)| match to {
                        _ if !same(n) => Some(n.to_string()),
                        Other::Named(new) => Some(new.clone()),
                        Other::Gone(..) if ends.iter().all(|n| same(n)) => None,
                        Other::Gone(prev, after) => if k == 0 { after.clone() } else { prev.clone() },
                    }).collect();
                    felt |= mv.del;
                    rest = &next[1..];
                    let Some(mut l) = l else {
                        o += "#REF!";
                        let n = if rest.starts_with("#REF!") { 5 } else { reach(rest, true) };
                        if rest[..n].ends_with(':') { o.push(':') }
                        rest = &rest[n..];
                        continue;
                    };
                    l.dedup();
                    // 칸 이름처럼 보이거나 기호가 든 이름은 따옴표로 감싼다.
                    let bare = |n: &String| n.chars().all(|c| c.is_alphanumeric() || c == '_') && !n.starts_with(|c: char| c.is_ascii_digit()) && parse_ref(n).is_none() && !n.trim_start_matches(['r', 'R', 'c', 'C']).chars().all(|c| "0123456789cC".contains(c));
                    o += &if l.iter().all(bare) { l.join(":") } else { format!("'{}'", l.join(":").replace('\'', "''")) };
                    o.push('!');
                    on = Some(false);
                    continue;
                }
            }
            // 다른 파일의 시트(`[1]시트!A1`)는 그대로 둔다.
            on = Some(!o.ends_with(']') && named.to_lowercase() == sheet.to_lowercase());
            o += run;
            o.push('!');
            rest = &next[1..];
            continue;
        }
        let mine = on.take().unwrap_or(home);
        if !word(c) || !mine {
            o += run;
            continue;
        }
        let list: Vec<&str> = run.split(':').collect();
        let call = next.starts_with(['(', '[']);
        let whole = list.len() == 2 && kind(list[0]) == kind(list[1]);
        if let (true, false, [a, b]) = (whole, call, &list[..]) {
            if let (Some(p), Some(q)) = (read(a), read(b)) {
                // 행만 적은 자리는 열이 바뀌어도, 열만 적은 자리는 행이 바뀌어도 그대로다.
                let (x, y) = if mv.axis == 0 { (p.0, q.0) } else { (p.1, q.1) };
                let moves = kind(a) == 0 || (kind(a) == 2) == (mv.axis == 0);
                if !moves {
                    felt |= mv.del;
                    o += run;
                    continue;
                }
                match mv.span(x.min(y), x.max(y)) {
                    None => {
                        o += "#REF!";
                        felt = true;
                    }
                    Some((lo, hi)) => {
                        felt |= hi - lo != x.abs_diff(y) || mv.del && hi - lo + 1 == mv.max();
                        let (x2, y2) = if x <= y { (lo, hi) } else { (hi, lo) };
                        let to = |k: Pos, v: u32| if mv.axis == 0 { (v, k.1) } else { (k.0, v) };
                        if (x, y) == (x2, y2) {
                            o += run;
                            continue;
                        }
                        o += &format!("{}:{}", write(a, to(p, x2)), write(b, to(q, y2)));
                    }
                }
                hit = true;
                continue;
            }
        }
        for (i, s) in list.iter().enumerate() {
            o += if i > 0 { ":" } else { "" };
            let name = call && i + 1 == list.len() || kind(s) > 0;
            match read(s).filter(|_| !name) {
                Some(k) => {
                    felt |= mv.pos(k).is_none();
                    let new = mv.pos(k).map_or("#REF!".into(), |n| if n == k { s.to_string() } else { write(s, n) });
                    hit |= new != *s;
                    o += &new;
                }
                None => o += s,
            }
        }
    }
    // 새 줄은 비어 있어, 빈칸을 세지 않는 함수만 쓴 수식은 값이 그대로다.
    let calm = ["", "SUM", "AVERAGE", "MIN", "MAX", "COUNT", "COUNTA", "PRODUCT", "SUBTOTAL", "SUMIF", "IF", "IFERROR", "AND", "OR", "ABS", "INT", "ROUND", "ROUNDUP", "ROUNDDOWN"];
    felt &= mv.del || !f.rsplit_once('(').map_or("", |s| s.0).split('(').all(|s| calm.contains(&s[s.rfind(|c: char| !c.is_alphanumeric() && c != '.' && c != '_').map_or(0, |i| i + s[i..].chars().next().map_or(1, char::len_utf8))..].to_uppercase().as_str()));
    (hit.then_some(o), felt)
}

/// `name` 요소마다 `f`가 준 것으로 바꾼다. None이면 뺀다.
pub(super) fn each(text: &str, name: &str, f: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let (open, end) = (format!("<{name}"), format!("</{name}>"));
    let (mut o, mut done, mut i) = (String::new(), 0, 0);
    while let Some(at) = text[i..].find(&open).map(|n| i + n) {
        i = at + open.len();
        if !matches!(text.as_bytes().get(i), Some(b' ' | b'>' | b'/' | b'\n' | b'\r' | b'\t')) { continue }
        let Some(t) = tag(text, at) else { break };
        let to = if t.empty { t.end } else { match text[t.end..].find(&end) { Some(n) => t.end + n + end.len(), None => break } };
        o += &text[done..at];
        o += &f(&text[at..to]).unwrap_or_default();
        (done, i) = (to, to);
    }
    if done == 0 { text.into() } else { o + &text[done..] }
}

/// 글에 쓰인 요소의 이름들. 앞에 붙는 것(`c:`, `ns0:`)은 프로그램마다 다르다.
pub(super) fn named(text: &str, local: &str) -> BTreeSet<String> {
    text.match_indices(local).filter_map(|(i, _)| {
        let from = text[..i].rfind('<')? + 1;
        let end = matches!(text.as_bytes().get(i + local.len()), Some(b' ' | b'>' | b'/' | b'\n' | b'\r' | b'\t'));
        let pre = &text[from..i];
        (end && (pre.is_empty() || pre.ends_with(':') && pre[..pre.len() - 1].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))).then(|| [pre, local].concat())
    }).collect()
}

/// 여는 태그의 속성 하나를 바꾼다. `f`가 None이면 요소를 뺀다.
pub(super) fn reattr(el: &str, key: &str, f: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let t = tag(el, 0)?;
    let Some(old) = attr(t.attrs, key) else { return Some(el.into()) };
    Some([&with_attr(&el[..t.end], key, &f(old)?), &el[t.end..]].concat())
}

/// 속이 빈 요소는 빼고, 적어 둔 수를 맞춘다.
pub(super) fn recount(text: &str, name: &str) -> String {
    each(text, name, &mut |el| {
        let n = kids(el).len();
        let t = tag(el, 0)?;
        if n == 0 { None } else if attr(t.attrs, "count").is_some() { Some([&with_attr(&el[..t.end], "count", &n.to_string()), &el[t.end..]].concat()) } else { Some(el.into()) }
    })
}

/// 요소 속의 글이 수식인 것들을 옮긴다.
fn formulas(text: String, home: bool, sheet: &str, mv: &Move) -> String {
    let names: BTreeSet<String> = ["formula", "formula1", "formula2", "f", "calculatedColumnFormula", "totalsRowFormula"].iter().flat_map(|n| named(&text, n)).collect();
    names.iter().fold(text, |t, n| {
        each(&t, n, &mut |el| {
            let g = tag(el, 0)?;
            let to = el.rfind("</").unwrap_or(el.len());
            let new = (!g.empty).then(|| refs(&plain(&el[g.end..to]), home, sheet, mv)).flatten();
            Some(new.map_or(el.into(), |f| [&el[..g.end], &esc(&f), &el[to..]].concat()))
        })
    })
}

/// 요소 속 숫자 하나를 바꾼다.
fn renumber(el: &str, name: &str, f: impl Fn(u32) -> u32) -> String {
    each(el, name, &mut |x| {
        let (a, b) = (x.find('>')? + 1, x.rfind("</")?);
        Some(x[a..b].trim().parse().map_or(x.into(), |n| [&x[..a], &f(n).to_string(), &x[b..]].concat()))
    })
}
fn number_in(el: &str, name: &str) -> Option<u32> {
    let t = tag(el, el.find(&format!("<{name}>"))?)?;
    el[t.end..].split('<').next()?.trim().parse().ok()
}

/// 그림과 차트, 단추가 놓인 자리. `pre`는 이름 앞에 붙는 것이다.
fn anchors(text: &str, outer: &str, mv: &Move) -> String {
    let outer = named(text, outer);
    let pre = outer.iter().next().and_then(|n| n.rfind(':').map(|i| &n[..i + 1])).unwrap_or("");
    let (from, to, axis) = (format!("{pre}from"), format!("{pre}to"), ["row", "col"][mv.axis]);
    let inner = |outer: &str| if text.contains("<xdr:col>") { "xdr:".to_string() } else { outer.to_string() };
    let p = inner(pre);
    let (line, off) = (format!("{p}{axis}"), format!("{p}{axis}Off"));
    outer.iter().fold(text.to_string(), |t, n| each(&t, n, &mut |el| {
        let how = tag(el, 0).and_then(|t| attr(t.attrs, "editAs")).unwrap_or("");
        let part = |k: &str| { let a = el.find(&format!("<{k}>"))?; number_in(&el[a..], &line) };
        let Some(a) = part(&from).filter(|_| how != "absolute") else { return Some(el.into()) };
        let shift = |x: u32| mv.near(x);
        let by = shift(a) as i64 - a as i64;
        let step = |x: &str, f: &dyn Fn(u32) -> u32| {
            let gone = mv.del && number_in(x, &line).is_some_and(|n| mv.one(n).is_none());
            let x = renumber(x, &line, f);
            if gone { renumber(&x, &off, |_| 0) } else { x }
        };
        let o = each(el, &from, &mut |x| Some(step(x, &shift)));
        Some(each(&o, &to, &mut |x| Some(if how == "oneCell" { renumber(x, &line, |n| (n as i64 + by).max(0) as u32) } else { step(x, &shift) })))
    }))
}

/// 필터의 자리와 열 번호. 제목 행이 사라지면 필터도 없앤다.
fn filter(text: &str, mv: &Move) -> String {
    let t = each(text, "autoFilter", &mut |el| {
        let g = parse_range(attr(tag(el, 0)?.attrs, "ref")?)?;
        if mv.axis == 0 { mv.one(g[0])?; }
        let new = mv.range(g)?;
        let el = if mv.axis == 0 { el.to_string() } else {
            each(el, "filterColumn", &mut |c| {
                let id: u32 = attr(tag(c, 0)?.attrs, "colId")?.parse().ok()?;
                let id = mv.one(g[1] + id)? - new[1];
                reattr(c, "colId", &|_| Some(id.to_string()))
            })
        };
        reattr(&el, "ref", &|_| Some(spell(new)))
    });
    let t = each(&t, "sortCondition", &mut |el| reattr(el, "ref", &|r| mv.list(r)));
    each(&t, "sortState", &mut |el| reattr(el, "ref", &|r| mv.list(r)))
}

/// 표 정의. 새로 생긴 열의 제목은 `heads`에 담는다.
fn table(text: &str, mv: &Move, heads: &mut Vec<(Pos, String)>) -> Res<String> {
    let at = text.find("<table").ok_or(ODD)?;
    let t = tag(text, at).ok_or(ODD)?;
    let num = |k: &str, or: u32| attr(t.attrs, k).and_then(|n| n.parse().ok()).unwrap_or(or);
    let (head, foot) = (num("headerRowCount", 1), num("totalsRowCount", 0));
    let g = attr(t.attrs, "ref").and_then(parse_range).ok_or(ODD)?;
    let hard = "표의 제목 행이나 요약 행, 표 전체는 지울 수 없습니다. 표의 내용만 지워 주세요.";
    let new = mv.range(g).ok_or(hard)?;
    let mut o = with_attr(&text[at..t.end], "ref", &spell(new));
    let mut rest = text[t.end..].to_string();
    if mv.axis == 0 {
        let gone = |a: u32, n: u32| (a..a + n).any(|r| mv.one(r).is_none());
        if gone(g[0], head) || gone(g[2] + 1 - foot, foot) || new[2] - new[0] < head + foot {
            return Err(hard.into());
        }
    } else if new[3] - new[1] != g[3] - g[1] {
        if attr(t.attrs, "tableType") == Some("queryTable") {
            return Err("바깥 자료와 이어진 표의 열은 넣거나 뺄 수 없습니다.".into());
        }
        let (from, to) = rest.find("<tableColumns").and_then(|a| Some((a, a + rest[a..].find("</tableColumns>")? + 15))).ok_or(ODD)?;
        let mut l: Vec<String> = kids(&rest[from..to]).iter().map(|k| k.1.to_string()).collect();
        if l.len() as u32 != g[3] - g[1] + 1 { return Err(ODD.into()) }
        if mv.del {
            let mut c = g[1];
            l.retain(|_| { c += 1; mv.one(c - 1).is_some() });
        } else {
            let of = |x: &str, k: &str| tag(x, 0).and_then(|t| attr(t.attrs, k)).map(|v| unescape(v).to_lowercase()).unwrap_or_default();
            let mut id = l.iter().filter_map(|x| of(x, "id").parse::<u32>().ok()).max().unwrap_or(0);
            let mut n = 0;
            for i in 0..mv.n {
                let name = loop {
                    n += 1;
                    let name = format!("열{n}");
                    if !l.iter().any(|x| of(x, "name") == name) { break name }
                };
                id += 1;
                l.insert((mv.at - g[1] + i) as usize, format!("<tableColumn id=\"{id}\" name=\"{name}\"/>"));
                if head > 0 { heads.push(((g[0] + head - 1, mv.at + i), name)) }
            }
        }
        rest.replace_range(from..to, &format!("<tableColumns count=\"{}\">{}</tableColumns>", l.len(), l.concat()));
    }
    o += &filter(&rest, mv);
    Ok([&text[..at], &o].concat())
}

impl Book {
    /// `ask`: { axis, runs: [[첫 줄, 줄 수], …], del }
    pub(super) fn lines(&mut self, i: usize, ask: &Value, now: f64) -> Res<Value> {
        let axis = (ask["axis"].as_u64() == Some(1)) as usize;
        let runs = serde_json::from_value(ask["runs"].clone()).unwrap_or_default();
        let mv = Move::new(axis, ask["del"] == true, runs).ok_or("한 번에 넣거나 뺄 수 없는 크기입니다.")?;
        let text = self.text(i)?;
        self.guarded(&text, [["insertRows", "insertColumns"], ["deleteRows", "deleteColumns"]][mv.del as usize][axis])?;
        let (at, said) = (mv.area(), mv.said());
        let mut o = self.whole(i, at, |b| {
            b.survey()?;
            let text = b.text(i)?;
            let (hot, all) = b.slide(i, text, &mv)?;
            b.edit.model = None;
            b.relist()?;
            if !all && hot.is_empty() { return Ok(()) }
            b.wake(now)?;
            let all = all.then(|| b.edit.model.as_ref().expect("방금 읽었다").all());
            b.settle(&all.unwrap_or(hot))
        })?;
        // 화면도 정렬과 필터의 자리를 같이 옮긴다. 되돌릴 때는 거꾸로다.
        self.edit.undo.last_mut().expect("방금 넣었다").moved = said.clone();
        o["moved"] = said;
        Ok(o)
    }

    /// 수식을 다시 셈해 달라진 값을 적는다.
    pub(super) fn settle(&mut self, hot: &[(usize, u32, u32)]) -> Res<()> {
        let mut m = self.edit.model.take().expect("wake 뒤에 부른다");
        let mut keys: BTreeMap<usize, BTreeSet<Pos>> = BTreeMap::new();
        for c in m.recalc(hot).changed {
            keys.entry(c.0).or_default().insert((c.1, c.2));
        }
        for (s, set) in keys {
            let (t, _) = patch(&self.text(s)?, &set, &mut |k, old, _| {
                let raw = old?;
                let cm = tag(raw, 0).and_then(|t| attr(t.attrs, "cm")).map(|c| format!(" cm=\"{c}\"")).unwrap_or_default();
                cell_xml(k, style_of(raw), &cm, m.get((s, k.0, k.1)), &formula_at(raw).map(|(a, b)| raw[a..b].to_string()).unwrap_or_default())
            })?;
            self.pkg.parts.insert(self.sheets[s].path.clone(), t);
        }
        Ok(())
    }

    /// 칸의 수식을 옮긴다. 나눠 쓰던 수식은 칸마다 따로 적는다.
    fn slid(&self, s: usize, k: Pos, xml: &str, home: bool, sheet: &str, mv: &Move, hit: &mut bool) -> Res<String> {
        let Some((a, b)) = formula_at(xml) else { return Ok(xml.into()) };
        let (f, open) = (formula_of(xml).ok_or(ODD)?, tag(xml, a).ok_or(ODD)?);
        if f.kind == "dataTable" && home {
            return Err("데이터 표가 있는 시트의 행과 열은 넣거나 뺄 수 없습니다.".into());
        }
        let shared = f.si.is_some();
        let old = match f.si.filter(|_| f.text.is_empty()) {
            Some(si) => { let m = self.edit.masters.get(&(s, si)).ok_or(ODD)?; shift(&m.2, k.0 as i64 - m.0 as i64, k.1 as i64 - m.1 as i64) }
            None => f.text,
        };
        let (new, mut felt) = refs_felt(&old, home, sheet, mv);
        felt |= f.kind == "array" && new.is_some();
        // 자리를 세는 함수는 가리키는 칸이 그대로여도 값이 달라진다.
        *hit = felt || (home || new.is_some()) && { let up = old.to_uppercase(); ["ROW(", "COLUMN(", "CELL(", "INDIRECT(", "OFFSET("].iter().any(|w| up.contains(w)) };
        if new.is_none() && !shared && !(home && f.range.is_some()) { return Ok(xml.into()) }
        let mut head = if shared { "<f>".to_string() } else { xml[a..open.end].to_string() };
        if let Some(g) = f.range.filter(|_| home && !shared) {
            let to = mv.range(g).filter(|n| n[2] - n[0] == g[2] - g[0] && n[3] - n[1] == g[3] - g[1]).ok_or("여러 칸에 걸친 배열 수식이 있어 그 사이에는 넣거나 뺄 수 없습니다.")?;
            head = with_attr(&head, "ref", &spell(to));
        }
        if head.ends_with("/>") { return Ok([&xml[..a], &head, &xml[b..]].concat()) }
        Ok([&xml[..a], &head, &esc(&new.unwrap_or(old)), "</f>", &xml[b..]].concat())
    }

    /// 파트들을 고친다. 값이 달라질 수 있는 수식이 든 칸의 새 자리와, 이름이나 표가 달라져 모두 다시 셈해야 하는지를 돌려준다.
    fn slide(&mut self, i: usize, text: String, mv: &Move) -> Res<(Vec<(usize, u32, u32)>, bool)> {
        let mut all = false;
        let sheet = self.sheets[i].name.clone();
        let mut hot = vec![];
        let mut new: Vec<(String, String)> = vec![];
        let mut heads = vec![];
        let rels = self.pkg.rels(&self.sheets[i].path);
        let main = self.pkg.main_part().ok_or(ODD)?;
        for r in rels.values().filter(|r| !r.external) {
            let Some(t) = self.pkg.text(&r.target) else { continue };
            let t = match r.kind.as_str() {
                "table" => {
                    let size = |t: &str| tag(t, t.find("<table")?).and_then(|t| parse_range(attr(t.attrs, "ref")?)).map(|g| (g[2] - g[0], g[3] - g[1]));
                    let new = table(&t, mv, &mut heads)?;
                    all |= size(&t) != size(&new);
                    new
                }
                "comments" => each(&t, "comment", &mut |el| reattr(el, "ref", &|r| mv.list(r))),
                "threadedComment" => each(&t, "threadedComment", &mut |el| reattr(el, "ref", &|r| mv.list(r))),
                "drawing" => anchors(&anchors(&t, "twoCellAnchor", mv), "oneCellAnchor", mv),
                "vmlDrawing" => notes(&t, mv.axis, &|k| mv.pos(k), &|_, l| mv.near(l as u32) as i64 - l),
                "ctrlProp" => ["fmlaLink", "fmlaRange", "fmlaTxbx"].iter().fold(t, |t, k| each(&t, "formControlPr", &mut |el| reattr(el, k, &|f| Some(refs(&plain(f), true, &sheet, mv).map_or(f.into(), |f| esc(&f)))))),
                "pivotTable" => {
                    // 필터와 본문 사이를 벌리거나 좁혀도 안 된다.
                    let mut cut = parse_xml(&t).ok().and_then(|x| pivot::zone(&x)).is_some_and(|g| mv.range(g).is_none_or(|n| (n[2] - n[0], n[3] - n[1]) != (g[2] - g[0], g[3] - g[1])));
                    let t = each(&t, "location", &mut |el| reattr(el, "ref", &|r| parse_range(r).and_then(|g| mv.range(g)).map(spell)).filter(|x| {
                        let size = |x: &str| tag(x, 0).and_then(|t| parse_range(attr(t.attrs, "ref")?)).map(|g| (g[2] - g[0], g[3] - g[1]));
                        size(x) == size(el)
                    }).or_else(|| { cut = true; None }));
                    if cut { return Err("피벗 테이블이 걸쳐 있어 넣거나 뺄 수 없습니다.".into()) }
                    t
                }
                _ => continue,
            };
            new.push((r.target.clone(), t));
        }
        self.elsewhere(Some(i), &sheet, mv, &mut new, &mut hot)?;
        let wb = self.pkg.text(&main).ok_or(ODD)?;
        let wb = each(&wb, "definedName", &mut |el| {
            let (t, to) = (tag(el, 0)?, el.rfind("</")?);
            let home = attr(t.attrs, "localSheetId").and_then(|n| n.parse::<usize>().ok()) == Some(i);
            let (new, felt) = refs_felt(&plain(&el[t.end..to]), home, &sheet, mv);
            all |= (felt || new.as_ref().is_some_and(|n| n.contains(':'))) && !attr(t.attrs, "name")?.starts_with("_xlnm.");
            Some(new.map_or(el.into(), |f| [&el[..t.end], &esc(&f), &el[to..]].concat()))
        });
        new.push((main, wb));

        let mut t = self.slide_sheet(i, &text, &sheet, mv, &mut hot)?;
        if !heads.is_empty() {
            let l: BTreeMap<Pos, String> = heads.into_iter().collect();
            t = patch(&t, &l.keys().copied().collect(), &mut |k, old, _| cell_xml(k, old.map_or(0, style_of), "", &V::T(l[&k].as_str().into()), ""))?.0;
        }
        new.push((self.sheets[i].path.clone(), t));
        for (p, t) in new {
            if self.pkg.text(&p).as_ref() != Some(&t) { self.pkg.parts.insert(p, t); }
        }
        Ok((hot, all))
    }

    pub(super) fn elsewhere(&self, skip: Option<usize>, sheet: &str, mv: &Move, new: &mut Vec<(String, String)>, hot: &mut Vec<(usize, u32, u32)>) -> Res<()> {
        // 다른 시트와 모든 차트, 표에서 이 시트를 가리키는 것
        let said = esc(sheet).to_lowercase();
        // 글자를 `&#44032;`처럼 번호로 적는 프로그램도 있다.
        let called = |t: &str| t.contains("&#") || t.contains(&esc(sheet)) || t.contains(sheet) || sheet.contains('\'') || sheet != said && t.to_lowercase().contains(&said);
        for s in (0..self.sheets.len()).filter(|s| Some(*s) != skip) {
            let t = self.text(s)?;
            if !called(&t) { continue }
            let Some((from, to)) = body(&t)? else { continue };
            let (mut o, mut done) = (String::with_capacity(t.len()), from);
            for row in rows(&t, (from, to)) {
                let row = row?;
                for c in cells(&t, row.body) {
                    let (c, a, b) = c?;
                    let mut hit = false;
                    let x = self.slid(s, (row.n, c), &t[a..b], false, sheet, mv, &mut hit)?;
                    if hit { hot.push((s, row.n, c)) }
                    if x != t[a..b] { o += &t[done..a]; o += &x; done = b }
                }
            }
            o += &t[done..to];
            let (h, f) = (formulas(t[..from].into(), false, sheet, mv), formulas(t[to..].into(), false, sheet, mv));
            // 엑셀은 이름을 바꿔도 링크를 그대로 두어 끊어지게 한다. 우리는 함께 바꾼다.
            let f = if matches!(mv.sheet, Some(Other::Named(_))) { each(&f, "hyperlink", &mut |el| reattr(el, "location", &|l| Some(refs(&plain(l), false, sheet, mv).map_or(l.into(), |l| esc(&l))))) } else { f };
            new.push((self.sheets[s].path.clone(), [h, o, f].concat()));
        }
        for p in self.pkg.list() {
            if !p.ends_with(".xml") || new.iter().any(|n| n.0 == p) { continue }
            if p.contains("/charts/") || p.contains("/chartEx/") {
                let Some(t) = self.pkg.text(&p).filter(|t| called(t)) else { continue };
                new.push((p, formulas(t, false, sheet, mv)));
            } else if p.contains("/pivotCache/pivotCacheDefinition") {
                let Some(t) = self.pkg.text(&p) else { continue };
                let t = each(&t, "worksheetSource", &mut |el| {
                    let here = attr(tag(el, 0)?.attrs, "sheet").is_some_and(|s| unescape(s).to_lowercase() == sheet.to_lowercase());
                    if let Some(Other::Named(n)) = mv.sheet.as_ref().filter(|_| here) { return reattr(el, "sheet", &|_| Some(esc(n))) }
                    if here { reattr(el, "ref", &|r| Some(mv.list(r).unwrap_or(r.into()))) } else { Some(el.into()) }
                });
                new.push((p, t));
            }
        }
        for s in 0..self.sheets.len() {
            for r in self.pkg.rels(&self.sheets[s].path).values().filter(|r| r.kind == "table") {
                let k = new.iter().position(|n| n.0 == r.target);
                let Some(t) = k.map(|k| new[k].1.clone()).or_else(|| self.pkg.text(&r.target)) else { continue };
                let t = formulas(t, Some(s) == skip, sheet, mv);
                match k { Some(k) => new[k].1 = t, None => new.push((r.target.clone(), t)) }
            }
        }
        Ok(())
    }

    fn slide_sheet(&self, i: usize, text: &str, sheet: &str, mv: &Move, hot: &mut Vec<(usize, u32, u32)>) -> Res<String> {
        let (from, to) = body(text)?.ok_or("칸이 없는 시트는 고칠 수 없습니다.")?;
        // 여는 태그까지가 머리다. 빈 시트는 태그 하나뿐이다.
        let mut o = String::with_capacity(text.len());
        let full = "시트의 끝까지 내용이 있어 더 넣을 수 없습니다.";
        // 새 줄은 바로 앞줄의 서식을 따른다.
        let (mut form, mut fresh) = (None, !mv.del && mv.axis == 0);
        let put = |o: &mut String, form: &Option<(String, Vec<(u32, u32)>)>| if let Some((open, l)) = form {
            for n in mv.at..mv.at + mv.n {
                let cells: String = l.iter().map(|(c, s)| format!("<c r=\"{}\" s=\"{s}\"/>", name(n, *c))).collect();
                *o += &format!("{}{cells}</row>", with_attr(open, "r", &(n + 1).to_string()));
            }
        };
        for row in rows(text, (from, to)) {
            let row = row?;
            if fresh && row.n >= mv.at { put(&mut o, &form); fresh = false }
            let Some(n) = (if mv.axis == 0 { mv.one(row.n) } else { Some(row.n) }) else {
                if !mv.del && text[row.body.0..row.body.1].contains("<v") { return Err(full.into()) }
                // 지우는 행에 배열 수식의 일부만 있으면 안 된다.
                for c in cells(text, row.body) { let (c, a, b) = c?; self.slid(i, (row.n, c), &text[a..b], true, sheet, mv, &mut false).or_else(|e| if formula_of(&text[a..b]).and_then(|f| f.range).is_some_and(|g| mv.range(g).is_none()) { Ok(String::new()) } else { Err(e) })?; }
                continue;
            };
            let mut open = with_attr(&text[row.at..row.tag.end], "r", &(n + 1).to_string());
            if let Some(v) = attr(row.tag.attrs, "spans").filter(|_| mv.axis == 1) { open = open.replacen(&format!("spans=\"{v}\""), "", 1) }
            let mut l = vec![];
            o += &open;
            let mut last = row.body.0;
            for c in cells(text, row.body) {
                let (c, a, b) = c?;
                let xml = &text[a..b];
                let mut hit = false;
                last = b;
                let Some(k) = mv.pos((row.n, c)) else {
                    if !mv.del && !xml.ends_with("/>") { return Err(full.into()) }
                    if formula_of(xml).and_then(|f| f.range.filter(|_| f.si.is_none())).is_some_and(|g| mv.range(g).is_some()) { return Err("여러 칸에 걸친 배열 수식이 있어 그 사이에는 넣거나 뺄 수 없습니다.".into()) }
                    continue;
                };
                let x = self.slid(i, (row.n, c), xml, true, sheet, mv, &mut hit)?;
                if hit { hot.push((i, k.0, k.1)) }
                let t = tag(&x, 0).ok_or(ODD)?;
                o += &with_attr(&x[..t.end], "r", &name(k.0, k.1));
                o += &x[t.end..];
                let s = style_of(xml);
                if s > 0 { l.push((c, s)) }
                if mv.axis == 1 && !mv.del && s > 0 && c + 1 == mv.at {
                    for n in mv.at..mv.at + mv.n { let _ = write!(o, "<c r=\"{}\" s=\"{s}\"/>", name(row.n, n)); }
                }
            }
            if !row.tag.empty { o += &text[last..row.end] }
            if fresh && row.n + 1 == mv.at {
                let keep: String = ["s", "customFormat", "ht", "customHeight"].iter().filter_map(|k| Some(format!(" {k}=\"{}\"", attr(row.tag.attrs, k)?))).collect();
                form = (!keep.is_empty() || !l.is_empty()).then(|| (format!("<row r=\"1\"{keep}>"), l));
            }
        }
        if fresh { put(&mut o, &form) }

        let bare = text[..from].ends_with("/>");
        let mut head = if bare { text[..from].into() } else { formulas(text[..from].into(), true, sheet, mv) };
        head = each(&head, "dimension", &mut |el| reattr(el, "ref", &|r| Some(mv.list(r).unwrap_or("A1".into()))));
        let mut loose = false;
        head = each(&head, "pane", &mut |el| {
            let t = tag(el, 0)?;
            if !attr(t.attrs, "state").is_some_and(|s| s.starts_with("frozen")) { return Some(el.into()) }
            let key = ["ySplit", "xSplit"][mv.axis];
            let Some(n) = attr(t.attrs, key).and_then(|n| n.parse::<f64>().ok()).map(|n| n as u32) else { return Some(el.into()) };
            // 고정한 줄 사이에 넣으면 고정한 자리도 늘어난다.
            let new = mv.edge(n);
            let mut el = reattr(el, key, &|_| Some(new.to_string()))?;
            if new == 0 {
                loose = true;
                attr(t.attrs, ["xSplit", "ySplit"][mv.axis]).filter(|n| *n != "0")?;
                el = reattr(&el, "activePane", &|_| Some(["topRight", "bottomLeft"][mv.axis].into()))?;
            }
            reattr(&el, "topLeftCell", &|r| { let k = parse_range(r)?; Some(if mv.axis == 0 { name(mv.near(k[0]), k[1]) } else { name(k[0], mv.near(k[1])) }) })
        });
        // 없어진 칸막이를 가리키는 고른 자리가 남으면 안 된다. 적지 않아도 되는 것이다.
        if loose { head = each(&head, "selection", &mut |_| None) }
        if mv.axis == 1 {
            head = each(&head, "cols", &mut |el| {
                let l: String = kids(el).iter().filter_map(|(_, x)| {
                    let t = tag(x, 0)?;
                    let n = |k| attr(t.attrs, k)?.parse::<u32>().ok()?.checked_sub(1);
                    let (a, b) = (n("min")?, n("max")?);
                    // 새 열은 왼쪽 열의 너비와 서식을 따른다.
                    let (a, b) = if mv.del { mv.span(a, b)? } else { (mv.one(a)?, if b + 1 >= mv.at { (b + mv.n).min(MAX_COL - 1) } else { b }) };
                    Some(with_attr(&with_attr(x, "min", &(a + 1).to_string()), "max", &(b + 1).to_string()))
                }).collect();
                (!l.is_empty()).then(|| format!("<cols>{l}</cols>"))
            });
        }
        let mut t = formulas(text[to..].into(), true, sheet, mv);
        t = filter(&t, mv);
        for (n, k) in [("mergeCell", "ref"), ("hyperlink", "ref"), ("conditionalFormatting", "sqref"), ("dataValidation", "sqref"), ("ignoredError", "sqref"), ("protectedRange", "sqref"), ("cellWatch", "r")] {
            t = each(&t, n, &mut |el| reattr(el, k, &|r| mv.list(r)));
        }
        // 한 칸만 남은 합친 칸은 합친 칸이 아니다.
        t = each(&t, "mergeCell", &mut |el| attr(tag(el, 0)?.attrs, "ref")?.contains(':').then(|| el.into()));
        for n in ["x14:conditionalFormatting", "x14:dataValidation", "x14:sparkline"] {
            t = each(&t, n, &mut |el| {
                let mut gone = false;
                let x = each(el, "xm:sqref", &mut |q| { let (a, b) = (q.find('>')? + 1, q.rfind("</")?); match mv.list(&q[a..b]) { Some(l) => Some([&q[..a], &l, &q[b..]].concat()), None => { gone = true; None } } });
                (!gone).then_some(x)
            });
        }
        let brk = ["brk", ["rowBreaks", "colBreaks"][mv.axis]];
        t = each(&t, brk[1], &mut |el| {
            let x = each(el, brk[0], &mut |b| reattr(b, "id", &|n| { let n: u32 = n.parse().ok()?; mv.one(n.checked_sub(1)?)?; Some(mv.edge(n).to_string()) }));
            let n = kids(&x).len().to_string();
            if n == "0" { None } else { reattr(&x, "count", &|_| Some(n.clone())).and_then(|x| reattr(&x, "manualBreakCount", &|_| Some(n.clone()))) }
        });
        for n in ["mergeCells", "hyperlinks", "dataValidations", "ignoredErrors", "protectedRanges", "cellWatches", "x14:conditionalFormattings", "x14:dataValidations", "x14:sparklines"] {
            t = recount(&t, n);
        }
        t = each(&t, "x14:sparklineGroup", &mut |el| el.contains("<x14:sparkline>").then(|| el.into()));
        for n in ["x14:sparklineGroups", "ext", "extLst"] { t = recount(&t, n) }
        t = anchors(&t, "anchor", mv);
        Ok(if bare && !o.is_empty() { [head[..head.len() - 2].trim_end(), ">", &o, "</sheetData>", &t].concat() } else { [head, o, t].concat() })
    }

    /// 파트를 갈아 끼운 뒤 시트와 이름의 목록을 다시 읽는다.
    pub(super) fn relist(&mut self) -> Res<Value> {
        let main = self.pkg.main_part().ok_or(ODD)?;
        self.pkg.size.reset();
        let l = listing(&self.pkg, &self.theme, &main)?;
        (self.sheets, self.names) = (l.sheets, l.names);
        Ok(l.meta)
    }
}

/// 옛 형식의 메모 상자. 메모의 자리는 여기에도 적혀 있다. `to`는 칸이 옮겨 간 자리, `by`는 (칸, 상자의 줄)을 받아 상자를 옮길 만큼이다.
pub(super) fn notes(text: &str, axis: usize, to: &dyn Fn(Pos) -> Option<Pos>, by: &dyn Fn(Option<Pos>, i64) -> i64) -> String {
    let first = |s: &str, n: &str| named(s, n).into_iter().next().unwrap_or_else(|| n.into());
    named(text, "shape").iter().fold(text.to_string(), |t, n| each(&t, n, &mut |el| {
        let (row, col) = (first(el, "Row"), first(el, "Column"));
        let at = number_in(el, &row).zip(number_in(el, &col));
        let x = match at { Some(k) => { let n = to(k)?; renumber(&renumber(el, &row, |_| n.0), &col, |_| n.1) } None => el.into() };
        Some(each(&x, &first(el, "Anchor"), &mut |q| {
            let (a, b) = (q.find('>')? + 1, q.rfind("</")?);
            let mut l: Vec<i64> = q[a..b].split(',').filter_map(|n| n.trim().parse().ok()).collect();
            let k = 2 * (1 - axis);
            if l.len() != 8 { return Some(q.into()) }
            let by = by(at, l[k]);
            for k in [k, k + 4] { l[k] += by }
            Some(format!("{}{}{}", &q[..a], l.iter().map(i64::to_string).collect::<Vec<_>>().join(", "), &q[b..]))
        }))
    }))
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{book, read};
    use super::*;

    #[test]
    fn formulas_without_a_value_are_counted_too() {
        let mut b = book(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>A1+1</f></c><c r="C1"><f>B1+1</f><v></v></c></row></sheetData>"#, &[]);
        b.edit(&json!({ "sheet": 0, "now": 1.0, "cells": [[3, 3, "=C1+1"]] })).unwrap();
        assert_eq!(["B1", "C1", "D4"].map(|k| read(&b).1[k][2].clone()), ["2", "3", "4"]);
    }

    #[test]
    fn tables_are_read_and_counted_again() {
        let s = r#"<sheetData><row r="1"><c r="A1" t="str"><v>값</v></c><c r="C1"><f>SUM(표[값])</f><v>6</v></c></row><row r="2"><c r="A2"><v>1</v></c></row><row r="3"><c r="A3"><v>2</v></c></row><row r="4"><c r="A4"><v>3</v></c></row></sheetData>"#;
        let mut b = book(s, &[("_rels/s.xml.rels", r#"<R><Relationship Id="t" Type="x/table" Target="t.xml"/></R>"#), ("t.xml", r#"<table id="1" name="표" displayName="표" ref="A1:A4"><tableColumns count="1"><tableColumn id="1" name="값"/></tableColumns></table>"#)]);
        b.edit(&json!({ "sheet": 0, "now": 1.0, "cells": [[1, 0, "10"]] })).unwrap();
        assert_eq!(read(&b).1["C1"][2], "15");
        assert!(b.edit(&json!({ "sheet": 0, "now": 1.0, "cells": [[0, 0, "새 제목"]] })).unwrap_err().contains("표의 제목"));
        b.edit(&json!({ "sheet": 0, "now": 1.0, "lines": { "axis": 0, "runs": [[2, 1]], "del": true } })).unwrap();
        assert_eq!(read(&b).1["C1"][2], "13");
    }

    #[test]
    fn elements_are_found_under_any_prefix() {
        let mv = Move::new(0, false, vec![[1, 2]]).unwrap();
        let v = r#"<xml><a:shapetype/><n0:shape id="1"><n2:Row>3</n2:Row><n2:Column>1</n2:Column><n2:Anchor>1, 2, 3, 4, 5, 6, 7, 8</n2:Anchor></n0:shape></xml>"#;
        assert_eq!(notes(v, 0, &|k| mv.pos(k), &|_, l| mv.near(l as u32) as i64 - l), v.replace(">3<", ">5<").replace("1, 2, 3, 4, 5, 6, 7, 8", "1, 2, 5, 4, 5, 6, 9, 8"));
        assert_eq!(formulas("<ser><f>'가'!$A$1:$A$3</f><fill/></ser>".into(), false, "가", &mv), "<ser><f>&#39;가&#39;!$A$1:$A$5</f><fill/></ser>");
        assert_eq!(anchors("<wsDr><oneCellAnchor><from><col>4</col><row>2</row></from></oneCellAnchor></wsDr>", "oneCellAnchor", &mv), "<wsDr><oneCellAnchor><from><col>4</col><row>4</row></from></oneCellAnchor></wsDr>");
    }

    fn xml(b: &Book, p: &str) -> String { b.pkg.text(p).unwrap() }

    #[test]
    fn references_follow_the_lines() {
        let row = |at, n, del| Move::new(0, del, vec![[at, n]]).unwrap();
        let col = |at, n, del| Move::new(1, del, vec![[at, n]]).unwrap();
        let l = [
            ("A1+A5+$B$6", row(4, 2, false), "A1+A7+$B$8"),
            ("SUM(A1:A5)+SUM(A5:A9)+SUM(A:A)+SUM(5:6)", row(4, 1, false), "SUM(A1:A6)+SUM(A6:A10)+SUM(A:A)+SUM(6:7)"),
            ("SUM(A1:A5)+A3+SUM(A3:B4)", row(2, 2, true), "SUM(A1:A3)+#REF!+SUM(#REF!)"),
            ("SUM(B:D)+B2+$D$2+SUM(2:3)", col(2, 1, true), "SUM(B:C)+B2+$C$2+SUM(2:3)"),
            ("IF(A5=\"A5\",LOG10(A6),가!A5)+'가'!A5+다른!A5+'It''s'!A5+[1]가!A5", row(0, 1, false), "IF(A6=\"A5\",LOG10(A7),가!A6)+'가'!A6+다른!A5+'It''s'!A5+[1]가!A5"),
            ("표[열]+Goal+A1:INDEX(A5:A6,1)", row(3, 1, false), "표[열]+Goal+A1:INDEX(A6:A7,1)"),
            ("B7:A5", row(5, 1, false), "B8:A5"),
        ];
        for (f, mv, want) in l { assert_eq!(refs(f, true, "가", &mv).as_deref(), Some(want), "{f}") }
        // 떨어진 묶음을 한 번에: 2, 4~5, 8행
        let mv = Move::new(0, true, vec![[3, 2], [1, 1], [7, 1]]).unwrap();
        assert_eq!(refs("A1+A3+A6+A9+A4+SUM(A1:A9)+SUM(A4:A6)+SUM(A2:A5)+SUM(A4:A5)", true, "가", &mv).as_deref(), Some("A1+A2+A3+A5+#REF!+SUM(A1:A5)+SUM(A3:A3)+SUM(A2:A2)+SUM(#REF!)"));
        assert_eq!([0, 1, 4, 5, 7, 8].map(|x| (mv.near(x), mv.edge(x))), [(0, 0), (1, 1), (2, 2), (2, 2), (4, 4), (4, 4)]);
        assert!(Move::new(0, true, vec![[3, 2], [4, 1]]).is_none() && Move::new(1, false, vec![[MAX_COL - 1, 2]]).is_none());
        assert_eq!(refs("A5+나!A1", false, "가", &row(0, 1, false)), None);
        assert_eq!(refs("A1:C1048576+A:XFD", true, "가", &row(3, 1, false)), None);
    }

    #[test]
    fn rows_and_columns_move_with_everything() {
        let sheet = r##"<dimension ref="A1:C4"/><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols><col min="2" max="2" width="20"/></cols><sheetData><row r="1" ht="30" customHeight="1"><c r="A1" s="1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">A1*10</f><v>10</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>20</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><f t="shared" si="0"/><v>30</v></c><c r="C3"><f>SUM(A1:A3)+Goal</f><v>9</v></c></row></sheetData><autoFilter ref="A1:C3"><filterColumn colId="1"/></autoFilter><mergeCells count="2"><mergeCell ref="A4:B5"/><mergeCell ref="D2:D3"/></mergeCells><conditionalFormatting sqref="A1:A3 C2"><cfRule type="expression"><formula>A1&gt;$A$2</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation sqref="B2"><formula1>$A$2:$A$3</formula1></dataValidation></dataValidations><hyperlinks><hyperlink ref="A2" r:id="x"/></hyperlinks>"##;
        let draw = r#"<xdr:wsDr><xdr:twoCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>5</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>7</xdr:rowOff></xdr:from><xdr:to><xdr:col>2</xdr:col><xdr:colOff>5</xdr:colOff><xdr:row>9</xdr:row><xdr:rowOff>7</xdr:rowOff></xdr:to></xdr:twoCellAnchor></xdr:wsDr>"#;
        let style = r#"<styleSheet><fonts><font/></fonts><cellXfs count="2"><xf/><xf fontId="0"/></cellXfs></styleSheet>"#;
        let more = [
            ("st.xml", style), ("_rels/s.xml.rels", r#"<R><Relationship Id="d" Type="x/drawing" Target="d.xml"/><Relationship Id="t" Type="x/table" Target="t.xml"/></R>"#), ("d.xml", draw),
            ("xl/charts/chart1.xml", "<c:f>'가'!$A$1:$A$3</c:f>"),
            ("t.xml", r#"<table id="1" name="표" displayName="표" ref="F1:G4"><autoFilter ref="F1:G4"/><tableColumns count="2"><tableColumn id="1" name="이름"/><tableColumn id="2" name="열1"/></tableColumns></table>"#),
        ];
        let mut b = book(sheet, &more);
        let was = [xml(&b, "s.xml"), xml(&b, "b.xml"), xml(&b, "t.xml")];
        let go = |b: &mut Book, axis: u32, at: u32, n: u32, del: bool| b.edit(&json!({ "sheet": 0, "now": 1.0, "lines": { "axis": axis, "runs": [[at, n]], "del": del } }));
        let r = go(&mut b, 0, 1, 2, false).unwrap();
        assert_eq!(r["book"]["sheets"], json!(["가"]));
        let t = xml(&b, "s.xml");
        for s in [
            r#"<row r="2" ht="30" customHeight="1"><c r="A2" s="1"/></row><row r="3" ht="30" customHeight="1">"#, r#"<c r="B4"><f>A4*10</f><v>20</v></c>"#, r#"<f>SUM(A1:A5)+Goal</f>"#, r#"<autoFilter ref="A1:C5">"#, r#"<mergeCell ref="A6:B7"/><mergeCell ref="D4:D5"/>"#,
            r#"sqref="A1:A5 C4"><cfRule type="expression"><formula>A1&gt;$A$4</formula>"#, r#"sqref="B4"><formula1>$A$4:$A$5</formula1>"#, r#"<hyperlink ref="A4""#, r#"ySplit="1""#,
        ] { assert!(t.contains(s), "{s}\n{t}") }
        assert!(xml(&b, "b.xml").contains("$B$5") && xml(&b, "xl/charts/chart1.xml").contains("$A$1:$A$5") && xml(&b, "t.xml").contains(r#"ref="F1:G6""#));
        assert!(xml(&b, "d.xml").contains("<xdr:row>3</xdr:row><xdr:rowOff>7") && xml(&b, "d.xml").contains("<xdr:row>11</xdr:row>"));
        assert_eq!(read(&b).1["C5"][2], "36");
        assert_eq!((&r["moved"], &b.turn(false).unwrap()["moved"]), (&json!([0, false, [[1, 2, 0]]]), &json!([0, true, [[1, 2, 0]]])));
        assert_eq!([xml(&b, "s.xml"), xml(&b, "b.xml"), xml(&b, "t.xml")], was);
        assert_eq!(b.names[&(None, "goal".into())], "'가'!$B$3");
        // 지운 행을 가리키던 수식은 깨지고 범위는 줄어든다.
        go(&mut b, 0, 1, 1, true).unwrap();
        let t = xml(&b, "s.xml");
        assert_eq!((&read(&b).1["C2"][2], t.contains("hyperlink"), t.contains("dataValidation"), t.contains("mergeCell ref=\"D")), (&json!("34"), false, false, false));
        b.turn(false).unwrap();
        // 표의 한가운데에 열을 넣으면 제목도 생긴다.
        go(&mut b, 1, 6, 1, false).unwrap();
        assert!(xml(&b, "t.xml").contains(r#"ref="F1:H4"><autoFilter ref="F1:H4"/><tableColumns count="3"><tableColumn id="1" name="이름"/><tableColumn id="3" name="열2"/>"#), "{}", xml(&b, "t.xml"));
        assert_eq!(read(&b).1["G1"][2], "열2");
        go(&mut b, 1, 1, 1, true).unwrap();
        let t = xml(&b, "s.xml");
        assert!(t.contains(r#"<autoFilter ref="A1:B3"></autoFilter>"#) && !t.contains("<cols>") && t.contains("SUM(A1:A3)+Goal"), "{t}");
        assert_eq!(read(&b).1["B3"][2], "#REF!");
        assert!(go(&mut b, 0, 0, 1, true).unwrap_err().contains("표의 제목"));
        for _ in 0..2 { b.turn(false).unwrap(); }
        assert_eq!([xml(&b, "s.xml"), xml(&b, "b.xml"), xml(&b, "t.xml")], was);
    }
}
