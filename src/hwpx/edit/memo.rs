//! 한글 메모: 넣기, 고치기, 지우기. 메모는 글을 감싼 필드이고, 메모의 글은 필드의 시작에 들어 있다.

use super::*;
use crate::parts::{now, said, utc};
use crate::raw::attr;

const LOST: &str = "메모를 찾지 못했습니다.";
/// `%%me`. 한글은 필드의 종류마다 이 번호를 똑같이 적는다.
const KIND: u32 = u32::from_be_bytes(*b"%%me");

impl Hwpx {
    pub(super) fn memo(&mut self, at: [Pos; 2], ask: &Value) -> Res<[Pos; 2]> {
        let id = ask["id"].as_str().unwrap_or("");
        match ask["do"].as_str() {
            Some("add") => self.pin(at, &said(&ask["text"])?),
            Some("edit") => self.reword(at, id, &said(&ask["text"])?),
            Some("del") => self.unpin(at, id),
            Some("reply" | "done") => Err("한글 메모에는 답글과 해결 표시가 없습니다.".into()),
            _ => Err("알 수 없는 고치기입니다.".into()),
        }
    }

    /// 메모에 매길 다음 번호. 번호가 같거나 0이면 한글이 다시 저장할 때 메모의 끝을 버린다.
    fn next_no(&self) -> u32 {
        let max = |t: String| t.match_indices("\"MEMO\"").filter_map(|(i, _)| {
            let a = t[..i].rfind('<')?;
            let z = attr(tag(&t, a)?.attrs, "zorder").and_then(|z| z.parse::<u32>().ok());
            let own = &t[a..t[a..].find("subList").map_or(t.len(), |e| a + e)];
            z.max(own.split_once("name=\"Number\">").and_then(|n| n.1.split('<').next()?.trim().parse().ok()))
        }).filter(|n| *n < 1 << 30).max();
        self.parts.iter().filter_map(|p| max(self.pkg.text(p)?)).max().unwrap_or(0) + 1
    }
    /// 메모의 글이 될 문단들
    fn slips(&self, text: &str, pre: &str) -> String {
        let head = self.pkg.text(HEADER).and_then(|t| parse_xml(&t).ok()).unwrap_or_default();
        let style = head.find("styles").and_then(|l| l.cs("style").find(|s| s.a("engName") == Some("Memo") || s.a("name") == Some("메모")));
        let get = |k: &str| esc(style.and_then(|s| s.a(k)).unwrap_or("0"));
        text.split('\n').map(|t| {
            let mut p = Para::new(node(&format!("<{pre}p id=\"0\" paraPrIDRef=\"{}\" styleIDRef=\"{}\" pageBreak=\"0\" columnBreak=\"0\" merged=\"0\"><{pre}run charPrIDRef=\"{}\"/></{pre}p>", get("paraPrIDRef"), get("id"), get("charPrIDRef"))));
            p.put(0, t, false, None);
            let mut o = String::new();
            p.node().write(&mut o);
            o
        }).collect()
    }

