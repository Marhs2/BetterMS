//! Word 고치기. 바뀐 문단의 XML만 갈아 끼우고 나머지는 한 글자도 건드리지 않는다. 모르는 내용도 사라지지 않게 하려는 것이다.
//! 자리는 (문단, 글자)다. 문단은 본문 파트에 나오는 차례이고, 글자가 아닌 것(그림·탭·필드 표시)도 자리 하나를 차지한다.

use std::collections::HashSet;
use super::field_kind;
use crate::ooxml::*;
use crate::parts::{address, is_blue, shown, BLUE, REL};
use crate::past::Past;
use crate::raw::{attr, clean, hits, letters, linked, node, places, plain, stretch, tag, tree, with_attr, without_attr, Node, Place, ODD};
use serde_json::{json, Value};

mod clip;
mod look;
mod memo;
pub(super) mod page;
mod table;
mod track;

type Pos = (usize, u32);

pub struct Word {
    pub pkg: Package,
    main: String,
    /// 지금 고치는 파트와 그 문단이 시작하는 번호. 본문이나 머리글이다.
    on: String,
    base: usize,
    paras: Option<Vec<Place>>,
    /// 고칠 수 없는 까닭
    lock: Option<&'static str>,
    pub past: Past,
    /// 표의 여러 칸을 골랐을 때 고칠 문단. 없으면 사이의 것을 모두 고친다.
    only: Option<HashSet<usize>>,
    /// 넣고 지운 글을 변경 내용으로 남긴다. 고칠 때마다 문서의 설정을 따른다.
    tracking: bool,
}

impl Word {
    pub fn new(pkg: Package, sealed: bool) -> Word {
        let main = pkg.main_part().unwrap_or_default();
        let settings = rel_of(&pkg.rels(&main), "settings").and_then(|p| pkg.xml(p)).unwrap_or_default();
        let guard = settings.c("documentProtection").is_some_and(|p| is_true(p.a("enforcement")));
        let lock = if sealed {
            Some("암호가 걸린 파일은 아직 고칠 수 없습니다.")
        } else if guard {
            Some("편집이 제한된 문서라 고칠 수 없습니다. Word에서 [편집 제한]을 풀어 주세요.")
        } else {
            None
        };
        Word { pkg, on: main.clone(), base: 0, main, paras: None, lock, past: Past::new(), only: None, tracking: false }
    }

    pub fn edit(&mut self, ask: &Value) -> Res<Value> {
        if let Some(l) = self.lock {
            return Err(l.into());
        }
        // 읽은 크기는 여는 동안만 센다.
        self.pkg.size.reset();
        self.enter(ask["at"][0][0].as_u64().unwrap_or(0) as usize)?;
        let at = self.span(&ask["at"])?;
        let was = self.pkg.parts.clone();
        let base = self.base;
        self.only = ask["only"].as_array().map(|l| l.iter().filter_map(|i| (i.as_u64()? as usize).checked_sub(base)).chain([at[0].0, at[1].0]).collect());
        self.tracking = self.tracks();
        let done = self.act(ask, at).and_then(|after| {
            if let Some(t) = was.get(&self.on).and_then(|t| memo::sweep(t, self.text())) { self.pkg.parts.insert(self.on.clone(), t); }
            // 고친 뒤에도 자리를 셀 수 있어야 한다.
            self.paras = Some(places(self.text(), "p")?);
            Ok(after)
        });
        let after = match done {
            Ok(a) => a,
            Err(e) => {
                self.pkg.parts = was;
                self.paras = None;
                return Err(e);
            }
        };
        // 밖에서는 파트마다 띄운 번호로 부른다.
        let out = |at: [Pos; 2], base: usize| at.map(|p| (p.0 + base, p.1));
        let (at, after) = (out(at, base), out(after, self.base));
        // 여러 곳을 바꾼 것을 되돌린 뒤 그 사이를 통째로 고르고 있으면 안 된다.
        let at = if ask["swap"].is_array() { after } else { at };
        self.past.keep(&was, &self.pkg, json!(at), json!(after), ask["join"] == true);
        Ok(self.past.state(json!(after)))
    }

    fn act(&mut self, ask: &Value, at: [Pos; 2]) -> Res<[Pos; 2]> {
        if ask["swap"].is_array() {
            let text = clean(ask["text"].as_str().unwrap_or("")).replace('\n', " ");
            for [p, a, b] in hits(&ask["swap"])? {
                let p = (p as usize).checked_sub(self.base).ok_or(ODD)?;
                let (was, old) = (*self.paras().get(p).ok_or(ODD)?, self.text().len());
                self.replace([(p, a), (p, b)], &text, &Value::Null)?;
                let by = self.text().len() as isize - old as isize;
                // 기록할 때는 문단 자리를 이미 다시 셌다.
                if !self.tracking { stretch(self.paras.as_mut().ok_or(ODD)?, was, by) }
            }
            return Ok([at[0]; 2]);
        }
        if let Some(t) = ask["text"].as_str() {
            let (n, ahead) = (self.text().len(), ask["ahead"] == true && t.is_empty());
            let p = if self.tracking { let [a, b] = self.revise(at, &clean(t), &ask["as"])?; if t.is_empty() && !ahead { a } else { b } } else { self.replace(at, &clean(t), &ask["as"])? };
            // 이미 지운 글처럼 지울 것이 없으면 그 뒤로 지나간다.
            let p = if ahead && self.text().len() == n { at[1] } else { p };
            return Ok([p, p]);
        }
        if let Some(on) = ask["track"].as_bool() {
            return self.track(on).map(|()| at);
        }
        if let Some(yes) = ask["settle"].as_bool() {
            return self.settle(at, yes, ask);
        }
        if ask["paste"].is_object() {
            return self.paste(at, &ask["paste"]);
        }
        if ask["look"].is_object() {
            return self.look(at, &ask["look"]);
        }
        if ask["para"].is_object() {
            return self.shape(at, &ask["para"]);
        }
        if ask["table"].is_object() {
            return self.table(at, &ask["table"]);
        }
        if ask["memo"].is_object() {
            return self.memo(at, &ask["memo"]);
        }
        if let Some(l) = ask.get("link") {
            return self.link(at, l.as_str());
        }
        if ask["grow"].is_array() {
            return self.grow(at, &ask["grow"]).map(|()| at);
        }
        if let Some(f) = ask["pic"].as_str() {
            let p = self.photo(at, f, ask)?;
            return Ok([p, p]);
        }
        if let Some(f) = ask["field"].as_str() {
            let p = self.field(at, f)?;
            return Ok([p, p]);
        }
        // 나머지는 문서의 구역을 고친다.
        if self.base > 0 {
            return Err(ODD.into());
        }
        if ask["paper"].is_object() {
            return self.paper(at[0], &ask["paper"]).map(|()| at);
        }
        if let Some(on) = ask["first"].as_bool() {
            return self.first_page(at[0], on).map(|()| at);
        }
        if let Some(to) = ask["number"].as_str() {
            return self.number(to).map(|()| at);
        }
        if ask["band"].is_object() {
            return self.band(&ask["band"]);
        }
        Err("알 수 없는 고치기입니다.".into())
    }

    pub fn turn(&mut self, again: bool) -> Res<Value> {
        let Some(at) = self.past.turn(&mut self.pkg, again)? else { return Ok(self.past.state(Value::Null)) };
        // 머리글을 만든 일을 되돌렸으면 고치던 파트가 없다.
        (self.on, self.base, self.paras) = (self.main.clone(), 0, None);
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
        // 넣었다가 되돌린 그림은 담지 않는다.
        let (new, drop) = if self.pkg.blobs.is_empty() { Default::default() } else { crate::parts::orphans(&self.pkg)? };
        self.pkg.sure(&new, &drop)
    }
    // ───────────── 자리 ─────────────

    fn ready(&mut self) -> Res<()> {
        if self.paras.is_none() {
            let t = self.pkg.text(&self.on).ok_or(ODD)?;
            self.paras = Some(places(&t, "p")?);
            self.pkg.parts.insert(self.on.clone(), t);
        }
        Ok(())
    }
    fn text(&self) -> &str {
        self.pkg.parts.get(&self.on).map_or("", |t| t)
    }
    fn paras(&self) -> &[Place] {
        self.paras.as_deref().unwrap_or(&[])
    }
    fn span(&self, v: &Value) -> Res<[Pos; 2]> {
        let one = |v: &Value| Some(((v[0].as_u64()? as usize).checked_sub(self.base)?, v[1].as_u64()? as u32)).filter(|p| p.0 < self.paras().len());
        let (a, b) = (one(&v[0]).ok_or(ODD)?, one(&v[1]).ok_or(ODD)?);
        Ok(if b < a { [b, a] } else { [a, b] })
    }
    fn para(&self, i: usize) -> Res<Node> {
        let p = self.paras()[i];
        tree(&self.text()[p.a..p.b])?.pop().ok_or(ODD.into())
    }
    /// `a..b`를 바꾼다. 문단 자리는 다시 세어야 한다.
    fn swap_text(&mut self, a: usize, b: usize, new: &[Node]) {
        let mut o = String::new();
        new.iter().for_each(|n| n.write(&mut o));
        if let Some(t) = self.pkg.parts.get_mut(&self.on) {
            t.replace_range(a..b, &o);
        }
    }
    /// 고를 때 함께 고칠 문단. 다른 문단 안에 든 것은 그 문단이 맡는다.
    fn among(&self, at: [Pos; 2]) -> Res<Vec<usize>> {
        let l = self.paras();
        let (a, b) = (at[0].0, at[1].0);
        if l[a].inside != l[b].inside {
            return Err("글상자의 안과 밖을 한꺼번에 고칠 수는 없습니다.".into());
        }
        let home = l[a].inside;
        Ok((a..=b).filter(|i| l[*i].inside == home && self.only.as_ref().is_none_or(|o| o.contains(i))).collect())
    }

    // ───────────── 글 ─────────────

    /// 고른 곳을 `text`로 바꾸고 새 커서 자리를 돌려준다.
    fn replace(&mut self, at: [Pos; 2], text: &str, like: &Value) -> Res<Pos> {
        if self.tracking {
            return self.revise(at, text, like).map(|p| p[1]);
        }
        let [(p1, o1), (p2, o2)] = at;
        let lines: Vec<&str> = text.split('\n').collect();
        let first = lines[0].chars().count() as u32;
        let list = self.among(at)?;
        let l = self.paras();
        let (from, to) = (l[p1], l[p2]);
        let mut head = self.para(p1)?;
        put_text(&mut head, o1, lines[0], p1 != p2 || o2 > o1, like);
        if p1 == p2 {
            let end = o1 + first - cut(&mut head, o1 + first, o2 + first);
            if lines.len() == 1 {
                self.swap_text(from.a, from.b, &[head]);
                return Ok((p1, end));
            }
            let (new, pos) = self.lines(head, end, &lines[1..], p1, like);
            self.swap_text(from.a, from.b, &new);
            return Ok(pos);
        }
        let end = o1 + first - cut(&mut head, o1 + first, u32::MAX);
        let mut tail = self.para(p2)?;
        cut(&mut tail, 0, o2);
        let parted = |n: &Node| n.c("pPr").is_some_and(|p| p.c("sectPr").is_some());
        let mut keep = vec![];
        for i in &list[..list.len() - 1] {
            let mut p = self.para(*i)?;
            if parted(&p) && *i != p1 {
                cut(&mut p, 0, u32::MAX);
                keep.push(p);
            }
        }
        if from.home == to.home && !parted(&head) && keep.is_empty() {
            join(&mut head, tail);
            let (new, pos) = if lines.len() == 1 { (vec![head], (p1, end)) } else { self.lines(head, end, &lines[1..], p1, like) };
            self.swap_text(from.a, to.b, &new);
            return Ok(pos);
        }
        let mut pos = (p1, end);
        let mut new = vec![head];
        if lines.len() > 1 {
            (new, pos) = self.lines(new.pop().unwrap(), end, &lines[1..], p1, like);
        }
        if from.home == to.home {
            new.extend(keep);
            new.push(tail);
            self.swap_text(from.a, to.b, &new);
            return Ok(pos);
        }
        // 표의 칸처럼 서로 다른 곳에 걸쳐 있으면 글만 지운다.
        for i in list.into_iter().rev() {
            let at = self.paras()[i];
            let one = if i == p1 {
                std::mem::take(&mut new)
            } else if i == p2 {
                vec![std::mem::take(&mut tail)]
            } else {
                let mut p = self.para(i)?;
                cut(&mut p, 0, u32::MAX);
                vec![p]
            };
            self.swap_text(at.a, at.b, &one);
        }
        Ok(pos)
    }

