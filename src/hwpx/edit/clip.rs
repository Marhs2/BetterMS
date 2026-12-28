//! 서식을 지키는 복사와 붙여넣기. 모양의 번호는 문서마다 뜻이 다르므로 붙일 때마다 머리 파일에서 찾아 옮긴다.

use super::look::each_of;
use super::table::{Grid, Seat};
use super::*;
use crate::clip::{asked, drawn, shaped, Block, Clip, Line, Lists, Piece};
use crate::parts::{known, names, visit};

/// 조각만 든 구역의 글
pub fn alone(c: &Clip, full: bool) -> String {
    let mut t = c.root.clone();
    if full { c.nodes.iter().for_each(|n| n.write(&mut t)) }
    t + &format!("</{}>", c.root[1..].split([' ', '>', '\n', '\t', '\r']).next().unwrap_or(""))
}

/// 보이지 않는 것과 고친 자취를 뺀다. 지운 것으로 표시된 글도 버린다.
fn pure(l: &mut Vec<Node>, gone: &mut bool) {
    l.retain_mut(|k| {
        match k.name() {
            "deleteBegin" => { *gone = true; return false }
            "deleteEnd" => { *gone = false; return false }
            "insertBegin" | "insertEnd" | "secPr" | "linesegarray" => return false,
            "ctrl" if !takes("ctrl", k.kids.iter().map(Node::name)) => return false,
            _ => {}
        }
        if *gone && !k.open.starts_with('<') { return false }
        pure(&mut k.kids, gone);
        true
    });
}

/// 표 하나만 든 문단이면 그 표
fn sole(p: &Para) -> Option<&Node> {
    let mut l = p.bits.iter().filter(|b| b.size > 0);
    l.next().filter(|b| b.node.name() == "tbl").map(|b| &b.node).filter(|_| l.next().is_none())
}

/// 붙인다. `shape`이면 문단의 모양도 뒤의 것을 따른다.
fn glue(a: &mut Para, b: Para, shape: bool) {
    let was = a.open.clone();
    if shape { wear(a, &b) }
    let open = a.open.clone();
    a.join(b);
    a.open = if shape { open } else { was };
}
fn wear(a: &mut Para, b: &Para) {
    for k in ["paraPrIDRef", "styleIDRef"] { if let Some(v) = b.a(k) { a.open = with_attr(&a.open, k, &v) } }
}

/// 조각을 옮기는 동안 아는 것
struct Move<'a> {
    from: &'a Clip,
    head: Head,
    home: bool,
    /// (목록, 저쪽 번호) → 이쪽 번호
    seen: HashMap<(&'static str, String), String>,
}