    fn pin(&mut self, at: [Pos; 2], text: &str) -> Res<[Pos; 2]> {
        let [(p1, o1), (p2, o2)] = at;
        self.among(at)?;
        if p1 >> SEC != p2 >> SEC || self.place(p1)?.home != self.place(p2)?.home { return Err("메모는 이어진 글에만 넣을 수 있습니다. 표의 칸이나 구역은 하나씩 골라 주세요.".into()) }
        let mut p = self.para(p1)?;
        let (pre, no, id, secs) = (p.pre(), self.next_no(), some_id(), now());
        let t = (secs + 11_644_473_600) as u64 * 10_000_000;
        // 한글은 만든 때를 우리 시각으로 적고 Z를 붙인다. shortcut: 다른 시간대에서도 한국 시각으로 적는다. 명령에 든 때는 세계 시각이라 맞다.
        let begin = node(&format!(
            "<{pre}ctrl><{pre}fieldBegin id=\"{id}\" type=\"MEMO\" name=\"\" editable=\"1\" dirty=\"0\" zorder=\"{no}\" fieldid=\"{KIND}\"><{pre}parameters cnt=\"7\" name=\"\"><{pre}integerParam name=\"Prop\">0</{pre}integerParam><{pre}stringParam name=\"Command\">MEMO/65535/{no}/{}/{}//\\;;</{pre}stringParam><{pre}stringParam name=\"ID\">memo{no}</{pre}stringParam><{pre}integerParam name=\"Number\">{no}</{pre}integerParam><{pre}stringParam name=\"Author\"/><{pre}stringParam name=\"MemoShapeIDRef\">65535</{pre}stringParam><{pre}stringParam name=\"CreateDateTime\">{}</{pre}stringParam></{pre}parameters><{pre}subList id=\"\" textDirection=\"HORIZONTAL\" lineWrap=\"BREAK\" vertAlign=\"TOP\" linkListIDRef=\"0\" linkListNextIDRef=\"0\" textWidth=\"0\" textHeight=\"0\" hasTextRef=\"0\" hasNumRef=\"0\">{}</{pre}subList></{pre}fieldBegin></{pre}ctrl>",
            t as u32, t >> 32, utc(secs + 9 * 3600), self.slips(text, &pre)));
        let shut = node(&format!("<{pre}ctrl><{pre}fieldEnd beginIDRef=\"{id}\" fieldid=\"{KIND}\"/></{pre}ctrl>"));
        let more = paras_in(&begin);
        // 자리 `off`의 글 앞이나(시작) 뒤(끝)
        let spot = |p: &Para, off: u32, end: bool| {
            let mut n = 0;
            if end && off == 0 { return 0 }
            p.bits.iter().position(|b| { n += b.size; b.size > 0 && if end { n >= off } else { n > off } }).map_or(p.bits.len(), |i| i + end as usize)
        };
        // 다른 필드에 걸치면 그 필드를 통째로 감싼다.
        let whole = |p: &Para, mut a: usize, mut b: usize| {
            for (x, y, _) in p.fields().into_iter().chain(p.fields()) {
                let [one, two] = [a, b].map(|i| x < i && i <= y);
                if one && !two { a = x } else if two && !one { b = y + 1 }
            }
            (a, b)
        };
        let put = |p: &mut Para, i: usize, like: usize, node: Node| { let run = p.bits.get(like).or(p.bits.last()).map_or(0, |b| b.run); p.bits.insert(i, Bit { run, t: None, node, size: 1 }) };
        if p1 == p2 {
            let a = spot(&p, o1, false);
            let (a, b) = whole(&p, a, if o1 == o2 { a } else { spot(&p, o2, true).max(a) });
            put(&mut p, b, b.saturating_sub(1), shut);
            put(&mut p, a, a, begin);
        } else {
            let (mut q, at) = (self.para(p2)?, self.place(p2)?);
            let b = whole(&q, usize::MAX, spot(&q, o2, true)).1;
            put(&mut q, b, b.saturating_sub(1), shut);
            self.swap(p2 >> SEC, at.a, at.b, vec![q.node()]);
            let a = whole(&p, spot(&p, o1, false), usize::MAX).0;
            put(&mut p, a, a, begin);
        }
        let spot = self.place(p1)?;
        self.swap(p1 >> SEC, spot.a, spot.b, vec![p.node()]);
        Ok([(p1, o1 + 1), if p1 == p2 { (p1, o2 + 1) } else { (p2 + more, o2) }])
    }

    /// 메모가 든 구역과, 필드의 시작이 놓인 곳
    fn slot(&mut self, id: &str) -> Res<(u32, Place)> {
        if id.is_empty() { return Err(LOST.into()) }
        for s in 0..self.parts.len() {
            self.count(s)?;
            let t = self.text(s as u32);
            if !t.contains(&format!("\"{id}\"")) { continue }
            let hit = places(t, "fieldBegin")?.into_iter().find(|p| tag(t, p.a).is_some_and(|g| attr(g.attrs, "type") == Some("MEMO") && attr(g.attrs, "id") == Some(id)));
            if let Some(p) = hit { return Ok((s as u32, p)) }
        }
        Err(LOST.into())
    }
    /// 자리 `at`을 품은 가장 안쪽 문단
    fn host(&self, sec: u32, at: usize) -> Res<u32> {
        self.list(sec).iter().rposition(|p| p.a < at && at < p.b).map(|i| sec << SEC | i as u32).ok_or(ODD.into())
    }

