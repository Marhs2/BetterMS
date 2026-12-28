//! 칸의 서식과 합치기, 열과 행의 크기

use super::*;

/// 요소 바로 아래의 것들: (이름, XML)
pub(super) fn kids(raw: &str) -> Vec<(&str, &str)> {
    let mut o = vec![];
    let Some(t) = tag(raw, 0).filter(|t| !t.empty) else { return o };
    let mut i = t.end;
    while let Some(at) = raw[i..].find('<').map(|n| i + n).filter(|a| !raw[*a..].starts_with("</")) {
        let Some(t) = tag(raw, at) else { break };
        let name = raw[at + 1..t.end].split([' ', '/', '>', '\n', '\r', '\t']).next().unwrap_or("");
        let end = if t.empty { Some(t.end) } else { raw[t.end..].find(&format!("</{name}>")).map(|n| t.end + n + name.len() + 3) };
        let Some(end) = end else { break };
        o.push((name, &raw[at..end]));
        i = end;
    }
    o
}

/// 아래에 있는 것 하나를 바꾸거나 넣거나(`Some`) 뺀다. `order`는 정해진 차례다.
fn set_kid(raw: &str, order: &[&str], name: &str, new: Option<String>) -> String {
    let Some(t) = tag(raw, 0) else { return raw.into() };
    let root = raw[1..t.end].split([' ', '/', '>']).next().unwrap_or("");
    let rank = |n: &str| order.iter().position(|o| *o == n).unwrap_or(order.len());
    let mut l: Vec<(&str, &str)> = kids(raw).into_iter().filter(|k| k.0 != name).collect();
    if let Some(n) = &new {
        l.insert(l.iter().position(|k| rank(k.0) > rank(name)).unwrap_or(l.len()), (name, n));
    }
    let open = raw[..t.end - 1 - t.empty as usize].trim_end();
    format!("{open}>{}</{root}>", l.iter().map(|k| k.1).collect::<String>())
}

const FONT: [&str; 15] = ["b", "i", "strike", "condense", "extend", "outline", "shadow", "u", "vertAlign", "sz", "color", "name", "family", "charset", "scheme"];
const SIDES: [&str; 5] = ["left", "right", "top", "bottom", "diagonal"];

/// 스타일 파트의 목록 하나
struct List {
    /// 여는 태그의 자리와 닫는 태그가 시작하는 자리
    at: (usize, usize, usize),
    all: Vec<String>,
    old: usize,
    seen: HashMap<String, u32>,
}

impl List {
    fn new(text: &str, name: &'static str) -> Option<List> {
        let from = text.find(&format!("<{name}"))?;
        let open = tag(text, from).filter(|t| !t.empty)?.end;
        let to = open + text[open..].find(&format!("</{name}>"))?;
        let all: Vec<String> = kids(&text[from..to]).into_iter().map(|k| k.1.to_string()).collect();
        let seen = all.iter().enumerate().rev().map(|(i, x)| (x.clone(), i as u32)).collect();
        Some(List { at: (from, open, to), old: all.len(), all, seen })
    }
    fn get(&self, i: u32) -> &str {
        self.all.get(i as usize).map_or("", |s| s)
    }
    /// 같은 것이 있으면 그 번호, 없으면 뒤에 더한다.
    fn add(&mut self, new: String) -> u32 {
        let all = &mut self.all;
        *self.seen.entry(new).or_insert_with_key(|k| { all.push(k.clone()); all.len() as u32 - 1 })
    }
}

/// 스타일 파트. 목록의 뒤에만 더하므로 있던 번호는 그대로다.
pub(super) struct Lists {
    path: String,
    text: String,
    fonts: List,
    fills: List,
    borders: List,
    xfs: List,
}

impl Lists {
    fn save(self, b: &mut Book) -> Res<()> {
        if self.xfs.all.len() > 65_000 {
            return Err("파일에 서식이 너무 많아 더 만들 수 없습니다.".into());
        }
        let mut text = self.text;
        let mut l = [self.fonts, self.fills, self.borders, self.xfs];
        l.sort_by_key(|l| std::cmp::Reverse(l.at.0));
        for l in l.iter().filter(|l| l.all.len() > l.old) {
            text.insert_str(l.at.2, &l.all[l.old..].concat());
            let open = with_attr(&text[l.at.0..l.at.1], "count", &l.all.len().to_string());
            text.replace_range(l.at.0..l.at.1, &open);
        }
        b.set_styles(self.path, text).ok_or_else(|| ODD.into())
    }
}

/// 소수 자릿수를 하나 늘리거나 줄인 형식. 수의 형식이 아니면 없다.
fn places(code: &str, up: bool) -> Option<String> {
    if code.eq_ignore_ascii_case("general") {
        return Some(if up { "0.0" } else { "0" }.into());
    }
    let mut done = false;
    let one = |part: &str| {
        // 따옴표와 대괄호 안의 글자는 형식이 아니다.
        let (mut quote, mut skip, mut last, mut dot) = (None, false, None, None);
        for (i, c) in part.char_indices() {
            match (quote, c) {
                _ if skip => skip = false,
                (Some(q), _) => if c == q { quote = None },
                (_, '"') => quote = Some('"'),
                (_, '[') => quote = Some(']'),
                (_, '\\' | '_' | '*') => skip = true,
                (_, '.') if last.is_some() && dot.is_none() => dot = Some(i),
                (_, '0' | '#' | '?') => last = Some(i),
                (_, 'E' | 'e' | '/') if last.is_some() => break,
                _ => {}
            }
        }
        let last = last? + 1;
        Some(match (dot.filter(|d| *d < last), up) {
            (Some(_), true) => [&part[..last], "0", &part[last..]].concat(),
            (None, true) => [&part[..last], ".0", &part[last..]].concat(),
            (Some(d), false) => [&part[..if last - 1 == d + 1 { d } else { last - 1 }], &part[last..]].concat(),
            (None, false) => part.into(),
        })
    };
    let l: Vec<String> = code.split(';').map(|p| one(p).inspect(|_| done = true).unwrap_or_else(|| p.into())).collect();
    done.then(|| l.join(";"))
}

