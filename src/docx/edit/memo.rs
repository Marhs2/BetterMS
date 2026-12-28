//! Word 메모: 넣기, 고치기, 답글, 해결, 지우기. 답글과 해결 여부는 commentsExtended에 메모 마지막 문단의 번호로 적는다.

use super::*;
use crate::parts::{names, now, utc};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const W15: &str = "http://schemas.microsoft.com/office/word/2012/wordml";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const LOST: &str = "메모를 찾지 못했습니다.";

/// 메모에 적을 글
pub(crate) fn said(v: &Value) -> Res<String> {
    let t = clean(v.as_str().unwrap_or("")).replace('\u{c}', " ");
    if t.trim().is_empty() { return Err("메모에 적을 글이 없습니다.".into()) }
    if t.chars().count() > 30_000 { return Err("메모가 너무 깁니다.".into()) }
    Ok(t)
}

/// 메모 표시 하나: (이름, 번호, 적힌 곳)
fn marks(t: &str) -> Vec<(&str, String, usize, usize)> {
    t.match_indices("comment").filter_map(|(i, _)| {
        let a = t[..i].rfind('<').filter(|a| t[a + 1..i].is_empty() || t[a + 1..i].ends_with(':') && !t[a + 1..i].contains([' ', '>']))?;
        let g = tag(t, a)?;
        let name = &t[i..g.attrs.as_ptr() as usize - t.as_ptr() as usize];
        let shut = format!("</{}{name}>", &t[a + 1..i]);
        let b = if g.empty { g.end } else { g.end + t[g.end..].starts_with(&shut).then_some(shut.len())? };
        matches!(name, "commentRangeStart" | "commentRangeEnd" | "commentReference").then(|| Some((name, Node { open: t[a..g.end].into(), ..Node::default() }.a("id")?, a, b)))?
    }).collect()
}

/// 고치다가 짝을 잃은 범위 표시를 뺀다. 처음부터 짝이 없던 것은 그대로 둔다.
pub(super) fn sweep(was: &str, now: &str) -> Option<String> {
    if !was.contains("commentRange") && !now.contains("commentRange") { return None }
    let whole = |l: &[(&str, String, usize, usize)]| -> HashSet<String> {
        let has = |n: &str| l.iter().filter(|m| m.0 == n).map(|m| m.1.clone()).collect::<HashSet<_>>();
        &(&has("commentRangeStart") & &has("commentRangeEnd")) & &has("commentReference")
    };
    let l = marks(now);
    let gone = &whole(&marks(was)) - &whole(&l);
    let mut o = now.to_string();
    let hit: Vec<_> = l.iter().filter(|m| m.0 != "commentReference" && gone.contains(&m.1)).collect();
    hit.iter().rev().for_each(|m| o.replace_range(m.2..m.3, ""));
    (!hit.is_empty()).then_some(o)
}

/// `uri`의 앞붙이. 없으면 `want`로 알리고, 모르는 프로그램이 건너뛰게 적어 둔다.
fn space(root: &mut Node, uri: &str, want: &str) -> Res<String> {
    let l = names(&root.open);
    if let Some(n) = l.iter().find(|n| n.1 == uri && !n.0.is_empty()) { return Ok(format!("{}:", n.0)) }
    if l.iter().any(|n| n.0 == want) { return Err(ODD.into()) }
    root.open = with_attr(&root.open, &format!("xmlns:{want}"), uri);
    if uri == MC { return Ok(format!("{want}:")) }
    let mc = space(root, MC, "mc")?;
    let list = root.a("Ignorable").map_or(want.into(), |v| format!("{v} {want}"));
    root.open = with_attr(&root.open, &format!("{mc}Ignorable"), &list);
    Ok(format!("{want}:"))
}

/// 메모를 찾는 열쇠: 마지막 문단의 번호
fn key(c: &Node) -> Option<String> { c.kids.iter().rev().find_map(|p| p.a("paraId")) }
fn has(n: &Node, id: &str) -> bool { n.a("id").as_deref() == Some(id) }

