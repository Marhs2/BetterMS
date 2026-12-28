//! PowerPoint 고치기. 바뀐 곳의 XML만 갈아 끼우고 나머지는 한 글자도 건드리지 않는다.
//! 글의 자리는 (문단, 글자)다. 문단 번호는 `슬라이드 << 16 | 그 슬라이드에서 몇 번째`이고, 글자가 아닌 것(줄바꿈·번호 필드·수식)도 자리 하나를 차지한다.
//! 도형은 슬라이드 맨 바깥에 놓인 차례로 가리킨다. 묶음은 하나로 친다.

use crate::ooxml::*;
use crate::past::Past;
use crate::raw::{clean, hits, letters, node, places, stretch, tree, with_attr, without_attr, Node, Place, ODD};
use serde_json::{json, Value};

pub use shape::KINDS;

mod grid;
mod motion;
mod notes;
mod shape;
mod slides;
#[cfg(test)]
mod tests;
mod turn;

type Pos = (usize, u32);

const PPR: [&str; 17] = [
    "lnSpc", "spcBef", "spcAft", "buClrTx", "buClr", "buSzTx", "buSzPct", "buSzPts", "buFontTx", "buFont", "buNone", "buAutoNum", "buChar", "buBlip", "tabLst", "defRPr", "extLst",
];
const RPR: [&str; 22] = [
    "ln", "noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill", "effectLst", "effectDag", "highlight", "uLnTx", "uLn", "uFillTx", "uFill", "latin", "ea", "cs", "sym", "hlinkClick", "hlinkMouseOver", "rtl", "extLst",
];
const FILLS: [&str; 6] = ["noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill"];

pub struct Deck {
    pub pkg: Package,
    main: String,
    /// 고칠 수 없는 까닭
    lock: Option<&'static str>,
    pub past: Past,
    layouts: Vec<(String, String)>,
}

impl Deck {
    pub fn new(pkg: Package, sealed: bool) -> Deck {
        let main = pkg.main_part().unwrap_or_default();
        let guard = pkg.xml(&main).is_some_and(|p| p.c("modifyVerifier").is_some());
        let lock = if sealed {
            Some("암호가 걸린 파일은 아직 고칠 수 없습니다.")
        } else if guard {
            Some("쓰기 암호가 걸린 문서라 고칠 수 없습니다. PowerPoint에서 쓰기 암호를 풀어 주세요.")
        } else {
            None
        };
        let layouts = slides::layouts(&pkg, &main);
        Deck { pkg, main, lock, past: Past::new(), layouts }
    }

    /// 새 슬라이드로 고를 수 있는 레이아웃의 이름들
    pub fn layouts(&self) -> Vec<&str> {
        self.layouts.iter().map(|l| l.1.as_str()).collect()
    }

    pub fn edit(&mut self, ask: &Value) -> Res<Value> {
        if let Some(l) = self.lock {
            return Err(l.into());
        }
        // 읽은 크기는 여는 동안만 센다.
        self.pkg.size.reset();
        let was = self.pkg.parts.clone();
        let done = if ask["swap"].is_array() { self.swaps(ask) } else if ask["at"].is_array() { self.words(ask) } else if ask["shapes"].is_object() { self.shapes(&ask["shapes"]) } else if ask["notes"].is_object() { self.notes(&ask["notes"]) } else { self.slides(&ask["slides"]) };
        match done {
            Ok((before, after)) => {
                self.past.keep(&was, &self.pkg, before, after.clone(), ask["join"] == true);
                Ok(self.past.state(after))
            }
            Err(e) => {
                self.pkg.parts = was;
                Err(e)
            }
        }
    }

    pub fn turn(&mut self, again: bool) -> Res<Value> {
        let at = self.past.turn(&mut self.pkg, again)?.unwrap_or_default();
        Ok(self.past.state(at))
    }
    pub fn saved(&mut self) {
        self.past.saved();
    }
    pub fn bytes(&self) -> Res<Vec<u8>> {
        if let Some(l) = self.lock {
            return Err(l.into());
        }
        self.pkg.size.reset();
        let (new, drop) = crate::parts::orphans(&self.pkg)?;
        self.pkg.sure(&new, &drop)
    }