/// 시트의 요소가 놓이는 차례
const ORDER: [&str; 41] = [
    "sheetPr", "dimension", "sheetViews", "sheetFormatPr", "cols", "sheetData", "sheetCalcPr", "sheetProtection", "protectedRanges", "scenarios", "autoFilter", "sortState", "dataConsolidate",
    "customSheetViews", "mergeCells", "phoneticPr", "conditionalFormatting", "dataValidations", "hyperlinks", "printOptions", "pageMargins", "pageSetup", "headerFooter", "rowBreaks", "colBreaks",
    "customProperties", "cellWatches", "ignoredErrors", "smartTags", "drawing", "legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts",
    "extLst", "AlternateContent", "/worksheet",
];

/// 시트 바로 아래의 요소가 놓인 자리
pub(super) fn piece(text: &str, name: &str) -> Option<(usize, usize)> {
    let mid = text.find("<sheetData")?;
    let after = ORDER.iter().position(|o| *o == name)? > 5;
    let (from, to) = if after { (text.rfind("</sheetData>").unwrap_or(mid), text.len()) } else { (0, mid) };
    let key = format!("<{name}");
    let at = text[from..to].match_indices(&key).map(|m| from + m.0).find(|a| matches!(text.as_bytes().get(a + key.len()), Some(b' ' | b'>' | b'/' | b'\n' | b'\r' | b'\t')))?;
    let t = tag(text, at)?;
    Some((at, if t.empty { t.end } else { t.end + text[t.end..].find(&format!("</{name}>"))? + name.len() + 3 }))
}

/// 요소를 바꾸거나 정해진 자리에 넣는다. `new`가 비면 뺀다.
pub(super) fn set_piece(text: &mut String, name: &str, new: &str) -> Res<()> {
    if let Some((a, b)) = piece(text, name) {
        text.replace_range(a..b, new);
    } else if !new.is_empty() {
        let k = ORDER.iter().position(|o| *o == name).ok_or(ODD)?;
        let at = ORDER[k + 1..].iter().find_map(|n| if *n == "sheetData" { text.find("<sheetData") } else if *n == "/worksheet" { text.rfind("</worksheet>") } else { piece(text, n).map(|p| p.0) }).ok_or(ODD)?;
        text.insert_str(at, new);
    }
    Ok(())
}

/// 자리 g에서 a와 겹치지 않는 곳: 위, 아래, 왼쪽, 오른쪽
pub(super) fn minus(g: [u32; 4], a: [u32; 4]) -> Vec<[u32; 4]> {
    let (r0, c0, r1, c1) = (g[0].max(a[0]), g[1].max(a[1]), g[2].min(a[2]), g[3].min(a[3]));
    if r0 > r1 || c0 > c1 { return vec![g] }
    let mut rest = vec![];
    if g[0] < r0 { rest.push([g[0], g[1], r0 - 1, g[3]]) }
    if g[2] > r1 { rest.push([r1 + 1, g[1], g[2], g[3]]) }
    if g[1] < c0 { rest.push([r0, g[1], r1, c0 - 1]) }
    if g[3] > c1 { rest.push([r0, c1 + 1, r1, g[3]]) }
    rest
}

pub(super) fn range(g: [u32; 4]) -> String { if g[0] == g[2] && g[1] == g[3] { name(g[0], g[1]) } else { format!("{}:{}", name(g[0], g[1]), name(g[2], g[3])) } }

pub(super) fn merges(text: &str) -> Vec<[u32; 4]> {
    piece(text, "mergeCells").map_or(vec![], |(a, b)| kids(&text[a..b]).iter().filter_map(|k| parse_range(attr(tag(k.1, 0)?.attrs, "ref")?)).collect())
}
pub(super) fn set_merges(text: &mut String, l: &[[u32; 4]]) -> Res<()> {
    let all: String = l.iter().map(|g| format!("<mergeCell ref=\"{}:{}\"/>", name(g[0], g[1]), name(g[2], g[3]))).collect();
    set_piece(text, "mergeCells", &if l.is_empty() { String::new() } else { format!("<mergeCells count=\"{}\">{all}</mergeCells>", l.len()) })
}

/// 열 a부터 b까지의 `<col>`을 바꾼다. `f`는 (열, 있던 태그)를 받는다.
pub(super) fn set_cols(text: &mut String, list: &BTreeSet<u32>, f: &mut dyn FnMut(u32, &str) -> String) -> Res<()> {
    let old = piece(text, "cols").map_or(String::new(), |(a, b)| text[a..b].into());
    let wide = piece(text, "sheetFormatPr").and_then(|(a, _)| attr(tag(text, a)?.attrs, "defaultColWidth").map(str::to_string)).unwrap_or("9.140625".into());
    let mut o: Vec<(u32, u32, String)> = vec![];
    let mut left = list.clone();
    for (_, x) in kids(&old) {
        let t = tag(x, 0).ok_or(ODD)?;
        let n = |k| attr(t.attrs, k).and_then(|v| v.parse::<u32>().ok()).filter(|n| *n > 0).ok_or(ODD);
        let (a, b) = (n("min")? - 1, n("max")? - 1);
        if a > b || b >= MAX_COL { return Err(ODD.into()) }
        // 바꿀 열이 끼어 있으면 앞뒤로 나눈다.
        let mut i = a;
        for c in list.range(a..=b) {
            left.remove(c);
            if i < *c { o.push((i, c - 1, x.into())) }
            o.push((*c, *c, f(*c, x)));
            i = c + 1;
        }
        if i <= b { o.push((i, b, x.into())) }
    }
    o.extend(left.into_iter().map(|c| (c, c, f(c, &format!("<col min=\"1\" max=\"1\" width=\"{wide}\"/>")))));
    o.sort_by_key(|c| c.0);
    // 나란히 있는 같은 것은 하나로 적는다.
    let mut l: Vec<(u32, u32, String)> = vec![];
    for (a, b, x) in o {
        let x = with_attr(&with_attr(&x, "min", "1"), "max", "1");
        match l.last_mut() { Some(p) if p.1 + 1 == a && p.2 == x => p.1 = b, _ => l.push((a, b, x)) }
    }
    let all: String = l.iter().map(|(a, b, x)| with_attr(&with_attr(x, "min", &(a + 1).to_string()), "max", &(b + 1).to_string())).collect();
    set_piece(text, "cols", &format!("<cols>{all}</cols>"))
}