    /// 고른 글에 링크를 걸거나 뺀다. 고른 것이 없으면 주소를 글로 적는다. 닿은 링크는 통째로 빠진다.
    fn link(&mut self, at: [Pos; 2], to: Option<&str>) -> Res<[Pos; 2]> {
        if self.text().contains("purl.oclc.org/ooxml/wordprocessingml") {
            return Err("엄격한 형식(Strict)의 파일에는 링크를 걸 수 없습니다. Word에서 보통 문서로 저장해 주세요.".into());
        }
        let to = to.map(address).transpose()?;
        let main = self.on.clone();
        let (mut out, bare) = (at, at[0] == at[1]);
        if let Some(u) = to.as_deref().filter(|_| bare) {
            out[1] = self.replace(at, shown(u), &Value::Null)?;
            self.paras = Some(places(self.text(), "p")?);
        }
        let id = to.map(|u| self.pkg.link(&main, &u, &format!("{REL}/hyperlink"), true)).transpose()?;
        let styles: Vec<String> = self.styles().cs("style").filter(|s| s.val("name").is_some_and(|n| n.eq_ignore_ascii_case("hyperlink"))).filter_map(|s| s.a("styleId").map(str::to_string)).collect();
        let at = out;
        for i in self.among(at)?.into_iter().rev() {
            let mut p = self.para(i)?;
            let (a, b) = (if i == at[0].0 { at[0].1 } else { 0 }, if i == at[1].0 { at[1].1 } else { p.count() });
            let (a, b) = unlink(&mut p, a, b, &styles);
            if let Some(id) = &id { tie(&mut p, a, b, id)? }
            if i == at[0].0 { out[0].1 = a }
            if i == at[1].0 { out[1].1 = b }
            let spot = self.paras()[i];
            self.swap_text(spot.a, spot.b, &[p]);
        }
        self.pkg.unlinked(&main)?;
        Ok(if bare { [out[1]; 2] } else { out })
    }

    /// 고른 그림의 크기를 바꾼다.
    fn grow(&mut self, at: [Pos; 2], size: &Value) -> Res<()> {
        const NO: &str = "이 그림의 크기는 바꿀 수 없습니다.";
        let [w, h] = crate::parts::fit(&json!({ "size": size }), 9525.0, [f64::MAX; 2])?;
        let (no, off) = at[0];
        let mut p = self.para(no)?;
        let b = p.bits().into_iter().find(|b| b.run && b.from <= off && off < b.to).ok_or(NO)?;
        let mut n = b.from;
        let kid = p.at_mut(&b.path).kids.iter_mut().find(|k| { n += self::size(k); n > off }).filter(|k| k.name() == "drawing").ok_or(NO)?;
        let held = kid.kids.iter_mut().find(|k| matches!(k.name(), "inline" | "anchor")).ok_or(NO)?;
        let put = |n: &mut Node, w: f64, h: f64| n.open = with_attr(&with_attr(&n.open, "cx", &w.to_string()), "cy", &h.to_string());
        let read = |n: &Node, k: &str| n.a(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0);
        let ext = held.c_mut("extent").ok_or(NO)?;
        let by = [w / read(ext, "cx").ok_or(NO)?, h / read(ext, "cy").ok_or(NO)?];
        put(ext, w, h);
        // 자른 그림이나 돌린 그림은 속의 크기가 다르므로 같은 비율로 키운다. 차트는 겉의 크기만 있다.
        let inner = held.c_mut("graphic").and_then(|g| g.c_mut("graphicData")).and_then(|g| g.kids.iter_mut().find(|k| !k.name().is_empty()));
        let inner = inner.and_then(|k| { let n = if k.c("grpSpPr").is_some() { "grpSpPr" } else { "spPr" }; k.c_mut(n) }).and_then(|k| k.c_mut("xfrm")).and_then(|k| k.c_mut("ext"));
        if let Some(e) = inner {
            if let (Some(a), Some(b)) = (read(e, "cx"), read(e, "cy")) { put(e, (a * by[0]).round(), (b * by[1]).round()) }
        }
        let spot = self.paras()[no];
        self.swap_text(spot.a, spot.b, &[p]);
        Ok(())
    }

    /// 그림을 글자 하나처럼 넣고 그 뒤의 자리를 돌려준다.
    fn photo(&mut self, at: [Pos; 2], file: &str, ask: &Value) -> Res<Pos> {
        if self.text().contains("purl.oclc.org/ooxml/wordprocessingml") {
            return Err("엄격한 형식(Strict)의 파일에는 그림을 넣을 수 없습니다. Word에서 보통 문서로 저장해 주세요.".into());
        }
        let (no, off) = self.replace(at, "", &Value::Null)?;
        self.paras = Some(places(self.text(), "p")?);
        let [w, h] = crate::parts::fit(ask, 9525.0, self.room(no)?.map(|n| n * 635.0))?;
        let mut p = self.para(no)?;
        let pre = p.pre();
        let new = self.drawing(crate::parts::photo(file)?, [w, h], &pre)?;
        put_text(&mut p, off, "\u{fffc}", false, &json!({}));
        if self.tracking { track::inserted(&mut p, off, off + 1, &mut self.pen()) }
        let b = p.bits().into_iter().find(|b| b.from == off && b.to > off && b.run).ok_or(ODD)?;
        *p.at_mut(&b.path).kids.iter_mut().find(|k| k.name() == "t").ok_or(ODD)? = new;
        let spot = self.paras()[no];
        self.swap_text(spot.a, spot.b, &[p]);
        Ok((no, off + 1))
    }
    /// 그림에 아직 쓰지 않은 번호
    fn next_id(&self) -> u64 {
        let t = self.text();
        t.match_indices("docPr ").filter_map(|(i, _)| tag(t, t[..i].rfind('<')?)).filter_map(|t| attr(t.attrs, "id")?.parse::<u64>().ok()).max().unwrap_or(0) + 1
    }
    /// 그림 파일을 넣고, 글자처럼 놓을 그림을 만든다. 크기는 EMU다.
    fn drawing(&mut self, file: (Vec<u8>, &str, &str), [w, h]: [f64; 2], pre: &str) -> Res<Node> {
        const DRAW: &str = "http://schemas.openxmlformats.org/drawingml/2006";
        let main = self.on.clone();
        let dir = main.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
        let r = self.pkg.pictured(&main, &format!("{dir}media/image"), file)?;
        let (id, size) = (self.next_id(), format!("cx=\"{w}\" cy=\"{h}\""));
        Ok(node(&format!(
            "<{pre}drawing><wp:inline xmlns:wp=\"{DRAW}/wordprocessingDrawing\" distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent {size}/><wp:docPr id=\"{id}\" name=\"그림 {id}\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"{DRAW}/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic xmlns:a=\"{DRAW}/main\"><a:graphicData uri=\"{DRAW}/picture\"><pic:pic xmlns:pic=\"{DRAW}/picture\"><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"그림 {id}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip xmlns:r=\"{REL}\" r:embed=\"{r}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext {size}/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></{pre}drawing>")))
    }

    /// `p`를 `off`에서 나누고 사이에 줄을 넣는다. (문단들, 마지막 줄의 끝)
    fn lines(&self, p: Node, off: u32, more: &[&str], no: usize, like: &Value) -> (Vec<Node>, Pos) {
        let mut out = vec![];
        let mut rest = p;
        let mut at = off;
        for t in more {
            let (a, mut b) = self.divide(rest, at);
            at = t.chars().count() as u32;
            put_text(&mut b, 0, t, true, like);
            out.push(a);
            rest = b;
        }
        let no = no + out.iter().map(paras_in).sum::<usize>();
        out.push(rest);
        (out, (no, at))
    }

    /// 문단을 둘로 나눈다. 제목 끝에서 나누면 다음 문단은 그 스타일이 정한 것을 따른다.
    fn divide(&self, mut p: Node, off: u32) -> (Node, Node) {
        let pre = p.pre();
        let mut fresh = Node { open: strip_ids(&p.open), kids: vec![], end: p.end.clone() };
        fresh.hold();
        let ppr = p.c("pPr").cloned();
        if off == 0 && p.count() > 0 {
            // 앞에 빈 문단을 둔다. 책갈피와 글은 원래 문단에 남는다.
            if let Some(mut q) = ppr {
                q.kids.retain(|k| !matches!(k.name(), "sectPr" | "pPrChange"));
                fresh.kids.push(q);
            }
            if let Some(q) = p.c_mut("pPr") {
                q.kids.retain(|k| k.name() != "pageBreakBefore");
            }
            return (fresh, p);
        }
        let end = off >= p.count();
        let tail = sever(&mut p, off);
        if let Some(mut q) = ppr {
            q.kids.retain(|k| !matches!(k.name(), "pageBreakBefore" | "pPrChange"));
            let next = q.val("pStyle").filter(|_| end).and_then(|s| self.next_style(&s));
            if let Some(n) = next {
                q.kids.retain(|k| matches!(k.name(), "sectPr"));
                q.set(&look::PPR, "pStyle", n.map(|n| node(&format!("<{pre}pStyle {pre}val=\"{}\"/>", esc(&n)))));
            }
            fresh.kids.push(q);
        }
        if let Some(q) = p.c_mut("pPr") {
            q.kids.retain(|k| k.name() != "sectPr");
        }
        fresh.kids.extend(tail);
        (p, fresh)
    }

    /// 이 스타일 뒤에 다른 스타일이 오기로 되어 있으면 그 스타일. 기본 스타일이면 `Some(None)`
    fn next_style(&self, id: &str) -> Option<Option<String>> {
        let st = self.styles();
        let s = st.cs("style").find(|s| s.a("styleId") == Some(id))?;
        let n = s.val("next").filter(|n| *n != id)?;
        let base = st.cs("style").any(|s| s.a("styleId") == Some(n) && is_true(s.a("default")));
        Some(Some(n.to_string()).filter(|_| !base))
    }
    fn styles(&self) -> El {
        rel_of(&self.pkg.rels(&self.main), "styles").and_then(|p| parse_xml(&self.pkg.text(p)?).ok()).unwrap_or_default()
    }

    /// 본문이 가리키는 파트. 없으면 `blank`로 만든다.
    fn part(&mut self, kind: &str, blank: &str) -> Res<String> {
        if let Some(p) = rel_of(&self.pkg.rels(&self.main), kind) {
            return Ok(p.to_string());
        }
        let dir = self.main.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
        let all = self.pkg.list();
        let path = (0..).map(|n| if n == 0 { format!("{dir}{kind}.xml") } else { format!("{dir}{kind}{n}.xml") }).find(|p| !all.contains(p)).unwrap();
        let mime = format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml");
        let (_, more) = linked(&self.pkg, &self.main, &path, &format!("http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}"), &mime)?;
        self.pkg.parts.extend(more);
        self.pkg.parts.insert(path.clone(), blank.into());
        Ok(path)
    }
}

/// 새 문단이 될 때 같은 번호가 둘이 되지 않게 한다.
fn strip_ids(open: &str) -> String {
    without_attr(&without_attr(open, "paraId"), "textId")
}

fn paras_in(n: &Node) -> usize {
    (n.name() == "p") as usize + n.kids.iter().map(paras_in).sum::<usize>()
}

// ───────────── 문단 속 조각 ─────────────

/// 조각의 아래 것이 차지하는 자리 수. `atoms`와 같아야 한다.
fn size(k: &Node) -> u32 {
    match k.name() {
        "" | "rPr" => 0,
        "t" | "delText" => k.kids.iter().filter(|k| !k.open.starts_with('<')).map(|k| letters(&k.open).len() as u32).sum(),
        _ => 1,
    }
}

/// 문단 안의 조각 하나
#[derive(Clone, Debug)]
struct Bit {
    path: Vec<usize>,
    from: u32,
    to: u32,
    run: bool,
    /// 지운 것으로 표시된 글. 다시 지우거나 그 안에 쓰지 않는다.
    out: bool,
    link: bool,
}

impl Node {
    fn bits(&self) -> Vec<Bit> {
        let mut o = vec![];
        walk(self, &mut vec![], &mut 0, false, false, &mut o);
        o
    }
    /// 문단이 차지하는 자리 수
    fn count(&self) -> u32 {
        self.bits().last().map_or(0, |b| b.to)
    }
    fn at_mut(&mut self, path: &[usize]) -> &mut Node {
        path.iter().fold(self, |n, i| &mut n.kids[*i])
    }
    fn at(&self, path: &[usize]) -> &Node {
        path.iter().fold(self, |n, i| &n.kids[*i])
    }
}