impl Hwpx {
    /// 고른 것을 떠 둔다. 문서는 바뀌지 않는다.
    pub fn copy(&mut self, ask: &Value) -> Res<Value> {
        let mut c = self.clip(ask)?;
        // 모습은 이 조각만 든 문서를 그려서 읽는다.
        let mut only = self.pkg.snap();
        for (i, p) in self.parts.iter().enumerate() { only.parts.insert(p.clone(), alone(&c, i == 0)); }
        if let Ok(v) = super::super::open(&only, true) {
            c.blocks = v["sections"].as_array().into_iter().flatten().flat_map(|s| drawn(s["html"].as_str().unwrap_or(""), &|f| self.pkg.read(f))).collect();
        }
        Ok(c.keep())
    }
    /// 고른 조각. 다른 곳에 줄 모습은 아직 비었다.
    pub fn clip(&mut self, ask: &Value) -> Res<Clip> {
        self.pkg.size.reset();
        let [(mut p1, o1), (mut p2, o2)] = self.span(&ask["at"])?;
        let sec = p1 >> SEC;
        let root = { let t = self.text(sec); let i = t.find("sec").and_then(|i| t[..i].rfind('<')).ok_or(ODD)?; t[i..tag(t, i).ok_or(ODD)?.end].to_string() };
        let (mut nodes, mut open, mut full, grid) = (vec![], true, [true; 2], ask["only"].is_array());
        if grid {
            let ((spot, t, one), two) = (self.table_of(p1)?.ok_or(ODD)?, self.table_of(p2)?.ok_or(ODD)?);
            if two.0.a != spot.a || p2 >> SEC != sec { return Err(ODD.into()) }
            let mut g = Grid::new(t);
            let (a, b) = (&g.cells[one], &g.cells[two.2]);
            let r = g.whole([0, 1].map(|x| a.at[x].min(b.at[x])), [0, 1].map(|x| (a.at[x] + a.span[x]).max(b.at[x] + b.span[x])));
            for x in [1, 0] { let n = g.count(x); g.remove(x, r.1[x], n); g.remove(x, 0, r.0[x]) }
            let host = self.para(self.outer(p1)?.ok_or(ODD)?)?;
            let mut p = host.bare(&host.look(0));
            p.bits = vec![Bit { run: 0, t: None, node: g.node([0, 0]).0, size: 1 }];
            nodes.push(p.node());
        } else {
            // 두 끝이 같은 곳에 놓일 때까지 밖으로 나온다. 칸을 떼어 낼 수는 없으므로 표를 품은 문단째로 뜬다.
            let (a, b) = (p1, p2);
            let deep = |me: &Hwpx, mut i: u32| -> Res<u32> { let mut n = 0; while let Some(o) = me.outer(i)? { i = o; n += 1 } Ok(n) };
            let (mut d1, mut d2) = (deep(self, p1)?, deep(self, p2)?);
            while (d1, d2) != (0, 0) && (p1 >> SEC != p2 >> SEC || self.place(p1)?.home != self.place(p2)?.home) {
                let (x, y) = (d1 >= d2, d2 >= d1);
                if x { p1 = self.outer(p1)?.ok_or(ODD)?; d1 -= 1 }
                if y { p2 = self.outer(p2)?.ok_or(ODD)?; d2 -= 1 }
            }
            let (home, mut l) = (self.place(p1)?, vec![]);
            let same = p1 >> SEC == p2 >> SEC;
            for s in sec..=p2 >> SEC {
                for i in (0..self.list(s).len() as u32).map(|i| s << SEC | i).filter(|i| (p1..=p2).contains(i)) {
                    let at = self.place(i)?;
                    if same && at.home == home.home || !same && at.inside.is_none() { l.push((i, self.para(i)?)) }
                }
            }
            if let Some((_, p)) = l.last_mut().filter(|n| n.0 == b) {
                full[1] = o2 >= p.size();
                if p2 > p1 && o2 == 0 { l.pop(); open = false } else { p.cut(o2, u32::MAX); }
            }
            if let Some((_, p)) = l.first_mut().filter(|n| n.0 == a) { full[0] = o1 == 0; p.cut(0, o1); }
            nodes = l.into_iter().map(|n| n.1.node()).collect();
        }
        pure(&mut nodes, &mut false);
        let mut c = Clip::new(self.kind, self.pkg.snap(), root, nodes);
        (c.open, c.full, c.grid) = (open, full, grid);
        Ok(c)
    }
    /// 문단을 품은 문단
    fn outer(&self, id: u32) -> Res<Option<u32>> { Ok(self.place(id)?.inside.map(|i| id >> SEC << SEC | i as u32)) }

    /// 고른 곳을 떠 둔 조각이나 HTML로 바꾼다.
    pub(super) fn paste(&mut self, at: [Pos; 2], ask: &Value) -> Res<[Pos; 2]> {
        let (clip, blocks) = asked(ask);
        let mut left = usize::MAX;
        if self.only.is_some() { for p in at { if let Some((_, t, i)) = self.table_of(p.0)? { left = left.min(Grid::new(t).cells[i].at[1]) } } }
        let blocks = clip.as_ref().map_or(&blocks[..], |c| &c.blocks);
        if clip.is_none() && blocks.is_empty() {
            let p = self.replace(at, &clean(ask["text"].as_str().unwrap_or("")), &Value::Null)?;
            return Ok([p; 2]);
        }
        let spot = self.replace(at, "", &Value::Null)?;
        self.count((spot.0 >> SEC) as usize)?;
        let (new, open, full) = match &clip {
            // 옛 형식의 레코드에는 우리가 옮길 수 없는 번호가 있어 같은 문서에서만 그대로 쓴다.
            Some(c) if c.kind == self.kind && (c.kind == "hwpx" || c.pkg.id == self.pkg.id) => (self.bring(c, spot.0)?, c.open, c.full),
            c => {
                let (pre, wide) = (self.para(spot.0)?.pre(), self.room(spot.0)?[0]);
                (self.build(blocks, spot.0, true, &pre, wide)?, c.as_ref().is_none_or(|c| c.open), c.as_ref().map_or_else(|| shaped(blocks), |c| c.full))
            }
        };
        let new: Vec<Para> = new.into_iter().map(Para::new).collect();
        if new.is_empty() { return Ok([spot; 2]) }
        let grid = Some(&new[0]).filter(|_| new.len() == 1 && clip.as_ref().is_none_or(|c| c.grid)).and_then(sole);
        let filled = match grid { Some(t) => self.fill(spot, left, t)?, None => None };
        let spot = match filled { Some(p) => p, None => self.lay(spot, new, open, full)? };
        Ok([spot; 2])
    }

