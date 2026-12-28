//! 슬라이드의 표: 행과 열을 넣고 빼기. 칸은 합쳐서 가려진 것까지 모두 적혀 있어 빠짐없는 격자다.

use super::*;

/// 걸친 수를 적는 속성과 이어지는 칸이라는 속성
type Names = (&'static str, &'static str);
const DOWN: Names = ("rowSpan", "vMerge");
const ALONG: Names = ("gridSpan", "hMerge");

fn on(c: &Node, name: &str) -> bool {
    is_true(c.a(name).as_deref())
}
fn span(c: &Node, name: &str) -> usize {
    c.a(name).and_then(|v| v.parse().ok()).unwrap_or(1).max(1)
}
fn spanned(c: &mut Node, name: &str, n: usize) {
    c.open = if n > 1 { with_attr(&c.open, name, &n.to_string()) } else { without_attr(&c.open, name) };
}

/// 같은 모양의 빈 칸
fn blank(c: &Node) -> Node {
    let mut c = c.clone();
    if let Some(b) = c.c_mut("txBody") {
        let mut first = true;
        b.kids.retain(|k| k.name() != "p" || std::mem::take(&mut first));
        if let Some(p) = b.c_mut("p") {
            cut(p, 0, u32::MAX);
        }
    }
    c
}

/// 줄들의 `k`번째 앞에 `like`번째 줄을 닮은 빈 줄을 넣는다.
fn add(g: &mut Vec<Vec<Node>>, k: usize, like: usize, (wide, tied): Names) {
    let mut new: Vec<Node> = g[like].iter().map(blank).collect();
    for (c, n) in new.iter_mut().enumerate() {
        // 합친 칸의 가운데에 넣으면 그 칸이 늘어난다.
        if g.get(k).is_some_and(|r| r.get(c).is_some_and(|x| on(x, tied))) {
            *n = blank(&g[k][c]);
            if let Some(top) = (0..k).rev().find(|r| !on(&g[*r][c], tied)) {
                let s = span(&g[top][c], wide);
                spanned(&mut g[top][c], wide, s + 1);
            }
        } else {
            n.open = without_attr(&without_attr(&n.open, wide), tied);
        }
    }
    g.insert(k, new);
}

fn del(g: &mut Vec<Vec<Node>>, k: usize, (wide, tied): Names) {
    for c in 0..g[k].len() {
        let s = span(&g[k][c], wide);
        if on(&g[k][c], tied) {
            if let Some(top) = (0..k).rev().find(|r| !on(&g[*r][c], tied)) {
                let s = span(&g[top][c], wide);
                spanned(&mut g[top][c], wide, s - 1);
            }
        } else if s > 1 && g.get(k + 1).is_some_and(|r| c < r.len()) {
            // 합친 칸의 첫 줄을 빼면 다음 줄이 그 칸을 이어받는다.
            let mut head = g[k][c].clone();
            spanned(&mut head, wide, s - 1);
            g[k + 1][c] = head;
        }
    }
    g.remove(k);
}

fn turned(g: Vec<Vec<Node>>) -> Vec<Vec<Node>> {
    let n = g.first().map_or(0, Vec::len);
    let mut o: Vec<Vec<Node>> = (0..n).map(|_| vec![]).collect();
    for r in g {
        for (c, n) in r.into_iter().enumerate() {
            o[c].push(n);
        }
    }
    o
}

fn emu(n: &Node, a: &str) -> i64 {
    n.a(a).and_then(|v| v.parse().ok()).unwrap_or(0)
}

