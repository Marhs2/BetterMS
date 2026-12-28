//! 서식을 지키는 복사와 붙여넣기. 조각은 원래 XML 그대로 뜨고, 다른 문서에 붙일 때는 필요한 스타일·번호·그림을 함께 옮긴다.

use super::table::{cells, nth, shell, tied, under, whole, widths};
use super::*;
use crate::clip::{asked, drawn, shaped, Block, Clip, Grid, Line, Lists, Piece};
use crate::parts::{known, names, rename, visit};
use std::collections::HashMap;

const STRICT: &str = "purl.oclc.org/ooxml/wordprocessingml";

/// 글을 쓴 자취와 자리에 매인 것을 뺀다. 넣은 것으로 표시된 글은 남기고 지운 글은 버린다.
fn pure(l: &mut Vec<Node>) {
    let mut i = 0;
    while i < l.len() {
        let n = l[i].name();
        if matches!(n, "ins" | "moveTo") { let k = std::mem::take(&mut l[i].kids); l.splice(i..=i, k); continue }
        let trace = matches!(n, "del" | "moveFrom" | "proofErr" | "sectPr" | "permStart" | "permEnd" | "lastRenderedPageBreak" | "numberingChange" | "cellIns" | "cellDel" | "cellMerge" | "tblGridChange" | "dataBinding");
        if trace || n.ends_with("PrChange") || ["moveFromRange", "moveToRange", "customXmlIns", "customXmlDel", "customXmlMove"].iter().any(|p| n.starts_with(p)) { l.remove(i); continue }
        let k = &mut l[i];
        if k.name() == "sdtPr" { k.kids.retain(|c| c.name() != "id") }
        if k.open.starts_with('<') { for a in ["paraId", "textId", "anchorId", "editId"] { if k.open.contains(a) { k.open = without_attr(&k.open, a) } } }
        pure(&mut k.kids);
        i += 1;
    }
}

fn each<'a>(l: &'a [Node], f: &mut dyn FnMut(&'a Node)) { for n in l { f(n); each(&n.kids, f) } }
/// 안쪽까지 `keep`이 거짓인 것을 뺀다.
fn sift(l: &mut Vec<Node>, keep: &dyn Fn(&Node) -> bool) {
    l.retain(|n| keep(n));
    l.iter_mut().for_each(|n| sift(&mut n.kids, keep));
}
fn tables(n: &Node) -> bool { n.name() == "tbl" }
/// 파트의 맨 위 태그
fn top_tag(t: &str) -> &str {
    let at = t.match_indices('<').map(|m| m.0).find(|i| !t[i + 1..].starts_with(['?', '!']));
    at.and_then(|i| Some(&t[i..tag(t, i)?.end])).unwrap_or("")
}
fn bare(pre: &str) -> Node { node(&format!("<{pre}p></{pre}p>")) }
fn raw(n: &Node) -> String { let mut o = String::new(); n.write(&mut o); o }

/// 한 파트의 맨 위 요소
fn root(pkg: &Package, main: &str, kind: &str) -> Node {
    rel_of(&pkg.rels(main), kind).and_then(|p| tree(&pkg.text(p)?).ok()).and_then(|l| l.into_iter().find(|n| !n.name().is_empty())).unwrap_or_default()
}
fn by<'a>(n: &'a Node, name: &str, key: &str, id: &str) -> Option<&'a Node> { n.kids.iter().find(|k| k.name() == name && k.a(key).as_deref() == Some(id)) }

/// 조각을 옮기는 동안 아는 것
struct Move<'a> {
    from: &'a Clip,
    styles: Node,
    nums: Node,
    seen: HashMap<(&'static str, String), Option<String>>,
}