/// 행들의 여는 태그를 바꾼다. 없던 행은 만든다.
pub(super) fn set_rows(text: &str, list: &BTreeSet<u32>, f: &mut dyn FnMut(u32, &str) -> String) -> Res<String> {
    let (from, to) = body(text)?.ok_or("칸이 없는 시트는 고칠 수 없습니다.")?;
    let bare = text[..from].ends_with("/>");
    let mut o = if bare { [text[..from - 2].trim_end(), ">"].concat() } else { text[..from].to_string() };
    let (mut done, mut want) = (from, list.iter().copied().peekable());
    let fresh = |o: &mut String, n: u32, f: &mut dyn FnMut(u32, &str) -> String| { *o += &f(n, &format!("<row r=\"{}\">", n + 1)); *o += "</row>" };
    for row in rows(text, (from, to)) {
        let row = row?;
        o += &text[done..row.at];
        done = row.at;
        while let Some(n) = want.next_if(|n| *n < row.n) { fresh(&mut o, n, f) }
        if want.next_if_eq(&row.n).is_some() {
            o += &f(row.n, &text[row.at..row.tag.end]);
            done = row.tag.end;
        }
    }
    o += &text[done..to];
    for n in want { fresh(&mut o, n, f) }
    o += if bare { "</sheetData>" } else { "" };
    Ok(o + &text[to..])
}

impl Book {
    fn lists(&self) -> Res<Lists> {
        let odd = "이 파일의 서식은 고칠 수 없습니다. Excel에서 다시 저장한 뒤 열어 주세요.";
        let (path, text) = self.style_part().ok_or(odd)?;
        let get = |n| List::new(&text, n).ok_or(odd);
        let (fonts, fills, borders, xfs) = (get("fonts")?, get("fills")?, get("borders")?, get("cellXfs")?);
        Ok(Lists { fonts, fills, borders, xfs, path, text })
    }

    /// 서식에 속성을 더한 새 서식의 번호
    pub(super) fn new_style(&mut self, s: u32, set: &[(&str, &str)]) -> Option<u32> {
        let mut l = self.lists().ok()?;
        let new = set.iter().fold(l.xfs.all.get(s as usize)?.clone(), |t, (k, v)| with_attr(&t, k, v));
        let n = l.xfs.add(new);
        if l.xfs.all.len() > l.xfs.old { l.save(self).ok()?; }
        Some(n)
    }

    /// 걸러진 행 사이에 흩어진 자리들(`areas`)도 한 번에 되돌릴 수 있게 입힌다.
    pub(super) fn dress_all(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let Some(l) = ask["areas"].as_array().filter(|l| !l.is_empty()) else { return self.dress(i, ask) };
        for (n, at) in l.iter().enumerate() {
            self.dress(i, &json!({ "at": at, "look": ask["look"] }))?;
            if n == 0 { continue }
            let e = &mut self.edit.undo;
            let (Some(b), Some(a)) = (e.pop(), e.pop()) else { return Err(ODD.into()) };
            // 같은 칸을 두 번 고쳤으면 처음 모습이 남아야 한다.
            let cells: BTreeMap<Pos, Option<String>> = b.cells.into_iter().chain(a.cells).flat_map(|c| c.1).collect();
            let parts: BTreeMap<String, Option<Packed>> = b.parts.into_iter().chain(a.parts).collect();
            e.push(Step { sheet: i, at: a.at, cells: if cells.is_empty() { vec![] } else { vec![(i, cells.into_iter().collect())] }, parts: parts.into_iter().collect(), moved: Value::Null, group: 0 });
        }
        Ok(self.state(i, area(&l[0])?))
    }