    // ───────────── 글 ─────────────

    /// `n`번째 슬라이드의 파트. 고칠 수 있게 풀어 둔다.
    fn page(&mut self, n: usize) -> Res<String> {
        let path = self.paths()?.into_iter().nth(n).ok_or(ODD)?;
        self.hold(&path)?;
        Ok(path)
    }
    fn hold(&mut self, path: &str) -> Res<()> {
        if !self.pkg.parts.contains_key(path) {
            let t = self.pkg.text(path).ok_or(ODD)?;
            self.pkg.parts.insert(path.into(), t);
        }
        Ok(())
    }

    /// 여러 슬라이드의 글을 한꺼번에 바꾼다.
    fn swaps(&mut self, ask: &Value) -> Res<(Value, Value)> {
        let text = clean(ask["text"].as_str().unwrap_or("")).replace(['\n', '\u{c}'], " ");
        let l = hits(&ask["swap"])?;
        for g in l.chunk_by(|a, b| a[0] >> 16 == b[0] >> 16) {
            let path = self.page((g[0][0] >> 16) as usize)?;
            let list = places(&self.pkg.parts[&path], "p")?;
            let mut t = Text { t: self.pkg.parts.remove(&path).ok_or(ODD)?, list };
            for [p, a, b] in g {
                let p = (p & 0xffff) as usize;
                let (was, old) = (*t.list.get(p).ok_or(ODD)?, t.t.len());
                t.replace([(p, *a), (p, *b)], &text, &Value::Null)?;
                let by = t.t.len() as isize - old as isize;
                stretch(&mut t.list, was, by);
            }
            places(&t.t, "p")?;
            self.pkg.parts.insert(path, t.t);
        }
        let [p, a, _] = l[l.len() - 1];
        Ok((json!([[p, a], [p, a]]), json!([[p, a], [p, a]])))
    }

    fn words(&mut self, ask: &Value) -> Res<(Value, Value)> {
        let one = |v: &Value| Some((v[0].as_u64()? as usize, v[1].as_u64()? as u32));
        let (a, b) = (one(&ask["at"][0]).ok_or(ODD)?, one(&ask["at"][1]).ok_or(ODD)?);
        let (a, b) = if b < a { (b, a) } else { (a, b) };
        let base = a.0 & !0xffff;
        if b.0 & !0xffff != base {
            return Err("여러 슬라이드의 글을 한꺼번에 고칠 수는 없습니다.".into());
        }
        let path = self.page(base >> 16)?;
        let list = places(&self.pkg.parts[&path], "p")?;
        let at = [(a.0 - base, a.1), (b.0 - base, b.1)];
        if at[1].0 >= list.len() {
            return Err(ODD.into());
        }
        let link = ask.get("link").map(|l| l.as_str().map(crate::parts::address).transpose()).transpose()?;
        let id = match &link { Some(Some(u)) => json!(self.pkg.link(&path, u, &format!("{}/hyperlink", crate::parts::REL), true)?), _ => Value::Null };
        let mut t = Text { t: self.pkg.parts.remove(&path).ok_or(ODD)?, list };
        let after = if let Some(u) = &link {
            // 고른 것이 없으면 주소를 글로 적는다.
            let end = match u { Some(u) if at[0] == at[1] => { let e = t.replace(at, crate::parts::shown(u), &ask["as"])?; t.list = places(&t.t, "p")?; e } _ => at[1] };
            t.look([at[0], end], &json!({ "link": id })).map(|_| if at[0] == at[1] { [end; 2] } else { at })
        } else if let Some(s) = ask["text"].as_str() {
            t.replace(at, &clean(s).replace('\u{c}', ""), &ask["as"]).map(|p| [p, p])
        } else if ask["look"].is_object() {
            t.look(at, &ask["look"]).map(|_| at)
        } else if ask["para"].is_object() {
            t.shape(at, &ask["para"]).map(|_| at)
        } else if ask["table"].is_object() {
            t.table(at[0], ask["table"]["do"].as_str().unwrap_or("")).map(|p| [p, p])
        } else {
            Err("알 수 없는 고치기입니다.".into())
        }?;
        // 고친 뒤에도 자리를 셀 수 있어야 한다.
        let n = places(&t.t, "p")?.len();
        self.pkg.parts.insert(path.clone(), t.t);
        if link.is_some() { self.pkg.unlinked(&path)? }
        // 표를 지우면 커서가 있을 문단이 없다.
        let after = if after[1].0 < n { json!(after.map(|p| (p.0 + base, p.1))) } else { json!({ "slide": base >> 16, "shapes": [] }) };
        Ok((json!([a, b]), after))
    }
}