impl Word {
    /// 고른 것을 떠 둔다. 문서는 바뀌지 않는다.
    pub fn copy(&mut self, ask: &Value) -> Res<Value> {
        self.pkg.size.reset();
        self.enter(ask["at"][0][0].as_u64().unwrap_or(0) as usize)?;
        let [(p1, o1), (p2, o2)] = self.span(&ask["at"])?;
        let all = tree(self.text())?;
        let top = all.iter().find(|n| !n.name().is_empty()).ok_or(ODD)?;
        let (a, b) = (nth(top, p1).ok_or(ODD)?, nth(top, p2).ok_or(ODD)?);
        let (mut nodes, mut open, mut full, grid) = (vec![], true, [true; 2], ask["only"].is_array());
        // 둘을 함께 품는 것까지 올라간다. 표의 줄이나 칸을 떼어 낼 수는 없으므로 표째로 뜬다.
        let mut n = a.iter().zip(&b).take_while(|(x, y)| x == y).count().min(a.len() - 1).min(b.len() - 1);
        if grid {
            let t = (0..=n).rev().find(|n| tables(top.at(&a[..*n]))).ok_or(ODD)?;
            nodes.push(some_cells(top.at(&a[..t]), &a[t..], &b[t..]).ok_or(ODD)?);
        } else {
            while n > 0 && !matches!(top.at(&a[..n]).name(), "body" | "tc" | "txbxContent" | "sdtContent" | "customXml") || top.at(&a[..n]).kids[a[n]].name() == "tc" || top.at(&a[..n]).kids[a[n]].name() == "tr" { n -= 1 }
            nodes = top.at(&a[..n]).kids[a[n]..=b[n]].iter().filter(|k| !k.name().is_empty()).cloned().collect();
            let own = |p: &[usize]| p.len() == n + 1;
            if own(&b) {
                let p = nodes.last_mut().ok_or(ODD)?;
                full[1] = o2 >= p.count();
                if p2 > p1 && o2 == 0 { nodes.pop(); open = false } else { cut(p, o2, u32::MAX); }
            }
            if own(&a) { full[0] = o1 == 0; if let Some(p) = nodes.first_mut() { cut(p, 0, o1); } }
        }
        pure(&mut nodes);
        let mut c = Clip::new("docx", self.pkg.snap(), top.open.clone(), nodes);
        (c.part, c.open, c.full, c.grid) = (self.on.clone(), open, full, grid);
        // 모습은 이 조각만 든 문서를 그려서 읽는다.
        let mut only = self.pkg.snap();
        let (pre, mut shown) = (top.pre(), c.nodes.clone());
        // shortcut: 머리글의 그림과 링크는 번호가 본문의 것과 달라 다른 종류의 문서로는 옮기지 않는다.
        if self.base > 0 {
            sift(&mut shown, &|n| !matches!(n.name(), "drawing" | "pict" | "object"));
            for n in &mut shown { visit(n, &mut |k| if k.name() == "hyperlink" { k.open = without_attr(&k.open, "id") }) }
        }
        let inner = shown.iter().map(raw).collect::<String>();
        let head = top.open.replacen(&format!("<{pre}{}", top.name()), &format!("<{pre}document"), 1);
        only.parts.insert(self.main.clone(), format!("{head}<{pre}body>{inner}</{pre}body></{pre}document>"));
        if let Ok(v) = super::super::open(&only, true) {
            c.blocks = v["sections"].as_array().into_iter().flatten().flat_map(|s| drawn(s["html"].as_str().unwrap_or(""), &|f| self.pkg.read(f))).collect();
        }
        Ok(c.keep())
    }

    /// 고른 곳을 떠 둔 조각이나 HTML로 바꾼다.
    pub(super) fn paste(&mut self, at: [Pos; 2], ask: &Value) -> Res<[Pos; 2]> {
        let (clip, blocks) = asked(ask);
        let col = |w: &Word, i: usize| -> Res<usize> { Ok(w.table_of(i)?.and_then(|(_, t, p)| place_of(&t, &p)).map_or(0, |p| p.1)) };
        let left = if self.only.is_some() { Some(col(self, at[0].0)?.min(col(self, at[1].0)?)) } else { None };
        let blocks = clip.as_ref().map_or(&blocks[..], |c| &c.blocks);
        if clip.is_none() && blocks.is_empty() {
            let p = self.replace(at, &clean(ask["text"].as_str().unwrap_or("")), &Value::Null)?;
            return Ok([p; 2]);
        }
        let mut spot = self.replace(at, "", &Value::Null)?;
        self.recount()?;
        let same = clip.as_ref().filter(|c| c.kind == "docx" && c.root.contains(STRICT) == self.text().contains(STRICT));
        let (new, open, full) = match (same, &clip) {
            (Some(c), _) => (self.bring(c)?, c.open, c.full),
            (_, c) => {
                let (pre, wide) = (self.para(spot.0)?.pre(), self.room(spot.0)?[0]);
                (self.build(blocks, spot.0, &pre, wide)?, c.as_ref().is_none_or(|c| c.open), c.as_ref().map_or_else(|| shaped(blocks), |c| c.full))
            }
        };
        if new.is_empty() { return Ok([spot; 2]) }
        let grid = clip.as_ref().map_or(new.len() == 1, |c| c.grid) && tables(&new[0]);
        let filled = if grid { self.fill(spot, left, &new[0])? } else { None };
        spot = match filled { Some(p) => p, None => self.lay(spot, new, open, full)? };
        Ok([spot; 2])
    }
    fn recount(&mut self) -> Res<()> { self.paras = Some(places(self.text(), "p")?); Ok(()) }