    /// 서식을 입힌다. `look`: { font: {이름: 값}, fill, align: {이름: 값}, code, places, border, clear }
    pub(super) fn dress(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let (a, look) = (area(&ask["at"])?, &ask["look"]);
        let text = self.text(i)?;
        self.guarded(&text, "formatCells")?;
        let whole = [a[1] == 0 && a[3] == MAX_COL - 1, a[0] == 0 && a[2] == MAX_ROW - 1];
        let kind = look["border"].as_str().unwrap_or("");
        let mut keys: BTreeSet<Pos> = if whole[0] || whole[1] { self.within(&text, &a)?.into_iter().collect() } else {
            if (a[2] - a[0] + 1) as usize * (a[3] - a[1] + 1) as usize > MOST { return Err("한 번에 고치기에는 칸이 너무 많습니다.".into()) }
            grid(&a).collect()
        };
        if kind == "none" {
            // 옆 칸이 가진 맞닿은 선도 지워야 선이 사라진다.
            keys.extend(self.within(&text, &[a[0].saturating_sub(1), a[1].saturating_sub(1), (a[2] + 1).min(MAX_ROW - 1), (a[3] + 1).min(MAX_COL - 1)])?);
        }
        let inside = |k: Pos| (a[0]..=a[2]).contains(&k.0) && (a[1]..=a[3]).contains(&k.1);
        // 왼쪽, 오른쪽, 위, 아래: 긋기, 지우기, 그대로
        let lines = |k: Pos| -> [Option<bool>; 4] {
            let edge = [k.1 == a[1], k.1 == a[3], k.0 == a[0], k.0 == a[2]];
            match kind {
                "all" => [Some(true); 4],
                "box" => edge.map(|e| e.then_some(true)),
                "bottom" => [None, None, None, edge[3].then_some(true)],
                "top" => [None, None, edge[2].then_some(true), None],
                "none" if inside(k) => [Some(false); 4],
                "none" => {
                    let (row, col) = ((a[0]..=a[2]).contains(&k.0), (a[1]..=a[3]).contains(&k.1));
                    [row && k.1 == a[3] + 1, row && k.1 + 1 == a[1], col && k.0 == a[2] + 1, col && k.0 + 1 == a[0]].map(|e| e.then_some(false))
                }
                _ => [None; 4],
            }
        };
        let cols = self.col_styles(&text)?;
        let mut was: BTreeMap<Pos, u32> = BTreeMap::new();
        patch(&text, &keys, &mut |k, old, row| {
            was.insert(k, old.map_or_else(|| row.unwrap_or_else(|| cols(k.1)), style_of));
            old.map(str::to_string)
        })?;
        let mut need: BTreeSet<(u32, [Option<bool>; 4])> = was.iter().map(|(k, s)| (*s, lines(*k))).collect();
        // 열이나 행 전체에 정해 둔 서식도 바꾼다.
        let far = lines((a[0] + 1, a[1] + 1));
        if whole[1] { need.extend((a[1]..=a[3]).map(|c| (cols(c), far))) }
        let mut lines_of: BTreeMap<u32, u32> = BTreeMap::new();
        if whole[0] && !whole[1] {
            for row in rows(&text, body(&text)?.ok_or(ODD)?) { let row = row?; if (a[0]..=a[2]).contains(&row.n) { lines_of.insert(row.n, attr(row.tag.attrs, "s").filter(|_| is_true(attr(row.tag.attrs, "customFormat"))).and_then(|s| s.parse().ok()).unwrap_or(0)); } }
            if a[2] - a[0] > 10_000 { return Err("한 번에 고치기에는 행이 너무 많습니다.".into()) }
            for r in a[0]..=a[2] { lines_of.entry(r).or_insert(0); }
            need.extend(lines_of.values().map(|s| (*s, far)));
        }
        let new = self.styled(look, &need)?;
        if whole[0] || whole[1] {
            return self.whole(i, a, |b| {
                let mut t = b.recolor(&text, &keys, &|k| new[&(was[&k], lines(k))])?;
                if whole[1] { set_cols(&mut t, &(a[1]..=a[3]).collect(), &mut |c, x| with_attr(x, "style", &new[&(cols(c), far)].to_string()))? }
                else { t = set_rows(&t, &lines_of.keys().copied().collect(), &mut |r, x| with_attr(&with_attr(x, "s", &new[&(lines_of[&r], far)].to_string()), "customFormat", "1"))? }
                b.pkg.parts.insert(b.sheets[i].path.clone(), t);
                Ok(())
            });
        }
        let mut old = vec![];
        let (t, _) = patch(&text, &keys, &mut |k, x, row| {
            old.push((k, x.map(str::to_string)));
            let s = new[&(was[&k], lines(k))];
            match x { Some(x) => Some(with_attr(x, "s", &s.to_string())), None => (s != row.unwrap_or_else(|| cols(k.1))).then(|| format!("<c r=\"{}\" s=\"{s}\"/>", name(k.0, k.1))) }
        })?;
        self.pkg.parts.insert(self.sheets[i].path.clone(), t);
        self.push(Step { sheet: i, at: a, cells: vec![(i, old)], parts: vec![], moved: Value::Null, group: 0 });
        Ok(self.state(i, a))
    }
    fn recolor(&self, text: &str, keys: &BTreeSet<Pos>, new: &dyn Fn(Pos) -> u32) -> Res<String> {
        Ok(patch(text, keys, &mut |k, x, _| x.map(|x| with_attr(x, "s", &new(k).to_string())))?.0)
    }

    /// (있던 서식, 그을 선)마다 새 서식의 번호
    pub(super) fn styled(&mut self, look: &Value, need: &BTreeSet<(u32, [Option<bool>; 4])>) -> Res<BTreeMap<(u32, [Option<bool>; 4]), u32>> {
        if look["clear"] == true { return Ok(need.iter().map(|n| (*n, 0)).collect()) }
        let mut codes: BTreeMap<u32, String> = BTreeMap::new();
        for s in need.iter().map(|n| n.0).collect::<BTreeSet<_>>() {
            let src = self.styles.codes.get(s as usize).map_or("General".into(), |c| c.src.clone());
            let day = self.styles.codes.get(s as usize).is_some_and(|c| c.date);
            let code = look["code"].as_str().map(str::to_string).or_else(|| places(&src, look["places"].as_i64()? > 0).filter(|_| !day));
            if let Some(id) = code.and_then(|c| self.code_id(&c)) { codes.insert(s, id); }
        }
        let mut l = self.lists()?;
        let mut o = BTreeMap::new();
        for (s, sides) in need {
            let mut x = l.xfs.get(*s).to_string();
            if x.is_empty() { return Err(ODD.into()) }
            let id = |x: &str, k: &str| tag(x, 0).and_then(|t| attr(t.attrs, k)?.parse().ok()).unwrap_or(0u32);
            let set = |x: &mut String, k: &str, n: u32, apply: &str| *x = with_attr(&with_attr(x, k, &n.to_string()), apply, "1");
            if let Some(f) = look["font"].as_object() {
                let mut font = l.fonts.get(id(&x, "fontId")).to_string();
                if font.is_empty() { font = "<font/>".into() }
                for (k, v) in f {
                    let v = v.as_str().unwrap_or("");
                    let new = match k.as_str() {
                        _ if v.is_empty() => None,
                        "color" => Some(format!("<color rgb=\"FF{}\"/>", esc(v))),
                        "b" | "i" | "strike" | "u" => Some(format!("<{k}/>")),
                        "name" | "sz" => Some(format!("<{k} val=\"{}\"/>", esc(v))),
                        _ => continue,
                    };
                    font = set_kid(&font, &FONT, k, new);
                    // 테마 글꼴이라는 표시가 남으면 이름을 바꿔도 소용없다.
                    if k == "name" { for k in ["family", "charset", "scheme"] { font = set_kid(&font, &FONT, k, None) } }
                }
                let n = l.fonts.add(font);
                set(&mut x, "fontId", n, "applyFont");
            }
            if let Some(c) = look["fill"].as_str() {
                let n = if c.is_empty() { 0 } else { l.fills.add(format!("<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF{}\"/><bgColor indexed=\"64\"/></patternFill></fill>", esc(c))) };
                set(&mut x, "fillId", n, "applyFill");
            }
            if sides.iter().any(Option::is_some) {
                let mut b = l.borders.get(id(&x, "borderId")).to_string();
                if b.is_empty() { b = "<border/>".into() }
                for (k, on) in SIDES.iter().zip(sides) {
                    let Some(on) = on else { continue };
                    b = match *k { "left" => set_kid(&b, &SIDES, "start", None), "right" => set_kid(&b, &SIDES, "end", None), _ => b };
                    b = set_kid(&b, &SIDES, k, Some(if *on { format!("<{k} style=\"thin\"><color indexed=\"64\"/></{k}>") } else { format!("<{k}/>") }));
                }
                let n = l.borders.add(b);
                set(&mut x, "borderId", n, "applyBorder");
            }
            if let Some(n) = codes.get(s) { x = with_attr(&with_attr(&x, "numFmtId", n), "applyNumberFormat", "1") }
            if let Some(f) = look["align"].as_object() {
                let old = kids(&x).iter().find(|k| k.0 == "alignment").map_or("<alignment/>".to_string(), |k| k.1.into());
                let new = f.iter().fold(old, |t, (k, v)| with_attr(&t, k, &esc(v.as_str().unwrap_or(""))));
                x = with_attr(&set_kid(&x, &["alignment", "protection"], "alignment", Some(new)), "applyAlignment", "1");
            }
            o.insert((*s, *sides), l.xfs.add(x));
        }
        l.save(self)?;
        Ok(o)
    }

