//! 변경 내용 추적. 넣고 지운 글을 누가 언제 고쳤는지와 함께 남기고, 남긴 것을 반영하거나 되돌린다.
//! 서식과 표의 모양을 바꾼 것은 기록하지 않는다.

use super::*;
use crate::parts::{now, utc, zone};

/// 기록에 적는 이름. 컴퓨터의 사용자 이름은 묻지 않고 파일에 남기지 않는다.
const ME: &str = "Papertab";
/// 이름을 바꾸기 전에 적은 것도 우리 것이다.
const WAS: &str = "BetterMS";
/// 반영하거나 되돌릴 것에 잠깐 붙이는 표시
const PICK: &str = "bm-pick";
/// `trackRevisions`까지의 차례. 여기에 없는 것은 모두 그 뒤에 온다.
const ORDER: [&str; 32] = [
    "writeProtection", "view", "zoom", "removePersonalInformation", "removeDateAndTime", "doNotDisplayPageBoundaries", "displayBackgroundShape", "printPostScriptOverText",
    "printFractionalCharacterWidth", "printFormsData", "embedTrueTypeFonts", "embedSystemFonts", "saveSubsetFonts", "saveFormsData", "mirrorMargins", "alignBordersAndEdges",
    "bordersDoNotSurroundHeader", "bordersDoNotSurroundFooter", "gutterAtTop", "hideSpellingErrors", "hideGrammaticalErrors", "activeWritingStyle", "proofState", "formsDesign",
    "attachedTemplate", "linkStyles", "stylePaneFormatFilter", "stylePaneSortMethod", "documentType", "mailMerge", "revisionView", "trackRevisions",
];

/// 새 기록에 적을 번호와 때
pub(super) struct Pen {
    id: u64,
    date: String,
}
impl Pen {
    pub(super) fn tag(&mut self, pre: &str, name: &str) -> Node {
        self.id += 1;
        node(&format!("<{pre}{name} {pre}id=\"{}\" {pre}author=\"{ME}\" {pre}date=\"{}\"/>", self.id - 1, self.date))
    }
}

fn change(n: &str) -> bool { matches!(n, "ins" | "del" | "moveFrom" | "moveTo") }
fn mine(n: &Node, name: &str) -> bool { n.name() == name && n.a("author").is_some_and(|a| *a == *ME || *a == *WAS) }
/// 문단 끝을 넣거나 지웠다는 표시
pub(super) fn ends(p: &Node) -> impl Iterator<Item = &Node> { p.c("pPr").and_then(|q| q.c("rPr")).into_iter().flat_map(|r| &r.kids).filter(|k| change(k.name())) }
pub(super) fn set_end(p: &mut Node, new: Vec<Node>) {
    let pre = p.pre();
    if new.is_empty() && ends(p).next().is_none() { return }
    let q = look::ppr(p);
    if q.c("rPr").is_none() { q.set(&look::PPR, "rPr", Some(node(&format!("<{pre}rPr/>")))) }
    let r = q.c_mut("rPr").unwrap();
    r.kids.retain(|k| !change(k.name()));
    r.hold().splice(0..0, new);
    if r.kids.is_empty() { q.kids.retain(|k| k.name() != "rPr") }
    if q.kids.is_empty() { p.kids.retain(|k| k.name() != "pPr") }
}
/// 뒤 문단을 붙인다. 합친 문단의 끝은 뒤 문단의 것이다.
fn fuse(a: &mut Node, b: Node) {
    let end = ends(&b).cloned().collect();
    join(a, b);
    set_end(a, end);
}

/// `path`의 조각을 `name`으로 감싼다. 옆에 내 것이 있으면 거기에 넣는다.
fn wrap(p: &mut Node, path: &[usize], name: &str, pen: &mut Pen) {
    let pre = p.pre();
    let Some((&i, up)) = path.split_last() else { return };
    let up = p.at_mut(up);
    let one = up.kids.remove(i);
    if i > 0 && mine(&up.kids[i - 1], name) { return up.kids[i - 1].hold().push(one) }
    if up.kids.get(i).is_some_and(|k| mine(k, name)) { return up.kids[i].hold().insert(0, one) }
    let mut new = pen.tag(&pre, name);
    new.hold().push(one);
    up.kids.insert(i, new);
}