/// `hit`인 것 바로 뒤에 넣는다.
fn after(n: &mut Node, hit: &dyn Fn(&Node) -> bool, new: &mut Vec<Node>) {
    if let Some(i) = n.kids.iter().position(hit) { let l = std::mem::take(new); n.kids.splice(i + 1..i + 1, l); }
    for k in &mut n.kids { if new.is_empty() { return } after(k, hit, new) }
}

/// 자리 `off`에 자리 없는 것을 끼운다. 묶음의 가장자리면 그 바깥에 둔다. `head`이면 뒤 글에, 아니면 앞 글에 붙인다.
fn wedge(p: &mut Node, off: u32, head: bool, new: Vec<Node>) {
    split(p, off);
    let l = p.bits();
    let left = l.iter().rfind(|b| b.to <= off && b.to > b.from);
    let right = l.iter().find(|b| b.from >= off && b.to > b.from);
    let (hit, side) = if head { right.map(|b| (b, 0)).or(left.map(|b| (b, 1))) } else { left.map(|b| (b, 1)).or(right.map(|b| (b, 0))) }.unzip();
    let Some(mut path) = hit.map(|b| b.path.clone()) else {
        let at = p.kids.iter().rposition(|k| k.name() == "pPr").map_or(0, |i| i + 1);
        p.hold().splice(at..at, new);
        return;
    };
    let side = side.unwrap();
    while path.len() > 1 {
        let (i, up) = path.split_last().unwrap();
        let home = p.at(up);
        let edge = if side == 0 { home.kids[..*i].iter().all(|k| k.name().is_empty()) } else { home.kids[i + 1..].iter().all(|k| k.name().is_empty()) };
        if !edge && home.name() != "sdtContent" { break }
        path.pop();
    }
    let (i, up) = path.split_last().unwrap();
    p.at_mut(up).kids.splice(i + side..i + side, new);
}

impl Word {
    pub(super) fn memo(&mut self, at: [Pos; 2], ask: &Value) -> Res<[Pos; 2]> {
        if self.text().contains("purl.oclc.org/ooxml/wordprocessingml") {
            return Err("엄격한 형식(Strict)의 파일에는 메모를 넣을 수 없습니다. Word에서 보통 문서로 저장해 주세요.".into());
        }
        let id = ask["id"].as_str().unwrap_or("");
        match ask["do"].as_str() {
            Some("add") => self.pin(at, &said(&ask["text"])?),
            Some("edit") => self.reword(id, &said(&ask["text"])?).map(|()| at),
            Some("reply") => self.answer(at, id, &said(&ask["text"])?),
            Some("done") => self.settle(id, ask["on"] == true).map(|()| at),
            Some("del") => self.unpin(at, id),
            _ => Err("알 수 없는 고치기입니다.".into()),
        }
    }

