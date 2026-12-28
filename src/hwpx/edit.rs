//! 한글(hwpx) 고치기. 바뀐 문단의 XML만 갈아 끼우고, 모르는 내용은 그대로 둔다.
//! 자리는 (문단, 글자)다. 문단은 구역마다 `1 << SEC`씩 띄워 센 차례이고, 표나 필드의 시작처럼 글자가 아닌 것도 자리 하나를 차지한다.

use super::{doubled, listing, sections, takes, wide, HEADER, SEC};
use crate::ooxml::*;
use crate::past::Past;
use crate::raw::{append, clean, hits, letters, node, places, plain, stretch, tag, tree, with_attr, Node, Place, ODD};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

mod clip;
pub use clip::alone;
mod look;
mod memo;
mod page;
mod table;
use look::Head;

type Pos = (u32, u32);

pub struct Hwpx {
    pub pkg: Package,
    /// 복사한 조각의 종류. 옛 형식을 풀어 놓은 것이면 `hwp`다.
    pub kind: &'static str,
    parts: Vec<String>,
    /// 구역마다 문단이 놓인 곳. 고치기 전에는 비었다.
    secs: Vec<Option<Vec<Place>>>,
    /// 글자·문단 모양의 목록. 고치는 동안에만 펼쳐 둔다.
    head: Option<Head>,
    pub past: Past,
    /// 표의 여러 칸을 골랐을 때 고칠 문단. 없으면 사이의 것을 모두 고친다.
    only: Option<HashSet<u32>>,
}

impl Hwpx {
    pub fn new(pkg: Package) -> Hwpx {
        let parts = sections(&pkg).1;
        Hwpx { secs: parts.iter().map(|_| None).collect(), parts, pkg, kind: "hwpx", head: None, past: Past::new(), only: None }
    }

    pub fn edit(&mut self, ask: &Value) -> Res<Value> { self.check(ask, &mut |_| Ok(())) }
    /// 고친 것을 `sure`가 받아들일 때만 남긴다.
    pub fn check(&mut self, ask: &Value, sure: &mut dyn FnMut(&Package) -> Res<()>) -> Res<Value> {
        // 읽은 크기는 여는 동안만 센다.
        self.pkg.size.reset();
        let at = self.span(&ask["at"])?;
        let was = self.pkg.parts.clone();
        self.only = ask["only"].as_array().map(|l| l.iter().filter_map(|i| i.as_u64()).map(|i| i as u32).chain([at[0].0, at[1].0]).collect());
        let done = self.loosen(at).and_then(|()| self.act(ask, at)).and_then(|after| {
            // 고친 뒤에도 자리를 셀 수 있어야 한다.
            (at[0].0 >> SEC..=at[1].0 >> SEC).try_for_each(|s| self.count(s as usize))?;
            if let Some(t) = self.head.as_ref().and_then(Head::text) {
                self.pkg.parts.insert(HEADER.into(), t);
            }
            sure(&self.pkg)?;
            Ok(after)
        });
        self.head = None;
        let after = match done {
            Ok(a) => a,
            Err(e) => {
                self.pkg.parts = was;
                self.secs.fill(None);
                return Err(e);
            }
        };
        // 여러 곳을 바꾼 것을 되돌린 뒤 그 사이를 통째로 고르고 있으면 안 된다.
        let at = if ask["swap"].is_array() { after } else { at };
        self.past.keep(&was, &self.pkg, json!(at), json!(after), ask["join"] == true);
        Ok(self.past.state(json!(after)))
    }