/// `Doc::inline`과 같은 차례로 조각을 찾는다.
fn walk(n: &Node, path: &mut Vec<usize>, off: &mut u32, out: bool, link: bool, o: &mut Vec<Bit>) {
    for (i, k) in n.kids.iter().enumerate() {
        path.push(i);
        let mut one = |size: u32, run: bool, path: &[usize]| {
            o.push(Bit { path: path.into(), from: *off, to: *off + size, run, out, link });
            *off += size;
        };
        match k.name() {
            "r" => one(k.kids.iter().map(size).sum(), true, path),
            "oMath" | "oMathPara" => one(1, false, path),
            "fldSimple" if k.a("instr").is_some_and(|i| field_kind(&i).is_some()) => one(1, false, path),
            "hyperlink" => walk(k, path, off, out, true, o),
            "sdt" => {
                if let Some(j) = k.kids.iter().position(|c| c.name() == "sdtContent") {
                    path.push(j);
                    walk(&k.kids[j], path, off, out, link, o);
                    path.pop();
                }
            }
            "del" | "moveFrom" => walk(k, path, off, true, link, o),
            "fldSimple" | "ins" | "moveTo" | "smartTag" | "customXml" | "dir" | "bdo" => walk(k, path, off, out, link, o),
            _ => {}
        }
        path.pop();
    }
}

/// 글을 담은 것들: `<w:t>`, 탭, 줄바꿈
fn pieces(pre: &str, text: &str) -> Vec<Node> {
    let mut o = vec![];
    for t in text.split_inclusive(['\t', '\u{b}', '\u{c}']) {
        let word = t.trim_end_matches(['\t', '\u{b}', '\u{c}']);
        if !word.is_empty() {
            o.push(node(&format!("<{pre}t xml:space=\"preserve\">{}</{pre}t>", esc(word))));
        }
        match t.chars().last() {
            Some('\t') => o.push(node(&format!("<{pre}tab/>"))),
            Some('\u{b}') => o.push(node(&format!("<{pre}br/>"))),
            Some('\u{c}') => o.push(node(&format!("<{pre}br {pre}type=\"page\"/>"))),
            _ => {}
        }
    }
    o
}

/// `<w:t>`를 글자 `at`에서 나눈다.
fn halve(t: &Node, at: u32) -> (Node, Node) {
    let (mut a, mut b) = (t.clone(), t.clone());
    let raw: String = t.kids.iter().filter(|k| !k.open.starts_with('<')).map(|k| k.open.as_str()).collect();
    let l = letters(&raw);
    let at = (at as usize).min(l.len());
    for (n, s) in [(&mut a, l[..at].concat()), (&mut b, l[at..].concat())] {
        n.kids = vec![Node { open: s, ..Node::default() }];
        n.open = preserve(&n.open);
    }
    (a, b)
}
fn preserve(open: &str) -> String {
    crate::raw::with_attr(open, "xml:space", "preserve")
}

/// 조각을 자리 `at`에서 둘로 나눈다.
fn split_run(r: &Node, at: u32) -> (Node, Node) {
    let (mut a, mut b) = (Node { kids: vec![], ..r.clone() }, Node { kids: vec![], ..r.clone() });
    let mut n = 0;
    for k in &r.kids {
        let s = size(k);
        if k.name() == "rPr" {
            a.kids.push(k.clone());
            b.kids.push(k.clone());
        } else if n + s <= at {
            a.kids.push(k.clone());
        } else if n >= at {
            b.kids.push(k.clone());
        } else {
            let (x, y) = halve(k, at - n);
            a.kids.push(x);
            b.kids.push(y);
        }
        n += s;
    }
    (a, b)
}

/// 자리 `off`에서 조각이 나뉘어 있게 한다.
fn split(p: &mut Node, off: u32) {
    if let Some(b) = p.bits().into_iter().find(|b| b.run && b.from < off && off < b.to) {
        let (i, up) = b.path.split_last().unwrap();
        let home = p.at_mut(up);
        let (x, y) = split_run(&home.kids[*i], off - b.from);
        home.kids.splice(*i..*i + 1, [x, y]);
    }
}

/// 자리 `off`가 지운 글의 가운데면 그것을 둘로 나눈다.
fn open_out(p: &mut Node, off: u32) {
    let l = p.bits();
    let (Some(x), Some(y)) = (l.iter().rfind(|k| k.to <= off && k.to > k.from), l.iter().find(|k| k.from >= off && k.to > k.from)) else { return };
    let same = x.path.iter().zip(&y.path).take_while(|(a, b)| a == b).count();
    let Some(n) = (1..=same).find(|n| matches!(p.at(&y.path[..*n]).name(), "del" | "moveFrom")).filter(|n| y.path.len() == n + 1) else { return };
    let (i, up) = (y.path[n - 1], p.at_mut(&y.path[..n - 1]));
    let one = &mut up.kids[i];
    let rest = Node { open: one.open.clone(), end: one.end.clone(), kids: one.kids.split_off(y.path[n]) };
    up.kids.insert(i + 1, rest);
}

/// 조각 안 자리 `at`에 글을 넣는다.
fn into_run(r: &mut Node, at: u32, text: &str, pre: &str) {
    let mut n = 0;
    let mut spot = r.kids.len();
    for (i, k) in r.kids.iter_mut().enumerate() {
        let s = size(k);
        if k.name() == "t" && n <= at && at <= n + s {
            if text.contains(['\t', '\u{b}', '\u{c}']) {
                let (a, b) = halve(k, at - n);
                let mut new = vec![a];
                new.extend(pieces(pre, text));
                new.push(b);
                new.retain(|k| k.name() != "t" || size(k) > 0);
                r.kids.splice(i..i + 1, new);
            } else {
                let (a, b) = halve(k, at - n);
                *k = Node { kids: vec![Node { open: [&a.kids[0].open, esc(text).as_str(), &b.kids[0].open].concat(), ..Node::default() }], open: a.open, end: a.end };
                if k.end.is_empty() {
                    let t = std::mem::take(&mut k.kids);
                    k.hold().extend(t);
                }
            }
            return;
        }
        if n >= at && s > 0 {
            spot = spot.min(i);
        }
        n += s;
    }
    r.hold();
    r.kids.splice(spot..spot, pieces(pre, text));
}

/// 문단의 `off`에 글을 넣는다. `right`이면 뒤 글의 서식을, 아니면 앞 글의 서식을 따른다. `like`는 그 위에 덧입힐 서식이다.
fn put_text(p: &mut Node, off: u32, text: &str, right: bool, like: &Value) {
    if text.is_empty() {
        return;
    }
    let pre = p.pre();
    let bits = p.bits();
    let left = bits.iter().rfind(|b| b.run && !b.out && b.from < off && off <= b.to && !(b.link && off == b.to && !bits.iter().any(|n| n.link && n.from == off && n.to > off && n.path[0] == b.path[0])));
    let after = bits.iter().find(|b| b.run && !b.out && b.from <= off && off < b.to && !(b.link && off == b.from && !bits.iter().any(|n| n.link && n.to == off && n.from < off && n.path[0] == b.path[0])));
    let home = if right { after.or(left) } else { left.or(after) };
    if let Some(b) = home.filter(|_| !like.is_object()) {
        return into_run(p.at_mut(&b.path), off - b.from, text, &pre);
    }
    let base = home.map(|b| p.at(&b.path)).and_then(|r| r.c("rPr")).cloned();
    // 링크 옆이나 빈 문단: 링크가 아닌 가까운 글, 없으면 문단 끝의 서식을 따른다.
    let base = base.or_else(|| bits.iter().rfind(|b| home.is_none() && b.run && !b.link && !b.out && b.to <= off).and_then(|b| p.at(&b.path).c("rPr").cloned()));
    let base = base.or_else(|| {
        let mut m = p.c("pPr").filter(|_| home.is_none())?.c("rPr")?.clone();
        m.kids.retain(|k| !matches!(k.name(), "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange"));
        Some(m)
    });
    let mut r = node(&format!("<{pre}r></{pre}r>"));
    let mut rpr = base.unwrap_or_else(|| node(&format!("<{pre}rPr/>")));
    if like.is_object() {
        look::dress(&mut rpr, like, &pre);
    }
    if !rpr.kids.is_empty() {
        r.kids.push(rpr);
    }
    r.kids.extend(pieces(&pre, text));
    split(p, off);
    if home.is_none() { open_out(p, off) }
    let bits = p.bits();
    // 닿아 있는 조각에서 링크나 지운 글의 바깥까지 올라간다.
    let near = bits.iter().rfind(|b| b.to <= off && b.to > b.from).map(|b| (b, 1)).or_else(|| bits.iter().find(|b| b.from >= off).map(|b| (b, 0)));
    let near = if right { bits.iter().find(|b| b.from >= off && b.to > b.from).map(|b| (b, 0)).or(near) } else { near };
    let (mut path, side) = near.map_or((vec![], 1), |(b, s)| (b.path.clone(), s));
    // 링크의 가운데면 그 안에 그대로 둔다.
    let both = [bits.iter().rfind(|b| b.to <= off && b.to > b.from), bits.iter().find(|b| b.from >= off && b.to > b.from)];
    let shared = if let [Some(x), Some(y)] = both { x.path.iter().zip(&y.path).take_while(|(a, b)| a == b).count() } else { 0 };
    let bad = (shared + 1..path.len()).find(|n| matches!(p.at(&path[..*n]).name(), "hyperlink" | "del" | "moveFrom"));
    if let Some(n) = bad.filter(|_| home.is_none()) {
        path.truncate(n);
    }
    match path.split_last() {
        Some((i, up)) => p.at_mut(up).kids.insert(i + side, r),
        None => {
            let at = p.kids.iter().rposition(|k| k.name() == "pPr").map_or(0, |i| i + 1);
            p.hold().insert(at, r);
        }
    }
}

/// 문단 안에서 시작하고 끝나는 필드: (시작, 결과가 시작하는 자리, 끝, 명령)
fn fields(p: &Node, bits: &[Bit]) -> Vec<(u32, Option<u32>, u32, String)> {
    let (mut open, mut o): (Vec<(u32, Option<u32>, String)>, _) = (vec![], vec![]);
    for r in bits.iter().filter(|b| b.run) {
        let mut n = r.from;
        for k in &p.at(&r.path).kids {
            match (k.name(), k.a("fldCharType").as_deref()) {
                ("fldChar", Some("begin")) => open.push((n, None, String::new())),
                ("fldChar", Some("separate")) => if let Some(f) = open.last_mut() { f.1 = Some(n) },
                ("fldChar", Some("end")) => if let Some((from, mid, code)) = open.pop() { o.push((from, mid, n, code)) },
                ("instrText", _) => if let Some(f) = open.last_mut() { f.2 += &k.kids.iter().map(|t| plain(&t.open)).collect::<String>() },
                _ => {}
            }
            n += size(k);
        }
    }
    o
}

fn to_link(code: &str) -> bool { code.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("HYPERLINK")) }

/// 링크의 모양을 벗긴다.
fn unblue(r: &mut Node, styles: &[String]) {
    let Some(q) = r.c_mut("rPr") else { return };
    let blue = q.c("color").is_some_and(|c| c.a("themeColor").is_some_and(|t| t == "hyperlink") || c.a("val").is_some_and(|v| is_blue(&v)));
    q.kids.retain(|k| !(k.name() == "rStyle" && k.a("val").is_some_and(|v| styles.contains(&v)) || blue && matches!(k.name(), "color" | "u")));
}

/// `a..b`에 닿은 링크를 통째로 빼고, 필드의 뼈대가 빠진 만큼 옮긴 `a..b`를 돌려준다.
fn unlink(p: &mut Node, a: u32, b: u32, styles: &[String]) -> (u32, u32) {
    let plain = |p: &mut Node, from: u32, to: u32| p.bits().iter().filter(|k| k.run && k.from >= from && k.to <= to).for_each(|k| unblue(p.at_mut(&k.path), styles));
    loop {
        let l = p.bits();
        let hit = l.iter().filter(|k| k.from < b && a < k.to).find_map(|k| (1..k.path.len()).map(|n| &k.path[..n]).find(|w| { let n = p.at(w); n.name() == "hyperlink" || n.name() == "fldSimple" && n.a("instr").is_some_and(|i| to_link(&i)) }));
        let Some((i, up)) = hit.and_then(|w| w.split_last()) else { break };
        let own = || l.iter().filter(|k| k.path.starts_with(up) && k.path.get(up.len()) == Some(i));
        let (from, to) = (own().next().map_or(0, |k| k.from), own().next_back().map_or(0, |k| k.to));
        plain(p, from, to);
        let up = p.at_mut(up);
        let kids = std::mem::take(&mut up.kids[*i].kids);
        up.kids.splice(*i..=*i, kids);
    }
    let l = p.bits();
    let mut bone: Vec<u32> = vec![];
    for (from, mid, end, code) in fields(p, &l) {
        let Some(m) = mid.filter(|m| to_link(&code) && m + 1 < b && a < end) else { continue };
        plain(p, m + 1, end);
        bone.extend((from..=m).chain([end]));
    }
    if bone.is_empty() { return (a, b) }
    for k in l.iter().rev().filter(|k| k.run) {
        let (r, mut n) = (p.at_mut(&k.path), k.from);
        r.kids.retain(|x| { let s = size(x); n += s; s == 0 || !bone.contains(&(n - s)) });
        if k.to > k.from && r.kids.iter().all(|x| size(x) == 0) {
            let (i, up) = k.path.split_last().unwrap();
            p.at_mut(up).kids.remove(*i);
        }
    }
    let less = |n: u32| n - bone.iter().filter(|x| **x < n).count() as u32;
    (less(a), less(b))
}