    /// 파트 하나를 펼쳐 고친다. `f`는 맨 바깥 요소를 받는다.
    fn change<T>(&mut self, part: &str, f: impl FnOnce(&mut Node) -> Res<T>) -> Res<T> {
        let mut l = tree(&self.pkg.text(part).ok_or(ODD)?)?;
        let v = f(l.iter_mut().find(|n| !n.name().is_empty()).ok_or(ODD)?)?;
        let mut o = String::new();
        l.iter().for_each(|n| n.write(&mut o));
        self.pkg.parts.insert(part.into(), o);
        Ok(v)
    }
    fn side(&self, kind: &str) -> Option<String> { rel_of(&self.pkg.rels(&self.main), kind).map(str::to_string) }
    fn notes(&mut self) -> Res<String> {
        self.part("comments", &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:comments xmlns:w=\"{W}\" xmlns:mc=\"{MC}\" xmlns:w14=\"{W14}\" mc:Ignorable=\"w14\"></w:comments>"))
    }
    /// 답글과 해결 여부를 적는 파트
    fn threads(&mut self) -> Res<String> {
        if let Some(p) = self.side("commentsExtended") { return Ok(p) }
        let dir = self.main.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
        let path = Some(format!("{dir}commentsExtended.xml")).filter(|p| !self.pkg.list().contains(p)).unwrap_or_else(|| self.pkg.fresh(&format!("{dir}commentsExtended"), "xml"));
        let (_, more) = linked(&self.pkg, &self.main, &path, "http://schemas.microsoft.com/office/2011/relationships/commentsExtended", "application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml")?;
        self.pkg.parts.extend(more);
        self.pkg.parts.insert(path.clone(), format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w15:commentsEx xmlns:w15=\"{W15}\" xmlns:mc=\"{MC}\" mc:Ignorable=\"w15\"></w15:commentsEx>"));
        Ok(path)
    }

    /// 메모를 목록에 적고 번호를 돌려준다.
    fn write(&mut self, text: &str) -> Res<String> {
        let part = self.notes()?;
        let used = marks(self.text()).into_iter().map(|m| m.1).filter_map(|i| i.parse::<i32>().ok()).max();
        let mark = self.fresh_id(&part);
        self.change(&part, |r| {
            let (w, w14) = (r.pre(), space(r, W14, "w14")?);
            let id = r.kids.iter().filter_map(|c| c.a("id")?.parse::<i32>().ok()).max().max(used).map_or(0, |n| n.saturating_add(1)).to_string();
            let mut c = node(&format!("<{w}comment {w}id=\"{id}\" {w}author=\"\" {w}date=\"{}\"></{w}comment>", utc(now())));
            fill(&mut c, text, &w, &w14, &mark);
            r.hold().push(c);
            Ok(id)
        })
    }
    /// 어느 문단과도 겹치지 않는 문단 번호. 80000000보다 작아야 한다.
    fn fresh_id(&self, part: &str) -> String {
        let t = self.pkg.text(part).unwrap_or_default();
        let from = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |t| t.as_nanos() as u32);
        (0..).map(|n| format!("{:08X}", (from.wrapping_add(n) & 0x7fff_ffff).max(1))).find(|i| !self.text().contains(i) && !t.contains(i)).unwrap()
    }

    fn pin(&mut self, at: [Pos; 2], text: &str) -> Res<[Pos; 2]> {
        self.among(at)?;
        if self.paras()[at[0].0].inside.is_some() { return Err("글상자 안의 글에는 메모를 넣을 수 없습니다.".into()) }
        let id = self.write(text)?;
        let pre = self.para(at[0].0)?.pre();
        let mark = |n: &str| node(&format!("<{pre}{n} {pre}id=\"{id}\"/>"));
        let mut tail = vec![mark("commentRangeEnd"), node(&format!("<{pre}r><{pre}commentReference {pre}id=\"{id}\"/></{pre}r>"))];
        if at[0] == at[1] { tail.insert(0, mark("commentRangeStart")) }
        for (k, (no, off)) in at.into_iter().enumerate().rev() {
            if k == 0 && at[0] == at[1] { break }
            let mut p = self.para(no)?;
            // 자동으로 적히는 글의 명령 가운데에는 넣지 않는다.
            let hit = fields(&p, &p.bits()).into_iter().filter(|f| f.0 < off && off <= f.1.unwrap_or(f.2)).map(|f| if k == 0 { f.0 } else { f.2 + 1 });
            let off = if k == 0 { hit.min() } else { hit.max() }.unwrap_or(off);
            wedge(&mut p, off, k == 0, if k == 0 { vec![mark("commentRangeStart")] } else { std::mem::take(&mut tail) });
            let (was, old) = (self.paras()[no], self.text().len());
            self.swap_text(was.a, was.b, &[p]);
            let by = self.text().len() as isize - old as isize;
            stretch(self.paras.as_mut().ok_or(ODD)?, was, by);
        }
        Ok(at)
    }

    fn reword(&mut self, id: &str, text: &str) -> Res<()> {
        let part = self.side("comments").ok_or(LOST)?;
        let mark = self.fresh_id(&part);
        self.change(&part, |r| {
            let w = r.pre();
            let c = r.kids.iter().position(|c| c.name() == "comment" && has(c, id)).ok_or(LOST)?;
            let mut o = String::new();
            r.kids[c].write(&mut o);
            if ["tbl", "drawing", "pict", "object"].iter().any(|n| places(&o, n).is_ok_and(|l| !l.is_empty())) { return Err("그림이나 표가 든 메모는 고칠 수 없습니다.".into()) }
            let w14 = space(r, W14, "w14")?;
            let had = key(&r.kids[c]);
            fill(&mut r.kids[c], text, &w, &w14, &had.unwrap_or(mark));
            Ok(())
        })
    }

    /// 메모의 문단 번호와 맨 위 메모의 (번호, 문단 번호)
    fn root(&mut self, id: &str) -> Res<(String, String, String)> {
        let part = self.side("comments").ok_or(LOST)?;
        let mark = self.fresh_id(&part);
        let all = self.change(&part, |r| {
            let w = r.pre();
            let i = r.kids.iter().position(|c| c.name() == "comment" && has(c, id)).ok_or(LOST)?;
            if key(&r.kids[i]).is_none() {
                let w14 = space(r, W14, "w14")?;
                let c = &mut r.kids[i];
                if c.c("p").is_none() { c.hold().push(node(&format!("<{w}p></{w}p>"))) }
                let p = c.kids.iter_mut().rfind(|k| k.name() == "p").unwrap();
                p.open = with_attr(&p.open, &format!("{w14}paraId"), &mark);
            }
            Ok(r.kids.iter().filter_map(|c| Some((c.a("id")?, key(c)?))).collect::<Vec<_>>())
        })?;
        let own = all.iter().find(|c| c.0 == id).ok_or(LOST)?.1.clone();
        let up = self.parents()?;
        let mut top = own.clone();
        for _ in 0..20 { if let Some(p) = up.iter().find(|e| e.0 == top).and_then(|e| e.1.clone()).filter(|p| all.iter().any(|c| c.1 == *p)) { top = p } }
        let top_id = all.iter().find(|c| c.1 == top).ok_or(LOST)?.0.clone();
        Ok((own, top_id, top))
    }
    /// (문단 번호, 답한 메모의 문단 번호)
    fn parents(&self) -> Res<Vec<(String, Option<String>)>> {
        let Some(p) = self.side("commentsExtended") else { return Ok(vec![]) };
        Ok(tree(&self.pkg.text(&p).ok_or(ODD)?)?.iter().flat_map(|r| &r.kids).filter_map(|e| Some((e.a("paraId")?, e.a("paraIdParent")))).collect())
    }

    fn answer(&mut self, at: [Pos; 2], id: &str, text: &str) -> Res<[Pos; 2]> {
        let (_, top, up) = self.root(id)?;
        let new = self.write(text)?;
        let part = self.notes()?;
        let own = self.change(&part, |r| r.kids.iter().find(|c| has(c, &new)).and_then(key).ok_or(ODD.into()))?;
        let part = self.threads()?;
        self.change(&part, |r| {
            let (e, a) = (r.pre(), space(r, W15, "w15")?);
            if !r.kids.iter().any(|k| k.a("paraId").as_ref() == Some(&up)) { r.hold().push(node(&format!("<{e}commentEx {a}paraId=\"{up}\" {a}done=\"0\"/>"))) }
            r.hold().push(node(&format!("<{e}commentEx {a}paraId=\"{own}\" {a}paraIdParent=\"{up}\" {a}done=\"0\"/>")));
            Ok(())
        })?;
        // 답글의 표시는 원래 메모의 표시 바로 뒤에 둔다. 표시가 문서에 없으면 목록에만 남는다.
        let l = marks(self.text());
        let had = |n: &str| l.iter().any(|m| m.0 == n && m.1 == top);
        let (start, end) = (had("commentRangeStart") && had("commentRangeEnd"), had("commentReference"));
        if !end { return Ok(at) }
        let out = self.shifted(at, &[top.clone()], 1)?;
        let main = self.main.clone();
        self.change(&main, |r| {
            let w = r.pre();
            let mark = |n: &str| node(&format!("<{w}{n} {w}id=\"{new}\"/>"));
            if start { after(r, &|k| k.name() == "commentRangeStart" && has(k, &top), &mut vec![mark("commentRangeStart")]) }
            let mut tail = vec![node(&format!("<{w}r><{w}commentReference {w}id=\"{new}\"/></{w}r>"))];
            if start { tail.insert(0, mark("commentRangeEnd")) }
            after(r, &|k| k.name() == "r" && k.kids.iter().any(|k| k.name() == "commentReference" && has(k, &top)), &mut tail);
            Ok(())
        })?;
        Ok(out)
    }

    /// 메모 표시가 그 앞에 생기거나 사라진 만큼 자리를 옮긴다.
    fn shifted(&self, at: [Pos; 2], ids: &[String], by: i32) -> Res<[Pos; 2]> {
        let mut out = at;
        for (o, (no, off)) in out.iter_mut().zip(at) {
            let p = self.para(no)?;
            let mut n = 0i32;
            for b in p.bits().iter().filter(|b| b.run) {
                let mut seat = b.from;
                for k in &p.at(&b.path).kids {
                    if k.name() == "commentReference" && k.a("id").is_some_and(|i| ids.contains(&i)) && (if by > 0 { b.to } else { seat }) < off { n += by }
                    seat += size(k);
                }
            }
            o.1 = off.saturating_add_signed(n);
        }
        Ok(out)
    }

    fn settle(&mut self, id: &str, on: bool) -> Res<()> {
        let (_, _, top) = self.root(id)?;
        let part = self.threads()?;
        let v = if on { "1" } else { "0" };
        self.change(&part, |r| {
            let (e, a) = (r.pre(), space(r, W15, "w15")?);
            if !r.kids.iter().any(|k| k.a("paraId").as_ref() == Some(&top)) { r.hold().push(node(&format!("<{e}commentEx {a}paraId=\"{top}\"/>"))) }
            for k in r.kids.iter_mut().filter(|k| [k.a("paraId"), k.a("paraIdParent")].contains(&Some(top.clone()))) { k.open = with_attr(&k.open, &format!("{a}done"), v) }
            Ok(())
        })
    }

    /// 메모를 지운다. 맨 위 메모면 답글도 함께 지운다.
    fn unpin(&mut self, at: [Pos; 2], id: &str) -> Res<[Pos; 2]> {
        let (own, _, top) = self.root(id)?;
        let up = self.parents()?;
        let mut keys = vec![own.clone()];
        for _ in 0..20 { if own == top { let l: Vec<String> = up.iter().filter(|e| e.1.as_ref().is_some_and(|p| keys.contains(p)) && !keys.contains(&e.0)).map(|e| e.0.clone()).collect(); keys.extend(l) } }
        let part = self.notes()?;
        let ids = self.change(&part, |r| {
            let hit = |c: &Node| c.name() == "comment" && (has(c, id) || key(c).is_some_and(|k| keys.contains(&k)));
            let ids: Vec<String> = r.kids.iter().filter(|c| hit(c)).filter_map(|c| c.a("id")).collect();
            r.kids.retain(|c| !hit(c));
            Ok(ids)
        })?;
        let gone = |k: &Node| k.a("paraId").is_some_and(|i| keys.contains(&i));
        if let Some(p) = self.side("commentsExtended") {
            self.change(&p, |r| {
                r.kids.retain(|k| !gone(k));
                // 지운 답글에 달린 답글은 맨 위 메모에 남긴다.
                for k in r.kids.iter_mut().filter(|k| k.a("paraIdParent").as_ref() == Some(&own)) { let a = k.pre(); k.open = with_attr(&k.open, &format!("{a}paraIdParent"), &top) }
                Ok(())
            })?;
        }
        let mut lasting = vec![];
        if let Some(p) = self.side("commentsIds") {
            self.change(&p, |r| { lasting = r.kids.iter().filter(|k| gone(k)).filter_map(|k| k.a("durableId")).collect(); r.kids.retain(|k| !gone(k)); Ok(()) })?;
        }
        if let Some(p) = self.side("commentsExtensible").filter(|_| !lasting.is_empty()) {
            self.change(&p, |r| { r.kids.retain(|k| !k.a("durableId").is_some_and(|i| lasting.contains(&i))); Ok(()) })?;
        }
        let out = self.shifted(at, &ids, -1)?;
        let rels = self.pkg.rels(&self.main);
        let homes: Vec<String> = rels.values().filter(|r| !r.external && matches!(r.kind.as_str(), "footnotes" | "endnotes" | "header" | "footer")).map(|r| r.target.clone()).chain([self.main.clone()]).collect();
        fn drop(n: &mut Node, ids: &[String]) {
            n.kids.retain_mut(|k| {
                let mine = |k: &Node| k.name().starts_with("comment") && k.a("id").is_some_and(|i| ids.contains(&i));
                if matches!(k.name(), "commentRangeStart" | "commentRangeEnd") && mine(k) { return false }
                if k.name() == "r" && k.kids.iter().any(mine) {
                    k.kids.retain(|k| !mine(k));
                    return !k.kids.iter().all(|k| matches!(k.name(), "" | "rPr"));
                }
                drop(k, ids);
                true
            });
        }
        for p in homes {
            if self.pkg.text(&p).is_some_and(|t| marks(&t).iter().any(|m| ids.contains(&m.1))) { self.change(&p, |r| { drop(r, &ids); Ok(()) })? }
        }
        Ok(out)
    }
}