/// 넣은 글 `a..b`를 내가 넣은 것으로 표시한다.
pub(super) fn inserted(p: &mut Node, a: u32, b: u32, pen: &mut Pen) {
    // 내가 넣은 글에 이어 썼으면 이미 표시되어 있다.
    if p.bits().iter().any(|k| k.from <= a && b <= k.to && (1..k.path.len()).any(|n| mine(p.at(&k.path[..n]), "ins"))) { return }
    split(p, a);
    split(p, b);
    for k in p.bits().iter().rev().filter(|k| k.run && k.from >= a && k.to <= b && k.to > k.from) {
        let own = (1..k.path.len()).find(|n| p.at(&k.path[..*n]).name() == "ins");
        let Some(n) = own else { wrap(p, &k.path, "ins", pen); continue };
        if mine(p.at(&k.path[..n]), "ins") || n + 1 != k.path.len() { continue }
        // 다른 사람이 넣은 글의 가운데면 그것을 둘로 나누고 사이에 둔다.
        let (i, j) = (k.path[n - 1], k.path[n]);
        let up = p.at_mut(&k.path[..n - 1]);
        let mut old = up.kids.remove(i);
        let mut rest = Node { open: old.open.clone(), end: old.end.clone(), kids: old.kids.split_off(j) };
        let one = rest.kids.remove(0);
        let new = [old, one, rest].into_iter().filter(|k| k.name() == "r" || !k.kids.is_empty());
        let at = i + new.clone().position(|k| k.name() == "r").unwrap_or(0);
        up.kids.splice(i..i, new);
        wrap(p, &[&k.path[..n - 1], &[at]].concat(), "ins", pen);
    }
}

/// 붙이는 것을 모두 넣은 것으로 표시한다. 표는 줄째로 남긴다.
/// shortcut: `r`이 아닌 필드와 수식은 표시하지 않아 되돌려도 남는다. 지울 때처럼 막아야 하면 여기서 살핀다.
pub(super) fn fresh(n: &mut Node, cell: bool, pen: &mut Pen) {
    match n.name() {
        "p" => {
            let (c, pre) = (n.count(), n.pre());
            inserted(n, 0, c, pen);
            if !cell { set_end(n, vec![pen.tag(&pre, "ins")]) }
        }
        "tr" => {
            let pre = n.pre();
            if n.c("trPr").is_none() { let i = n.kids.iter().position(|k| k.name() == "tc").unwrap_or(0); n.kids.insert(i, node(&format!("<{pre}trPr></{pre}trPr>"))) }
            n.c_mut("trPr").unwrap().hold().push(pen.tag(&pre, "ins"));
            n.kids.iter_mut().for_each(|k| fresh(k, true, pen));
        }
        _ => n.kids.iter_mut().for_each(|k| fresh(k, cell, pen)),
    }
}

/// `a..b`를 지운 것으로 표시한다. 내가 넣은 글은 정말로 지운다. (`a` 앞에서 사라진 자리 수, 사라진 자리 수)
fn struck(p: &mut Node, a: u32, b: u32, pen: &mut Pen) -> Res<(u32, u32)> {
    let bits = p.bits();
    let gone = gone(p, &bits, a, b);
    let mut l: Vec<(u32, u32)> = vec![];
    let mut put = |x: u32| match l.last_mut() { Some(k) if k.1 == x => k.1 += 1, _ => l.push((x, x + 1)) };
    for r in bits.iter().filter(|b| !b.out) {
        if !r.run {
            if a <= r.from && r.from < b { return Err("쪽 번호나 수식은 기록하면서 지울 수 없습니다. [변경 내용 기록]을 끄고 지워 주세요.".into()) }
            continue;
        }
        let mut n = r.from;
        for k in &p.at(&r.path).kids {
            let bone = matches!(k.name(), "fldChar" | "instrText");
            (n..n + size(k)).filter(|x| gone.iter().any(|g| g.0 <= *x && *x <= g.1) || !bone && a <= *x && *x < b).for_each(&mut put);
            n += size(k);
        }
    }
    let (mut before, mut lost) = (0, 0);
    for (x, y) in l.into_iter().rev() {
        split(p, x);
        split(p, y);
        for k in p.bits().iter().rev().filter(|k| k.from >= x && k.to <= y && k.to > k.from) {
            if (1..k.path.len()).any(|n| mine(p.at(&k.path[..n]), "ins")) {
                pluck(p, &k.path);
                lost += k.to - k.from;
                before += a.min(k.to) - a.min(k.from);
                continue;
            }
            for t in &mut p.at_mut(&k.path).kids {
                let old = t.name().to_string();
                if matches!(&*old, "t" | "instrText") { called(t, if old == "t" { "delText" } else { "delInstrText" }) }
            }
            wrap(p, &k.path, "del", pen);
        }
    }
    Ok((before, lost))
}
/// 요소의 이름만 바꾼다.
fn called(n: &mut Node, new: &str) {
    let (pre, old) = (n.pre(), n.name().to_string());
    n.open = format!("<{pre}{new}{}", &n.open[1 + pre.len() + old.len()..]);
    if !n.end.is_empty() { n.end = format!("</{pre}{new}>") }
}