    fn reword(&mut self, at: [Pos; 2], id: &str, text: &str) -> Res<[Pos; 2]> {
        let (sec, spot) = self.slot(id)?;
        let host = self.host(sec, spot.a)?;
        let mut f = tree(&self.text(sec)[spot.a..spot.b])?.pop().ok_or(ODD)?;
        let old = paras_in(&f);
        let pre = f.pre();
        let l = f.c_mut("subList").ok_or(LOST)?;
        let mut o = String::new();
        l.write(&mut o);
        if ["tbl", "pic", "rect", "equation", "container", "ole"].iter().any(|n| places(&o, n).is_ok_and(|l| !l.is_empty())) { return Err("그림이나 표가 든 메모는 고칠 수 없습니다.".into()) }
        // 처음 글의 모양을 그대로 쓴다.
        let like = l.c("p").map(|p| (p.open.clone(), p.c("run").map(|r| r.a("charPrIDRef").unwrap_or("0".into()))));
        let mut new = tree(&self.slips(text, &pre))?;
        if let Some((open, look)) = like {
            for (i, p) in new.iter_mut().enumerate() {
                p.open = if i == 0 || !open.contains(" id=") { open.clone() } else { with_attr(&open, "id", "0") };
                if let Some(k) = &look { for r in &mut p.kids { r.open = with_attr(&r.open, "charPrIDRef", k) } }
            }
        }
        l.hold().retain(|k| k.name() != "p");
        l.kids.extend(new);
        let by = paras_in(&f) as i32 - old as i32;
        self.swap(sec, spot.a, spot.b, vec![f]);
        self.count(sec as usize)?;
        Ok(at.map(|(p, o)| (if p >> SEC == sec && p > host { p.saturating_add_signed(by) } else { p }, o)))
    }

    fn unpin(&mut self, at: [Pos; 2], id: &str) -> Res<[Pos; 2]> {
        let (sec, first) = self.slot(id)?;
        let host = self.host(sec, first.a)?;
        self.loosen([(host, 0); 2])?;
        let begin = self.slot(id)?.1;
        let t = self.text(sec);
        let ends = places(t, "fieldEnd")?;
        let mine = |p: &Place| tag(t, p.a).and_then(|g| attr(g.attrs, "beginIDRef"));
        let end = ends.iter().find(|p| mine(p) == Some(id)).copied();
        if end.is_none() && ends.iter().any(|p| mine(p).is_none()) { return Err(ODD.into()) }
        let less = paras_in(tree(&t[begin.a..begin.b])?.first().ok_or(ODD)?);
        // 표시 하나만 든 것은 감싼 것까지 뺀다.
        let ctrls = places(t, "ctrl")?;
        let whole = |p: Place| ctrls.iter().find(|c| c.a == p.home && tag(t, c.a).is_some_and(|g| g.end == p.a) && t[p.b..c.b].starts_with("</")).map_or((p.a, p.b), |c| (c.a, c.b));
        let mut gone: Vec<(usize, usize, u32)> = vec![];
        for p in [Some(begin), end].into_iter().flatten() { let (a, b) = whole(p); gone.push((a, b, self.host(sec, p.a)?)) }
        let mut out = at;
        for (o, (no, off)) in out.iter_mut().zip(at) {
            if no >> SEC != sec { continue }
            for (k, _) in gone.iter().enumerate().filter(|g| g.1.2 == no) {
                let (mut n, name, key) = (0, ["fieldBegin", "fieldEnd"][k], ["id", "beginIDRef"][k]);
                let seat = self.para(no)?.bits.iter().find_map(|b| { n += b.size; b.ctrl(name).filter(|f| f.a(key).as_deref() == Some(id)).map(|_| n - b.size) });
                if seat.is_some_and(|s| s < off) { o.1 -= 1 }
            }
            if no > host { o.0 -= less }
        }
        let part = self.parts[sec as usize].clone();
        let t = self.pkg.parts.get_mut(&part).ok_or(ODD)?;
        gone.sort_unstable();
        for (a, b, _) in gone.into_iter().rev() { t.replace_range(a..b, "") }
        self.count(sec as usize)?;
        Ok(out)
    }
}