/// 메모의 글을 갈아 끼운다. 첫 문단의 모양과 메모 번호 표시는 남기고, 마지막 문단이 `key`를 번호로 갖는다.
fn fill(c: &mut Node, text: &str, w: &str, w14: &str, key: &str) {
    let first = c.c("p").cloned();
    let runs = |p: &Node| p.kids.iter().filter(|k| k.name() == "r").cloned().collect::<Vec<_>>();
    let (mark, look) = first.as_ref().map(|p| { let l = runs(p); (l.iter().find(|r| r.c("annotationRef").is_some()).cloned(), l.iter().find(|r| r.c("t").is_some()).and_then(|r| r.c("rPr").cloned())) }).unwrap_or((Some(node(&format!("<{w}r><{w}annotationRef/></{w}r>"))), None));
    let base = first.map_or_else(|| node(&format!("<{w}p></{w}p>")), |mut p| { p.open = strip_ids(&p.open); p.hold().retain(|k| k.name() == "pPr"); p });
    let last = text.split('\n').count() - 1;
    let new = text.split('\n').enumerate().map(|(i, t)| {
        let mut p = base.clone();
        if i == last { p.open = with_attr(&p.open, &format!("{w14}paraId"), key) }
        p.kids.extend(mark.clone().filter(|_| i == 0));
        let mut r = node(&format!("<{w}r></{w}r>"));
        r.kids.extend(look.clone());
        r.kids.extend(pieces(w, t));
        if !t.is_empty() { p.kids.push(r) }
        p
    });
    let new: Vec<Node> = new.collect();
    c.hold().retain(|k| k.name() != "p");
    c.kids.extend(new);
}