/// 슬라이드 하나의 글과 그 문단들
struct Text {
    t: String,
    list: Vec<Place>,
}

impl Text {
    fn para(&self, i: usize) -> Res<Node> {
        let p = self.list[i];
        tree(&self.t[p.a..p.b])?.pop().ok_or(ODD.into())
    }
    fn swap(&mut self, a: usize, b: usize, new: &[Node]) {
        let mut o = String::new();
        new.iter().for_each(|n| n.write(&mut o));
        self.t.replace_range(a..b, &o);
    }

    /// 고른 곳을 `text`로 바꾸고 새 커서 자리를 돌려준다.
    fn replace(&mut self, [(p1, o1), (p2, o2)]: [Pos; 2], text: &str, like: &Value) -> Res<Pos> {
        let lines: Vec<&str> = text.split('\n').collect();
        let (from, to) = (self.list[p1], self.list[p2]);
        let one = p1 == p2;
        let mut head = self.para(p1)?;
        let first = lines[0].chars().count() as u32;
        put(&mut head, o1, lines[0], !one || o2 > o1, like);
        cut(&mut head, o1 + first, if one { o2 + first } else { u32::MAX });
        let same = from.home == to.home;
        if !one {
            let mut tail = self.para(p2)?;
            cut(&mut tail, 0, o2);
            if same {
                join(&mut head, tail);
            } else {
                // 표의 칸처럼 서로 다른 곳에 걸쳐 있으면 글만 지운다.
                self.swap(to.a, to.b, &[tail]);
                for i in (p1 + 1..p2).rev() {
                    let mut p = self.para(i)?;
                    cut(&mut p, 0, u32::MAX);
                    self.swap(self.list[i].a, self.list[i].b, &[p]);
                }
            }
        }
        let mut new = vec![];
        let mut at = o1 + first;
        for t in &lines[1..] {
            let mut b = divide(&mut head, at);
            at = t.chars().count() as u32;
            put(&mut b, 0, t, true, like);
            new.push(std::mem::replace(&mut head, b));
        }
        new.push(head);
        self.swap(from.a, if same { to.b } else { from.b }, &new);
        Ok((p1 + new.len() - 1, at))
    }

    fn look(&mut self, at: [Pos; 2], set: &Value) -> Res<()> {
        for i in (at[0].0..=at[1].0).rev() {
            let mut p = self.para(i)?;
            let pre = p.pre();
            let end = count(&p);
            let (a, b) = (if i == at[0].0 { at[0].1 } else { 0 }, if i == at[1].0 { at[1].1 } else { end });
            split(&mut p, a);
            split(&mut p, b);
            for (k, from, to) in bits(&p) {
                if from >= a && to <= b && p.kids[k].name() != "m" {
                    dress(rpr(&mut p.kids[k]), set, &pre);
                }
            }
            // 문단을 다 골랐으면 끝의 서식도 바꾼다. 이어 쓸 글이 이것을 따른다.
            if a == 0 && b >= end {
                let mut e = p.c("endParaRPr").cloned().unwrap_or_else(|| node(&format!("<{pre}endParaRPr/>")));
                if set.get("link").is_none() { dress(&mut e, set, &pre) }
                p.kids.retain(|k| k.name() != "endParaRPr");
                p.hold().push(e);
            }
            self.swap(self.list[i].a, self.list[i].b, &[p]);
        }
        Ok(())
    }