    /// 조각을 자리에 끼운다. 앞뒤에 남는 글은 첫 문단과 마지막 문단에 이어지고, 표는 제 문단에 따로 놓인다.
    fn lay(&mut self, (id, off): Pos, mut new: Vec<Para>, open: bool, full: [bool; 2]) -> Res<Pos> {
        let (sec, at, mut p) = (id >> SEC, self.place(id)?, self.para(id)?);
        let empty = p.size() == 0;
        if open && new.len() == 1 && sole(&new[0]).is_none() {
            let (one, tail) = (new.pop().unwrap(), p.sever(off));
            glue(&mut p, one, empty && full == [true; 2]);
            let end = p.size();
            glue(&mut p, tail, false);
            self.swap(sec, at.a, at.b, vec![p.node()]);
            return Ok((id, end));
        }
        let (mut a, b) = self.divide(p, off)?;
        if a.size() == 0 || sole(&new[0]).is_none() {
            let shape = a.size() == 0 && full[0];
            glue(&mut a, new.remove(0), shape);
        }
        new.insert(0, a);
        let mut end = 0;
        match new.last_mut().filter(|l| open && sole(l).is_none()) {
            Some(l) => {
                end = l.size();
                if b.size() > 0 || !full[1] { wear(l, &b) }
                glue(l, b, false);
            }
            None => new.push(b),
        }
        let new: Vec<Node> = new.into_iter().map(Para::node).collect();
        let no = id + new[..new.len() - 1].iter().map(paras_in).sum::<u32>();
        self.swap(sec, at.a, at.b, new);
        Ok((no, end))
    }

    /// 표 안이면 칸마다 채운다. 자리가 모자라거나 칸이 맞지 않으면 채우지 않는다.
    fn fill(&mut self, (id, _): Pos, left: usize, t: &Node) -> Res<Option<Pos>> {
        let Some((at, to, one)) = self.table_of(id)? else { return Ok(None) };
        let (mut to, from) = (Grid::new(to), Grid::new(t.clone()));
        let base = [to.cells[one].at[0], to.cells[one].at[1].min(left)];
        let mut jobs = vec![];
        for c in from.cells {
            let Some(i) = to.cells.iter().position(|k| k.at == [base[0] + c.at[0], base[1] + c.at[1]] && k.node.c("subList").is_some()) else { return Ok(None) };
            let Some(l) = c.node.c("subList").filter(|l| l.kids.iter().any(|k| k.name() == "p")) else { return Ok(None) };
            jobs.push((i, l.kids.clone()));
        }
        let Some((last, body)) = jobs.iter().max_by_key(|j| to.cells[j.0].at) else { return Ok(None) };
        // 커서는 마지막 칸의 끝에 둔다.
        let (goal, end) = (to.cells[*last].at, body.iter().rposition(|k| k.name() == "p").unwrap_or(0));
        let (more, size) = (body[..end].iter().map(paras_in).sum::<u32>(), Para::new(body[end].clone()).size());
        for (i, l) in jobs { to.cells[i].node.c_mut("subList").ok_or(ODD)?.hold().clone_from(&l) }
        let base = self.inner(id >> SEC, at)?;
        let (t, no) = to.node(goal);
        self.swap(id >> SEC, at.a, at.b, vec![t]);
        Ok(Some((base + no + more, size)))
    }

    // ───────────── 다른 한글 문서에서 ─────────────