#[cfg(test)]
mod tests {
    use super::super::tests::{body, word};
    use super::*;

    const P: &str = "<w:p><w:r><w:t>가나다</w:t></w:r></w:p>";

    /// 고친 뒤의 메모 목록: 쓴 글 / 해결 / 답글들
    fn list(w: &Word) -> Vec<String> {
        let v = super::super::super::open(&w.pkg.snap(), true).unwrap();
        v["review"]["memos"].as_array().into_iter().flatten().map(|m| format!("{}|{}|{}|{}", m["id"].as_str().unwrap(), m["text"].as_str().unwrap(), m["done"], m["replies"].as_array().unwrap().iter().map(|r| format!("{}:{}", r["id"].as_str().unwrap(), r["text"].as_str().unwrap())).collect::<Vec<_>>().join(","))).collect()
    }
    fn go(w: &mut Word, at: Value, memo: Value) -> Value {
        let v = w.edit(&json!({ "at": at, "memo": memo })).unwrap_or_else(|e| panic!("{e}"));
        w.bytes().unwrap();
        v["at"].clone()
    }

    #[test]
    fn a_memo_lives_its_whole_life() {
        let mut w = word(&P.repeat(3));
        let first = w.pkg.list();
        // 여러 문단에 걸친 메모
        assert_eq!(go(&mut w, json!([[0, 1], [2, 2]]), json!({ "do": "add", "text": "첫 줄\n<둘째>" })), json!([[0, 1], [2, 2]]));
        let (s, e, r) = ("<w:commentRangeStart w:id=\"0\"/>", "<w:commentRangeEnd w:id=\"0\"/>", "<w:r><w:commentReference w:id=\"0\"/></w:r>");
        assert_eq!(body(&w), format!("<w:p><w:r><w:t>가</w:t></w:r>{s}<w:r><w:t>나다</w:t></w:r></w:p>{P}<w:p><w:r><w:t>가나</w:t></w:r>{e}{r}<w:r><w:t>다</w:t></w:r></w:p>"));
        assert_eq!(list(&w), ["0|첫 줄\n<둘째>|false|"]);
        // 답글은 표시 하나만큼 뒤의 자리를 민다.
        assert_eq!(go(&mut w, json!([[2, 1], [2, 4]]), json!({ "do": "reply", "id": "0", "text": "답" })), json!([[2, 1], [2, 5]]));
        go(&mut w, json!([[0, 0], [0, 0]]), json!({ "do": "reply", "id": "1", "text": "답의 답" }));
        go(&mut w, json!([[0, 0], [0, 0]]), json!({ "do": "done", "id": "0", "on": true }));
        go(&mut w, json!([[0, 0], [0, 0]]), json!({ "do": "edit", "id": "1", "text": "고친 답\t끝" }));
        assert_eq!(list(&w), ["0|첫 줄\n<둘째>|true|1:고친 답\t끝,2:답의 답"]);
        assert_eq!(["RangeStart", "RangeEnd", "Reference"].map(|k| body(&w).matches(&format!("<w:comment{k} ")).count()), [3; 3]);
        let c = w.pkg.text("w/comments.xml").unwrap();
        assert!(c.contains("w:author=\"\" w:date=\"20") && c.matches("w14:paraId=").count() == 3 && c.matches("<w:annotationRef/>").count() == 3, "{c}");
        assert_eq!(w.pkg.text("w/commentsExtended.xml").unwrap().matches("w15:done=\"1\"").count(), 3);
        go(&mut w, json!([[0, 0], [0, 0]]), json!({ "do": "done", "id": "0", "on": false }));
        // 답글 하나를 지우고, 맨 위 메모를 지우면 남은 답글도 사라진다.
        assert_eq!(go(&mut w, json!([[2, 6], [2, 6]]), json!({ "do": "del", "id": "1" })), json!([[2, 5], [2, 5]]));
        assert_eq!(list(&w), ["0|첫 줄\n<둘째>|false|2:답의 답"]);
        assert_eq!(go(&mut w, json!([[2, 5], [2, 5]]), json!({ "do": "del", "id": "0" })), json!([[2, 3], [2, 3]]));
        assert!(list(&w).is_empty() && !body(&w).contains("comment") && !w.pkg.text("w/commentsExtended.xml").unwrap().contains("<w15:commentEx "));
        for _ in 0..8 { w.turn(false).unwrap(); }
        assert_eq!((body(&w), w.pkg.list()), (P.repeat(3), first));
        for bad in [json!({ "do": "add", "text": " \n" }), json!({ "do": "edit", "id": "9", "text": "x" }), json!({ "do": "del", "id": "0" }), json!({ "do": "?" })] { assert!(w.edit(&json!({ "at": [[0, 0], [0, 1]], "memo": bad })).is_err()) }
        assert_eq!(body(&w), P.repeat(3));
    }