/// `a..b`를 링크로 감싼다.
fn tie(p: &mut Node, a: u32, b: u32, id: &str) -> Res<()> {
    let pre = p.pre();
    split(p, a);
    split(p, b);
    // 고친 것으로 표시된 글은 링크를 품을 수 없다. 걸쳐 있으면 둘로 나눈다.
    for off in [b, a] {
        let l = p.bits();
        let (Some(x), Some(y)) = (l.iter().rfind(|k| k.to <= off && k.to > k.from), l.iter().find(|k| k.from >= off && k.to > k.from)) else { continue };
        let same = x.path.iter().zip(&y.path).take_while(|(a, b)| a == b).count();
        let Some(n) = (1..=same).find(|n| matches!(p.at(&y.path[..*n]).name(), "ins" | "moveTo")) else { continue };
        let up = p.at_mut(&y.path[..n - 1]);
        let one = &mut up.kids[y.path[n - 1]];
        let rest = Node { open: one.open.clone(), end: one.end.clone(), kids: one.kids.split_off(y.path[n]) };
        up.kids.insert(y.path[n - 1] + 1, rest);
    }
    let l: Vec<Bit> = p.bits().into_iter().filter(|k| !k.out && k.from >= a && k.to <= b && k.to > k.from).collect();
    let (Some(x), Some(y)) = (l.first(), l.last()) else { return Ok(()) };
    let mut deep = 0i32;
    for k in l.iter().filter(|k| k.run).flat_map(|k| &p.at(&k.path).kids) {
        match k.a("fldCharType").as_deref() { Some("begin") => deep += 1, Some("end") => deep -= 1, _ => {} }
        if deep < 0 { break }
    }
    if deep != 0 { return Err("자동으로 적히는 글의 일부에만 링크를 걸 수는 없습니다.".into()) }
    for k in l.iter().filter(|k| k.run) {
        let r = p.at_mut(&k.path);
        if r.c("rPr").is_none() { r.hold().insert(0, node(&format!("<{pre}rPr/>"))) }
        look::dress(r.c_mut("rPr").unwrap(), &json!({ "color": BLUE, "u": true }), &pre);
    }
    let same = x.path.iter().zip(&y.path).take_while(|(a, b)| a == b).count().min(x.path.len() - 1);
    let deep = (1..=same).find(|n| matches!(p.at(&x.path[..*n]).name(), "ins" | "moveTo")).map_or(same, |n| n - 1);
    let (i, j) = (x.path[deep], y.path[deep]);
    let up = p.at_mut(&x.path[..deep]);
    let mut link = node(&format!("<{pre}hyperlink xmlns:r=\"{REL}\" r:id=\"{id}\"></{pre}hyperlink>"));
    link.kids = up.kids.drain(i..=j).collect();
    up.kids.insert(i, link);
    Ok(())
}

/// `a..b`를 지울 때 통째로 사라질 필드: (시작, 끝)
fn gone(p: &Node, bits: &[Bit], a: u32, b: u32) -> Vec<(u32, u32)> {
    fields(p, bits).into_iter().filter(|(from, mid, n, code)| match *mid {
        _ if field_kind(code).is_some() => { let s = mid.unwrap_or(*n); a <= s && s < b }
        Some(m) if *n > m + 1 => a <= m + 1 && *n <= b,
        _ => a <= *from && *n < b,
    }).map(|f| (f.0, f.2)).collect()
}

/// 자리 `a..b`를 지운다. 필드는 보이는 결과가 다 지워질 때만 통째로 지우고, 아니면 뼈대를 남긴다. `a`보다 앞에서 지운 자리 수를 돌려준다.
fn cut(p: &mut Node, a: u32, b: u32) -> u32 {
    if a >= b {
        return 0;
    }
    let bits = p.bits();
    let gone = gone(p, &bits, a, b);
    let kill = |n: u32, bone: bool| gone.iter().any(|g| g.0 <= n && n <= g.1) || (!bone && a <= n && n < b);
    let lost = (0..a.min(bits.last().map_or(0, |b| b.to))).filter(|n| kill(*n, false) && !bits.iter().any(|r| r.out && r.from <= *n && *n < r.to)).count() as u32;
    let mut memos = vec![];
    for r in bits.iter().rev().filter(|b| !b.out && b.to > b.from) {
        let empty = if r.run {
            let run = p.at_mut(&r.path);
            let mut n = r.from;
            let mut kids = vec![];
            let mut hit = false;
            for mut k in std::mem::take(&mut run.kids) {
                let s = size(&k);
                if k.name() == "t" || k.name() == "delText" {
                    if (n..n + s).any(|i| kill(i, false)) {
                        let raw: String = k.kids.iter().filter(|k| !k.open.starts_with('<')).map(|k| k.open.as_str()).collect();
                        let left: String = letters(&raw).iter().zip(n..).filter(|(_, i)| !kill(*i, false)).map(|l| *l.0).collect();
                        hit = true;
                        if !left.is_empty() {
                            k.kids = vec![Node { open: left, ..Node::default() }];
                            k.open = preserve(&k.open);
                            kids.push(k);
                        }
                    } else {
                        kids.push(k);
                    }
                } else if s > 0 && kill(n, matches!(k.name(), "fldChar" | "instrText")) {
                    hit = true;
                    if k.name() == "commentReference" { memos.extend(k.a("id")) }
                } else {
                    kids.push(k);
                }
                n += s;
            }
            run.kids = kids;
            hit && run.kids.iter().all(|k| matches!(k.name(), "" | "rPr"))
        } else {
            kill(r.from, false)
        };
        if empty {
            pluck(p, &r.path);
        }
    }
    // 메모 표시를 지웠으면 메모가 걸린 범위도 없앤다.
    if !memos.is_empty() {
        fn drop(n: &mut Node, ids: &[String]) {
            n.kids.retain(|k| !(matches!(k.name(), "commentRangeStart" | "commentRangeEnd") && k.a("id").is_some_and(|i| ids.contains(&i))));
            n.kids.iter_mut().for_each(|k| drop(k, ids));
        }
        drop(p, &memos);
    }
    lost
}

/// 조각을 빼고, 비게 된 묶음도 함께 뺀다.
fn pluck(p: &mut Node, path: &[usize]) {
    let mut path = path.to_vec();
    while let Some(i) = path.pop() {
        let up = p.at_mut(&path);
        up.kids.remove(i);
        if path.is_empty() || !matches!(up.name(), "hyperlink" | "ins" | "moveTo" | "smartTag" | "dir" | "bdo" | "fldSimple") || !up.kids.iter().all(|k| k.name().is_empty()) {
            break;
        }
    }
}

/// 자리 `off` 뒤의 것을 떼어 낸다. 걸쳐 있는 링크는 양쪽에 남기고, 내용 컨트롤은 앞쪽에만 남긴다.
fn sever(p: &mut Node, off: u32) -> Vec<Node> {
    split(p, off);
    let bits = p.bits();
    let Some(b) = bits.iter().find(|b| b.from >= off && b.to > off) else { return vec![] };
    fn part(n: &mut Node, path: &[usize], whole: &dyn Fn(usize) -> bool, deep: usize) -> Vec<Node> {
        let i = path[0];
        if path.len() == 1 || whole(deep) {
            return n.kids.split_off(i);
        }
        let rest = n.kids.split_off(i + 1);
        let k = &mut n.kids[i];
        let inner = part(k, &path[1..], whole, deep + 1);
        let mut o = if matches!(k.name(), "sdt" | "sdtContent") { inner } else { vec![Node { open: k.open.clone(), kids: inner, end: k.end.clone() }] };
        o.extend(rest);
        o
    }
    // 앞에 남을 것이 없는 묶음은 통째로 옮긴다.
    let whole = |deep: usize| !bits.iter().any(|x| x.from < off && x.path.starts_with(&b.path[..=deep]));
    part(p, &b.path, &whole, 0)
}