impl Word {
    pub(super) fn tracks(&self) -> bool {
        let t = rel_of(&self.pkg.rels(&self.main), "settings").and_then(|p| self.pkg.text(p)).filter(|t| t.contains("trackRevisions"));
        t.and_then(|t| parse_xml(&t).ok()).is_some_and(|s| s.c("trackRevisions").is_some_and(El::on))
    }
    pub(super) fn track(&mut self, on: bool) -> Res<()> {
        let path = self.part("settings", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:settings xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"/>")?;
        let mut t = tree(&self.pkg.text(&path).ok_or(ODD)?)?;
        let s = t.iter_mut().find(|n| n.name() == "settings").ok_or(ODD)?;
        let pre = s.pre();
        s.set(&ORDER, "trackRevisions", on.then(|| node(&format!("<{pre}trackRevisions/>"))));
        let mut o = String::new();
        t.iter().for_each(|n| n.write(&mut o));
        self.pkg.parts.insert(path, o);
        Ok(())
    }
    /// 이 파트에서 쓰지 않은 번호부터 적는다.
    pub(super) fn pen(&self) -> Pen {
        let used = self.text().match_indices("id=\"").filter_map(|(i, _)| self.text()[i + 4..].split('"').next()?.parse::<u64>().ok()).max();
        // Word는 번호를 32비트로 읽는다.
        Pen { id: used.map_or(1, |n| n + 1).min(i32::MAX as u64 - 4096), date: utc(now() + zone()) }
    }

    /// 고른 곳을 지운 것으로, `text`를 넣은 것으로 남긴다. (지운 글의 앞, 넣은 글의 끝)
    pub(super) fn revise(&mut self, at: [Pos; 2], text: &str, like: &Value) -> Res<[Pos; 2]> {
        let [(p1, o1), (p2, o2)] = at;
        let list = self.among(at)?;
        let mut pen = self.pen();
        let lines: Vec<&str> = text.split('\n').collect();
        let first = lines[0].chars().count() as u32;
        let l = self.paras().to_vec();
        let (mut from, mut to, mut glue) = (at[0], at[1], vec![]);
        for i in list.into_iter().rev() {
            let mut p = self.para(i)?;
            if i == p2 && first > 0 {
                put_text(&mut p, o2, lines[0], false, like);
                inserted(&mut p, o2, o2 + first, &mut pen);
            }
            let (before, lost) = struck(&mut p, if i == p1 { o1 } else { 0 }, if i == p2 { o2 } else { u32::MAX }, &mut pen)?;
            if i == p2 { to.1 = o2 + first - lost }
            if i == p1 { from.1 -= before }
            // 표의 칸처럼 서로 다른 곳에 걸쳐 있으면 글만 지운다.
            let parted = p.c("pPr").is_some_and(|q| q.c("sectPr").is_some());
            if i != p2 && !parted && l[p1].home == l[p2].home && l[i].home == l[p2].home {
                if ends(&p).any(|k| mine(k, "ins")) { glue.push(i) } else if !ends(&p).any(|k| k.name() == "del") {
                    let mut end: Vec<Node> = ends(&p).cloned().collect();
                    end.push(pen.tag(&p.pre(), "del"));
                    set_end(&mut p, end);
                }
            }
            self.swap_text(l[i].a, l[i].b, &[p]);
        }
        self.paras = Some(places(self.text(), "p")?);
        if lines.len() > 1 {
            let (spot, p) = (self.paras()[p2], self.para(p2)?);
            let mut new;
            (new, to) = self.lines(p, to.1, &lines[1..], p2, like);
            for i in 1..new.len() {
                inserted(&mut new[i], 0, lines[i].chars().count() as u32, &mut pen);
                let end = pen.tag(&new[i - 1].pre(), "ins");
                set_end(&mut new[i - 1], vec![end]);
            }
            self.swap_text(spot.a, spot.b, &new);
            self.paras = Some(places(self.text(), "p")?);
        }
        // 내가 넣은 문단 끝을 지웠으면 정말로 이어 붙인다.
        for i in glue {
            let l = self.paras();
            let Some(j) = (i + 1..l.len()).find(|j| l[*j].a >= l[i].b).filter(|j| l[*j].home == l[i].home && self.text()[l[i].b..l[*j].a].trim().is_empty()) else { continue };
            let (a, b) = (l[i].a, l[j].b);
            let (mut p, q) = (self.para(i)?, self.para(j)?);
            let n = p.count();
            fuse(&mut p, q);
            if to.0 == j { to = (i, n + to.1) } else if to.0 > j { to.0 -= 1 }
            self.swap_text(a, b, &[p]);
            self.paras = Some(places(self.text(), "p")?);
        }
        Ok([from, to])
    }