    #[test]
    fn marks_stay_with_the_text() {
        let add = |body: &str, at: Value| { let mut w = word(body); go(&mut w, at, json!({ "do": "add", "text": "말" })); w };
        let mut w = add(P, json!([[0, 1], [0, 2]]));
        for (at, t) in [(json!([[0, 2], [0, 2]]), "x"), (json!([[0, 1], [0, 1]]), "\n"), (json!([[0, 1], [1, 0]]), "")] { w.edit(&json!({ "at": at, "text": t })).unwrap(); assert_eq!(["RangeStart", "RangeEnd", "Reference"].map(|k| body(&w).matches(k).count()), [1; 3], "{}", body(&w)) }
        // 메모 표시가 든 문단을 지우면 앞 문단에 남은 범위도 사라진다.
        let mut w = add(&P.repeat(3), json!([[0, 1], [1, 2]]));
        w.edit(&json!({ "at": [[0, 3], [2, 1]], "text": "" })).unwrap();
        assert!(!body(&w).contains("comment"), "{}", body(&w));
        // 링크를 통째로 고르면 그 바깥에, 일부만 고르면 그 안에 둔다. 빈 문단에도 넣을 수 있다.
        let link = "<w:p><w:hyperlink r:id=\"x\"><w:r><w:t>가나</w:t></w:r></w:hyperlink></w:p>";
        assert!(body(&add(link, json!([[0, 0], [0, 2]]))).starts_with("<w:p><w:commentRangeStart w:id=\"0\"/><w:hyperlink"));
        assert!(body(&add(link, json!([[0, 0], [0, 1]]))).contains("<w:t>가</w:t></w:r><w:commentRangeEnd w:id=\"0\"/>"));
        assert_eq!(body(&add("<w:p/>", json!([[0, 0], [0, 0]]))), "<w:p><w:commentRangeStart w:id=\"0\"/><w:commentRangeEnd w:id=\"0\"/><w:r><w:commentReference w:id=\"0\"/></w:r></w:p>");
        let ch = |k: &str| format!("<w:r><w:fldChar w:fldCharType=\"{k}\"/></w:r>");
        let field = format!("<w:p>{}<w:r><w:instrText>REF x</w:instrText></w:r>{}<w:r><w:t>12</w:t></w:r>{}</w:p>", ch("begin"), ch("separate"), ch("end"));
        assert!(body(&add(&field, json!([[0, 2], [0, 4]]))).starts_with("<w:p><w:commentRangeStart"));
        let boxed = format!("<w:p><w:r><w:pict><w:txbxContent>{P}</w:txbxContent></w:pict></w:r></w:p>");
        assert!(word(&boxed).edit(&json!({ "at": [[1, 0], [1, 1]], "memo": { "do": "add", "text": "x" } })).is_err());
    }