    /// 조각을 자리에 끼운다. 앞뒤에 남는 글은 첫 문단과 마지막 문단에 이어진다.
    fn lay(&mut self, (i, off): Pos, mut new: Vec<Node>, open: bool, full: [bool; 2]) -> Res<Pos> {
        let (mut p, at) = (self.para(i)?, self.paras()[i]);
        let (pre, empty) = (p.pre(), p.count() == 0);
        let end: Vec<Node> = track::ends(&p).cloned().collect();
        let mut pen = self.tracking.then(|| self.pen());
        if let Some(pen) = &mut pen { new.iter_mut().for_each(|n| track::fresh(n, false, pen)) }
        let shape = |to: &mut Node, from: &Node| {
            // 구역의 끝은 그 자리에 남는다.
            let sect = to.c("pPr").and_then(|q| q.c("sectPr")).or(from.c("pPr").and_then(|q| q.c("sectPr"))).cloned();
            to.kids.retain(|k| k.name() != "pPr");
            if let Some(q) = from.c("pPr") { to.hold().insert(0, q.clone()) }
            if let Some(s) = sect { look::ppr(to).set(&look::PPR, "sectPr", Some(s)) }
        };
        let inner = |n: Node| n.kids.into_iter().filter(|k| k.name() != "pPr");
        let text = |n: &Node| n.name() == "p";
        if open && new.len() == 1 && text(&new[0]) {
            let one = new.pop().unwrap();
            if empty && full == [true; 2] { shape(&mut p, &one) }
            let (n, tail) = (one.count(), sever(&mut p, off));
            p.hold().extend(inner(one).chain(tail));
            if self.tracking { track::set_end(&mut p, end) }
            self.swap_text(at.a, at.b, &[p]);
            return Ok((i, off + n));
        }
        let (mut a, b) = self.divide(p, off);
        let joined = self.text()[..at.a].trim_end().ends_with(&format!("</{pre}tbl>"));
        if text(&new[0]) {
            let one = new.remove(0);
            if a.count() == 0 && full[0] { shape(&mut a, &one) }
            a.hold().extend(inner(one));
            new.insert(0, a);
        } else if a.count() > 0 || joined || inner(a.clone()).next().is_some() {
            // 표 둘이 맞닿으면 Word가 하나로 합친다.
            new.insert(0, a);
        }
        let n = new.last().filter(|l| open && text(l)).map(Node::count);
        match n {
            Some(_) => {
                let l = new.last_mut().unwrap();
                if b.count() == 0 && full[1] { let s = b.c("pPr").and_then(|q| q.c("sectPr")).cloned(); if s.is_some() { look::ppr(l).set(&look::PPR, "sectPr", s) } } else { shape(l, &b) }
                l.hold().extend(inner(b));
            }
            None => new.push(b),
        }
        if let Some(pen) = &mut pen {
            if text(&new[0]) { track::set_end(&mut new[0], vec![pen.tag(&pre, "ins")]) }
            track::set_end(new.last_mut().unwrap(), end);
        }
        let no = i + new[..new.len() - 1].iter().map(paras_in).sum::<usize>();
        self.swap_text(at.a, at.b, &new);
        Ok((no, n.unwrap_or(0)))
    }