impl Text {
    /// 커서가 있는 표를 고치고 커서가 갈 자리를 돌려준다.
    pub(super) fn table(&mut self, at: Pos, what: &str) -> Res<Pos> {
        let here = self.list[at.0].a;
        let holds = |p: &&Place| p.a < here && here < p.b;
        let frame = places(&self.t, "graphicFrame")?.into_iter().rfind(|p| holds(&p)).ok_or("표 안에 커서를 두고 다시 해 주세요.")?;
        let first = self.list.iter().filter(|p| p.a < frame.a).count();
        if what == "del" {
            self.t.replace_range(frame.a..frame.b, "");
            // 표에 있던 것 다음의 문단. 없으면 부르는 쪽이 알아챈다.
            return Ok((usize::MAX, 0));
        }
        let mut f = tree(&self.t[frame.a..frame.b])?.pop().ok_or(ODD)?;
        let old = [f.c("xfrm").and_then(|x| x.c("ext")).cloned()];
        let t = f.c_mut("graphic").and_then(|g| g.c_mut("graphicData")).and_then(|d| d.c_mut("tbl")).ok_or("표 안에 커서를 두고 다시 해 주세요.")?;
        // 커서가 있는 칸: 앞에 있는 칸의 문단을 세어 찾는다.
        let paras = |n: &Node| { let mut o = String::new(); n.write(&mut o); places(&o, "p").map_or(0, |l| l.len()) };
        let (mut left, mut spot) = (at.0 - first, None);
        for (r, tr) in t.kids.iter().filter(|k| k.name() == "tr").enumerate() {
            for (c, tc) in tr.kids.iter().filter(|k| k.name() == "tc").enumerate() {
                let n = paras(tc);
                if spot.is_none() && left < n { spot = Some((r, c)) }
                left = left.saturating_sub(if spot.is_none() { n } else { 0 });
            }
        }
        let (r, c) = spot.ok_or(ODD)?;
        // 줄마다 칸이 아닌 것(extLst)과 칸을 나누어 든다.
        let (mut lines, mut g): (Vec<Node>, Vec<Vec<Node>>) = (vec![], vec![]);
        let from = t.kids.iter().position(|k| k.name() == "tr").ok_or(ODD)?;
        for mut tr in t.kids.extract_if(.., |k| k.name() == "tr") {
            g.push(tr.kids.extract_if(.., |k| k.name() == "tc").collect());
            lines.push(tr);
        }
        let wide = g[0].len();
        if g.iter().any(|r| r.len() != wide) || t.c("tblGrid").is_none_or(|g| g.kids.iter().filter(|k| k.name() == "gridCol").count() != wide) {
            return Err("칸의 수가 맞지 않는 표라 고칠 수 없습니다.".into());
        }
        let (rs, cs) = (span(&g[r][c], DOWN.0), span(&g[r][c], ALONG.0));
        let (mut nr, mut nc, mut grow) = (r, c, [0, 0]);
        match what {
            "row-above" | "row-below" => {
                let k = if what == "row-above" { r } else { r + rs };
                let like = if what == "row-above" { r } else { r + rs - 1 };
                let mut line = lines[like].clone();
                fresh(&mut line);
                add(&mut g, k, like, DOWN);
                grow[1] = emu(&line, "h");
                lines.insert(k, line);
                nr = k;
            }
            "row-del" if g.len() > 1 => {
                grow[1] = -emu(&lines[r], "h");
                del(&mut g, r, DOWN);
                lines.remove(r);
                nr = r.min(g.len() - 1);
            }
            "col-left" | "col-right" | "col-del" => {
                let cols = &mut t.c_mut("tblGrid").ok_or(ODD)?.kids;
                let spots: Vec<usize> = cols.iter().enumerate().filter(|k| k.1.name() == "gridCol").map(|k| k.0).collect();
                let mut k = turned(g);
                if what == "col-del" {
                    if wide == 1 { return Err("마지막 열은 지울 수 없습니다. 표를 지워 주세요.".into()) }
                    grow[0] = -emu(&cols[spots[c]], "w");
                    del(&mut k, c, ALONG);
                    cols.remove(spots[c]);
                    nc = c.min(wide - 2);
                } else {
                    let (to, like) = if what == "col-left" { (c, c) } else { (c + cs, c + cs - 1) };
                    let mut new = cols[spots[like]].clone();
                    fresh(&mut new);
                    grow[0] = emu(&new, "w");
                    add(&mut k, to, like, ALONG);
                    cols.insert(spots.get(to).copied().unwrap_or(spots[wide - 1] + 1), new);
                    nc = to;
                }
                g = turned(k);
            }
            "row-del" => return Err("마지막 행은 지울 수 없습니다. 표를 지워 주세요.".into()),
            _ => return Err("알 수 없는 고치기입니다.".into()),
        }
        let before: usize = g.iter().enumerate().flat_map(|(i, r)| r.iter().enumerate().map(move |(j, n)| (i, j, n))).take_while(|k| (k.0, k.1) < (nr, nc)).map(|k| paras(k.2)).sum();
        for (tr, tcs) in lines.iter_mut().zip(g) {
            tr.hold().splice(0..0, tcs);
        }
        t.kids.splice(from..from, lines);
        if let Some(e) = f.c_mut("xfrm").and_then(|x| x.c_mut("ext")) {
            for (n, d) in ["cx", "cy"].iter().zip(grow) {
                e.open = with_attr(&e.open, n, &(emu(old[0].as_ref().unwrap(), n) + d).max(0).to_string());
            }
        }
        self.swap(frame.a, frame.b, &[f]);
        Ok((first + before, 0))
    }
}

/// 새 행과 열이 있던 것과 같은 번호를 갖지 않게 한다.
fn fresh(n: &mut Node) {
    n.kids.retain(|k| k.name() != "extLst");
}