    fn act(&mut self, ask: &Value, at: [Pos; 2]) -> Res<[Pos; 2]> {
        if ask["swap"].is_array() {
            let text = clean(ask["text"].as_str().unwrap_or("")).replace(['\n', '\u{c}'], " ");
            for [p, a, b] in hits(&ask["swap"])? {
                let sec = p >> SEC;
                let (was, old) = (self.place(p)?, self.text(sec).len());
                self.replace([(p, a), (p, b)], &text, &Value::Null)?;
                let by = self.text(sec).len() as isize - old as isize;
                stretch(self.secs[sec as usize].as_mut().ok_or(ODD)?, was, by);
            }
            return Ok([at[0]; 2]);
        }
        if let Some(t) = ask["text"].as_str() {
            let p = self.replace(at, &clean(t), &ask["as"])?;
            return Ok([p, p]);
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
        let at = self.past.turn(&mut self.pkg, again)?.unwrap_or(Value::Null);
        self.secs.fill(None);
        Ok(self.past.state(at))
    }

    pub fn sections(&self) -> usize { self.parts.len() }
    pub fn saved(&mut self) {
        self.past.saved();
    }
    pub fn bytes(&self) -> Res<Vec<u8>> {
        self.pkg.size.reset();
        // 넣었다가 되돌린 그림은 담지 않는다.
        let files = if self.pkg.blobs.is_empty() { HashMap::new() } else { sections(&self.pkg).0 };
        let drop: Vec<String> = self.pkg.blobs.keys().filter(|b| !files.values().any(|f| f == *b)).cloned().collect();
        self.pkg.sure(&HashMap::new(), &drop)
    }

    // ───────────── 자리 ─────────────

    /// 글을 고칠 수 있게 꺼내 둔다.
    fn take(&mut self, part: &str) -> Res<()> {
        if !self.pkg.parts.contains_key(part) {
            let t = self.pkg.text(part).ok_or(ODD)?;
            self.pkg.parts.insert(part.into(), t);
        }
        Ok(())
    }
    fn count(&mut self, sec: usize) -> Res<()> {
        self.take(&self.parts.get(sec).ok_or(ODD)?.clone())?;
        self.secs[sec] = Some(places(self.text(sec as u32), "p")?);
        Ok(())
    }
    fn text(&self, sec: u32) -> &str {
        self.parts.get(sec as usize).and_then(|p| self.pkg.parts.get(p)).map_or("", |t| t)
    }
    fn list(&self, sec: u32) -> &[Place] {
        self.secs.get(sec as usize).and_then(|s| s.as_deref()).unwrap_or(&[])
    }
    fn place(&self, id: u32) -> Res<Place> {
        self.list(id >> SEC).get((id & ((1 << SEC) - 1)) as usize).copied().ok_or(ODD.into())
    }
    fn span(&mut self, v: &Value) -> Res<[Pos; 2]> {
        let one = |v: &Value| Some((v[0].as_u64()? as u32, v[1].as_u64()? as u32));
        let (a, b) = (one(&v[0]).ok_or(ODD)?, one(&v[1]).ok_or(ODD)?);
        let (a, b) = (a.min(b), a.max(b));
        for s in a.0 >> SEC..=b.0 >> SEC {
            if self.secs.get(s as usize).ok_or(ODD)?.is_none() {
                self.count(s as usize)?;
            }
        }
        self.place(a.0).and(self.place(b.0))?;
        Ok([a, b])
    }
    fn para(&self, id: u32) -> Res<Para> {
        let p = self.place(id)?;
        Ok(Para::new(tree(&self.text(id >> SEC)[p.a..p.b])?.pop().ok_or(ODD)?))
    }
    /// 구역의 `a..b`를 바꾼다. 문단 자리는 다시 세어야 한다.
    fn swap(&mut self, sec: u32, a: usize, b: usize, new: Vec<Node>) {
        let mut o = String::new();
        new.iter().for_each(|n| n.write(&mut o));
        if let Some(t) = self.pkg.parts.get_mut(&self.parts[sec as usize]) {
            t.replace_range(a..b, &o);
        }
    }
    /// 고를 때 함께 고칠 문단. 다른 문단 안에 든 것은 그 문단이 맡는다.
    fn among(&self, at: [Pos; 2]) -> Res<Vec<u32>> {
        let (a, b) = (at[0].0, at[1].0);
        let home = |i: u32| self.place(i).map(|p| (i >> SEC, p.inside));
        let (from, to) = (home(a)?, home(b)?);
        if from.1.is_some() != to.1.is_some() || from.1.is_some() && from != to {
            return Err("표나 글상자의 안과 밖을 한꺼번에 고칠 수는 없습니다.".into());
        }
        let all = (from.0..=to.0).flat_map(|s| (0..self.list(s).len() as u32).map(move |i| s << SEC | i));
        Ok(all.filter(|i| (a..=b).contains(i) && self.only.as_ref().is_none_or(|o| o.contains(i)) && home(*i).is_ok_and(|h| h.1 == from.1)).collect())
    }

    /// 한글이 저장해 둔 줄의 자리는 고친 문단부터 맞지 않는다. 지우면 한글이 열 때 다시 놓는다.
    fn loosen(&mut self, at: [Pos; 2]) -> Res<()> {
        for s in at[0].0 >> SEC..=at[1].0 >> SEC {
            let mut from = 0;
            if s == at[0].0 >> SEC {
                let mut p = self.place(at[0].0)?;
                while let Some(i) = p.inside { p = self.list(s)[i] }
                from = p.a;
            }
            let t = self.text(s);
            const NAME: &str = "linesegarray";
            if !t[from..].contains(NAME) { continue }
            let (mut o, mut i, mut seek) = (t[..from].to_string(), from, from);
            while let Some(n) = t[seek..].find(NAME).map(|n| seek + n) {
                seek = n + NAME.len();
                let Some(a) = t[i..n].rfind('<').map(|a| i + a).filter(|a| t[a + 1..n].is_empty() || t[a + 1..n].ends_with(':')) else { continue };
                let open = tag(t, a).ok_or(ODD)?;
                let shut = format!("</{}{NAME}", &t[a + 1..n]);
                let b = if open.empty { open.end } else { let e = t[open.end..].find(&shut).ok_or(ODD)? + open.end; e + t[e..].find('>').ok_or(ODD)? + 1 };
                o += &t[i..a];
                (i, seek) = (b, b);
            }
            o += &t[i..];
            self.pkg.parts.insert(self.parts[s as usize].clone(), o);
            self.count(s as usize)?;
        }
        Ok(())
    }

    // ───────────── 글 ─────────────

    /// 문단의 `off`에 글을 넣는다. `right`이면 뒤 글의 서식을, 아니면 앞 글의 서식을 따른다. `like`는 그 위에 덧입힐 서식이다.
    fn put(&mut self, p: &mut Para, off: u32, text: &str, right: bool, like: &Value) -> Res<()> {
        if text.is_empty() {
            return Ok(());
        }
        let base = p.spot(off, right).1.map(|i| p.look(i)).unwrap_or("0".into());
        let new = if like.is_object() { Some(self.head()?.dress(&base, &p.style(), like)?) } else { None };
        p.put(off, text, right, new.filter(|n| *n != base));
        // 형광펜 표시는 자리가 없으므로 글을 넣은 뒤에 칠해도 자리가 같다.
        if let Some(m) = like["mark"].as_str().or((like["clear"] == true).then_some("")) {
            p.pen(off, off + text.chars().count() as u32, m);
        }
        Ok(())
    }

    /// 고른 곳을 `text`로 바꾸고 새 커서 자리를 돌려준다.
    fn replace(&mut self, at: [Pos; 2], text: &str, like: &Value) -> Res<Pos> {
        let [(p1, o1), (p2, o2)] = at;
        // 쪽 나누기는 새 쪽에서 시작하는 다음 문단이다.
        let mut lines: Vec<(bool, String)> = vec![(false, String::new())];
        for c in text.chars() {
            match c {
                '\n' | '\u{c}' => lines.push((c == '\u{c}', String::new())),
                c => lines.last_mut().unwrap().1.push(c),
            }
        }
        let first = lines.remove(0).1;
        let list = self.among(at)?;
        let (from, to) = (self.place(p1)?, self.place(p2)?);
        let mut head = self.para(p1)?;
        self.put(&mut head, o1, &first, at[0] != at[1], like)?;
        let n = first.chars().count() as u32;
        let end = o1 + n - head.cut(o1 + n, if p1 == p2 { o2.saturating_add(n) } else { u32::MAX });
        let sec = p1 >> SEC;
        if p1 == p2 {
            let (new, pos) = self.lines(head, end, &lines, p1, like)?;
            self.swap(sec, from.a, from.b, new);
            return Ok(pos);
        }
        let mut tail = self.para(p2)?;
        tail.cut(0, o2);
        if sec == p2 >> SEC && from.home == to.home {
            // 머리말처럼 보이지 않는 것이 사이에 있으면 남긴다.
            for i in &list[1..list.len() - 1] {
                let mut p = self.para(*i)?;
                p.cut(0, u32::MAX);
                p.bits.retain(|b| !b.blank());
                if !p.bits.is_empty() { head.join(p) }
            }
            head.join(tail);
            let (new, pos) = self.lines(head, end, &lines, p1, like)?;
            self.swap(sec, from.a, to.b, new);
            return Ok(pos);
        }
        // 표의 칸처럼 서로 다른 곳에 걸쳐 있으면 글만 지운다.
        let (new, pos) = self.lines(head, end, &lines, p1, like)?;
        let (mut new, mut tail) = (Some(new), Some(tail));
        for i in list.into_iter().rev() {
            let at = self.place(i)?;
            let one = if i == p1 {
                new.take().unwrap_or_default()
            } else if i == p2 {
                tail.take().map(Para::node).into_iter().collect()
            } else {
                let mut p = self.para(i)?;
                p.cut(0, u32::MAX);
                vec![p.node()]
            };
            self.swap(i >> SEC, at.a, at.b, one);
        }
        Ok(pos)
    }

    /// 고른 글에 링크를 걸거나 뺀다. 고른 것이 없으면 주소를 글로 적는다. 닿은 링크는 통째로 빠진다.
    fn link(&mut self, at: [Pos; 2], to: Option<&str>) -> Res<[Pos; 2]> {
        let to = to.map(crate::parts::address).transpose()?;
        let (mut at, bare) = (at, at[0] == at[1]);
        if let Some(u) = to.as_deref().filter(|_| bare) {
            at[1] = self.replace(at, crate::parts::shown(u), &Value::Null)?;
            self.count((at[0].0 >> SEC) as usize)?;
        }
        let mut out = at;
        self.each(at, &mut |me, p, a, b| {
            let last = b != u32::MAX;
            let (a2, b2) = me.unlink(p, a, b.min(p.size()))?;
            let (a2, b2) = match &to { Some(u) => me.tie(p, a2, b2, u)?, None => (a2, b2) };
            // 앞의 문단만 0이 아닌 데서 시작하고, 끝 문단만 끝이 정해져 있다.
            if a == at[0].1 { out[0].1 = a2 }
            if last { out[1].1 = b2 }
            Ok(())
        })?;
        if bare { out[1].1 += 1; out[0] = out[1] }
        Ok(out)
    }
    /// `a..b`에 닿은 링크를 통째로 빼고, 빠진 만큼 옮긴 `a..b`를 돌려준다.
    fn unlink(&mut self, p: &mut Para, a: u32, b: u32) -> Res<(u32, u32)> {
        let at: Vec<u32> = p.bits.iter().scan(0, |n, b| { *n += b.size; Some(*n - b.size) }).collect();
        let l: Vec<(usize, usize)> = p.fields().into_iter().map(|f| (f.0, f.1)).filter(|(x, y)| p.bits[*x].ctrl("fieldBegin").is_some_and(|f| f.a("type").as_deref() == Some("HYPERLINK")) && at[*x] + 1 < b && a < at[*y]).collect();
        let style = p.style();
        for (x, y) in &l {
            for i in *x..=*y {
                let id = p.look(i);
                if !self.head()?.blue(&id)? { continue }
                let new = self.head()?.dress(&id, &style, &json!({ "color": "000000", "u": false }))?;
                p.bits[i].run = p.run(p.bits[i].run, &new);
            }
        }
        let bone: Vec<usize> = l.iter().flat_map(|f| [f.0, f.1]).collect();
        let mut n = 0;
        p.bits.retain(|_| { n += 1; !bone.contains(&(n - 1)) });
        p.settle(None);
        let less = |n: u32| n - bone.iter().filter(|i| at[**i] < n).count() as u32;
        Ok((less(a), less(b)))
    }
    /// `a..b`를 링크로 감싸고 감싼 글의 자리를 돌려준다.
    fn tie(&mut self, p: &mut Para, a: u32, b: u32, url: &str) -> Res<(u32, u32)> {
        let mut n = 0;
        let hit: Vec<usize> = p.bits.iter().enumerate().filter(|(_, k)| { n += k.size; k.size > 0 && n > a && n <= b }).map(|k| k.0).collect();
        let (Some(x), Some(y)) = (hit.first().copied(), hit.last().copied()) else { return Ok((a, b)) };
        let mut deep = 0i32;
        for k in &p.bits[x..=y] {
            deep += k.ctrl("fieldBegin").is_some() as i32 - k.ctrl("fieldEnd").is_some() as i32;
            if deep < 0 { break }
        }
        if deep != 0 { return Err("자동으로 적히는 글이나 메모의 일부에만 링크를 걸 수는 없습니다.".into()) }
        let (pre, id, style, plain) = (p.pre(), some_id(), p.style(), p.bits[y].run);
        for i in x..=y {
            let new = self.head()?.dress(&p.look(i), &style, &json!({ "color": crate::parts::BLUE, "u": true }))?;
            if new != p.look(i) { p.bits[i].run = p.run(p.bits[i].run, &new) }
        }
        // 명령에서는 쌍점과 쌍반점 앞에 빗금을 둔다. 627272811은 `%hlk`다.
        let code: String = url.chars().flat_map(|c| matches!(c, ':' | ';' | '\\').then_some('\\').into_iter().chain([c])).collect();
        let word = |n: &str, v: &str| format!("<{pre}stringParam name=\"{n}\">{}</{pre}stringParam>", esc(v));
        let open = node(&format!(
            "<{pre}ctrl><{pre}fieldBegin id=\"{id}\" type=\"HYPERLINK\" name=\"\" editable=\"0\" dirty=\"1\" zorder=\"-1\" fieldid=\"627272811\"><{pre}parameters cnt=\"6\" name=\"\"><{pre}integerParam name=\"Prop\">0</{pre}integerParam>{}{}{}{}{}</{pre}parameters></{pre}fieldBegin></{pre}ctrl>",
            word("Command", &format!("{code};1;0;0;")), word("Path", url), word("Category", "HWPHYPERLINK_TYPE_URL"), word("TargetType", "HWPHYPERLINK_TARGET_BOOKMARK"), word("DocOpenType", "HWPHYPERLINK_JUMP_CURRENTTAB")));
        let shut = node(&format!("<{pre}ctrl><{pre}fieldEnd beginIDRef=\"{id}\" fieldid=\"627272811\"/></{pre}ctrl>"));
        // 링크 뒤에 이어 쓰는 글은 링크의 모양을 따르지 않는다.
        p.bits.insert(y + 1, Bit { run: plain, t: None, node: shut, size: 1 });
        p.bits.insert(x, Bit { run: p.bits[x].run, t: None, node: open, size: 1 });
        Ok((a + 1, b + 1))
    }

    /// 고른 그림의 크기를 바꾼다. 원래 크기는 두고 지금 크기와 늘린 배수를 고친다.
    fn grow(&mut self, at: [Pos; 2], size: &Value) -> Res<()> {
        const NO: &str = "이 그림의 크기는 바꿀 수 없습니다.";
        let [w, h] = crate::parts::fit(&json!({ "size": size }), 75.0, [f64::MAX; 2])?;
        let (no, off) = at[0];
        let mut p = self.para(no)?;
        let mut n = 0;
        let pic = &mut p.bits.iter_mut().find(|b| { n += b.size; b.size > 0 && n > off }).filter(|b| b.node.name() == "pic").ok_or(NO)?.node;
        let read = |n: Option<&Node>, k: &str| n.and_then(|n| n.a(k)).and_then(|v| v.parse::<f64>().ok());
        if read(pic.c("rotationInfo"), "angle").unwrap_or(0.0) != 0.0 { return Err("돌린 그림의 크기는 아직 바꿀 수 없습니다.".into()) }
        let old = ["width", "height"].map(|k| read(pic.c("sz"), k).filter(|n| *n > 0.0));
        let [Some(a), Some(b)] = old else { return Err(NO.into()) };
        let by = [w / a, h / b];
        let org = ["width", "height"].map(|k| read(pic.c("orgSz"), k).unwrap_or(0.0));
        let put = |n: &mut Node, l: [(&str, f64); 2]| for (k, v) in l { n.open = with_attr(&n.open, k, &v.to_string()) };
        if let Some(n) = pic.c_mut("sz") { put(n, [("width", w), ("height", h)]); for k in ["widthRelTo", "heightRelTo"] { n.open = with_attr(&n.open, k, "ABSOLUTE") } }
        // 0이면 원래 크기와 같다는 뜻이다.
        if let Some(n) = pic.c_mut("curSz") {
            let was = ["width", "height"].map(|k| read(Some(n), k).filter(|n| *n > 0.0));
            put(n, [("width", (was[0].unwrap_or(org[0]) * by[0]).round()), ("height", (was[1].unwrap_or(org[1]) * by[1]).round())]);
        }
        if let Some(n) = pic.c_mut("rotationInfo") { put(n, [("centerX", (w / 2.0).round()), ("centerY", (h / 2.0).round())]) }
        if let Some(n) = pic.c_mut("renderingInfo").and_then(|n| n.c_mut("scaMatrix")) {
            let was = ["e1", "e5"].map(|k| read(Some(n), k).unwrap_or(1.0));
            put(n, [("e1", was[0] * by[0]), ("e5", was[1] * by[1])]);
        }
        let spot = self.place(no)?;
        self.swap(no >> SEC, spot.a, spot.b, vec![p.node()]);
        Ok(())
    }

    /// 그림을 글자 하나처럼 넣고 그 뒤의 자리를 돌려준다.
    fn photo(&mut self, at: [Pos; 2], file: &str, ask: &Value) -> Res<Pos> {
        let (no, off) = self.replace(at, "", &Value::Null)?;
        let sec = no >> SEC;
        self.count(sec as usize)?;
        let [w, h] = crate::parts::fit(ask, 75.0, self.room(no)?)?;
        let [full, high] = crate::parts::fit(ask, 75.0, [f64::MAX; 2])?;
        let mut p = self.para(no)?;
        let pic = self.drawing(sec, crate::parts::photo(file)?, [w, h], [full, high], &p.pre())?;
        p.put(off, "\u{fffc}", false, None);
        let mut n = 0;
        let b = p.bits.iter_mut().find(|b| { n += b.size; b.size > 0 && n > off }).ok_or(ODD)?;
        (b.t, b.node) = (None, pic);
        let at = self.place(no)?;
        self.swap(sec, at.a, at.b, vec![p.node()]);
        Ok((no, off + 1))
    }
    /// 그림 파일을 묶음에 넣고 그 이름을 준다.
    fn store(&mut self, b: std::sync::Arc<[u8]>, ext: &str, mime: &str) -> Res<String> {
        let (list, had, all) = (listing(&self.pkg), sections(&self.pkg).0, self.pkg.list());
        let name = (1..).map(|n| format!("image{n}")).find(|n| !had.contains_key(n) && !all.iter().any(|p| p.strip_prefix("BinData/").is_some_and(|p| p.split('.').next() == Some(n)))).unwrap();
        let t = self.pkg.text(&list).ok_or(ODD)?;
        let m = places(&t, "manifest")?.into_iter().next().ok_or(ODD)?;
        let new = append(&t[m.a..m.b], "item", &format!("id=\"{name}\" href=\"BinData/{name}.{ext}\" media-type=\"{mime}\" isEmbeded=\"1\""))?;
        self.pkg.parts.insert(list, [&t[..m.a], &new, &t[m.b..]].concat());
        self.pkg.blobs.insert(format!("BinData/{name}.{ext}"), b);
        Ok(name)
    }
    /// 글자처럼 놓을 그림. `size`로 보이고 원래는 `full`만 하다.
    fn drawing(&mut self, sec: u32, (b, ext, mime): (Vec<u8>, &str, &str), [w, h]: [f64; 2], [full, high]: [f64; 2], pre: &str) -> Res<Node> {
        let name = self.store(b.into(), ext, mime)?;
        // 그림의 꼭짓점과 셈은 다른 이름 공간에 있다. 문서가 알리지 않았으면 그림에 적는다.
        let text = self.text(sec);
        let core = tag(text, text.find("sec ").and_then(|i| text[..i].rfind('<')).ok_or(ODD)?).and_then(|r| crate::parts::names(r.attrs).into_iter().find(|n| n.1.ends_with("/core") && !n.0.is_empty()));
        let (hc, ns) = core.map_or(("hc".into(), " xmlns:hc=\"http://www.hancom.co.kr/hwpml/2011/core\"".into()), |n| (n.0, String::new()));
        let (id, one) = (some_id(), "e1=\"1\" e2=\"0\" e3=\"0\" e4=\"0\" e5=\"1\" e6=\"0\"");
        let four = |n: &str| format!("<{pre}{n} left=\"0\" right=\"0\" top=\"0\" bottom=\"0\"/>");
        Ok(node(&format!(
            "<{pre}pic{ns} id=\"{id}\" zOrder=\"0\" numberingType=\"PICTURE\" textWrap=\"TOP_AND_BOTTOM\" textFlow=\"BOTH_SIDES\" lock=\"0\" dropcapstyle=\"None\" href=\"\" groupLevel=\"0\" instid=\"{}\" reverse=\"0\"><{pre}offset x=\"0\" y=\"0\"/><{pre}orgSz width=\"{w}\" height=\"{h}\"/><{pre}curSz width=\"{w}\" height=\"{h}\"/><{pre}flip horizontal=\"0\" vertical=\"0\"/><{pre}rotationInfo angle=\"0\" centerX=\"{}\" centerY=\"{}\" rotateimage=\"1\"/><{pre}renderingInfo><{hc}:transMatrix {one}/><{hc}:scaMatrix {one}/><{hc}:rotMatrix {one}/></{pre}renderingInfo><{pre}imgRect><{hc}:pt0 x=\"0\" y=\"0\"/><{hc}:pt1 x=\"{w}\" y=\"0\"/><{hc}:pt2 x=\"{w}\" y=\"{h}\"/><{hc}:pt3 x=\"0\" y=\"{h}\"/></{pre}imgRect><{pre}imgClip left=\"0\" right=\"{full}\" top=\"0\" bottom=\"{high}\"/>{}<{pre}imgDim dimwidth=\"{full}\" dimheight=\"{high}\"/><{hc}:img binaryItemIDRef=\"{name}\" bright=\"0\" contrast=\"0\" effect=\"REAL_PIC\" alpha=\"0\"/><{pre}effects/><{pre}sz width=\"{w}\" widthRelTo=\"ABSOLUTE\" height=\"{h}\" heightRelTo=\"ABSOLUTE\" protect=\"0\"/><{pre}pos treatAsChar=\"1\" affectLSpacing=\"0\" flowWithText=\"1\" allowOverlap=\"0\" holdAnchorAndSO=\"0\" vertRelTo=\"PARA\" horzRelTo=\"PARA\" vertAlign=\"TOP\" horzAlign=\"LEFT\" vertOffset=\"0\" horzOffset=\"0\"/>{}<{pre}shapeComment/></{pre}pic>",
            id / 2, (w / 2.0).round(), (h / 2.0).round(), four("inMargin"), four("outMargin"))))
    }

    /// `p`를 `off`에서 나누고 사이에 줄을 넣는다. (문단들, 마지막 줄의 끝)
    fn lines(&mut self, p: Para, off: u32, more: &[(bool, String)], no: u32, like: &Value) -> Res<(Vec<Node>, Pos)> {
        let (mut out, mut rest, mut at) = (vec![], p, off);
        for (page, t) in more {
            let (a, mut b) = self.divide(rest, at)?;
            at = t.chars().count() as u32;
            self.put(&mut b, 0, t, true, like)?;
            if *page { b.open = with_attr(&b.open, "pageBreak", "1") }
            out.push(a.node());
            rest = b;
        }
        let no = no + out.iter().map(paras_in).sum::<u32>();
        out.push(rest.node());
        Ok((out, (no, at)))
    }

    /// 문단을 둘로 나눈다. 끝에서 나누면 다음 문단은 스타일이 정한 것을 따른다.
    fn divide(&mut self, mut p: Para, off: u32) -> Res<(Para, Para)> {
        let mut b = p.sever(off);
        if p.size() > 0 && b.size() == 0 {
            let (own, head) = (p.style(), self.head()?);
            let next = head.style(&own).and_then(|s| s.a("nextStyleIDRef")).filter(|n| *n != own);
            if let Some(s) = next.and_then(|n| head.style(&n)) { b.wear(&s) }
        }
        Ok((p, b))
    }

    fn head(&mut self) -> Res<&mut Head> {
        if self.head.is_none() {
            self.head = Some(Head::new(&self.pkg.text(HEADER).ok_or(ODD)?, doubled(&self.pkg))?);
        }
        self.head.as_mut().ok_or(ODD.into())
    }

    /// 고른 문단마다 `f`를 부른다: (문단, 고른 곳의 처음, 끝). 사이에 낀 표의 칸도 든다.
    fn each(&mut self, at: [Pos; 2], f: &mut dyn FnMut(&mut Hwpx, &mut Para, u32, u32) -> Res<()>) -> Res<()> {
        fn go(me: &mut Hwpx, n: &mut Node, id: &mut u32, at: [Pos; 2], f: &mut dyn FnMut(&mut Hwpx, &mut Para, u32, u32) -> Res<()>) -> Res<()> {
            // 머리말이나 각주는 화면에서 고른 것이 아니다.
            if matches!(n.name(), "ctrl" | "secPr") {
                let end = *id + paras_in(n);
                // 고르고 있는 머리말이면 그 안을 고친다.
                if !(*id..end).contains(&at[0].0) || !(*id..end).contains(&at[1].0) {
                    *id = end;
                    return Ok(());
                }
            }
            let own = (n.name() == "p").then(|| { *id += 1; *id - 1 });
            for k in &mut n.kids { go(me, k, id, at, f)? }
            if let Some(i) = own.filter(|i| (at[0].0..=at[1].0).contains(i) && me.only.as_ref().is_none_or(|o| o.contains(i))) {
                let mut p = Para::new(std::mem::take(n));
                let done = f(me, &mut p, if i == at[0].0 { at[0].1 } else { 0 }, if i == at[1].0 { at[1].1 } else { u32::MAX });
                *n = p.node();
                done?;
            }
            Ok(())
        }
        for s in at[0].0 >> SEC..=at[1].0 >> SEC {
            let l = self.list(s);
            // 겉의 문단: 다음 것이 시작하기 전까지가 그 안에 든 문단이다.
            let tops: Vec<u32> = (0..l.len() as u32).filter(|i| l[*i as usize].inside.is_none()).collect();
            let ends = tops.iter().skip(1).copied().chain([l.len() as u32]);
            let hit: Vec<u32> = tops.iter().copied().zip(ends).filter(|(a, b)| s << SEC | *a <= at[1].0 && at[0].0 < s << SEC | *b).map(|t| t.0).collect();
            // 번호 매기기는 앞 문단을 따르므로 앞에서부터 고치고, 밀린 만큼 뒤로 간다.
            let mut moved = 0;
            for i in hit {
                let Place { a, b, .. } = self.place(s << SEC | i)?;
                let (a, b) = ((a as isize + moved) as usize, (b as isize + moved) as usize);
                let mut n = tree(&self.text(s)[a..b])?.pop().ok_or(ODD)?;
                go(self, &mut n, &mut (s << SEC | i), at, f)?;
                let was = self.text(s).len();
                self.swap(s, a, b, vec![n]);
                moved += self.text(s).len() as isize - was as isize;
            }
        }
        Ok(())
    }
}

/// 개체와 필드에 붙일, 겹치지 않을 번호
fn some_id() -> u32 {
    1_000_000_000 + std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_nanos())
}