    /// 표 안이면 칸마다 채운다. 자리가 모자라거나 칸이 맞지 않으면 채우지 않는다.
    fn fill(&mut self, (i, _): Pos, left: Option<usize>, t: &Node) -> Res<Option<Pos>> {
        let Some((at, mut to, path)) = self.table_of(i)? else { return Ok(None) };
        let (rows, Some((r0, c0))) = (under(&to, "tr"), place_of(&to, &path)) else { return Ok(None) };
        let c0 = left.map_or(c0, |l| l.min(c0));
        let mut jobs = vec![];
        for (r, row) in under(t, "tr").iter().map(|r| t.at(r)).enumerate() {
            for (c, g, _) in cells(row).into_iter().filter(|c| tied(row.at(&c.0)) != Some(false)) {
                let Some(line) = rows.get(r0 + r) else { return Ok(None) };
                let Some(k) = cells(to.at(line)).into_iter().find(|k| k.1 == c0 + g && tied(to.at(line).at(&k.0)) != Some(false)) else { return Ok(None) };
                jobs.push(([&line[..], &k.0].concat(), row.at(&c)));
            }
        }
        let Some((last, _)) = jobs.last().cloned() else { return Ok(None) };
        for (k, from) in jobs {
            let one = to.at_mut(&k);
            one.kids.retain(|k| k.name() == "tcPr");
            one.hold().extend(from.kids.iter().filter(|k| k.name() != "tcPr").cloned());
        }
        if self.tracking { return Err("표의 칸을 덮어쓰는 것은 기록할 수 없습니다. [변경 내용 기록]을 끄고 붙여 주세요.".into()) }
        // 커서는 마지막 칸의 끝에 둔다.
        let base = self.paras().iter().position(|q| q.a > at.a).ok_or(ODD)?;
        let no = (0..paras_in(&to)).rev().find(|n| nth(&to, *n).is_some_and(|p| p.starts_with(&last) && p.len() == last.len() + 1)).ok_or(ODD)?;
        let end = to.at(&nth(&to, no).ok_or(ODD)?).count();
        self.swap_text(at.a, at.b, &[to]);
        Ok(Some((base + no, end)))
    }

    // ───────────── 같은 종류의 문서에서 ─────────────

    /// 조각을 이 문서에 둘 수 있게 고친다. 번호는 새로 매기고, 가리키는 것이 없으면 가져온다.
    fn bring(&mut self, c: &Clip) -> Res<Vec<Node>> {
        let mut new = c.nodes.clone();
        let main = c.pkg.main_part().ok_or(ODD)?;
        let mut m = Move { styles: root(&c.pkg, &main, "styles"), nums: root(&c.pkg, &main, "numbering"), from: c, seen: HashMap::new() };
        self.marks(&mut new, &m)?;
        self.dress_as(&mut new, &mut m)?;
        // 그림과 링크
        let text: String = new.iter().map(raw).collect();
        let (mut map, mut parts, mut lost) = (HashMap::new(), HashMap::new(), vec![]);
        for (id, target, kind, outer) in c.pkg.rels_of(&c.part) {
            if !text.contains(&format!("\"{id}\"")) { continue }
            let own = self.on.clone();
            let to = if outer { target } else if c.pkg.read(&target).is_none() { lost.push(id); continue } else { self.pkg.brought(&c.pkg, &target, &mut parts)? };
            map.insert(id, self.pkg.link(&own, &to, &kind, outer)?);
        }
        let (theirs, here) = (names(&c.root), names(top_tag(self.text())));
        let mut all = theirs.clone();
        for n in &mut new { visit(n, &mut |k| all.extend(names(&k.open))) }
        let mut id = self.next_id();
        for n in &mut new {
            visit(n, &mut |k| {
                rename(k, &all, &map);
                if k.name() == "docPr" { k.open = with_attr(&k.open, "id", &id.to_string()); id += 1 }
                if k.name() == "extLst" { k.kids.retain(|e| !e.kids.iter().any(|c| c.name() == "creationId")) }
            });
            known(n, &theirs, &here);
        }
        if !lost.is_empty() { sift(&mut new, &|n| !(matches!(n.name(), "drawing" | "pict" | "object") && lost.iter().any(|l| raw(n).contains(&format!("\"{l}\""))))) }
        Ok(new)
    }