    fn shape(&mut self, at: [Pos; 2], set: &Value) -> Res<()> {
        for i in (at[0].0..=at[1].0).rev() {
            let mut p = self.para(i)?;
            let pre = p.pre();
            if p.c("pPr").is_none() {
                p.hold().insert(0, node(&format!("<{pre}pPr/>")));
            }
            let q = p.c_mut("pPr").unwrap();
            let num = |q: &Node, n: &str| q.a(n).and_then(|v| v.parse::<i64>().ok());
            let put = |q: &mut Node, n: &str, v: &str| q.open = with_attr(&q.open, n, v);
            if let Some(a) = [("left", "l"), ("center", "ctr"), ("right", "r"), ("both", "just")].iter().find(|a| set["align"] == a.0) {
                put(q, "algn", a.1);
            }
            let lvl = num(q, "lvl").unwrap_or(0);
            if !set["list"].is_null() {
                q.kids.retain(|k| !matches!(k.name(), "buFontTx" | "buFont" | "buNone" | "buAutoNum" | "buChar" | "buBlip"));
                let one = |s: String| node(&format!("<{pre}{s}/>"));
                let (step, mark) = match set["list"].as_str() {
                    Some("bullet") => (285_750, one("buChar char=\"•\"".into())),
                    Some(_) => (342_900, one("buAutoNum type=\"arabicPeriod\"".into())),
                    None => (0, one("buNone".into())),
                };
                q.set(&PPR, "buFont", (step > 0).then(|| one(format!("buFont typeface=\"{}\"", if step == 342_900 { "+mj-lt" } else { "Arial" }))));
                let name = mark.name().to_string();
                q.set(&PPR, &name, Some(mark));
                put(q, "marL", &(lvl * STEP + step).to_string());
                put(q, "indent", &(-step).to_string());
            }
            if let Some(d) = set["indent"].as_i64() {
                let new = (lvl + d.signum()).clamp(0, 8);
                put(q, "lvl", &new.to_string());
                // 자리를 따로 정한 문단은 수준만 바꾸면 움직이지 않는다.
                if let Some(m) = num(q, "marL") {
                    put(q, "marL", &(m + (new - lvl) * STEP).clamp(0, 51_206_400).to_string());
                }
            }
            for (k, name, unit, rate) in [("line", "lnSpc", "spcPct", 100_000.0), ("before", "spcBef", "spcPts", 100.0), ("after", "spcAft", "spcPts", 100.0)] {
                if let Some(v) = set[k].as_f64().filter(|v| (0.0..=1584.0).contains(v)) {
                    q.set(&PPR, name, Some(node(&format!("<{pre}{name}><{pre}{unit} val=\"{}\"/></{pre}{name}>", (v * rate).round()))));
                }
            }
            self.swap(self.list[i].a, self.list[i].b, &[p]);
        }
        Ok(())
    }
}

/// 들여쓰기 한 단계 (EMU)
const STEP: i64 = 457_200;

// ───────────── 문단 속 조각 ─────────────

/// 문단의 아래 것이 차지하는 자리 수. `drawing::paragraph`가 붙이는 것과 같아야 한다.
fn room(k: &Node) -> u32 {
    match k.name() {
        "r" => letters(&said(k)).len() as u32,
        "br" | "fld" | "m" => 1,
        _ => 0,
    }
}
fn said(r: &Node) -> String {
    r.c("t").iter().flat_map(|t| &t.kids).filter(|k| !k.open.starts_with('<')).map(|k| k.open.as_str()).collect()
}
fn say(r: &mut Node, raw: String) {
    if let Some(t) = r.c_mut("t") {
        *t.hold() = vec![Node { open: raw, ..Node::default() }];
    }
}
/// (몇 번째 아래 것인지, 시작, 끝). 자리를 차지하지 않는 것은 뺀다.
fn bits(p: &Node) -> Vec<(usize, u32, u32)> {
    let mut n = 0;
    p.kids.iter().enumerate().filter_map(|(i, k)| {
        let s = room(k);
        n += s;
        (s > 0).then_some((i, n - s, n))
    }).collect()
}
fn count(p: &Node) -> u32 {
    p.kids.iter().map(room).sum()
}
fn linked(k: &Node) -> bool {
    k.c("rPr").is_some_and(|r| r.c("hlinkClick").is_some())
}
/// `rPr`과 `endParaRPr`은 이름만 다르다.
fn renamed(r: &Node, name: &str) -> Node {
    let mut n = r.clone();
    let full = format!("{}{}", r.pre(), r.name());
    n.open = n.open.replacen(&full, &format!("{}{name}", r.pre()), 1);
    n.end = n.end.replacen(&full, &format!("{}{name}", r.pre()), 1);
    n
}
fn rpr(k: &mut Node) -> &mut Node {
    let pre = k.pre();
    if k.c("rPr").is_none() {
        k.hold().insert(0, node(&format!("<{pre}rPr/>")));
    }
    k.c_mut("rPr").unwrap()
}