    /// 조각을 이 문서에 둘 수 있게 고친다. 개체의 번호는 새로 매기고, 가리키는 모양과 그림은 가져온다.
    fn bring(&mut self, c: &Clip, at: u32) -> Res<Vec<Node>> {
        let mut new = c.nodes.clone();
        let mut m = Move { from: c, head: Head::new(&c.pkg.text(HEADER).ok_or(ODD)?, doubled(&c.pkg))?, home: c.pkg.id == self.pkg.id, seen: HashMap::new() };
        // shortcut: 다른 문서로는 메모와 차트를 옮기지 않는다. 옮길 일이 잦으면 메모 모양과 차트 파트까지 함께 가져온다.
        if !m.home { new.iter_mut().for_each(|n| alien(&mut n.kids, &mut vec![])) }
        let (mut id, mut map): (u32, HashMap<String, u32>) = (some_id(), HashMap::new());
        let mut next = |old: String| *map.entry(old).or_insert_with(|| { id += 2; id });
        for n in &mut new {
            visit(n, &mut |k| {
                let key = match k.name() { "p" => { if k.a("id").is_some() { k.open = with_attr(&k.open, "id", "0") } return } "fieldBegin" => "id", "fieldEnd" => "beginIDRef", _ if k.a("zOrder").is_some() => "id", _ => return };
                let Some(old) = k.a(key) else { return };
                let new = next(format!("{}{old}", key == "id" && k.name() != "fieldBegin"));
                k.open = with_attr(&k.open, key, &new.to_string());
                if k.a("instid").is_some() { k.open = with_attr(&k.open, "instid", &(new / 2).to_string()) }
            });
        }
        for n in &mut new { self.refer(n, &mut m)? }
        let text = self.text(at >> SEC);
        let here = names(&text[..text.find("sec").and_then(|i| tag(text, text[..i].rfind('<')?)).ok_or(ODD)?.end]);
        for n in &mut new { known(n, &names(&c.root), &here) }
        Ok(new)
    }
    /// 안에 적힌 번호를 모두 이 문서의 것으로 바꾼다.
    fn refer(&mut self, n: &mut Node, m: &mut Move) -> Res<()> {
        for (key, list) in [("charPrIDRef", "charProperties"), ("paraPrIDRef", "paraProperties"), ("styleIDRef", "styles"), ("borderFillIDRef", "borderFills"), ("tabPrIDRef", "tabProperties"), ("binaryItemIDRef", "")] {
            if !n.open.contains(key) { continue }
            let Some(old) = n.a(key) else { continue };
            let new = if list.is_empty() { self.binary(&old, m)? } else { self.entry(list, &old, m)? };
            if new != old { n.open = with_attr(&n.open, key, &new) }
        }
        if n.name() == "heading" {
            let list = match n.a("type").as_deref() { Some("BULLET") => "bullets", Some("NUMBER") => "numberings", _ => return Ok(()) };
            let new = self.entry(list, &n.a("idRef").unwrap_or_default(), m)?;
            n.open = with_attr(&n.open, "idRef", &new);
        }
        if n.name() == "fontRef" {
            for f in m.head.list("fontfaces")?.kids.clone() {
                let Some(lang) = f.a("lang").map(|l| l.to_lowercase()) else { continue };
                let Some(face) = n.a(&lang).and_then(|id| f.kids.iter().find(|k| k.a("id").as_ref() == Some(&id))?.a("face")) else { continue };
                if let Some((_, id)) = self.head()?.font(&face)?.into_iter().find(|l| l.0 == lang) { n.open = with_attr(&n.open, &lang, &id) }
            }
        }
        n.kids.iter_mut().try_for_each(|k| self.refer(k, m))
    }
    /// 모양 하나를 가져온다. 똑같은 것이 있으면 그것을 쓴다.
    fn entry(&mut self, list: &'static str, id: &str, m: &mut Move) -> Res<String> {
        let key = (list, id.to_string());
        if let Some(n) = m.seen.get(&key) { return Ok(n.clone()) }
        // 없는 것을 가리키던 번호는 그대로 둔다. 4294967295는 없음이다.
        let Some(mut one) = m.head.find(list, id)? else { return Ok(id.into()) };
        let same = list == "numberings" && m.home && self.head()?.find(list, id)?.as_ref() == Some(&one);
        let named = if list == "styles" { let (name, kind) = (one.a("name"), one.a("type")); self.head()?.list(list)?.kids.iter().find(|s| s.a("name") == name && s.a("type") == kind).and_then(|s| s.a("id")) } else { None };
        if let Some(n) = if same { Some(id.into()) } else { named } { m.seen.insert(key, n); return self.entry(list, id, m) }
        if list == "styles" { one.open = with_attr(&one.open, "nextStyleIDRef", "0") }
        self.refer(&mut one, m)?;
        let (root, theirs, old) = (m.head.root()?.open.clone(), m.head.old, self.head()?.old);
        // 여백을 두 배로 적던 옛 판과 주고받을 때는 값을 맞춘다.
        if list == "paraProperties" && theirs != old {
            let by = if old { 2.0 } else { 0.5 };
            each_of(&mut one, "margin", false, &mut |n, k| if k == 1.0 { for v in &mut n.kids { if let Some(x) = v.a("value").and_then(|x| x.parse::<f64>().ok()) { v.open = with_attr(&v.open, "value", &((x * by).round() as i64).to_string()) } } });
        }
        let head = self.head()?;
        known(&mut one, &names(&root), &names(&head.root()?.open));
        // 다른 문서의 번호 목록은 똑같아도 1부터 다시 센다.
        let new = if list == "numberings" { head.push(list, one)? } else { head.add(list, one)? };
        if list == "styles" {
            let l = head.list(list)?;
            if let Some(s) = l.kids.iter_mut().find(|s| s.a("id").as_ref() == Some(&new)) { s.open = with_attr(&s.open, "nextStyleIDRef", &new) }
        }
        m.seen.insert(key, new.clone());
        Ok(new)
    }
    /// 그림을 가져온다. 똑같은 그림이 있으면 그것을 쓰고, 읽을 수 없는 것은 비워 둔다.
    fn binary(&mut self, id: &str, m: &mut Move) -> Res<String> {
        let key = ("", id.to_string());
        if let Some(n) = m.seen.get(&key) { return Ok(n.clone()) }
        let (theirs, ours) = (sections(&m.from.pkg).0, sections(&self.pkg).0);
        let b = theirs.get(id).and_then(|p| Some((p.rsplit_once('.')?.1.to_string(), m.from.pkg.read(p)?)));
        let new = match b {
            _ if m.home && ours.contains_key(id) => id.into(),
            None => String::new(),
            Some((ext, b)) => match ours.iter().find(|f| f.1.contains("BinData/") && self.pkg.read(f.1).is_some_and(|had| had == b)) {
                Some(f) => f.0.clone(),
                None => {
                    let list = tree(&m.from.pkg.text(&listing(&m.from.pkg)).ok_or(ODD)?)?;
                    let mut mime = String::new();
                    for mut n in list { visit(&mut n, &mut |k| if k.name() == "item" && k.a("id").as_deref() == Some(id) { mime = k.a("media-type").unwrap_or_default() }) }
                    self.store(b.into(), &ext, &esc(&mime))?
                }
            },
        };
        m.seen.insert(key, new.clone());
        Ok(new)
    }