    /// 책갈피, 메모, 각주. 잘라 내어 옮긴 것은 그대로 두고, 이미 있는 것은 겹치지 않게 빼거나 새로 만든다.
    fn marks(&mut self, new: &mut Vec<Node>, m: &Move) -> Res<()> {
        // 머리글에는 각주와 메모를 둘 수 없다.
        let home = m.from.pkg.id == self.pkg.id && self.base == 0;
        let (mut used, mut top) = (HashSet::new(), 0u64);
        each(&tree(self.text())?, &mut |n| match n.name() {
            "bookmarkStart" => { top = top.max(n.a("id").and_then(|i| i.parse().ok()).unwrap_or(0)); used.insert(("name", n.a("name").unwrap_or_default().to_lowercase())); }
            k @ ("commentReference" | "footnoteReference" | "endnoteReference") => { used.insert((match k { "commentReference" => "memo", "footnoteReference" => "foot", _ => "end" }, n.a("id").unwrap_or_default())); }
            _ => {}
        });
        // 처음과 끝이 모두 든 책갈피만 옮긴다.
        let (mut ends, mut map, mut memos) = (HashSet::new(), HashMap::new(), HashSet::new());
        each(new, &mut |n| match n.name() { "bookmarkEnd" => { ends.insert(n.a("id").unwrap_or_default()); } "commentReference" => { memos.insert(n.a("id").unwrap_or_default()); } _ => {} });
        each(new, &mut |n| if n.name() == "bookmarkStart" {
            let (id, name) = (n.a("id").unwrap_or_default(), n.a("name").unwrap_or_default().to_lowercase());
            if ends.contains(&id) && !map.contains_key(&id) && used.insert(("name", name)) { top += 1; map.insert(id, top.to_string()); }
        });
        let list = root(&self.pkg, &self.main, "comments");
        memos.retain(|i| home && !used.contains(&("memo", i.clone())) && by(&list, "comment", "id", i).is_some());
        // shortcut: 다른 문서로는 각주와 메모를 옮기지 않는다. 옮길 일이 잦으면 그 본문의 스타일과 그림까지 함께 가져온다.
        sift(new, &|n| match n.name() {
            "bookmarkStart" | "bookmarkEnd" => n.a("id").is_some_and(|i| map.contains_key(&i)),
            "commentRangeStart" | "commentRangeEnd" | "commentReference" => n.a("id").is_some_and(|i| memos.contains(&i)),
            "footnoteReference" | "endnoteReference" => home,
            _ => true,
        });
        let mut done = Ok(());
        for n in new.iter_mut() {
            visit(n, &mut |k| {
                if k.name().starts_with("bookmark") { if let Some(i) = k.a("id").and_then(|i| map.get(&i).cloned()) { set(k, "id", &i) } }
                let (kind, of) = match k.name() { "footnoteReference" => ("footnotes", "foot"), "endnoteReference" => ("endnotes", "end"), _ => return };
                let id = k.a("id").unwrap_or_default();
                if used.insert((of, id.clone())) { return }
                match self.note(kind, &id) { Ok(i) => { used.insert((of, i.clone())); set(k, "id", &i) } Err(e) => done = Err(e) }
            });
        }
        done
    }
    /// 각주의 본문을 하나 더 만들고 그 번호를 준다.
    fn note(&mut self, kind: &str, id: &str) -> Res<String> {
        let l = root(&self.pkg, &self.main, kind);
        let mut one = by(&l, &kind[..kind.len() - 1], "id", id).cloned().ok_or(ODD)?;
        let next = (l.kids.iter().filter_map(|k| k.a("id")?.parse::<i64>().ok()).max().unwrap_or(0) + 1).to_string();
        set(&mut one, "id", &next);
        pure(&mut one.kids);
        sift(&mut one.kids, &|n| !n.name().starts_with("bookmark") && !n.name().starts_with("comment"));
        let path = rel_of(&self.pkg.rels(&self.main), kind).ok_or(ODD)?.to_string();
        self.add(&path, None, |_| raw(&one))?;
        Ok(next)
    }