    /// 고른 칸(`areas`)에 링크를 걸거나 뺀다. 넓게 걸린 링크는 고른 칸만 빠지고 나머지에는 남는다. `#시트!A1`은 이 파일의 칸으로 간다.
    pub(super) fn relink(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let mut text = self.text(i)?;
        self.guarded(&text, "insertHyperlinks")?;
        let list = ask["areas"].as_array().ok_or(ODD)?.iter().map(area).collect::<Res<Vec<_>>>()?;
        let at = *list.first().ok_or(ODD)?;
        let to = match ask["link"].as_str().map(str::trim) {
            Some(l) if l.starts_with('#') => {
                if l.len() < 2 || l.len() > 2000 { return Err("'#시트이름!A1'처럼 갈 칸을 적어 주세요.".into()) }
                Some(Err(l[1..].to_string()))
            }
            Some(l) => Some(Ok(crate::parts::address(l)?)),
            None => None,
        };
        if matches!(to, Some(Ok(_))) && text.contains("purl.oclc.org/ooxml/spreadsheetml") { return Err("엄격한 형식(Strict)의 파일에는 링크를 걸 수 없습니다. Excel에서 보통 통합 문서로 저장해 주세요.".into()) }
        self.whole(i, at, |b| {
            let own = b.sheets[i].path.clone();
            let mut l: Vec<String> = piece(&text, "hyperlinks").map_or(vec![], |(x, y)| kids(&text[x..y]).into_iter().map(|k| k.1.to_string()).collect());
            let mut bare = vec![];
            for a in &list {
                l = l.into_iter().flat_map(|raw| {
                    let Some(g) = tag(&raw, 0).and_then(|t| parse_range(attr(t.attrs, "ref")?)) else { return vec![raw] };
                    let (r0, c0, r1, c1) = (g[0].max(a[0]), g[1].max(a[1]), g[2].min(a[2]), g[3].min(a[3]));
                    if r0 > r1 || c0 > c1 { return vec![raw] }
                    bare.push([r0, c0, r1, c1]);
                    minus(g, *a).into_iter().map(|g| with_attr(&raw, "ref", &range(g))).collect()
                }).collect();
            }
            if let Some(to) = &to {
                let goal = match to {
                    Ok(u) => format!("xmlns:r=\"{0}\" r:id=\"{1}\"", crate::parts::REL, b.pkg.link(&own, u, &format!("{}/hyperlink", crate::parts::REL), true)?),
                    Err(p) => format!("location=\"{}\"", esc(p)),
                };
                l.extend(list.iter().map(|a| format!("<hyperlink ref=\"{}\" {goal}/>", range(*a))));
            }
            set_piece(&mut text, "hyperlinks", &if l.is_empty() { String::new() } else { format!("<hyperlinks>{}</hyperlinks>", l.concat()) })?;
            b.pkg.parts.insert(own.clone(), text);
            b.pkg.unlinked(&own)?;
            let (dress, font) = if to.is_some() { (&list, json!({ "color": crate::parts::BLUE, "u": "1" })) } else { (&bare, json!({ "color": "", "u": "" })) };
            for a in dress { b.dress(i, &json!({ "at": a, "look": { "font": font } }))?; }
            Ok(())
        })
    }

    /// 보호된 시트에서 막아 둔 일인지 본다.
    pub(super) fn guarded(&self, text: &str, what: &str) -> Res<()> {
        let p = piece(text, "sheetProtection").and_then(|(a, _)| tag(text, a));
        let shut = p.is_some_and(|t| is_true(attr(t.attrs, "sheet")) && !matches!(attr(t.attrs, what), Some("0" | "false")));
        if shut { Err("보호된 시트입니다. Excel에서 보호를 풀어야 고칠 수 있습니다.".into()) } else { Ok(()) }
    }