/// 뒤 문단을 앞 문단에 붙인다. 앞이 비었으면 뒤 문단의 모양을 따른다.
fn join(a: &mut Node, mut b: Node) {
    let at = b.kids.iter().position(|k| k.name() == "pPr");
    let mut ppr = at.map(|i| b.kids.remove(i));
    if a.count() > 0 {
        // 구역이 끝나는 자리는 뒤 문단의 것을 물려받는다.
        let Some(s) = ppr.as_mut().and_then(|q| { let i = q.kids.iter().position(|k| k.name() == "sectPr")?; Some(q.kids.remove(i)) }) else {
            a.hold().extend(b.kids);
            return;
        };
        look::ppr(a).set(&look::PPR, "sectPr", Some(s));
    } else {
        a.kids.retain(|k| k.name() != "pPr");
        if let Some(q) = ppr {
            a.hold().insert(0, q);
        }
    }
    a.hold().extend(b.kids);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

    pub(super) fn word(body: &str) -> Word {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let styles = format!("<w:styles {NS}><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"a\"><w:name w:val=\"Normal\"/></w:style><w:style w:type=\"paragraph\" w:styleId=\"1\"><w:name w:val=\"heading 1\"/><w:next w:val=\"a\"/></w:style></w:styles>");
        for (n, t) in [
            ("[Content_Types].xml", "<Types></Types>"),
            ("_rels/.rels", "<Relationships><Relationship Id=\"a\" Type=\"x/officeDocument\" Target=\"w/doc.xml\"/></Relationships>"),
            ("w/doc.xml", &format!("<w:document {NS}><w:body>{body}</w:body></w:document>")),
            ("w/_rels/doc.xml.rels", "<Relationships><Relationship Id=\"rId1\" Type=\"x/styles\" Target=\"styles.xml\"/></Relationships>"),
            ("w/styles.xml", &styles),
        ] {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        Word::new(Package::open(1, z.finish().unwrap().into_inner()).unwrap(), false)
    }
    pub(super) fn body(w: &Word) -> String {
        let t = w.pkg.text("w/doc.xml").unwrap();
        t.split_once("<w:body>").unwrap().1.split_once("</w:body>").unwrap().0.replace(" xml:space=\"preserve\"", "")
    }
    /// 고친 결과를 보고, 되돌리면 처음과 같은지, 다시 하면 또 같은지 본다.
    fn did(before: &str, ask: Value) -> (String, Value) {
        let mut w = word(before);
        let first = w.pkg.text("w/doc.xml").unwrap();
        let o = w.edit(&ask).unwrap();
        let after = body(&w);
        w.bytes().unwrap();
        w.turn(false).unwrap();
        assert_eq!(w.pkg.text("w/doc.xml").unwrap(), first);
        assert!(!w.past.dirty());
        w.turn(true).unwrap();
        assert_eq!(body(&w), after);
        (after, o["at"].clone())
    }
    fn text(before: &str, at: Value, t: &str) -> (String, Value) {
        did(before, json!({ "at": at, "text": t }))
    }

    const P: &str = "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>가&amp;나</w:t></w:r><w:r><w:t>다</w:t></w:r></w:p>";

    #[test]
    fn typing_goes_into_the_run_it_touches() {
        assert_eq!(text(P, json!([[0, 2], [0, 2]]), "<").0, P.replace("&amp;", "&amp;&lt;"));
        assert_eq!(text(P, json!([[0, 3], [0, 3]]), "x"), (P.replace("나", "나x"), json!([[0, 4], [0, 4]])));
        assert_eq!(text(P, json!([[0, 0], [0, 0]]), "x").0, P.replace("가", "x가"));
        // 고른 글을 바꾸면 고른 글의 서식을 따른다.
        assert_eq!(text(P, json!([[0, 3], [0, 4]]), "x").0, P.replace("다", "x"));
        assert_eq!(text(P, json!([[0, 0], [0, 4]]), "").0, "<w:p></w:p>");
        assert_eq!(text(P, json!([[0, 1], [0, 1]]), "\t").0, P.replace("<w:t>가&amp;나", "<w:t>가</w:t><w:tab/><w:t>&amp;나"));
        assert_eq!(text("<w:p/>", json!([[0, 0], [0, 0]]), "x").0, "<w:p><w:r><w:t>x</w:t></w:r></w:p>");
        let mark = "<w:p><w:pPr><w:rPr><w:ins w:id=\"1\"/><w:i/></w:rPr></w:pPr></w:p>";
        assert!(text(mark, json!([[0, 0], [0, 0]]), "x").0.ends_with("<w:r><w:rPr><w:i/></w:rPr><w:t>x</w:t></w:r></w:p>"));
        let new = did(P, json!({ "at": [[0, 1], [0, 1]], "text": "x", "as": { "b": false, "u": true } })).0;
        assert!(new.contains("<w:t>가</w:t></w:r><w:r><w:rPr><w:b w:val=\"0\"/><w:bCs w:val=\"0\"/><w:u w:val=\"single\"/></w:rPr><w:t>x</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>&amp;나"), "{new}");
    }

    #[test]
    fn many_places_change_in_one_step() {
        // 글상자를 품은 문단은 안과 밖을 모두 바꿔도 온전하다.
        let all = format!("{P}<w:p><w:r><w:t>가</w:t></w:r><w:r><w:pict><w:txbxContent>{P}{P}</w:txbxContent></w:pict></w:r><w:r><w:t>끝</w:t></w:r></w:p>{P}");
        let (new, at) = did(&all, json!({ "at": [[0, 0], [4, 1]], "text": "<바>\n", "swap": [[0, 0, 1], [0, 3, 4], [1, 0, 1], [2, 0, 1], [3, 0, 1], [4, 0, 1]] }));
        assert_eq!((new, at), (all.replace("가", "&lt;바&gt; ").replacen("다", "&lt;바&gt; ", 1), json!([[0, 0], [0, 0]])));
        assert!(word(P).edit(&json!({ "at": [[0, 0], [0, 0]], "text": "", "swap": [[0, 0, 2], [0, 1, 3]] })).is_err());
    }

    #[test]
    fn paragraphs_split_and_join() {
        let head = "<w:p w14:paraId=\"1\"><w:pPr><w:pStyle w:val=\"1\"/><w:sectPr/></w:pPr><w:bookmarkStart w:id=\"0\" w:name=\"b\"/><w:r><w:t>제목</w:t></w:r></w:p>";
        // 제목 끝에서는 본문으로 넘어가고, 구역의 끝은 뒤 문단이 가진다.
        assert_eq!(text(head, json!([[0, 2], [0, 2]]), "\n"), (head.replace("<w:sectPr/>", "") + "<w:p><w:pPr><w:sectPr/></w:pPr></w:p>", json!([[1, 0], [1, 0]])));
        assert_eq!(text(head, json!([[0, 0], [0, 0]]), "\n").0, format!("<w:p><w:pPr><w:pStyle w:val=\"1\"/></w:pPr></w:p>{head}"));
        let two = format!("{P}<w:tbl><w:tr><w:tc>{P}</w:tc></w:tr></w:tbl>{P}");
        assert_eq!(text(&two, json!([[2, 1], [0, 1]]), "x\ny").0, "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>가x</w:t></w:r></w:p><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>y&amp;나</w:t></w:r><w:r><w:t>다</w:t></w:r></w:p>");
        // 칸과 본문에 걸치면 글만 지운다.
        assert_eq!(text(&two, json!([[0, 3], [1, 3]]), "").0, format!("{}<w:tbl><w:tr><w:tc><w:p><w:r><w:t>다</w:t></w:r></w:p></w:tc></w:tr></w:tbl>{P}", P.replace("<w:r><w:t>다</w:t></w:r>", "")));
        // 구역이 끝나는 문단은 뒤와 합치지 않는다.
        assert_eq!(text(&format!("{head}{P}"), json!([[0, 2], [1, 0]]), "").0, format!("{head}{P}"));
    }

    #[test]
    fn links_fields_and_deleted_text_stay_whole() {
        let link = "<w:p><w:hyperlink r:id=\"x\"><w:r><w:t>가나</w:t></w:r></w:hyperlink><w:r><w:t>다</w:t></w:r></w:p>";
        assert_eq!(text(link, json!([[0, 2], [0, 2]]), "x").0, link.replace("다", "x다"));
        assert_eq!(text(link, json!([[0, 1], [0, 1]]), "x").0, link.replace("가나", "가x나"));
        assert_eq!(text(link, json!([[0, 0], [0, 2]]), "").0, "<w:p><w:r><w:t>다</w:t></w:r></w:p>");
        assert_eq!(text(link, json!([[0, 1], [0, 1]]), "\n").0.matches("<w:hyperlink r:id=\"x\">").count(), 2);
        let ch = |k: &str| format!("<w:r><w:fldChar w:fldCharType=\"{k}\"/></w:r>");
        let field = |code: &str| format!("<w:p><w:r><w:t>가</w:t></w:r>{}<w:r><w:instrText> {code} </w:instrText></w:r>{}<w:r><w:t>12</w:t></w:r>{}</w:p>", ch("begin"), ch("separate"), ch("end"));
        // 결과의 일부를 지우면 필드가 남고, 다 지우면 사라진다.
        assert_eq!(text(&field("REF x"), json!([[0, 4], [0, 5]]), "").0, field("REF x").replace("12", "2"));
        assert_eq!(text(&field("REF x"), json!([[0, 4], [0, 6]]), "").0, "<w:p><w:r><w:t>가</w:t></w:r></w:p>");
        // 쪽 번호는 결과가 나오는 자리 하나로 통째로 지운다.
        assert_eq!(text(&field("PAGE"), json!([[0, 3], [0, 4]]), "").0, "<w:p><w:r><w:t>가</w:t></w:r></w:p>");
        let del = "<w:p><w:del w:id=\"1\"><w:r><w:delText>가나</w:delText></w:r></w:del><w:r><w:t>다</w:t></w:r></w:p>";
        assert_eq!(text(del, json!([[0, 0], [0, 3]]), "x").0.replace("<w:r><w:t>x</w:t></w:r>", ""), "<w:p><w:del w:id=\"1\"><w:r><w:delText>가나</w:delText></w:r></w:del></w:p>");
    }

    #[test]
    fn random_links_keep_the_text() {
        for file in ["보고서", "검토"] {
            let bytes = std::fs::read(format!("{}/tests/samples/{file}.docx", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let mut w = Word::new(Package::open(1, bytes).unwrap(), false);
            w.ready().unwrap();
            let first = w.pkg.parts.clone();
            let mut x = 0x9e37_79b9_7f4a_7c15u64;
            let mut roll = move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % n.max(1) as u64) as usize };
            let letters = |w: &Word| { let mut o = String::new(); let t = w.text(); for (i, _) in t.match_indices("<w:t").filter(|(i, _)| matches!(t.as_bytes()[i + 4], b'>' | b' ')) { let i = i + t[i..].find('>').unwrap() + 1; o += &t[i..i + t[i..].find("</w:t>").unwrap()] } o };
            let was = letters(&w);
            w.paras = Some(places(w.text(), "p").unwrap());
            let count = w.paras().len();
            let mut n = 0;
            for _ in 0..150 {
                w.paras = Some(places(w.text(), "p").unwrap());
                let i = roll(count);
                let (j, size) = ((i + roll(8) / 6).min(count - 1), w.para(i).unwrap().count());
                let (a, b) = (roll(size as usize + 1) as u32, roll(w.para(j).unwrap().count() as usize + 1) as u32);
                let (a, b) = if i == j { (a.min(b), a.max(b)) } else { (a, b) };
                if i == j && a == b { continue }
                let ask = json!({ "at": [[i, a], [j, b]], "link": ([json!("a.kr"), json!("b@c.kr"), Value::Null][roll(3)]) });
                match w.edit(&ask) { Ok(_) => n += 1, Err(e) => { assert!(e.contains("링크"), "{file} {ask} {e}"); continue } }
                let t = w.text();
                assert!(letters(&w) == was && tree(t).is_ok(), "{file} {ask}");
                for k in ["begin", "separate", "end"] { assert_eq!(t.matches(&format!("fldCharType=\"{k}\"")).count(), t.matches("fldCharType=\"begin\"").count(), "{file} {ask} {k}") }
            }
            assert!(n > 60, "{n}");
            if let Ok(d) = std::env::var("BLANK") { std::fs::write(format!("{d}/{file}-링크.docx"), w.bytes().unwrap()).unwrap() }
            for _ in 0..n { w.turn(false).unwrap(); }
            for (k, v) in &first { assert_eq!(&w.pkg.parts[k], v) }
        }
    }

    #[test]
    fn links_wrap_whole_pieces() {
        let run = |t: &str| format!("<w:r><w:t>{t}</w:t></w:r>");
        let bone = |k: &str| format!("<w:r><w:fldChar w:fldCharType=\"{k}\"/></w:r>");
        // 필드로 된 링크는 뼈대까지 빠진다. 고른 자리는 그만큼 당겨진다.
        let field = format!("<w:p>{}<w:r><w:instrText>HYPERLINK \"http://x\"</w:instrText></w:r>{}{}{}{}</w:p>", bone("begin"), bone("separate"), run("가나"), bone("end"), run("다"));
        let (t, at) = did(&field, json!({ "at": [[0, 3], [0, 5]], "link": null }));
        assert_eq!((t.as_str(), &at), (format!("<w:p>{}{}</w:p>", run("가나"), run("다")).as_str(), &json!([[0, 0], [0, 2]])));
        // 옛 링크의 일부만 골라도 그 링크는 통째로 바뀐다.
        let old = format!("<w:p><w:hyperlink w:anchor=\"x\">{}{}</w:hyperlink>{}</w:p>", run("가"), run("나"), run("다"));
        assert_eq!(did(&old, json!({ "at": [[0, 0], [0, 1]], "link": null })).0, format!("<w:p>{}{}{}</w:p>", run("가"), run("나"), run("다")));
        // 넣은 것으로 표시된 글은 링크 안에 통째로 들어간다.
        let ins = format!("<w:p><w:ins w:id=\"1\">{}{}</w:ins>{}</w:p>", run("가"), run("나"), run("다"));
        let t = did(&ins, json!({ "at": [[0, 1], [0, 3]], "link": "http://x" })).0;
        assert!(t.starts_with(&format!("<w:p><w:ins w:id=\"1\">{}</w:ins><w:hyperlink ", run("가"))) && t.ends_with("</w:hyperlink></w:p>") && t.matches("<w:ins ").count() == 2, "{t}");
    }

    #[test]
    fn looks_and_lists() {
        let new = did(P, json!({ "at": [[0, 1], [0, 4]], "look": { "b": true, "size": 14, "color": "FF0000", "font": "바탕" } })).0;
        assert!(new.starts_with("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>가</w:t></w:r><w:r><w:rPr><w:rFonts w:ascii=\"바탕\""), "{new}");
        assert_eq!(new.matches("<w:b/><w:bCs/><w:color w:val=\"FF0000\"/><w:sz w:val=\"28\"/><w:szCs w:val=\"28\"/></w:rPr>").count(), 2);
        let mut w = word(&P.repeat(3));
        w.edit(&json!({ "at": [[0, 0], [0, 0]], "para": { "list": "number", "align": "center", "style": "heading 1" } })).unwrap();
        w.edit(&json!({ "at": [[1, 0], [1, 0]], "para": { "list": "number" } })).unwrap();
        let v = super::super::open(&w.pkg.snap(), true).unwrap();
        let html = v["sections"][0]["html"].as_str().unwrap();
        assert!(html.contains(">1.\t</span>") && html.contains(">2.\t</span>") && html.contains("data-s=\"heading 1\" data-l=\"number\""), "{html}");
        w.edit(&json!({ "at": [[2, 0], [2, 0]], "para": { "style": "heading 2" } })).unwrap();
        assert!(w.pkg.text("w/styles.xml").unwrap().contains("w:styleId=\"Heading2\""));
        for _ in 0..3 { w.turn(false).unwrap(); }
        assert_eq!((body(&w), w.pkg.list().contains(&"w/numbering.xml".to_string())), (P.repeat(3), false));
        assert!(!w.pkg.text("w/styles.xml").unwrap().contains("Heading2"));
    }

    #[test]
    fn rows_and_columns() {
        let c = |t: &str, pr: &str| format!("<w:tc><w:tcPr>{pr}</w:tcPr><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>");
        let t = format!(
            "<w:tbl><w:tblGrid><w:gridCol w:w=\"100\"/><w:gridCol w:w=\"100\"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr><w:tr>{}</w:tr></w:tbl><w:p/>",
            c("a", "<w:vMerge w:val=\"restart\"/>"), c("b", ""), c("", "<w:vMerge/>"), c("d", ""), c("e", "<w:gridSpan w:val=\"2\"/>")
        );
        let grid = |ask: &str, p: u32| {
            let (s, at) = did(&t, json!({ "at": [[p, 0], [p, 0]], "table": { "do": ask } }));
            let t = tree(&s).unwrap().remove(0);
            let rows: Vec<String> = under(&t, "tr").iter().map(|r| {
                let r = t.at(r);
                table::cells(r).iter().map(|c| { let c0 = r.at(&c.0); let mut o = String::new(); c0.write(&mut o); let x = parse_xml(&o).unwrap(); let mut said = String::new(); super::super::plain(&x, &mut said); format!("{said}{}{}", c.2, match table::tied(c0) { Some(true) => "^", Some(false) => "|", None => "" }) }).collect::<Vec<_>>().join(" ")
            }).collect();
            (rows.join("/"), at[0][0].as_u64().unwrap())
        };
        use super::table::under;
        assert_eq!(grid("row-below", 0), ("a1^ b1/1| 1/1| d1/e2".into(), 2));
        assert_eq!(grid("row-above", 0), ("1 1/a1^ b1/1| d1/e2".into(), 0));
        assert_eq!(grid("row-del", 0), ("1^ d1/e2".into(), 0));
        assert_eq!(grid("col-right", 0), ("a1^ 1^ b1/1| 1| d1/e3".into(), 1));
        assert_eq!(grid("col-left", 1), ("a1^ 1 b1/1| 1 d1/e3".into(), 1));
        assert_eq!(grid("col-del", 1), ("a1^/1|/e1".into(), 0));
        assert_eq!(did(&t, json!({ "at": [[0, 0], [4, 0]], "table": { "do": "col-del" } })).0, "<w:p/>");
        // 합친 칸을 자르지 않게 넓혀 합치고, 다시 나눈다.
        let over = |from: u32, to: u32, ask: Value| did(&t, json!({ "at": [[from, 0], [to, 0]], "table": ask })).0;
        let one = over(0, 1, json!({ "do": "merge" }));
        assert!(one.contains("<w:tc><w:tcPr><w:tcW w:w=\"200\" w:type=\"dxa\"/><w:gridSpan w:val=\"2\"/><w:vMerge w:val=\"restart\"/></w:tcPr>") && one.matches("<w:tc>").count() == 3 && one.contains(">a</w:t></w:r></w:p><w:p><w:r><w:t>b</w:t></w:r></w:p><w:p><w:r><w:t>d</w:t>"), "{one}");
        let mut w = word(&t);
        w.edit(&json!({ "at": [[0, 0], [1, 0]], "table": { "do": "merge" } })).unwrap();
        w.edit(&json!({ "at": [[0, 0], [0, 0]], "table": { "do": "split" } })).unwrap();
        assert_eq!((body(&w).matches("<w:tc>").count(), body(&w).contains("vMerge")), (5, false));
        assert!(word(&t).edit(&json!({ "at": [[1, 0], [1, 0]], "table": { "do": "merge" } })).is_err() && word(&t).edit(&json!({ "at": [[1, 0], [1, 0]], "table": { "do": "split" } })).is_err());
        assert_eq!(over(1, 1, json!({ "do": "fill", "color": "ffee00" })).matches("w:fill=\"FFEE00\"").count(), 1);
        // 맞닿은 칸의 변도 바뀐다: b의 오른쪽·위·왼쪽·아래와, a의 오른쪽, d의 위
        let new = over(1, 1, json!({ "do": "edge", "kind": "box" }));
        assert_eq!((new.matches("w:val=\"single\"").count(), new.matches("<w:right ").count(), new.matches("<w:top ").count()), (6, 2, 2), "{new}");
        assert_eq!(over(1, 1, json!({ "do": "edge", "kind": "none" })).matches("w:val=\"nil\"").count(), 6);
        let (new, at) = did(P, json!({ "at": [[0, 1], [0, 1]], "table": { "do": "new", "rows": 2, "cols": 3 } }));
        assert_eq!((new.matches("<w:tc>").count(), at), (6, json!([[1, 0], [1, 0]])));
        assert!(new.starts_with("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>가</w:t></w:r></w:p><w:tbl>") && new.ends_with("다</w:t></w:r></w:p>"), "{new}");
    }

    /// 붙인 결과를 보고, 되돌리면 처음과 같고 다시 하면 또 같은지 본다.
    fn put(w: &mut Word, mut ask: Value, what: Value) -> (String, Value) {
        let was = w.pkg.text("w/doc.xml").unwrap();
        ask["paste"] = what;
        let o = w.edit(&ask).unwrap_or_else(|e| panic!("{ask}: {e}"));
        let after = body(w);
        w.turn(false).unwrap();
        assert_eq!(w.pkg.text("w/doc.xml").unwrap(), was);
        w.turn(true).unwrap();
        assert_eq!(body(w), after);
        super::super::open(&Package::open(9, w.bytes().unwrap()).unwrap(), true).unwrap();
        (after, o["at"].clone())
    }
    fn copied(w: &mut Word, ask: Value) -> Value {
        let was = w.pkg.text("w/doc.xml").unwrap();
        let o = w.copy(&ask).unwrap();
        assert_eq!(w.pkg.text("w/doc.xml").unwrap(), was);
        json!({ "clip": o["mark"], "html": o["html"] })
    }

    #[test]
    fn pasted_text_keeps_its_looks() {
        let head = "<w:p w14:paraId=\"1\"><w:pPr><w:pStyle w:val=\"1\"/></w:pPr><w:bookmarkStart w:id=\"0\" w:name=\"b\"/><w:r><w:t>제목</w:t></w:r><w:bookmarkEnd w:id=\"0\"/></w:p>";
        let mut w = word(&format!("{head}{P}"));
        // 글의 일부는 그 자리의 문단을 따른다.
        let c = copied(&mut w, json!({ "at": [[1, 1], [1, 4]] }));
        assert_eq!(put(&mut w, json!({ "at": [[0, 1], [0, 1]] }), c.clone()), (format!("{}{P}", head.replace("목</w:t></w:r>", "</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>&amp;나</w:t></w:r><w:r><w:t>다</w:t></w:r><w:r><w:t>목</w:t></w:r>")), json!([[0, 4], [0, 4]])));
        // 문단을 다 고르면 스타일도 따라가고, 이미 있는 책갈피와 문단 번호는 겹치지 않는다.
        let c = copied(&mut w, json!({ "at": [[0, 0], [1, 0]] }));
        let (new, at) = put(&mut w, json!({ "at": [[1, 4], [1, 4]] }), c);
        assert_eq!((new.matches("pStyle").count(), new.matches("bookmarkStart").count(), new.matches("paraId").count(), new.matches("<w:p>").count() + new.matches("<w:p ").count(), at), (1, 1, 1, 3, json!([[2, 0], [2, 0]])));
        // 고른 것을 갈아 끼운다.
        let mut b = word(P);
        let c = copied(&mut w, json!({ "at": [[0, 0], [1, 4]] }));
        let (new, _) = put(&mut b, json!({ "at": [[0, 0], [0, 4]] }), c);
        assert!(new.contains("pStyle w:val=\"1\"") && new.contains("bookmarkStart") && !new.contains("paraId") && new.matches("나").count() == 2, "{new}");
    }

    /// 기록하면서 붙인 표와 글은 되돌리면 모두 사라지고, 반영하면 그냥 붙인 것과 같다.
    #[test]
    fn pasted_things_are_tracked_too() {
        let cell = |t: &str| format!("<w:tc><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>");
        let table = format!("<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"900\"/><w:gridCol w:w=\"900\"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>", cell("하나"), cell("둘"));
        let mut from = word(&format!("{P}{table}{P}"));
        for (a, b) in [([0, 1], [3, 2]), ([0, 0], [3, 4]), ([1, 0], [2, 1]), ([0, 2], [1, 1])] {
            let c = copied(&mut from, json!({ "at": [a, b] }));
            for at in [[[0, 0], [0, 0]], [[0, 2], [0, 2]], [[0, 1], [1, 2]], [[1, 4], [1, 4]]] {
                let (src, ask) = (format!("{P}{P}"), json!({ "at": at, "paste": c }));
                let (mut free, mut w) = (word(&src), tracked(&src));
                free.edit(&ask).unwrap();
                w.edit(&ask).unwrap();
                let words = |w: &Word| { let mut o = String::new(); let mut t = body(w).replace("</w:p>", "¶").replace("<w:tbl>", "▦"); while let Some((x, r)) = t.split_once('<') { o += x; t = r.split_once('>').unwrap().1.into() } o + &t };
                assert!(body(&w).contains("<w:ins ") && !words(&w).is_empty());
                let all = w.pkg.snap();
                for (yes, want) in [(false, words(&word(&src))), (true, words(&free))] {
                    w.pkg.parts = all.parts.clone();
                    w.paras = None;
                    w.edit(&json!({ "at": [[0, 0], [0, 0]], "settle": yes, "all": true })).unwrap();
                    assert_eq!(words(&w), want, "{a:?} {b:?} {at:?} {yes}");
                    assert!(!["<w:ins", "<w:del"].iter().any(|k| body(&w).contains(k)));
                }
            }
        }
        let c = copied(&mut from, json!({ "at": [[1, 0], [2, 1]], "only": [1, 2] }));
        assert!(tracked(&table).edit(&json!({ "at": [[0, 0], [0, 0]], "paste": c })).unwrap_err().contains("덮어쓰는"));
    }

    /// 머리글은 본문과 다른 파트라 그림과 링크의 번호도 따로 매긴다.
    #[test]
    fn headers_copy_and_take_things() {
        let mut w = word(P);
        let png = std::env::temp_dir().join(format!("clip-head-{}.png", std::process::id()));
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03\x08\x02\0\0\0").unwrap();
        w.edit(&json!({ "at": [[0, 4], [0, 4]], "pic": png.to_str(), "size": [20, 30] })).unwrap();
        w.edit(&json!({ "at": [[0, 0], [0, 2]], "link": "https://a.kr" })).unwrap();
        let c = copied(&mut w, json!({ "at": [[0, 0], [0, 5]] }));
        let at = w.edit(&json!({ "at": [[0, 0], [0, 0]], "band": { "foot": false } })).unwrap()["at"][0].clone();
        let end = w.edit(&json!({ "at": [at, at], "paste": c })).unwrap()["at"][0].clone();
        let part = w.on.clone();
        let (text, rels) = (w.pkg.text(&part).unwrap(), w.pkg.rels(&part));
        assert!(part != w.main && end[1] == 5 && rels.len() == 2, "{part} {end} {text}");
        for (id, r) in &rels { assert!(text.contains(&format!("\"{id}\"")) && (r.external || w.pkg.read(&r.target).is_some()), "{id} {text}") }
        // 머리글에서 본문으로
        let c = copied(&mut w, json!({ "at": [at, end] }));
        assert!(c["html"].as_str().unwrap().contains("가&amp;</span>"), "{c}");
        let mut b = word(P);
        b.pkg.id = 2;
        b.edit(&json!({ "at": [[0, 0], [0, 0]], "paste": c })).unwrap();
        let (text, rels) = (body(&b), b.pkg.rels("w/doc.xml"));
        let used: Vec<_> = rels.iter().filter(|(id, _)| text.contains(&format!("\"{id}\""))).collect();
        assert!(used.len() == 2 && text.contains("<w:drawing") && used.iter().all(|(_, r)| r.external || b.pkg.read(&r.target).is_some()), "{text}");
        super::super::open(&Package::open(9, b.bytes().unwrap()).unwrap(), true).unwrap();
        std::fs::remove_file(png).unwrap();
    }

    #[test]
    fn other_documents_get_what_the_text_needs() {
        let (mut a, mut b) = (word(P), word(P));
        b.pkg.id = 2;
        a.edit(&json!({ "at": [[0, 0], [0, 0]], "text": "앞\n" })).unwrap();
        a.edit(&json!({ "at": [[1, 0], [1, 4]], "para": { "list": "number", "style": "heading 3" } })).unwrap();
        a.edit(&json!({ "at": [[1, 0], [1, 2]], "link": "https://a.kr" })).unwrap();
        let png = std::env::temp_dir().join(format!("clip-{}.png", std::process::id()));
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x03\x08\x02\0\0\0").unwrap();
        a.edit(&json!({ "at": [[1, 4], [1, 4]], "pic": png.to_str(), "size": [20, 30] })).unwrap();
        b.edit(&json!({ "at": [[0, 0], [0, 4]], "para": { "list": "number" } })).unwrap();
        let c = copied(&mut a, json!({ "at": [[0, 0], [1, 5]] }));
        let html = c["html"].as_str().unwrap();
        assert!(html.contains("data:image/png;base64,") && html.contains("href=\"https://a.kr"), "{html}");
        let (new, _) = put(&mut b, json!({ "at": [[0, 4], [0, 4]] }), c.clone());
        let (rels, styles, nums) = (b.pkg.rels("w/doc.xml"), b.pkg.text("w/styles.xml").unwrap(), b.pkg.text("w/numbering.xml").unwrap());
        assert!(rels.values().any(|r| r.external) && styles.matches("heading 3").count() == 1 && nums.matches("<w:num ").count() == 2, "{styles}{nums}");
        for r in ["r:id=\"", "r:embed=\""] { let id = new.split_once(r).unwrap().1.split_once('"').unwrap().0; assert!(rels.contains_key(id), "{id}") }
        // 한 번 더 붙여도 스타일과 그림은 늘지 않는다.
        put(&mut b, json!({ "at": [[0, 0], [0, 0]] }), c);
        assert_eq!((b.pkg.text("w/styles.xml").unwrap(), b.pkg.blobs.len()), (styles, 1));
        let ids: Vec<String> = body(&b).split("<wp:docPr ").skip(1).map(|t| t.split_once('>').unwrap().0.into()).collect();
        assert!(ids.len() == 2 && ids[0] != ids[1]);
        std::fs::remove_file(png).unwrap();
    }

    #[test]
    fn pasted_cells_fill_a_table_or_make_one() {
        let c = |t: &str| format!("<w:tc><w:p><w:r><w:t>{t}</w:t></w:r></w:p></w:tc>");
        let t = format!("<w:tbl><w:tblGrid><w:gridCol w:w=\"10\"/><w:gridCol w:w=\"20\"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>{P}", c("a"), c("b"), c("c"), c("d"));
        let mut w = word(&t);
        let mark = copied(&mut w, json!({ "at": [[1, 0], [3, 1]], "only": [1, 3] }));
        let (new, at) = put(&mut w, json!({ "at": [[0, 0], [0, 0]] }), mark.clone());
        assert_eq!((new, at), (t.replacen(&c("a"), &c("b"), 1).replacen(&c("c"), &c("d"), 1), json!([[2, 1], [2, 1]])));
        let (new, _) = put(&mut w, json!({ "at": [[4, 1], [4, 1]] }), mark.clone());
        assert!(new.contains(&format!("가</w:t></w:r></w:p><w:tbl><w:tblGrid><w:gridCol w:w=\"20\"/></w:tblGrid><w:tr>{}</w:tr><w:tr>{}</w:tr></w:tbl><w:p><w:r><w:rPr><w:b/>", c("b"), c("d"))), "{new}");
        assert_eq!(put(&mut word(&t), json!({ "at": [[2, 1], [2, 1]] }), mark).0.matches("<w:tbl>").count(), 2);
        // 칸의 밖까지 고르면 표가 통째로 든다.
        let mut w = word(&t);
        let all = copied(&mut w, json!({ "at": [[3, 0], [4, 1]] }));
        assert!(put(&mut w, json!({ "at": [[4, 4], [4, 4]] }), all).0.matches("<w:tbl>").count() == 2);
    }

    #[test]
    fn html_and_hwpx_become_word() {
        let h = "<h1>제목</h1><p align=right><b>굵게</b> <span style='background:#ABCDEF;font-size:20pt'>색</span></p><ul><li>하나<li>둘</ul><table><tr><td colspan=2>칸<td rowspan=2>끝<tr><td>둘<td>셋</table><table><tr><td>표</table>";
        let mut w = word(&format!("<w:p/>{P}"));
        let (new, _) = put(&mut w, json!({ "at": [[0, 0], [0, 0]] }), json!({ "html": h }));
        for t in ["pStyle w:val=\"1\"", "<w:jc w:val=\"right\"/>", "w:fill=\"ABCDEF\"", "<w:sz w:val=\"40\"/>", "<w:gridSpan w:val=\"2\"/>", "</w:tbl><w:p></w:p><w:tbl>"] { assert!(new.contains(t), "{t}: {new}") }
        assert_eq!(new.matches("<w:numId ").count(), 2);
        assert!(new.find("<w:vMerge/>") > new.find("셋"), "{new}");
        let p = Package::open(3, std::fs::read(format!("{}/tests/samples/공문.hwpx", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
        let mut x = crate::hwpx::Hwpx::new(p);
        let o = x.copy(&json!({ "at": [[0, 0], [30, 0]] })).unwrap();
        put(&mut w, json!({ "at": [[0, 0], [0, 0]] }), json!({ "clip": o["mark"] }));
        assert!(body(&w).matches("<w:numId ").count() > 2);
        // 반대로도 옮긴다.
        let c = copied(&mut w, json!({ "at": [[0, 0], [2, 0]] }));
        x.edit(&json!({ "at": [[0, 0], [0, 0]], "paste": c })).unwrap();
        super::super::open(&w.pkg, true).unwrap();
        crate::hwpx::open(&Package::open(4, x.bytes().unwrap()).unwrap(), true).unwrap();
    }

    #[test]
    fn every_seat_names_the_letter_it_shows() {
        for name in ["검토", "보고서"] {
            let path = format!("{}/tests/samples/{name}.docx", env!("CARGO_MANIFEST_DIR"));
            let mut w = Word::new(Package::open(1, std::fs::read(path).unwrap()).unwrap(), false);
            w.ready().unwrap();
            let v = super::super::open(&w.pkg.snap(), true).unwrap();
            let mut seen = 0;
            for s in v["sections"].as_array().unwrap() {
                for bit in s["html"].as_str().unwrap().split("<span data-o=\"").skip(1) {
                    let (seat, rest) = bit.split_once('"').unwrap();
                    let n: Vec<u32> = seat.split(',').map(|n| n.parse().unwrap()).collect();
                    if n.len() == 3 { continue }
                    let shown = plain(rest.split_once('>').unwrap().1.split('<').next().unwrap());
                    let p = w.para(n[0] as usize).unwrap();
                    let mut all = String::new();
                    for b in p.bits().iter().filter(|b| b.run) {
                        for k in &p.at(&b.path).kids {
                            if matches!(k.name(), "t" | "delText") { all += &k.kids.iter().map(|k| plain(&k.open)).collect::<String>() } else if size(k) > 0 { all.push('\0') }
                        }
                    }
                    assert_eq!(all.chars().skip(n[1] as usize).take(shown.chars().count()).collect::<String>(), shown);
                    seen += 1;
                }
            }
            assert!(seen > 20, "{name} {seen}");
        }
    }

    #[test]
    fn paper_headers_and_page_numbers() {
        let two = format!("<w:p><w:pPr><w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:pPr></w:p>{P}<w:sectPr><w:cols/></w:sectPr>");
        // 커서가 든 구역만 바꾼다. 돌리면 여백도 함께 돈다.
        let (t, _) = did(&two, json!({ "at": [[1, 0], [1, 0]], "paper": { "wide": true, "mt": 100, "ml": 40 } }));
        assert!(t.contains("<w:pgSz w:w=\"11906\" w:h=\"16838\"/>") && t.ends_with("<w:sectPr><w:pgSz w:w=\"16838\" w:h=\"11906\" w:orient=\"landscape\"/><w:pgMar w:header=\"720\" w:footer=\"720\" w:gutter=\"0\" w:top=\"1500\" w:bottom=\"1440\" w:left=\"600\" w:right=\"1440\"/><w:cols/></w:sectPr>"), "{t}");
        let mut w = word(P);
        let at = json!([[0, 0], [0, 0]]);
        assert!(w.edit(&json!({ "at": at, "paper": { "ml": 700, "mr": 700 } })).is_err());
        w.edit(&json!({ "at": at, "paper": { "size": [528, 1009.6] } })).unwrap();
        assert!(body(&w).ends_with("<w:pgSz w:w=\"7920\" w:h=\"15144\" w:orient=\"portrait\"/><w:pgMar w:header=\"720\" w:footer=\"720\" w:gutter=\"0\" w:top=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:right=\"1440\"/></w:sectPr>"));
        // 여러 조각으로 적힌 쪽 번호는 한 자리다. 그 뒤에 쓴 글은 필드 밖에 놓인다.
        let ch = |k: &str| format!("<w:r><w:fldChar w:fldCharType=\"{k}\"/></w:r>");
        let of = |mid: &str| format!("<w:p>{}<w:r><w:instrText>PAGE</w:instrText></w:r>{mid}{}<w:r><w:t>쪽</w:t></w:r></w:p>", ch("begin"), ch("end"));
        for (mid, n) in [(String::new(), 3), (format!("{}<w:r><w:t>9</w:t></w:r>", ch("separate")), 5)] {
            let html = super::super::open(&word(&of(&mid)).pkg.snap(), true).unwrap()["sections"][0]["html"].to_string();
            assert!(html.contains(&format!("data-o=\\\"0,00000,{n:05}\\\"")) && html.contains(&format!("data-o=\\\"0,{n}\\\"")), "{html}");
        }
        // 머리글을 만들어 그 안에 쓰고 꾸민다. 본문은 그대로다.
        let o = w.edit(&json!({ "at": at, "band": { "kind": "default" } })).unwrap();
        let top = o["at"].clone();
        assert_eq!(top, json!([[3 << page::PART, 0], [3 << page::PART, 0]]));
        let o = w.edit(&json!({ "at": top, "text": "회사\n이름" })).unwrap();
        assert_eq!(o["at"][0], json!([(3 << page::PART) + 1, 2]));
        w.edit(&json!({ "at": [top[0], o["at"][0]], "look": { "b": true } })).unwrap();
        w.edit(&json!({ "at": o["at"], "field": "PAGE" })).unwrap();
        let head = w.pkg.text("w/header1.xml").unwrap().replace(" xml:space=\"preserve\"", "");
        assert_eq!(head.matches("<w:b/>").count(), 5, "{head}");
        assert!(head.contains("<w:t>이름</w:t></w:r><w:fldSimple w:instr=\" PAGE \"><w:r><w:rPr>") && body(&w).starts_with(P));
        // 다시 만들라고 하면 있는 것으로 간다.
        assert_eq!(w.edit(&json!({ "at": at, "band": { "kind": "default" } })).unwrap()["at"], top);
        let shown = |w: &Word| super::super::open(&w.pkg.snap(), true).unwrap()["sections"][0]["hf"].clone();
        assert!(shown(&w)["header-default"].as_str().unwrap().contains(&format!("data-o=\"{},0\"", 3 << page::PART)));
        // 글과 섞인 쪽 번호는 건드리지 않는다.
        assert!(w.edit(&json!({ "at": at, "number": "bottom-center" })).unwrap_err().contains("함께"));
        w.turn(false).unwrap();
        w.edit(&json!({ "at": at, "number": "bottom-center" })).unwrap();
        assert!(shown(&w)["footer-default"].as_str().unwrap().contains("class=\"pn\""));
        w.edit(&json!({ "at": at, "number": "top-right" })).unwrap();
        assert!(!shown(&w)["footer-default"].as_str().unwrap().contains("class=\"pn\"") && w.pkg.text("w/header1.xml").unwrap().contains("<w:p><w:pPr><w:jc w:val=\"right\"/></w:pPr><w:fldSimple"));
        w.edit(&json!({ "at": at, "number": "" })).unwrap();
        assert!(!w.pkg.text("w/header1.xml").unwrap().contains("PAGE"));
        w.edit(&json!({ "at": at, "first": true })).unwrap();
        assert!(body(&w).ends_with("<w:titlePg/></w:sectPr>"));
        w.bytes().unwrap();
        while w.past.state(Value::Null)["undo"].as_u64().unwrap() > 0 { w.turn(false).unwrap(); }
        assert!(body(&w) == P && !w.past.dirty() && w.pkg.text("w/header1.xml").is_none());
        w.edit(&json!({ "at": at, "text": "x" })).unwrap();
    }

    fn tracked(before: &str) -> Word {
        let mut w = word(before);
        w.edit(&json!({ "at": [[0, 0], [0, 0]], "track": true })).unwrap();
        assert!(w.tracks() && super::super::open(&w.pkg.snap(), true).unwrap()["track"] == true);
        w
    }
    /// 번호와 때를 뺀 본문
    fn bare(w: &Word) -> String {
        let mut o = String::new();
        let t = body(w);
        let mut rest = t.as_str();
        while let Some(i) = rest.find(" w:id=\"") {
            o += &rest[..i];
            rest = &rest[i + 7..];
            rest = &rest[rest.find('"').unwrap() + 1..];
            if let Some(r) = rest.strip_prefix(" w:author=\"Papertab\" w:date=\"") { rest = &r[r.find('"').unwrap() + 1..] }
        }
        o + rest
    }

    #[test]
    fn tracked_edits_say_what_changed() {
        let z = crate::parts::zone();
        assert!(z % 900 == 0 && z.abs() <= 14 * 3600 && (std::env::var("TZ").as_deref() != Ok("Asia/Seoul") || z == 9 * 3600), "{z}");
        let put = |w: &mut Word, at: Value, t: &str| w.edit(&json!({ "at": at, "text": t })).unwrap()["at"][0].clone();
        let mut w = tracked("<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>가나다</w:t></w:r></w:p><w:p><w:r><w:t>라</w:t></w:r></w:p>");
        // 넣은 글은 이어서 쳐도 한 덩이고, 지운 글은 남는다. 내가 넣은 글은 지우면 사라진다.
        let p = put(&mut w, json!([[0, 1], [0, 1]]), "x");
        assert_eq!(put(&mut w, json!([p, p]), "yz"), json!([0, 4]));
        let b = "<w:r><w:rPr><w:b/></w:rPr>";
        assert_eq!(bare(&w), format!("<w:p>{b}<w:t>가</w:t></w:r><w:ins>{b}<w:t>xyz</w:t></w:r></w:ins>{b}<w:t>나다</w:t></w:r></w:p><w:p><w:r><w:t>라</w:t></w:r></w:p>"));
        assert_eq!(put(&mut w, json!([[0, 3], [0, 5]]), ""), json!([0, 3]));
        assert_eq!(bare(&w), format!("<w:p>{b}<w:t>가</w:t></w:r><w:ins>{b}<w:t>xy</w:t></w:r></w:ins><w:del>{b}<w:delText>나</w:delText></w:r></w:del>{b}<w:t>다</w:t></w:r></w:p><w:p><w:r><w:t>라</w:t></w:r></w:p>"));
        // Delete는 지운 글의 뒤로 간다. 이미 지운 글도 지나간다.
        let ahead = |w: &mut Word, a: u32| w.edit(&json!({ "at": [[0, a], [0, a + 1]], "text": "", "ahead": true })).unwrap()["at"][0].clone();
        assert_eq!((ahead(&mut w, 3), ahead(&mut w, 4)), (json!([0, 4]), json!([0, 5])));
        // 고른 글을 바꾸면 지운 글 뒤에 넣는다. 줄도 표시한다.
        assert_eq!(put(&mut w, json!([[0, 5], [1, 1]]), "바\n사"), json!([2, 1]));
        assert!(bare(&w).ends_with("<w:p><w:pPr><w:rPr><w:ins/></w:rPr></w:pPr><w:del><w:r><w:delText>라</w:delText></w:r></w:del><w:ins><w:r><w:t>바</w:t></w:r></w:ins></w:p><w:p><w:ins><w:r><w:t>사</w:t></w:r></w:ins></w:p>"), "{}", bare(&w));
        assert!(bare(&w).starts_with("<w:p><w:pPr><w:rPr><w:del/></w:rPr></w:pPr>"));
        // 넣은 줄을 지우면 정말로 이어진다.
        assert_eq!(put(&mut w, json!([[1, 2], [2, 0]]), ""), json!([1, 2]));
        assert_eq!(body(&w).matches("<w:p>").count(), 2);
        let mut no = word("");
        no.pkg = w.pkg.snap();
        w.edit(&json!({ "at": [[0, 0], [0, 0]], "settle": true, "all": true })).unwrap();
        assert_eq!(bare(&w), format!("<w:p>{b}<w:t>가</w:t></w:r>{b}<w:t>xy</w:t></w:r><w:r><w:t>바</w:t></w:r><w:r><w:t>사</w:t></w:r></w:p>"));
        no.edit(&json!({ "at": [[0, 0], [0, 0]], "settle": false, "all": true })).unwrap();
        assert_eq!(bare(&no), format!("<w:p>{b}<w:t>가</w:t></w:r>{b}<w:t>나</w:t></w:r>{b}<w:t>다</w:t></w:r></w:p><w:p><w:r><w:t>라</w:t></w:r></w:p>"));
    }

    #[test]
    fn one_change_is_settled_at_a_time() {
        let of = |k: &str, who: &str, t: &str| format!("<w:{k} w:id=\"0\" w:author=\"{who}\" w:date=\"d\"><w:r><w:{0}>{t}</w:{0}></w:r></w:{k}>", if k == "del" { "delText" } else { "t" });
        let all = format!("<w:p>{}{}{}</w:p><w:p><w:r><w:rPr><w:b/><w:rPrChange w:id=\"0\" w:author=\"갑\"><w:rPr><w:i/></w:rPr></w:rPrChange></w:rPr><w:t>라</w:t></w:r></w:p>", of("ins", "갑", "가"), of("del", "갑", "나"), of("ins", "을", "다"));
        let ask = |at: Value, yes: bool, only: Value| did(&all, json!({ "at": at, "settle": yes, "only": only })).0;
        let r = |t: &str| format!("<w:r><w:t>{t}</w:t></w:r>");
        let line = json!([[0, 0], [0, 3]]);
        assert_eq!(ask(line.clone(), true, json!(["ins", "갑", "d"])), all.replace(&of("ins", "갑", "가"), &r("가")));
        assert_eq!(ask(line.clone(), false, json!(["ins", "을", "d"])), all.replace(&of("ins", "을", "다"), ""));
        assert_eq!(ask(line.clone(), false, json!(["del", "갑", "d"])), all.replace(&of("del", "갑", "나"), &r("나")));
        assert!(ask(line, true, Value::Null).starts_with(&format!("<w:p>{}{}</w:p>", r("가"), r("다"))));
        assert!(ask(json!([[1, 0], [1, 1]]), true, json!(["fmt", "갑", ""])).ends_with("<w:rPr><w:b/></w:rPr><w:t>라</w:t></w:r></w:p>"));
        assert!(ask(json!([[1, 0], [1, 0]]), false, Value::Null).ends_with("<w:rPr><w:i/></w:rPr><w:t>라</w:t></w:r></w:p>"));
        assert!(word(P).edit(&json!({ "at": [[0, 0], [0, 1]], "settle": true })).is_err());
        // 이름을 바꾸기 전에 우리가 넣은 글은 지우면 바로 없어지고, 다른 사람의 것은 지운 표시가 남는다.
        for (who, left) in [("BetterMS", false), ("Papertab", false), ("갑", true)] {
            let mut w = tracked(&format!("<w:p>{}</w:p>", of("ins", who, "가나다")));
            w.edit(&json!({ "at": [[0, 1], [0, 2]], "text": "" })).unwrap();
            assert_eq!(body(&w).contains("delText"), left, "{who}");
        }
        // 다른 사람이 넣은 글의 가운데에 쓰거나 지운다.
        let mut w = tracked(&format!("<w:p>{}</w:p>", of("ins", "갑", "가나다")));
        w.edit(&json!({ "at": [[0, 1], [0, 2]], "text": "x" })).unwrap();
        let t = bare(&w);
        assert!(t.contains("<w:del><w:r><w:delText>나</w:delText></w:r></w:del></w:ins><w:ins><w:r><w:t>x</w:t></w:r></w:ins><w:ins w:author=\"갑\" w:date=\"d\"><w:r><w:t>다</w:t></w:r></w:ins></w:p>"), "{t}");
        // 줄째 지운 표의 줄
        let row = |c: &str, m: &str| format!("<w:tr>{m}<w:tc><w:p><w:r><w:t>{c}</w:t></w:r></w:p></w:tc></w:tr>");
        let t = format!("<w:tbl>{}{}</w:tbl><w:p/>", row("가", "<w:trPr><w:del w:id=\"0\" w:author=\"갑\"/></w:trPr>"), row("나", ""));
        assert_eq!(did(&t, json!({ "at": [[0, 0], [0, 1]], "settle": true, "only": ["del", "갑", ""] })).0, format!("<w:tbl>{}</w:tbl><w:p/>", row("나", "")));
        assert_eq!(did(&t, json!({ "at": [[0, 0], [0, 1]], "settle": false })).0, t.replace("<w:trPr><w:del w:id=\"0\" w:author=\"갑\"/></w:trPr>", ""));
    }

    /// 아무렇게나 고쳐도 모두 되돌리면 처음 글이고, 모두 반영하면 기록하지 않고 고친 글과 같다.
    #[test]
    fn random_tracked_edits_settle_both_ways() {
        let mut seed = std::env::var("SEED").map_or(5u64, |s| s.parse().unwrap());
        let mut roll = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as usize % n };
        let show = |w: &Word| (0..w.paras().len()).map(|i| w.para(i).unwrap()).map(|p| { fn t(n: &Node, o: &mut String) { if n.open.starts_with('<') { if n.name() == "tab" { o.push('\t') } n.kids.iter().for_each(|k| t(k, o)) } else { *o += &plain(&n.open) } } let mut o = String::new(); t(&p, &mut o); o }).collect::<Vec<_>>();
        for round in 0..std::env::var("FUZZ").map_or(60, |n| n.parse().unwrap()) {
            // 글자마다 (글자, 새것인지, 지웠는지). 문단의 끝은 `\n`이다.
            let mut model: Vec<(char, bool, bool)> = vec![];
            let mut src = String::new();
            for i in 0..1 + roll(4) {
                src += "<w:p>";
                for _ in 0..roll(4) {
                    let t: String = (0..1 + roll(4)).map(|_| char::from(b'a' + roll(26) as u8)).collect();
                    let run = format!("<w:r>{}<w:t>{t}</w:t></w:r>", ["", "<w:rPr><w:b/></w:rPr>"][roll(2)]);
                    src += &if roll(4) == 0 { format!("<w:hyperlink w:anchor=\"x{i}\">{run}</w:hyperlink>") } else { run };
                    model.extend(t.chars().map(|c| (c, false, false)));
                }
                src += "</w:p>";
                model.push(('\n', false, false));
            }
            let lines = |m: &[(char, bool, bool)], f: &dyn Fn(&(char, bool, bool)) -> bool| m.iter().filter(|c| f(c)).map(|c| c.0).collect::<String>().strip_suffix('\n').unwrap().split('\n').map(String::from).collect::<Vec<_>>();
            let before = lines(&model, &|_| true);
            let mut w = tracked(&src);
            let spot = |m: &[(char, bool, bool)], i: usize| { let p = m[..i].iter().filter(|c| c.0 == '\n').count(); json!([p, i - m[..i].iter().rposition(|c| c.0 == '\n').map_or(0, |k| k + 1)]) };
            for _ in 0..12 {
                let (a, b) = (roll(model.len()), roll(model.len()));
                let (a, b) = if roll(3) == 0 { (a, a) } else { (a.min(b), a.max(b).min(a.min(b) + 6)) };
                let t = ["", "x", "yz", "\n", "p\nq", "\t"][roll(6)];
                let was = bare(&w);
                let mut ask = json!({ "at": [spot(&model, a), spot(&model, b)], "text": t });
                // 붙여 넣은 것도 똑같이 남는다.
                if ["x", "yz", "p\nq"].contains(&t) && roll(2) == 0 { ask = json!({ "at": ask["at"], "paste": { "html": t.split('\n').map(|l| format!("<p><b>{l}</b></p>")).collect::<String>() } }) }
                w.edit(&ask).unwrap();
                model.splice(b..b, t.chars().map(|c| (c, true, false)));
                for i in (a..b).rev() { if model[i].1 { model.remove(i); } else { model[i].2 = true } }
                w.ready().unwrap();
                assert_eq!(show(&w), lines(&model, &|_| true), "{round} {ask}\n{was}\n{}", bare(&w));
            }
            let all = w.pkg.snap();
            for (yes, want) in [(false, before), (true, lines(&model, &|c| !c.2))] {
                w.pkg.parts = all.parts.clone();
                w.paras = None;
                w.edit(&json!({ "at": [[0, 0], [0, 0]], "settle": yes, "all": true })).unwrap();
                w.paras = None;
                w.ready().unwrap();
                assert_eq!(show(&w), want, "{round} {yes} {src}");
                assert!(!["<w:ins", "<w:del", "bm-pick"].iter().any(|k| body(&w).contains(k)));
            }
        }
    }
}