    /// 조각이 가리키는 스타일과 번호를 이 문서의 것으로 바꾼다.
    fn dress_as(&mut self, new: &mut [Node], m: &mut Move) -> Res<()> {
        let mut done = Ok(());
        for n in new {
            visit(n, &mut |k| {
                let mut i = 0;
                while i < k.kids.len() {
                    let one = &k.kids[i];
                    let what = match one.name() { "pStyle" | "rStyle" | "tblStyle" => "style", "numId" if k.name() == "numPr" => "num", _ => { i += 1; continue } };
                    let id = one.a("val").unwrap_or_default();
                    let to = if what == "style" { self.style_as(&id, m) } else { self.num_as(&id, m) };
                    match to { Ok(Some(v)) => { set(&mut k.kids[i], "val", &v); i += 1 } Ok(None) => { k.kids.remove(i); } Err(e) => { done = Err(e); return } }
                }
            });
        }
        done
    }
    /// 이름이 같은 스타일이 있으면 그것을 쓰고, 없으면 옮겨 온다.
    fn style_as(&mut self, id: &str, m: &mut Move) -> Res<Option<String>> {
        let key = ("style", id.to_string());
        if let Some(s) = m.seen.get(&key) { return Ok(s.clone()) }
        let Some(mut one) = by(&m.styles, "style", "styleId", id).cloned() else { return Ok(None) };
        let (kind, name) = (one.a("type"), one.val("name").unwrap_or(id.into()));
        let here = self.styles();
        let hit = here.cs("style").find(|s| s.a("type") == kind.as_deref() && s.val("name").or(s.a("styleId")).is_some_and(|n| n.eq_ignore_ascii_case(&name))).and_then(|s| s.a("styleId")).map(String::from);
        if hit.is_some() { m.seen.insert(key, hit.clone()); return Ok(hit) }
        let new = std::iter::once(id.to_string()).chain((1..).map(|n| format!("{id}_{n}"))).find(|n| !here.cs("style").any(|s| s.a("styleId") == Some(n)) && !m.seen.values().any(|v| v.as_ref() == Some(n))).unwrap();
        // 서로를 가리키는 스타일이 있으므로 먼저 적어 둔다.
        m.seen.insert(key, Some(new.clone()));
        one.open = without_attr(&one.open, "default");
        set(&mut one, "styleId", &new);
        // 이름이 없는 스타일은 다른 프로그램이 읽지 않는다.
        if one.c("name").is_none() { let pre = one.pre(); one.hold().insert(0, node(&format!("<{pre}name {pre}val=\"{}\"/>", esc(&name)))) }
        for k in ["basedOn", "next", "link"] {
            let Some(v) = one.val(k) else { continue };
            match self.style_as(&v, m)? { Some(v) => set(one.c_mut(k).unwrap(), "val", &v), None => one.kids.retain(|c| c.name() != k) }
        }
        let mut l = [one];
        self.dress_as(&mut l, m)?;
        let [mut one] = l;
        let path = self.part("styles", &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"{}\"></w:styles>", look::W))?;
        known(&mut one, &names(&m.styles.open), &names(&root(&self.pkg, &self.main, "styles").open));
        self.add(&path, None, |_| raw(&one))?;
        Ok(Some(new))
    }
    /// 같은 번호 목록이 있으면 이어 가고, 없으면 옮겨 온다.
    fn num_as(&mut self, id: &str, m: &mut Move) -> Res<Option<String>> {
        if id == "0" { return Ok(Some("0".into())) }
        let key = ("num", id.to_string());
        if let Some(s) = m.seen.get(&key) { return Ok(s.clone()) }
        let find = |l: &Node| { let n = by(l, "num", "numId", id)?.clone(); let a = by(l, "abstractNum", "abstractNumId", &n.val("abstractNumId")?)?.clone(); Some((n, a)) };
        let Some((mut num, mut abs)) = find(&m.nums) else { return Ok(None) };
        let path = self.part("numbering", &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"{}\"></w:numbering>", look::W))?;
        let here = root(&self.pkg, &self.main, "numbering");
        // 다른 문서의 목록은 똑같아도 1부터 다시 센다.
        if m.from.pkg.id == self.pkg.id && find(&here).is_some_and(|(n, a)| (raw(&n), raw(&a)) == (raw(&num), raw(&abs))) { m.seen.insert(key, Some(id.into())); return Ok(Some(id.into())) }
        let most = |tag: &str, a: &str| here.kids.iter().filter(|k| k.name() == tag).filter_map(|n| n.a(a)?.parse::<i64>().ok()).max();
        let (new, base) = ((most("num", "numId").unwrap_or(0).max(0) + 1).to_string(), (most("abstractNum", "abstractNumId").unwrap_or(-1) + 1).to_string());
        // 그림 글머리와, 다른 목록이나 스타일과 이어진 것은 뗀다.
        sift(&mut abs.kids, &|n| !matches!(n.name(), "nsid" | "styleLink" | "numStyleLink" | "pStyle" | "lvlPicBulletId"));
        set(&mut abs, "abstractNumId", &base);
        set(&mut num, "numId", &new);
        if let Some(a) = num.c_mut("abstractNumId") { set(a, "val", &base) }
        sift(&mut num.kids, &|n| !matches!(n.name(), "pStyle" | "lvlPicBulletId"));
        for n in [&mut abs, &mut num] { known(n, &names(&m.nums.open), &names(&here.open)) }
        let tail = here.c("numIdMacAtCleanup").map(|_| "numIdMacAtCleanup");
        self.add(&path, if here.c("num").is_some() { Some("num") } else { tail }, |_| raw(&abs))?;
        self.add(&path, tail, |_| raw(&num))?;
        m.seen.insert(key, Some(new.clone()));
        Ok(Some(new))
    }

    // ───────────── 다른 종류의 문서와 HTML에서 ─────────────

    fn build(&mut self, l: &[Block], at: usize, pre: &str, wide: f64) -> Res<Vec<Node>> {
        let mut o: Vec<Node> = vec![];
        let (mut lists, mut first) = (Lists::default(), Some(at));
        for b in l {
            match b {
                Block::Line(l) => {
                    let mut num = None;
                    if let Some((n, deep, _)) = l.list {
                        let id = match lists.id(l) { Some(k) => k.clone(), None => { let id = self.list(if n { "number" } else { "bullet" }, first)?; lists.add(l, id.clone()); id } };
                        num = Some((id, deep));
                    } else { lists.gap() }
                    first = None;
                    o.push(self.sentence(l, num, pre, wide)?);
                }
                Block::Grid(g) => {
                    if o.last().is_some_and(tables) { o.push(bare(pre)) }
                    first = None;
                    lists.gap();
                    o.push(self.sheet(g, at, pre, wide)?);
                }
            }
        }
        // 그림들의 번호는 한꺼번에 매긴다.
        let mut id = self.next_id();
        for n in &mut o { visit(n, &mut |k| if k.name() == "docPr" { k.open = with_attr(&k.open, "id", &id.to_string()); id += 1 }) }
        Ok(o)
    }
    fn sentence(&mut self, l: &Line, num: Option<(String, u8)>, pre: &str, wide: f64) -> Res<Node> {
        let mut p = bare(pre);
        let one = |name: &str, val: &str| Some(node(&format!("<{pre}{name} {pre}val=\"{}\"/>", esc(val))));
        if l.head > 0 { if let Some(s) = self.style(&format!("heading {}", l.head))? { look::ppr(&mut p).set(&look::PPR, "pStyle", one("pStyle", &s)) } }
        if let Some((id, deep)) = num { look::ppr(&mut p).set(&look::PPR, "numPr", Some(node(&format!("<{pre}numPr><{pre}ilvl {pre}val=\"{}\"/><{pre}numId {pre}val=\"{id}\"/></{pre}numPr>", deep.min(8))))) }
        if !l.align.is_empty() { look::ppr(&mut p).set(&look::PPR, "jc", one("jc", l.align)) }
        let (main, strict) = (self.on.clone(), self.text().contains(STRICT));
        for (k, piece) in &l.runs {
            let mut r = node(&format!("<{pre}r><{pre}rPr/></{pre}r>"));
            let q = &mut r.kids[0];
            look::dress(q, &k.set(), pre);
            if let Some(c) = &k.mark {
                let name = ["yellow", "green", "cyan", "magenta", "blue", "red", "darkBlue", "darkCyan", "darkGreen", "darkMagenta", "darkRed", "darkYellow", "darkGray", "lightGray", "black"].into_iter().find(|n| crate::docx::mark(n).is_some_and(|m| m[1..].eq_ignore_ascii_case(c)));
                match name { Some(n) => q.set(&look::RPR, "highlight", one("highlight", n)), None => q.set(&look::RPR, "shd", Some(node(&format!("<{pre}shd {pre}val=\"clear\" {pre}color=\"auto\" {pre}fill=\"{c}\"/>")))) }
            }
            let link = k.link.as_ref().filter(|_| !strict);
            if link.is_some() { look::dress(q, &json!({ "color": BLUE, "u": true }), pre) }
            if q.kids.is_empty() { r.kids.clear() }
            match piece {
                Piece::Text(t) => r.kids.extend(pieces(pre, t)),
                Piece::Pic(b, size) if !strict => { let size = crate::parts::fit(&json!({ "size": size }), 9525.0, [wide * 635.0, f64::MAX])?; r.kids.push(self.drawing(crate::parts::drawn(b.clone())?, size, pre)?) }
                Piece::Pic(..) => continue,
            }
            let r = match link {
                Some(u) => { let id = self.pkg.link(&main, u, &format!("{REL}/hyperlink"), true)?; let mut h = node(&format!("<{pre}hyperlink xmlns:r=\"{REL}\" r:id=\"{id}\"></{pre}hyperlink>")); h.kids.push(r); h }
                None => r,
            };
            p.kids.push(r);
        }
        Ok(p)
    }
    fn sheet(&mut self, g: &Grid, at: usize, pre: &str, wide: f64) -> Res<Node> {
        let cols = g.fit(15.0, wide);
        let mut t = shell(pre, &cols, &format!("<{pre}tr></{pre}tr>").repeat(g.rows));
        for r in 0..g.rows {
            let mut line: Vec<_> = g.cells.iter().filter(|c| c.at[0] <= r && r < c.at[0] + c.span[0]).collect();
            line.sort_by_key(|c| c.at[1]);
            for c in line {
                let w: f64 = cols[c.at[1]..c.at[1] + c.span[1]].iter().sum();
                let span = if c.span[1] > 1 { format!("<{pre}gridSpan {pre}val=\"{}\"/>", c.span[1]) } else { String::new() };
                let tie = match (c.span[0] > 1, r == c.at[0]) { (false, _) => String::new(), (_, true) => format!("<{pre}vMerge {pre}val=\"restart\"/>"), _ => format!("<{pre}vMerge/>") };
                let fill = c.fill.as_ref().map_or(String::new(), |f| format!("<{pre}shd {pre}val=\"clear\" {pre}color=\"auto\" {pre}fill=\"{f}\"/>"));
                let mut k = node(&format!("<{pre}tc><{pre}tcPr><{pre}tcW {pre}w=\"{w}\" {pre}type=\"dxa\"/>{span}{tie}{fill}</{pre}tcPr></{pre}tc>"));
                if r == c.at[0] { k.kids.extend(self.build(&c.body, at, pre, (w - 216.0).max(200.0))?) }
                // 칸의 끝은 늘 문단이어야 한다.
                if !k.kids.last().is_some_and(|k| k.name() == "p") { k.kids.push(bare(pre)) }
                // 본문의 문단 간격은 표에서 너무 넓다.
                for p in k.kids.iter_mut().filter(|k| k.name() == "p") { look::ppr(p).set(&look::PPR, "spacing", Some(node(&format!("<{pre}spacing {pre}before=\"0\" {pre}after=\"0\"/>")))) }
                let i = t.kids.iter().enumerate().filter(|k| k.1.name() == "tr").nth(r).map(|k| k.0).ok_or(ODD)?;
                t.kids[i].kids.push(k);
            }
        }
        Ok(t)
    }
}