    /// 칸을 합치거나(`on`) 나눈다. 합치면 처음 나오는 값만 남는다.
    pub(super) fn merge(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let a = area(&ask["at"])?;
        let text = self.text(i)?;
        self.guarded(&text, "formatCells")?;
        let hit = |g: &[u32; 4]| g[0] <= a[2] && g[2] >= a[0] && g[1] <= a[3] && g[3] >= a[1];
        self.unpivoted(i, &hit)?;
        let mut l = merges(&text);
        if ask["merge"] != true {
            if !l.iter().any(hit) { return Err("합친 칸이 없습니다.".into()) }
            l.retain(|g| !hit(g));
            return self.whole(i, a, |b| { let mut t = text; set_merges(&mut t, &l)?; b.pkg.parts.insert(b.sheets[i].path.clone(), t); Ok(()) });
        }
        if a[0] == a[2] && a[1] == a[3] { return Err("합칠 칸을 둘 이상 골라 주세요.".into()) }
        if l.iter().any(|g| hit(g) && !(g[0] >= a[0] && g[1] >= a[1] && g[2] <= a[2] && g[3] <= a[3])) { return Err("다른 합친 칸에 일부만 걸쳐 있어 합칠 수 없습니다.".into()) }
        let m = self.edit.model.as_ref().expect("wake 뒤에 부른다");
        if m.tables.values().any(|t| t.at.0 == i && hit(&t.at.1)) { return Err("표 안의 칸은 합칠 수 없습니다.".into()) }
        l.retain(|g| !hit(g));
        let full: Vec<Pos> = self.within(&text, &a)?.into_iter().filter(|k| *m.get((i, k.0, k.1)) != V::None || m.formula((i, k.0, k.1)).is_some()).collect();
        let mut puts: BTreeMap<Pos, Put> = full.iter().map(|k| (*k, Put::new(V::None, None, None))).collect();
        let first = (a[0], a[1]);
        match full.first() {
            Some(k) if *k == first => { puts.remove(k); }
            Some(k) => { let at = (i, k.0, k.1); puts.insert(first, Put::new(m.get(at).clone(), m.formula(at).map(|f| (f.to_string(), m.is_array(at))), None)); }
            None => {}
        }
        l.push(a);
        self.whole(i, a, |b| {
            // 있던 합친 칸은 먼저 풀어야 그 안을 비울 수 있다.
            let mut t = text;
            set_merges(&mut t, &l[..l.len() - 1])?;
            b.pkg.parts.insert(b.sheets[i].path.clone(), t.clone());
            if !puts.is_empty() { b.change(i, &t, puts)?; }
            if ask["center"] == true { b.dress(i, &json!({ "at": [a[0], a[1], a[0], a[1]], "look": { "align": { "horizontal": "center", "vertical": "center" } } }))?; }
            let mut t = b.text(i)?;
            set_merges(&mut t, &l)?;
            b.pkg.parts.insert(b.sheets[i].path.clone(), t);
            Ok(())
        })
    }

    /// 방금 고친 칸의 글이 잘리면 그 행을 높인다. 사람이 높이를 정한 행은 그대로 둔다.
    // shortcut: 높이기만 한다. 글자를 도로 줄였을 때 낮추려면 행의 모든 칸을 재야 한다.
    pub(super) fn grow(&mut self, i: usize) -> Res<()> {
        let Some(step) = self.edit.undo.last() else { return Ok(()) };
        let keys: BTreeSet<Pos> = step.cells.iter().filter(|c| c.0 == i).flat_map(|c| c.1.iter().map(|c| c.0)).collect();
        let (at, text) = (step.at, self.text(i)?);
        let on = |r: u32, c: u32| if keys.is_empty() { at[0] <= r && r <= at[2] && at[1] <= c && c <= at[3] } else { keys.contains(&(r, c)) };
        let (first, last) = keys.first().zip(keys.last()).map_or((at[0], at[2]), |k| (k.0.0, k.1.0));
        let (joined, digit) = (merges(&text), self.styles.digit);
        let wide = piece(&text, "cols").map_or(vec![], |(a, b)| kids(&text[a..b]).iter().filter_map(|k| { let t = tag(k.1, 0)?; let n = |k| attr(t.attrs, k)?.parse::<f64>().ok(); Some((n("min")? as u32 - 1, n("max")? as u32 - 1, n("width")? * digit)) }).collect());
        let basic = piece(&text, "sheetFormatPr").and_then(|(a, _)| attr(tag(&text, a)?.attrs, "defaultColWidth")?.parse::<f64>().ok()).unwrap_or(9.0) * digit;
        let width = |c: u32| wide.iter().find(|k| k.0 <= c && c <= k.1).map_or(basic, |k| k.2);
        let mut new: BTreeMap<u32, f64> = BTreeMap::new();
        for row in rows(&text, body(&text)?.ok_or(ODD)?) {
            let row = row?;
            if row.n > last { break }
            let a = |k| attr(row.tag.attrs, k);
            // 높이가 적히지 않은 행은 여는 프로그램이 맞춘다.
            let Some(high) = a("ht").and_then(|h| h.parse::<f64>().ok()).map(|h| h / 0.75).filter(|h| *h > 0.0 && row.n >= first && !is_true(a("customHeight")) && !is_true(a("hidden"))) else { continue };
            for c in cells(&text, row.body) {
                let (c, from, to) = c?;
                if !on(row.n, c) { continue }
                let (xml, m) = (&text[from..to], joined.iter().find(|m| m[0] <= row.n && row.n <= m[2] && m[1] <= c && c <= m[3]));
                let said = match self.value(xml) { V::None => continue, V::T(t) if t.is_empty() => continue, V::T(t) => Some(t), _ => None };
                if m.is_some_and(|m| m[0] != m[2]) { continue }
                let css = self.styles.css.get(style_of(xml) as usize).map_or("", |c| c.as_str());
                let size = css.split_once("font-size:").and_then(|c| c.1.split_once("px")?.0.parse::<f64>().ok()).unwrap_or(44.0 / 3.0);
                let room = said.as_ref().filter(|_| css.contains("--wrap:1")).map(|_| m.map_or(c..=c, |m| m[1]..=m[3]).map(width).sum::<f64>());
                let need = tall(size, room, said.as_deref().unwrap_or(""));
                if need > high + 0.5 && (room.is_some() || cramped(size, high)) { new.entry(row.n).and_modify(|n| *n = n.max(need)).or_insert(need); }
            }
        }
        if new.is_empty() { return Ok(()) }
        let path = self.sheets[i].path.clone();
        let step = self.edit.undo.last_mut().expect("위에서 보았다");
        if let Some(k) = step.cells.iter().position(|c| c.0 == i) {
            // 되돌리면 행의 높이도 돌아오게 칸 대신 시트를 통째로 간직한다.
            let old = step.cells.remove(k).1;
            let mut it = old.iter();
            let (t, _) = patch(&text, &keys, &mut |_, _, _| it.next().and_then(|c| c.1.clone()))?;
            step.parts.push((path.clone(), Some(Packed::new(&t))));
        }
        let t = set_rows(&text, &new.keys().copied().collect(), &mut |r, x| with_attr(x, "ht", &number(new[&r] * 0.75)))?;
        self.pkg.parts.insert(path, t);
        Ok(())
    }