/// 자리 `off`에서 조각이 나뉘어 있게 한다.
fn split(p: &mut Node, off: u32) {
    if let Some((i, a, _)) = bits(p).into_iter().find(|b| b.1 < off && off < b.2) {
        let raw = said(&p.kids[i]);
        let l = letters(&raw);
        let (x, y) = l.split_at((off - a) as usize);
        let mut after = p.kids[i].clone();
        say(&mut after, y.concat());
        say(&mut p.kids[i], x.concat());
        p.kids.insert(i + 1, after);
    }
}

/// 문단의 `off`에 글을 넣는다. `right`이면 뒤 글의 서식을, 아니면 앞 글의 서식을 따른다. `like`는 그 위에 덧입힐 서식이다.
fn put(p: &mut Node, off: u32, text: &str, right: bool, like: &Value) {
    if text.is_empty() {
        return;
    }
    let pre = p.pre();
    let list = bits(p);
    let left = list.iter().find(|b| b.1 < off && off <= b.2).copied();
    let after = list.iter().find(|b| b.1 <= off && off < b.2).copied();
    let edge = left != after;
    let link = |b: &Option<(usize, u32, u32)>| b.is_some_and(|b| linked(&p.kids[b.0]));
    // 링크의 끝에 쓴 글은 링크가 되지 않는다.
    let out = edge && !(link(&left) && link(&after));
    let (a, b) = if right { (after, left) } else { (left, after) };
    let home = if out && link(&a) && b.is_some() && !link(&b) { b } else { a.or(b) };
    let plain = home.filter(|h| p.kids[h.0].name() == "r" && !(out && link(&home)) && p.kids[h.0].c("t").is_some());
    if let Some((i, a, _)) = plain.filter(|_| !like.is_object() && !text.contains('\u{b}')) {
        let raw = said(&p.kids[i]);
        let l = letters(&raw);
        let (x, y) = l.split_at((off - a) as usize);
        return say(&mut p.kids[i], [&x.concat(), &esc(text), &y.concat()].map(String::as_str).concat());
    }
    let base = home.and_then(|h| p.kids[h.0].c("rPr").cloned()).or_else(|| p.c("endParaRPr").filter(|_| home.is_none()).map(|e| renamed(e, "rPr")));
    let mut base = base.unwrap_or_else(|| node(&format!("<{pre}rPr lang=\"ko-KR\"/>")));
    if out || home.is_none() {
        base.kids.retain(|k| !matches!(k.name(), "hlinkClick" | "hlinkMouseOver"));
    }
    if like.is_object() {
        dress(&mut base, like, &pre);
    }
    split(p, off);
    let at = bits(p).iter().find(|b| b.1 >= off).map(|b| b.0);
    let at = at.or_else(|| p.kids.iter().position(|k| k.name() == "endParaRPr")).unwrap_or(p.kids.len());
    let mut new = vec![];
    for t in text.split_inclusive('\u{b}') {
        let word = t.trim_end_matches('\u{b}');
        if !word.is_empty() {
            let mut r = node(&format!("<{pre}r><{pre}t>{}</{pre}t></{pre}r>", esc(word)));
            r.kids.insert(0, base.clone());
            new.push(r);
        }
        if word.len() < t.len() {
            let mut b = node(&format!("<{pre}br></{pre}br>"));
            b.kids.push(base.clone());
            new.push(b);
        }
    }
    p.hold().splice(at..at, new);
}