fn paras_in(n: &Node) -> u32 {
    (n.name() == "p") as u32 + n.kids.iter().map(paras_in).sum::<u32>()
}

// ───────────── 문단 ─────────────

/// 글자까지 펼친 문단의 조각 하나: 글자, 글 속의 표시, 표 같은 개체
#[derive(Clone, Debug)]
struct Bit {
    /// `Para::runs`와 `Para::ts`에서의 번호. 번호가 같고 붙어 있는 것끼리 한 요소가 된다.
    run: usize,
    t: Option<usize>,
    node: Node,
    size: u32,
}

impl Bit {
    /// 빈 `run`이 사라지지 않게 두는 자리
    fn blank(&self) -> bool { self.node.open.is_empty() }
    /// `ctrl`에 든 것
    fn ctrl(&self, name: &str) -> Option<&Node> { Some(&self.node).filter(|n| self.t.is_none() && n.name() == "ctrl").and_then(|n| n.c(name)) }
}

#[derive(Clone, Default, Debug)]
struct Para {
    open: String,
    end: String,
    runs: Vec<Node>,
    ts: Vec<Node>,
    bits: Vec<Bit>,
    /// `run`이 아닌 것
    rest: Vec<Node>,
}

impl Para {
    fn new(mut n: Node) -> Para {
        n.hold();
        let mut p = Para { open: n.open, end: n.end, ..Para::default() };
        for mut r in std::mem::take(&mut n.kids) {
            if r.name() != "run" {
                if r.name() != "linesegarray" { p.rest.push(r) }
                continue;
            }
            let (run, kids) = (p.runs.len(), std::mem::take(r.hold()));
            p.runs.push(r);
            if kids.is_empty() { p.bits.push(Bit { run, t: None, node: Node::default(), size: 0 }) }
            for mut k in kids {
                if k.name() != "t" {
                    let size = takes(k.name(), k.kids.iter().map(Node::name)) as u32;
                    p.bits.push(Bit { run, t: None, node: k, size });
                    continue;
                }
                let (t, kids) = (Some(p.ts.len()), std::mem::take(k.hold()));
                p.ts.push(k);
                if kids.is_empty() { p.bits.push(Bit { run, t, node: Node::default(), size: 0 }) }
                for m in kids {
                    if m.open.starts_with('<') {
                        let size = wide(m.name()) as u32;
                        p.bits.push(Bit { run, t, node: m, size });
                    } else {
                        // 편집기가 넣은 줄바꿈은 글이 아니다.
                        p.bits.extend(letters(&m.open).into_iter().filter(|l| !matches!(plain(l).as_str(), "\n" | "\r")).map(|l| Bit { run, t, node: Node { open: l.into(), ..Node::default() }, size: 1 }));
                    }
                }
            }
        }
        if p.runs.is_empty() {
            let pre = p.pre();
            p.runs.push(Node { open: format!("<{pre}run charPrIDRef=\"0\">"), kids: vec![], end: format!("</{pre}run>") });
        }
        p.settle(None);
        p
    }
    /// 모양이 같은 빈 문단
    fn bare(&self, look: &str) -> Para {
        let mut p = Para { open: self.open.clone(), end: self.end.clone(), ..Para::default() };
        p.fresh();
        let r = self.runs.first().cloned().unwrap_or_default();
        p.runs.push(Node { open: with_attr(&r.open, "charPrIDRef", look), ..r });
        p.settle(None);
        p
    }
    /// 새로 생긴 문단은 쪽을 나누지 않고, 번호가 겹치지 않는다.
    fn fresh(&mut self) {
        for k in ["pageBreak", "columnBreak", "id"] {
            if self.a(k).is_some_and(|v| v != "0") { self.open = with_attr(&self.open, k, "0") }
        }
    }
    fn node(self) -> Node {
        let mut n = Node { open: self.open, kids: vec![], end: self.end };
        let (mut run, mut t): (Option<usize>, _) = (None, None);
        for b in self.bits {
            // 서식을 바꿔 나눴던 글이 다시 같아지면 합친다.
            let same = run.is_some_and(|r| r == b.run || t.is_some() && t == b.t && self.runs[r].open == self.runs[b.run].open);
            if !same {
                n.kids.push(self.runs[b.run].clone());
                (run, t) = (Some(b.run), None);
            }
            let r = n.kids.last_mut().unwrap();
            if t != b.t {
                if let Some(i) = b.t { r.kids.push(self.ts[i].clone()) }
                t = b.t;
            }
            if b.blank() { continue }
            if b.t.is_some() { r.kids.last_mut().unwrap().kids.push(b.node) } else { r.kids.push(b.node) }
        }
        n.kids.extend(self.rest);
        n
    }
    fn pre(&self) -> String { Node { open: self.open.clone(), ..Node::default() }.pre() }
    fn a(&self, name: &str) -> Option<String> { Node { open: self.open.clone(), ..Node::default() }.a(name) }
    fn style(&self) -> String { self.a("styleIDRef").unwrap_or_default() }
    fn size(&self) -> u32 { self.bits.iter().map(|b| b.size).sum() }
    /// 조각이 따르는 글자 모양
    fn look(&self, i: usize) -> String { self.runs[self.bits[i].run].a("charPrIDRef").unwrap_or("0".into()) }
    /// `run`과 같고 글자 모양만 다른 것
    fn run(&mut self, like: usize, look: &str) -> usize {
        let old = &self.runs[like];
        self.runs.push(Node { open: with_attr(&old.open, "charPrIDRef", look), ..old.clone() });
        self.runs.len() - 1
    }
    fn t(&mut self) -> usize {
        let pre = self.pre();
        self.ts.push(Node { open: format!("<{pre}t>"), kids: vec![], end: format!("</{pre}t>") });
        self.ts.len() - 1
    }
    /// 빈 문단에는 다음에 쓸 글의 서식을 아는 빈 `run`을 둔다.
    fn settle(&mut self, run: Option<usize>) {
        let run = run.or(self.bits.last().map(|b| b.run)).unwrap_or(0);
        if self.size() == 0 && !self.bits.iter().any(Bit::blank) { self.bits.push(Bit { run, t: None, node: Node::default(), size: 0 }) }
    }