    /// 열의 폭과 행의 높이(px). 0이면 숨긴다.
    pub(super) fn sizes(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let list = |k: &str| ask[k].as_array().into_iter().flatten().filter_map(|p| Some((p[0].as_u64()? as u32, p[1].as_f64()?))).collect::<BTreeMap<u32, f64>>();
        let (w, h) = (list("w"), list("h"));
        let mut t = self.text(i)?;
        self.guarded(&t, "formatColumns")?;
        let digit = self.styles.digit;
        let hide = |x: String, n: f64| if n > 0.0 { with_attr(&x, "hidden", "0") } else { with_attr(&x, "hidden", "1") };
        let number = |n: f64| number((n * 100.0).round() / 100.0);
        if !w.is_empty() { set_cols(&mut t, &w.keys().copied().filter(|c| *c < MAX_COL).collect(), &mut |c, x| { let x = hide(x.into(), w[&c]); if w[&c] > 0.0 { with_attr(&with_attr(&x, "width", &number(w[&c] / digit)), "customWidth", "1") } else { x } })? }
        if !h.is_empty() { t = set_rows(&t, &h.keys().copied().filter(|r| *r < MAX_ROW).collect(), &mut |r, x| { let x = hide(x.into(), h[&r]); if h[&r] > 0.0 { with_attr(&with_attr(&x, "ht", &number(h[&r] * 0.75)), "customHeight", "1") } else { x } })? }
        self.whole(i, [0; 4], |b| { b.pkg.parts.insert(b.sheets[i].path.clone(), t); Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{book, read};
    use super::*;

    const STYLES: &str = r#"<styleSheet><fonts count="1"><font><sz val="11"/><color theme="1"/><name val="맑은 고딕"/><family val="2"/><scheme val="minor"/></font></fonts><fills><fill/></fills><borders><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellXfs count="2"><xf numFmtId="0" fontId="0"/><xf numFmtId="9"><protection locked="0"/></xf></cellXfs></styleSheet>"#;
    fn xml(b: &Book, p: &str) -> String { b.pkg.text(p).unwrap() }
    fn look(b: &mut Book, at: [u32; 4], l: Value) -> Value { b.edit(&json!({ "sheet": 0, "at": at, "look": l })).unwrap() }

    #[test]
    fn looks_are_added_and_undone() {
        let mut b = book(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><f>A1*2</f><v>2</v></c></row></sheetData>"#, &[("st.xml", STYLES)]);
        let was = xml(&b, "s.xml");
        let r = look(&mut b, [0, 0, 1, 1], json!({ "font": { "b": "1", "name": "바탕", "sz": "14" }, "fill": "FFFF00", "align": { "horizontal": "center" } }));
        assert_eq!(r["css"].as_array().unwrap().len(), 4);
        let s = xml(&b, "st.xml");
        assert!(s.contains(r#"<font><b/><sz val="14"/><color theme="1"/><name val="바탕"/></font>"#), "{s}");
        assert!(s.contains(r#"fillId="1" applyFill="1" applyAlignment="1"><alignment horizontal="center"/><protection locked="0"/></xf></cellXfs>"#) && s.contains("<cellXfs count=\"4\">"), "{s}");
        let c = read(&b).1;
        assert_eq!((c["A1"][1].as_u64(), c["B1"][1].as_u64(), c["A2"][1].as_u64()), (Some(2), Some(3), Some(2)));
        assert!(xml(&b, "s.xml").contains(r#"<f>A1*2</f><v>2</v>"#));
        b.turn(false).unwrap();
        assert_eq!(xml(&b, "s.xml").replace("<row r=\"2\"></row>", ""), was);
        // 있던 서식을 다시 쓴다.
        assert!(look(&mut b, [0, 0, 0, 0], json!({ "font": { "b": "1", "name": "바탕", "sz": "14" }, "fill": "FFFF00", "align": { "horizontal": "center" } }))["css"].is_null());
        look(&mut b, [0, 0, 0, 0], json!({ "clear": true }));
        assert!(xml(&b, "s.xml").contains(r#"<c r="A1" s="0">"#));
    }

    #[test]
    fn rows_grow_with_their_text() {
        let mut b = book(r#"<cols><col min="2" max="2" width="10"/></cols><sheetData><row r="1" ht="16.5"><c r="A1" t="str"><v>제목</v></c></row><row r="2" ht="16.5" customHeight="1"><c r="A2" t="str"><v>제목</v></c></row><row r="3" ht="16.5"><c r="A3" t="str"><v>제목</v></c><c r="B3" t="str"><v>칸보다 훨씬 긴 글이라 여러 줄이 됩니다</v></c></row></sheetData><mergeCells><mergeCell ref="A3:A4"/></mergeCells>"#, &[("st.xml", STYLES)]);
        let was = xml(&b, "s.xml");
        look(&mut b, [0, 0, 2, 0], json!({ "font": { "sz": "24" } }));
        // 사람이 정한 높이와 여러 행을 합친 칸은 그대로다.
        let s = xml(&b, "s.xml");
        assert!(s.contains(r#"<row r="1" ht="33">"#) && s.contains(r#"<row r="2" ht="16.5" customHeight="1">"#) && s.contains(r#"<row r="3" ht="16.5">"#), "{s}");
        look(&mut b, [2, 1, 2, 1], json!({ "align": { "wrapText": "1" } }));
        assert!(!xml(&b, "s.xml").contains(r#"<row r="3" ht="16.5">"#));
        b.turn(false).unwrap();
        assert_eq!(xml(&b, "s.xml"), s);
        b.turn(false).unwrap();
        assert_eq!(xml(&b, "s.xml"), was);
        b.turn(true).unwrap();
        assert_eq!(xml(&b, "s.xml"), s);
        // 글을 적어도 높아진다.
        b.edit(&json!({ "sheet": 0, "cells": [[0, 0, "더 긴 제목"]] })).unwrap();
        assert!(xml(&b, "s.xml").contains(r#"<row r="1" ht="33">"#));
    }

    #[test]
    fn links_split_where_cells_leave_them() {
        let mut b = book("<sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c></row></sheetData>", &[("st.xml", STYLES)]);
        let mut link = |at: Value, l: Value| b.edit(&json!({ "sheet": 0, "areas": [at], "link": l })).map(|_| { let t = xml(&b, "s.xml"); let p = piece(&t, "hyperlinks").map_or(String::new(), |(x, y)| t[x..y].to_string()); (p, b.pkg.text("_rels/s.xml.rels").unwrap_or_default()) });
        let (t, r) = link(json!([0, 0, 2, 2]), json!("a.kr")).unwrap();
        assert!(t.contains("ref=\"A1:C3\"") && r.contains("https://a.kr"), "{t} {r}");
        let (t, _) = link(json!([1, 1, 1, 1]), json!("#'가'!B2")).unwrap();
        for k in ["\"A1:C1\"", "\"A3:C3\"", "\"A2\"", "\"C2\"", "ref=\"B2\" location=\"&#39;가&#39;!B2\""] { assert!(t.contains(k), "{k} {t}") }
        assert!(link(json!([1, 1, 1, 1]), json!("#")).is_err() && link(json!([1, 1, 1, 1]), json!("file:///a")).is_err());
        let (t, r) = link(json!([0, 0, 9, 9]), Value::Null).unwrap();
        assert!(t.is_empty() && !r.contains("a.kr"), "{t} {r}");
        for _ in 0..3 { b.turn(false).unwrap(); }
        assert!(!b.dirty() && !xml(&b, "s.xml").contains("hyperlink"));
    }

    #[test]
    fn borders_and_whole_columns() {
        let mut b = book(r#"<cols><col min="1" max="3" width="20"/></cols><sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row></sheetData>"#, &[("st.xml", STYLES)]);
        look(&mut b, [0, 0, 1, 1], json!({ "border": "box" }));
        let css = |b: &Book, n: &str| b.styles.css[read(b).1[n][1].as_u64().unwrap() as usize].clone();
        assert!(css(&b, "A1").contains("border-left") && css(&b, "A1").contains("border-top") && !css(&b, "A1").contains("border-right"));
        look(&mut b, [0, 1, 0, 1], json!({ "border": "all" }));
        look(&mut b, [0, 0, 0, 0], json!({ "border": "none" }));
        assert!(!css(&b, "A1").contains("border") && !css(&b, "B1").contains("border-left") && css(&b, "B1").contains("border-top"));
        look(&mut b, [0, 1, MAX_ROW - 1, 1], json!({ "code": "@" }));
        let t = xml(&b, "s.xml");
        assert!(t.contains(r#"<col min="1" max="1" width="20"/><col min="2" max="2" width="20" style="#) && t.contains(r#"<col min="3" max="3" width="20"/>"#), "{t}");
        b.edit(&json!({ "sheet": 0, "cells": [[7, 1, "007"]] })).unwrap();
        assert_eq!(read(&b).1["B8"][2], "007");
        b.turn(false).unwrap();
        b.turn(false).unwrap();
        assert!(xml(&b, "s.xml").contains(r#"<cols><col min="1" max="3" width="20"/></cols>"#));
        let was = xml(&b, "s.xml");
        b.edit(&json!({ "sheet": 0, "areas": [[0, 0, 0, 1], [3, 0, 3, 0]], "look": { "border": "none" } })).unwrap();
        b.turn(false).unwrap();
        assert_eq!(xml(&b, "s.xml").replace("<row r=\"4\"></row>", ""), was);
        look(&mut b, [2, 0, 2, MAX_COL - 1], json!({ "fill": "00FF00" }));
        assert!(xml(&b, "s.xml").contains("customFormat=\"1\"></row>"));
    }

    #[test]
    fn merging_keeps_one_value() {
        let mut b = book(r#"<sheetData><row r="1"><c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row><row r="2"><c r="A2"><v>9</v></c></row></sheetData><pageMargins left="1"/>"#, &[("st.xml", STYLES)]);
        let was = xml(&b, "s.xml");
        b.edit(&json!({ "sheet": 0, "at": [0, 0, 1, 1], "merge": true, "center": true })).unwrap();
        let (h, c) = read(&b);
        assert_eq!((&h["merges"], &c["A1"][2], &c["C1"][2]), (&json!([[0, 0, 1, 1]]), &json!("2"), &json!("0")));
        assert!(xml(&b, "s.xml").contains("</mergeCells><pageMargins"));
        assert!(b.edit(&json!({ "sheet": 0, "at": [1, 1, 2, 2], "merge": true })).is_err());
        b.turn(false).unwrap();
        assert_eq!(xml(&b, "s.xml"), was);
        b.turn(true).unwrap();
        b.edit(&json!({ "sheet": 0, "at": [0, 0, 0, 0], "merge": false })).unwrap();
        assert_eq!(read(&b).0["merges"], json!([]));
        b.edit(&json!({ "sheet": 0, "size": { "w": [[1, 100.0], [2, 0]], "h": [[4, 40.0]] } })).unwrap();
        let h = read(&b).0;
        assert_eq!((h["cols"][0][2].as_f64(), &h["cols"][1][2], &h["heights"]), (Some(100.0), &json!(0.0), &json!([[4, 40.0]])));
    }

    #[test]
    fn decimal_places() {
        let l = [("General", true, "0.0"), ("#,##0", true, "#,##0.0"), ("\"0.\"#,##0.00_);[Red]\\-#,##0.00", false, "\"0.\"#,##0.0_);[Red]\\-#,##0.0"), ("0.0%", false, "0%"), ("0.00E+00", true, "0.000E+00")];
        for (c, up, want) in l { assert_eq!(places(c, up).as_deref(), Some(want), "{c}") }
        assert_eq!(places("@", true), None);
    }
}