    // ───────────── 다른 종류의 문서와 HTML에서 ─────────────

    fn build(&mut self, l: &[Block], at: u32, mut first: bool, pre: &str, wide: f64) -> Res<Vec<Node>> {
        let (mut o, mut lists): (Vec<Node>, _) = (vec![], Lists::default());
        for b in l {
            match b {
                Block::Line(l) => {
                    let mut num = None;
                    // 개요는 스타일이 번호를 매긴다.
                    if let Some((n, deep, _)) = l.list.filter(|_| l.head == 0) {
                        let kind = if n { "NUMBER" } else { "BULLET" };
                        let id = match lists.id(l) { Some(k) => k.clone(), None => {
                            let up = if first { self.above(at, kind)? } else { None };
                            let id = match up { Some(i) => i, None => self.head()?.mark(!n)? };
                            lists.add(l, id.clone());
                            id
                        } };
                        num = Some(((kind, id), deep));
                    } else { lists.gap() }
                    o.push(self.sentence(l, num, at, pre, wide)?);
                }
                Block::Grid(g) => {
                    lists.gap();
                    let cols = g.fit(75.0, wide - 566.0);
                    let mut cells = vec![];
                    for c in &g.cells {
                        let w = cols[c.at[1]..c.at[1] + c.span[1]].iter().sum::<f64>() - 1020.0;
                        cells.push(Seat { at: c.at, span: c.span, fill: c.fill.clone(), body: self.build(&c.body, at, false, pre, w.max(500.0))? });
                    }
                    let t = self.sheet(pre, g.rows, &cols, cells)?;
                    let mut p = self.blank(0, pre)?;
                    p.bits = vec![Bit { run: 0, t: None, node: t, size: 1 }];
                    o.push(p.node());
                }
            }
            first = false;
        }
        Ok(o)
    }
    /// 바탕글이나 개요 스타일의 빈 문단
    fn blank(&mut self, head: u8, pre: &str) -> Res<Para> {
        let h = self.head()?;
        let s = match h.named(&format!("개요 {head}")) { Ok(s) if head > 0 => s, _ => h.named("")? };
        let of = |k: &str| s.a(k).unwrap_or("0".into());
        Ok(Para::new(node(&format!("<{pre}p id=\"0\" paraPrIDRef=\"{}\" styleIDRef=\"{}\" pageBreak=\"0\" columnBreak=\"0\" merged=\"0\"><{pre}run charPrIDRef=\"{}\"/></{pre}p>", of("paraPrIDRef"), of("id"), of("charPrIDRef")))))
    }
    fn sentence(&mut self, l: &Line, num: Option<((&str, String), u8)>, at: u32, pre: &str, wide: f64) -> Res<Node> {
        let mut p = self.blank(l.head, pre)?;
        let (base, style) = (p.look(0), p.style());
        let mut look = p.a("paraPrIDRef").unwrap_or_default();
        if !l.align.is_empty() { look = self.head()?.shape(&look, &json!({ "align": l.align }), None)? }
        if let Some((list, deep)) = num {
            look = self.head()?.shape(&look, &Value::Null, Some(&list))?;
            for _ in 0..deep.min(6) { look = self.head()?.shape(&look, &json!({ "indent": 1 }), None)? }
        }
        p.open = with_attr(&p.open, "paraPrIDRef", &look);
        // 형광펜의 끝은 자리가 없어 뒤에 이어 쓰는 글을 삼키므로 다 쓴 뒤에 칠한다.
        let mut pens = vec![];
        for (k, piece) in &l.runs {
            let (from, id) = (p.size(), self.head()?.dress(&base, &style, &k.set())?);
            match piece {
                Piece::Text(t) => p.put(from, t, false, Some(id)),
                Piece::Pic(b, size) => {
                    let ask = json!({ "size": size });
                    let (now, full) = (crate::parts::fit(&ask, 75.0, [wide, f64::MAX])?, crate::parts::fit(&ask, 75.0, [f64::MAX; 2])?);
                    let node = self.drawing(at >> SEC, crate::parts::drawn(b.clone())?, now, full, pre)?;
                    p.bits.retain(|b| !b.blank());
                    let run = p.run(0, &id);
                    p.bits.push(Bit { run, t: None, node, size: 1 });
                }
            }
            let mut to = [from, p.size()];
            if let Some(u) = &k.link { to = self.tie(&mut p, to[0], to[1], u)?.into(); }
            if let Some(c) = &k.mark { pens.push((to, format!("#{c}"))) }
        }
        for ([a, b], c) in pens { p.pen(a, b, &c) }
        Ok(p.node())
    }
}

/// 다른 문서로 옮길 수 없는 것을 뺀다. `open`은 열린 필드마다 메모인지다.
fn alien(l: &mut Vec<Node>, open: &mut Vec<bool>) {
    let mut i = 0;
    while i < l.len() {
        let k = &mut l[i];
        let mut gone = k.a("chartIDRef").is_some();
        if let Some(f) = k.c("fieldBegin").filter(|_| k.name() == "ctrl") { open.push(f.a("type").as_deref() == Some("MEMO")); gone = *open.last().unwrap() }
        if k.name() == "ctrl" && k.c("fieldEnd").is_some() { gone = open.pop() == Some(true) }
        if gone { l.remove(i); continue }
        alien(&mut k.kids, open);
        // 차트가 빠진 자리에는 옛 판을 위해 함께 적어 둔 것을 쓴다.
        if k.name() == "switch" && k.c("case").is_some_and(|c| c.kids.is_empty()) {
            let old = k.c_mut("default").map(|d| std::mem::take(&mut d.kids)).unwrap_or_default();
            let n = old.len();
            l.splice(i..=i, old);
            i += n;
            continue;
        }
        i += 1;
    }
}