    #[test]
    fn old_comments_are_kept() {
        let bytes = std::fs::read(format!("{}/tests/samples/검토.docx", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let mut w = Word::new(Package::open(1, bytes).unwrap(), false);
        let was = w.pkg.text("word/comments.xml").unwrap();
        let v = go(&mut w, json!([[0, 0], [0, 2]]), json!({ "do": "add", "text": "새 메모" }));
        let now = w.pkg.text("word/comments.xml").unwrap();
        assert!(now.starts_with(was.strip_suffix("</w:comments>").unwrap()) && now.contains("w:id=\"6\"") && v == json!([[0, 0], [0, 2]]));
        go(&mut w, json!([[0, 0], [0, 0]]), json!({ "do": "done", "id": "2", "on": true }));
        go(&mut w, json!([[0, 0], [0, 0]]), json!({ "do": "reply", "id": "1", "text": "네" }));
        go(&mut w, json!([[0, 0], [0, 0]]), json!({ "do": "del", "id": "0" }));
        let l = list(&w);
        assert!(l.len() == 3 && l[0].starts_with("1|") && l[0].ends_with("|true|7:네") && l[1].starts_with("2|") && l[1].ends_with("|true|") && l[2] == "6|새 메모|false|", "{l:?}");
        if let Ok(d) = std::env::var("BLANK") { std::fs::write(format!("{d}/검토-메모.docx"), w.bytes().unwrap()).unwrap() }
    }
}