    /// 자리 `off`에 글을 넣을 곳과, 서식을 따를 조각
    fn spot(&self, off: u32, right: bool) -> (usize, Option<usize>) {
        let (mut n, mut left, mut after) = (0, None, None);
        for (i, b) in self.bits.iter().enumerate().filter(|b| b.1.size > 0) {
            if n < off { left = Some(i) } else if after.is_none() { after = Some(i) }
            n += b.size;
        }
        let (left, after) = (left.map(|i| (i + 1, Some(i))), after.map(|i| (i, Some(i))));
        let last = self.bits.iter().rposition(Bit::blank).or(self.bits.len().checked_sub(1));
        (if right { after.or(left) } else { left.or(after) }).unwrap_or((self.bits.len(), last))
    }

    fn put(&mut self, off: u32, text: &str, right: bool, look: Option<String>) {
        let pre = self.pre();
        let (at, home) = self.spot(off, right);
        let (run, t) = home.map_or((0, None), |i| (self.bits[i].run, self.bits[i].t));
        let (run, t) = match look { Some(l) => (self.run(run, &l), None), None => (run, t) };
        let t = Some(t.unwrap_or_else(|| self.t()));
        let new: Vec<Bit> = text.chars().map(|c| Bit { run, t, size: 1, node: match c {
            '\t' => node(&format!("<{pre}tab width=\"4000\" leader=\"0\" type=\"1\"/>")),
            '\u{b}' => node(&format!("<{pre}lineBreak/>")),
            c => Node { open: esc(c.encode_utf8(&mut [0; 4])), ..Node::default() },
        } }).collect();
        self.bits.splice(at..at, new);
        self.bits.retain(|b| !b.blank());
    }