/// 자리 `a..b`를 지운다. 문단이 비면 있던 글의 서식을 문단 끝에 남긴다.
fn cut(p: &mut Node, a: u32, b: u32) {
    if a >= b {
        return;
    }
    let had = p.kids.iter().rfind(|k| room(k) > 0).and_then(|k| k.c("rPr")).cloned();
    for (i, from, to) in bits(p).into_iter().rev().filter(|k| k.1 < b && k.2 > a) {
        if a <= from && to <= b {
            p.kids.remove(i);
        } else {
            let raw = said(&p.kids[i]);
            let left = letters(&raw).iter().zip(from..).filter(|(_, n)| *n < a || *n >= b).map(|l| *l.0).collect();
            say(&mut p.kids[i], left);
        }
    }
    if count(p) == 0 {
        if let Some(mut r) = had {
            r.kids.retain(|k| !matches!(k.name(), "hlinkClick" | "hlinkMouseOver"));
            p.kids.retain(|k| k.name() != "endParaRPr");
            p.hold().push(renamed(&r, "endParaRPr"));
        }
    }
}

/// `p`를 `off`에서 나누고 뒤쪽을 돌려준다.
fn divide(p: &mut Node, off: u32) -> Node {
    split(p, off);
    let mut b = p.clone();
    cut(&mut b, 0, off);
    cut(p, off, u32::MAX);
    b
}

/// 뒤 문단을 앞 문단에 붙인다. 앞이 비었으면 뒤 문단의 모양을 따른다.
fn join(a: &mut Node, b: Node) {
    if count(a) == 0 {
        *a = b;
        return;
    }
    a.kids.retain(|k| k.name() != "endParaRPr");
    a.hold().extend(b.kids.into_iter().filter(|k| k.name() != "pPr"));
}

/// 글자 서식을 입힌다. `set`에 없는 것은 그대로 둔다.
fn dress(r: &mut Node, set: &Value, pre: &str) {
    let put = |r: &mut Node, n: &str, v: &str| r.open = with_attr(&r.open, n, v);
    if set["clear"] == true {
        for a in ["b", "i", "u", "strike", "baseline", "sz", "spc", "cap", "kern"] {
            r.open = without_attr(&r.open, a);
        }
        r.kids.retain(|k| matches!(k.name(), "hlinkClick" | "hlinkMouseOver" | "extLst" | "rtl"));
    }
    if let Some(l) = set.get("link") {
        r.kids.retain(|k| !matches!(k.name(), "hlinkClick" | "hlinkMouseOver"));
        if let Some(id) = l.as_str() { r.set(&RPR, "hlinkClick", Some(node(&format!("<{pre}hlinkClick xmlns:r=\"{}\" r:id=\"{id}\"/>", crate::parts::REL)))) }
    }
    // 레이아웃이 켠 것도 꺼야 하므로 끄는 것도 적는다.
    for (key, on, off) in [("b", "1", "0"), ("i", "1", "0"), ("u", "sng", "none"), ("strike", "sngStrike", "noStrike")] {
        if let Some(v) = set[key].as_bool() {
            put(r, key, if v { on } else { off });
        }
    }
    if let Some(v) = set["up"].as_str() {
        put(r, "baseline", match v { "super" => "30000", "sub" => "-25000", _ => "0" });
    }
    if let Some(n) = set["size"].as_f64().filter(|n| (1.0..=4000.0).contains(n)) {
        put(r, "sz", &((n * 100.0).round() as i64).to_string());
    }
    if let Some(c) = set["color"].as_str() {
        r.kids.retain(|k| !FILLS.contains(&k.name()));
        r.set(&RPR, "solidFill", Rgba::hex(c).map(|_| solid(c, pre)));
    }
    if let Some(m) = set["mark"].as_str() {
        let hex = crate::docx::mark(m).and_then(|c| c.strip_prefix('#').map(str::to_uppercase));
        r.set(&RPR, "highlight", hex.map(|h| node(&format!("<{pre}highlight><{pre}srgbClr val=\"{h}\"/></{pre}highlight>"))));
    }
    if let Some(f) = set["font"].as_str().filter(|f| !f.is_empty()) {
        for n in ["latin", "ea", "cs"] {
            r.set(&RPR, n, Some(node(&format!("<{pre}{n} typeface=\"{}\"/>", esc(f)))));
        }
    }
}

fn solid(hex: &str, pre: &str) -> Node {
    node(&format!("<{pre}solidFill><{pre}srgbClr val=\"{}\"/></{pre}solidFill>", hex.trim_start_matches('#').to_uppercase()))
}