fn set(n: &mut Node, name: &str, val: &str) {
    let full = tag(&n.open, 0).and_then(|t| t.attrs.split(['=', ' ', '\n', '\t', '\r']).find(|a| a.rsplit(':').next() == Some(name)).map(String::from));
    n.open = with_attr(&n.open, &full.unwrap_or_else(|| format!("{}{name}", n.pre())), &esc(val));
}

/// 표에서 경로가 든 칸의 줄과 열
fn place_of(t: &Node, path: &[usize]) -> Option<(usize, usize)> {
    let rows = under(t, "tr");
    let r = rows.iter().position(|r| path.starts_with(r))?;
    let c = cells(t.at(&rows[r])).into_iter().find(|c| path[rows[r].len()..].starts_with(&c.0))?;
    Some((r, c.1))
}
/// 두 칸을 품는 네모만 남긴 표
fn some_cells(t: &Node, a: &[usize], b: &[usize]) -> Option<Node> {
    let rows = under(t, "tr");
    let ((r0, c0), (r1, c1)) = (place_of(t, a)?, place_of(t, b)?);
    let [r0, c0, r1, c1] = whole(t, &rows, [r0.min(r1), c0.min(c1), r0.max(r1), c0.max(c1) + 1]);
    let mut o = t.clone();
    for (r, path) in rows.iter().enumerate().rev() {
        let (i, up) = path.split_last()?;
        if !(r0..=r1).contains(&r) { o.at_mut(up).kids.remove(*i); continue }
        let row = o.at_mut(path);
        for (c, g, n) in cells(row).into_iter().rev() {
            if g < c1 && c0 < g + n { continue }
            let (i, up) = c.split_last()?;
            row.at_mut(up).kids.remove(*i);
        }
        if let Some(q) = row.c_mut("trPr") { q.kids.retain(|k| !matches!(k.name(), "gridBefore" | "gridAfter" | "wBefore" | "wAfter")) }
    }
    let w = widths(t);
    let pre = t.pre();
    if let Some(g) = o.c_mut("tblGrid") { g.kids = w.iter().skip(c0).take(c1 - c0).map(|w| node(&format!("<{pre}gridCol {pre}w=\"{w}\"/>"))).collect() }
    let sum: f64 = w.iter().skip(c0).take(c1 - c0).sum();
    if let Some(q) = o.c_mut("tblPr").and_then(|q| q.c_mut("tblW")).filter(|_| sum > 0.0) { *q = node(&format!("<{pre}tblW {pre}w=\"{sum}\" {pre}type=\"dxa\"/>")) }
    Some(o)
}