    /// 고른 곳에 남은 변경을 반영하거나(`yes`) 되돌린다. `only`는 그 가운데 하나를 가리키는 [종류, 이름, 때]다.
    pub(super) fn settle(&mut self, at: [Pos; 2], yes: bool, ask: &Value) -> Res<[Pos; 2]> {
        let all = ask["all"] == true;
        if all {
            let parts: Vec<String> = self.pkg.rels(&self.main).values().filter(|r| !r.external && ["header", "footer", "footnotes", "endnotes"].iter().any(|k| r.kind.ends_with(k))).map(|r| r.target.clone()).chain([self.main.clone()]).collect();
            for p in parts {
                let Some(t) = self.pkg.text(&p) else { continue };
                if let Some(new) = resolved(&t, yes, true)? { self.pkg.parts.insert(p, new); }
            }
        } else {
            if !self.pick(at, ask["only"].as_array().map(|l| l.as_slice()))? { return Err("고른 곳에 남은 변경이 없습니다.".into()) }
            let new = resolved(self.text(), yes, false)?.ok_or(ODD)?;
            self.pkg.parts.insert(self.on.clone(), new);
        }
        let l = places(self.text(), "p")?;
        self.paras = Some(l);
        let no = at[0].0.min(self.paras().len().checked_sub(1).ok_or(ODD)?);
        let p = (no, at[0].1.min(self.para(no)?.count()));
        Ok([p; 2])
    }
    /// 고칠 변경에 표시를 붙인다.
    fn pick(&mut self, at: [Pos; 2], only: Option<&[Value]>) -> Res<bool> {
        let want = |n: &Node| {
            let kind = match n.name() { "ins" => "ins", "del" => "del", "moveFrom" => "from", "moveTo" => "to", k if k.ends_with("PrChange") => "fmt", _ => return false };
            only.is_none_or(|o| o.first().and_then(Value::as_str) == Some(kind) && [("author", 1), ("date", 2)].iter().all(|(k, i)| o.get(*i).and_then(Value::as_str).unwrap_or("") == n.a(k).unwrap_or_default()))
        };
        let mark = |n: &mut Node, any: &mut bool| if want(n) { n.open = with_attr(&n.open, PICK, "1"); *any = true };
        let mut any = false;
        let bare = at[0] == at[1];
        for i in self.among(at)?.into_iter().rev() {
            let mut p = self.para(i)?;
            let n = p.count();
            let (a, b) = (if i == at[0].0 { at[0].1 } else { 0 }, if i == at[1].0 { at[1].1 } else { n });
            let mut hit = false;
            for k in p.bits().iter().filter(|k| k.to > k.from && if bare { k.from <= a && a <= k.to } else { k.from < b && a < k.to }) {
                for d in 1..k.path.len() { mark(p.at_mut(&k.path[..d]), &mut hit) }
                if let Some(c) = p.at_mut(&k.path).c_mut("rPr").and_then(|r| r.c_mut("rPrChange")) { mark(c, &mut hit) }
            }
            let last = i == at[1].0;
            if let Some(q) = p.c_mut("pPr") {
                if only.is_some() || a == 0 && b == n && !bare { if let Some(c) = q.c_mut("pPrChange") { mark(c, &mut hit) } }
                // 문단의 끝까지 골랐거나 커서가 거기에 있으면 넣거나 지운 줄바꿈도 함께다.
                if !last || b == n && (only.is_some() || bare) { q.c_mut("rPr").into_iter().flat_map(|r| &mut r.kids).for_each(|k| mark(k, &mut hit)) }
            }
            if hit {
                let spot = self.paras()[i];
                self.swap_text(spot.a, spot.b, &[p]);
                any = true;
            }
        }
        if any { return Ok(true) }
        // 줄째 넣거나 지운 표의 줄
        let mut rows: Vec<Place> = places(self.text(), "tr")?.into_iter().filter(|r| self.paras()[at[0].0..=at[1].0].iter().any(|p| r.a < p.a && p.b < r.b)).collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.a));
        for r in rows {
            let mut t = tree(&self.text()[r.a..r.b])?.pop().ok_or(ODD)?;
            let mut hit = false;
            t.c_mut("trPr").into_iter().flat_map(|q| &mut q.kids).for_each(|k| mark(k, &mut hit));
            if hit { self.swap_text(r.a, r.b, &[t]); return Ok(true) }
        }
        Ok(false)
    }
}