    /// 형광펜으로 `a..b`를 칠하거나, 색이 없으면 지운다.
    fn pen(&mut self, a: u32, b: u32, name: &str) {
        let pre = self.pre();
        let mut n = 0;
        let (mut from, mut to) = (None, 0);
        for (i, k) in self.bits.iter().enumerate().filter(|b| b.1.size > 0) {
            if n >= a && n < b { from = from.or(Some(i)); to = i + 1 }
            n += k.size;
        }
        let Some(from) = from else { return };
        let open = |l: &[Bit]| l.iter().rfind(|b| b.node.name().starts_with("markpen")).filter(|b| b.node.name() == "markpenBegin").map(|b| b.node.clone());
        let (was, next) = (open(&self.bits[..from]), open(&self.bits[..to]));
        let shut = node(&format!("<{pre}markpenEnd/>"));
        let (first, last) = [from, to - 1].map(|i| (self.bits[i].run, self.bits[i].t)).into();
        let mut mid: Vec<Bit> = self.bits.drain(from..to).filter(|b| !b.node.name().starts_with("markpen")).collect();
        let mut mark = |(run, t): (usize, Option<usize>), node: Node| Bit { run, t: Some(t.unwrap_or_else(|| self.t())), node, size: 0 };
        let mut new: Vec<Bit> = was.map(|_| mark(first, shut.clone())).into_iter().collect();
        let color = if name.starts_with('#') { Some(name) } else { crate::docx::mark(name) };
        new.extend(color.map(|c| mark(first, node(&format!("<{pre}markpenBegin color=\"{}\"/>", c.to_uppercase())))));
        new.append(&mut mid);
        new.extend(color.map(|_| mark(last, shut)));
        new.extend(next.map(|n| mark(last, n)));
        self.bits.splice(from..from, new);
        self.tidy();
    }
    /// 아무것도 칠하지 않는 형광펜을 없앤다.
    fn tidy(&mut self) {
        while let Some(i) = self.bits.windows(2).position(|w| w[0].node.name() == "markpenBegin" && w[1].node.name() == "markpenEnd") { self.bits.drain(i..i + 2); }
    }

    /// 짝이 맞는 필드: (시작, 끝, 메모인지)
    fn fields(&self) -> Vec<(usize, usize, bool)> {
        let (mut open, mut o): (Vec<(usize, bool, Option<String>)>, _) = (vec![], vec![]);
        for (i, b) in self.bits.iter().enumerate() {
            if let Some(f) = b.ctrl("fieldBegin") { open.push((i, f.a("type").as_deref() == Some("MEMO"), f.a("id"))) }
            let Some(f) = b.ctrl("fieldEnd") else { continue };
            // 메모는 여러 문단에 걸치므로 앞 문단에서 시작한 것의 끝일 수 있다.
            let of = f.a("beginIDRef");
            let k = match &of { Some(id) => open.iter().rposition(|k| k.2.as_ref() == Some(id)), None => open.len().checked_sub(1) };
            if let Some(k) = k { let (a, memo, _) = open.remove(k); o.push((a, i, memo)) }
        }
        o
    }

    /// 자리 `a..b`를 지운다. 필드는 그 안의 글이 다 지워질 때만 함께 지운다. `a`보다 앞에서 지운 자리 수를 돌려준다.
    fn cut(&mut self, a: u32, b: u32) -> u32 {
        if a >= b { return 0 }
        let at: Vec<u32> = self.bits.iter().scan(0, |n, b| { *n += b.size; Some(*n - b.size) }).collect();
        let hit = |i: usize| self.bits[i].size > 0 && a <= at[i] && at[i] < b;
        let bone = |i: usize| self.bits[i].ctrl("fieldBegin").or(self.bits[i].ctrl("fieldEnd")).is_some();
        let mut gone: Vec<bool> = (0..self.bits.len()).map(|i| hit(i) && !bone(i)).collect();
        for (x, y, memo) in self.fields() {
            let inner = (x + 1..y).filter(|i| self.bits[*i].size > 0 && !bone(*i)).collect::<Vec<_>>();
            if memo && hit(x) || !inner.is_empty() && inner.iter().all(|i| gone[*i]) || inner.is_empty() && (hit(x) || hit(y)) { (gone[x], gone[y]) = (true, true) }
        }
        let lost = (0..self.bits.len()).filter(|i| gone[*i] && at[*i] < a).count() as u32;
        let run = gone.iter().position(|g| *g).map(|i| self.bits[i].run);
        let mut g = gone.iter();
        self.bits.retain(|_| !g.next().unwrap());
        self.tidy();
        self.settle(run);
        lost
    }