/// 표시한 변경(`all`이면 모두)을 반영하거나 되돌린 파트. 남은 것이 없으면 `None`
fn resolved(t: &str, yes: bool, all: bool) -> Res<Option<String>> {
    if !["ins ", "del ", "moveFrom", "moveTo", "Change "].iter().any(|k| t.contains(k)) { return Ok(None) }
    let mut root = Node { kids: tree(t)?, ..Node::default() };
    resolve(&mut root, yes, all);
    let mut o = String::new();
    root.write(&mut o);
    Ok(Some(o))
}
fn resolve(n: &mut Node, yes: bool, all: bool) {
    let hit = |k: &Node| all || k.a(PICK).is_some();
    // 넣은 것을 되돌리거나 지운 것을 반영하면 사라진다.
    let dies = |k: &Node| hit(k) && matches!(k.name(), "ins" | "moveTo" | "del" | "moveFrom") && matches!(k.name(), "del" | "moveFrom") == yes;
    let (mut out, mut old, mut glue): (Vec<Node>, _, Option<Node>) = (vec![], None, None);
    for mut k in std::mem::take(&mut n.kids) {
        match k.name() {
            _ if dies(&k) => continue,
            "ins" | "del" | "moveTo" | "moveFrom" if hit(&k) => {
                resolve(&mut k, yes, all);
                if matches!(k.name(), "del" | "moveFrom") { revive(&mut k) }
                out.extend(k.kids);
                continue;
            }
            "rPrChange" | "pPrChange" | "sectPrChange" | "tblPrChange" | "tblPrExChange" | "tcPrChange" | "trPrChange" | "tblGridChange" if hit(&k) => { old = Some(k).filter(|_| !yes); continue }
            "moveFromRangeStart" | "moveFromRangeEnd" | "moveToRangeStart" | "moveToRangeEnd" | "numberingChange" if all => continue,
            "tr" if k.c("trPr").is_some_and(|q| q.kids.iter().any(dies)) => continue,
            "p" => {
                let ends_here = ends(&k).any(dies) && k.c("pPr").is_none_or(|q| q.c("sectPr").is_none());
                resolve(&mut k, yes, all);
                if let Some(mut a) = glue.take() { fuse(&mut a, k); k = a }
                if ends_here { glue = Some(k) } else { out.push(k) }
                continue;
            }
            _ => {
                let had = !k.kids.is_empty();
                resolve(&mut k, yes, all);
                if had && k.kids.is_empty() && matches!(k.name(), "rPr" | "pPr" | "trPr") { continue }
            }
        }
        if k.name() == "tbl" && k.c("tr").is_none() && !k.kids.is_empty() { continue }
        // 이어 붙일 문단이 없으면 그대로 둔다. 표 앞의 빈 문단은 뺀다.
        if !k.name().is_empty() { if let Some(a) = glue.take() { if a.count() > 0 || k.name() != "tbl" { out.push(a) } } }
        out.push(k);
    }
    out.extend(glue);
    if let Some(o) = old {
        let was = o.kids.into_iter().find(|k| !k.name().is_empty()).map_or(vec![], |k| k.kids);
        let keep = |k: &Node| match n.name() { "pPr" => matches!(k.name(), "rPr" | "sectPr"), "sectPr" => matches!(k.name(), "headerReference" | "footerReference"), "rPr" => change(k.name()), _ => false };
        let (kept, _): (Vec<Node>, Vec<Node>) = out.into_iter().partition(keep);
        out = if n.name() == "pPr" { was.into_iter().chain(kept).collect() } else { kept.into_iter().chain(was).collect() };
    }
    n.kids = out;
}
/// 지운 글을 보통 글로 되돌린다.
fn revive(n: &mut Node) {
    match n.name() { "delText" => called(n, "t"), "delInstrText" => called(n, "instrText"), _ => n.kids.iter_mut().for_each(revive) }
}