    /// 자리 `off` 뒤의 것을 새 문단으로 떼어 낸다. 구역 설정처럼 자리가 없는 것은 앞에 남는다. 걸쳐 있는 필드와 형광펜은 양쪽에 남기고, 메모는 두 문단에 걸친다.
    fn sever(&mut self, off: u32) -> Para {
        let mut n = 0;
        let mut cut = self.bits.iter().position(|b| { n += b.size; b.size > 0 && n > off }).unwrap_or(self.bits.len());
        // 필드의 처음이나 끝에서 나누면 빈 필드를 만들지 않는다.
        while self.bits.get(cut).is_some_and(|b| b.ctrl("fieldEnd").is_some()) { cut += 1 }
        while let Some(i) = self.bits[..cut].iter().rposition(|b| b.size > 0).filter(|i| self.bits[*i].ctrl("fieldBegin").is_some()) { cut = i }
        let whole = self.fields();
        let mut b = Para { open: self.open.clone(), end: self.end.clone(), runs: self.runs.clone(), ts: self.ts.clone(), bits: self.bits.split_off(cut), rest: vec![] };
        b.fresh();
        // 안쪽 필드부터 닫고 바깥쪽부터 다시 연다.
        for (k, (x, y, _)) in whole.into_iter().filter(|f| !f.2 && f.0 < cut && cut <= f.1).enumerate() {
            let (mut again, id, i) = (self.bits[x].clone(), some_id().to_string(), y - cut + k);
            self.bits.push(b.bits[i].clone());
            if let Some(f) = again.node.c_mut("fieldBegin") { f.open = with_attr(&f.open, "id", &id) }
            if let Some(f) = b.bits[i].node.c_mut("fieldEnd").filter(|f| f.a("beginIDRef").is_some()) { f.open = with_attr(&f.open, "beginIDRef", &id) }
            b.bits.insert(0, again);
        }
        // 글 속의 표시: 형광펜과 바뀐 글
        let mut open: Vec<Bit> = vec![];
        for k in self.bits.iter().filter(|b| b.t.is_some()) {
            let name = k.node.name();
            if name.ends_with("Begin") { open.push(k.clone()) } else if name.ends_with("End") { open.pop(); }
        }
        for k in open {
            let mut shut = k.clone();
            shut.node.open = if k.node.name() == "markpenBegin" { format!("<{}markpenEnd/>", k.node.pre()) } else { k.node.open.replacen("Begin", "End", 1) };
            self.bits.push(shut);
            b.bits.insert(0, k);
        }
        let last = self.bits.iter().rposition(|b| b.size > 0).or(self.bits.len().checked_sub(1)).map(|i| self.bits[i].run);
        let first = b.bits.first().map(|b| b.run);
        self.tidy();
        b.tidy();
        self.settle(first.or(last));
        b.settle(last.or(first));
        b
    }
    /// 뒤 문단을 붙인다. 앞이 비었으면 뒤 문단의 모양을 따른다.
    fn join(&mut self, b: Para) {
        if self.size() == 0 {
            for k in ["paraPrIDRef", "styleIDRef"] {
                if let Some(v) = b.a(k) { self.open = with_attr(&self.open, k, &v) }
            }
            self.bits.retain(|b| !b.blank());
        }
        let (r, t) = (self.runs.len(), self.ts.len());
        self.runs.extend(b.runs);
        self.ts.extend(b.ts);
        let some = self.size() > 0;
        self.bits.extend(b.bits.into_iter().filter(|b| !some || !b.blank()).map(|b| Bit { run: b.run + r, t: b.t.map(|i| i + t), ..b }));
        self.rest.extend(b.rest);
    }

    /// 스타일이 정한 문단 모양과 글자 모양을 따른다.
    fn wear(&mut self, style: &Node) {
        for (k, from) in [("paraPrIDRef", "paraPrIDRef"), ("styleIDRef", "id")] {
            if let Some(v) = style.a(from) { self.open = with_attr(&self.open, k, &v) }
        }
        if let Some(v) = style.a("charPrIDRef") {
            for r in &mut self.runs { r.open = with_attr(&r.open, "charPrIDRef", &v) }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
