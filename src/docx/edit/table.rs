//! 표: 만들기, 행과 열을 넣고 빼기, 칸 합치기와 나누기, 배경색과 테두리

use super::*;

const TCPR: [&str; 15] = ["cnfStyle", "tcW", "gridSpan", "hMerge", "vMerge", "tcBorders", "shd", "noWrap", "tcMar", "textDirection", "tcFitText", "vAlign", "hideMark", "headers", "cellIns"];
const MOST: usize = 63;

/// 감싼 것까지 들어가 `name`을 찾는다. `unwrap_sdt`와 같은 차례다.
pub(super) fn under(n: &Node, name: &str) -> Vec<Vec<usize>> {
    fn go(n: &Node, name: &str, path: &mut Vec<usize>, o: &mut Vec<Vec<usize>>) {
        for (i, k) in n.kids.iter().enumerate() {
            path.push(i);
            if k.name() == name {
                o.push(path.clone());
            } else if k.name() == "sdt" {
                if let Some(j) = k.kids.iter().position(|c| c.name() == "sdtContent") {
                    path.push(j);
                    go(&k.kids[j], name, path, o);
                    path.pop();
                }
            } else if matches!(k.name(), "ins" | "customXml") {
                go(k, name, path, o);
            }
            path.pop();
        }
    }
    let mut o = vec![];
    go(n, name, &mut vec![], &mut o);
    o
}

fn number(n: Option<String>, d: usize) -> usize {
    n.and_then(|v| v.parse::<f64>().ok()).map_or(d, |v| v.max(0.0) as usize)
}

/// 한 줄의 칸들: (경로, 시작하는 열, 걸친 열 수)
pub(super) fn cells(row: &Node) -> Vec<(Vec<usize>, usize, usize)> {
    let mut g = number(row.c("trPr").and_then(|p| p.val("gridBefore")), 0).min(MOST);
    under(row, "tc").into_iter().map(|c| {
        let n = number(row.at(&c).c("tcPr").and_then(|p| p.val("gridSpan")), 1).clamp(1, MOST);
        g += n;
        (c, g - n, n)
    }).collect()
}

/// 안의 `left`번째 문단까지의 경로
pub(super) fn nth(n: &Node, mut left: usize) -> Option<Vec<usize>> {
    fn go(n: &Node, left: &mut usize, path: &mut Vec<usize>) -> bool {
        if n.name() == "p" {
            if *left == 0 { return true }
            *left -= 1;
        }
        for (i, k) in n.kids.iter().enumerate() {
            path.push(i);
            if go(k, left, path) { return true }
            path.pop();
        }
        false
    }
    let mut path = vec![];
    go(n, &mut left, &mut path).then_some(path)
}

/// 세로로 합친 칸에서 처음(Some(true))인지 이어지는 칸(Some(false))인지
pub(super) fn tied(c: &Node) -> Option<bool> {
    let m = c.c("tcPr")?.c("vMerge")?;
    Some(m.a("val").as_deref() == Some("restart"))
}

fn tcpr(c: &mut Node) -> &mut Node {
    let pre = c.pre();
    if c.c("tcPr").is_none() {
        c.hold().insert(0, node(&format!("<{pre}tcPr/>")));
    }
    c.c_mut("tcPr").unwrap()
}

/// 같은 모양의 빈 칸
fn blank(c: &Node) -> Node {
    let pre = c.pre();
    let like = c.kids.iter().find(|k| k.name() == "p");
    let mut p = Node { open: like.map_or(format!("<{pre}p>"), |p| strip_ids(&p.open)), kids: vec![], end: format!("</{pre}p>") };
    p.hold();
    if let Some(mut q) = like.and_then(|p| p.c("pPr")).cloned() {
        q.kids.retain(|k| !matches!(k.name(), "sectPr" | "pPrChange" | "pageBreakBefore"));
        // 빈 칸에 쓸 글은 있던 글의 서식을 따른다.
        if q.c("rPr").is_none() {
            if let Some(r) = like.and_then(|p| p.c("r")).and_then(|r| r.c("rPr")) { q.set(&look::PPR, "rPr", Some(r.clone())) }
        }
        p.kids.push(q);
    }
    let mut pr = c.c("tcPr").cloned();
    if let Some(q) = &mut pr {
        q.kids.retain(|k| !matches!(k.name(), "vMerge" | "hMerge" | "cellIns" | "cellDel" | "cellMerge" | "tcPrChange"));
    }
    Node { open: c.open.clone(), kids: pr.into_iter().chain([p]).collect(), end: c.end.clone() }
}

impl Word {
    /// 문단 `i`를 품은 가장 안쪽 표: (자리, 표, 표에서 그 문단까지의 경로)
    pub(super) fn table_of(&self, i: usize) -> Res<Option<(Place, Node, Vec<usize>)>> {
        let t = self.text();
        let at = self.paras()[i];
        let Some(p) = places(t, "tbl")?.into_iter().rfind(|p| p.a < at.a && at.b <= p.b) else { return Ok(None) };
        let tbl = tree(&t[p.a..p.b])?.pop().ok_or(ODD)?;
        let path = nth(&tbl, i - self.paras().iter().position(|q| q.a > p.a).ok_or(ODD)?).ok_or(ODD)?;
        Ok(Some((p, tbl, path)))
    }

    pub(super) fn table(&mut self, at: [Pos; 2], ask: &Value) -> Res<[Pos; 2]> {
        let what = ask["do"].as_str().unwrap_or("");
        if what == "new" {
            return self.new_table(at, ask["rows"].as_u64().unwrap_or(2).clamp(1, 200) as usize, ask["cols"].as_u64().unwrap_or(2).clamp(1, MOST as u64) as usize);
        }
        let (spot, mut t, path) = self.table_of(at[0].0)?.ok_or("표 안에 커서를 두고 다시 해 주세요.")?;
        let base = self.paras().iter().position(|q| q.a > spot.a).ok_or(ODD)?;
        let rows = under(&t, "tr");
        let ri = rows.iter().position(|r| path.starts_with(r)).ok_or(ODD)?;
        let list = cells(t.at(&rows[ri]));
        let ci = list.iter().position(|c| path[rows[ri].len()..].starts_with(&c.0)).ok_or(ODD)?;
        // 고른 끝이 같은 표 안이면 그 줄과 열까지
        let last = match self.table_of(at[1].0)? {
            Some((p, _, q)) if p.a == spot.a => {
                let r = rows.iter().position(|r| q.starts_with(r)).ok_or(ODD)?;
                let l = cells(t.at(&rows[r]));
                let c = l.iter().position(|c| q[rows[r].len()..].starts_with(&c.0)).ok_or(ODD)?;
                (r, l[c].1 + l[c].2)
            }
            _ => (ri, list[ci].1 + list[ci].2),
        };
        let grid = (list[ci].1.min(last.1 - 1), last.1.max(list[ci].1 + list[ci].2));
        // 끝나고 커서를 둘 칸: (줄, 열)
        let mut goal = (ri, list[ci].1);
        match what {
            "row-above" | "row-below" => {
                let below = what == "row-below";
                let from = if below { last.0 } else { ri };
                let like = t.at(&rows[from]).clone();
                // 새 줄을 가로지르는 세로 합치기는 이어 준다.
                let next = if below { rows.get(from + 1).map(|r| t.at(r).clone()) } else { Some(like.clone()) };
                let runs: Vec<usize> = next.iter().flat_map(|r| cells(r).into_iter().filter(|c| tied(r.at(&c.0)) == Some(false)).map(|c| c.1).collect::<Vec<_>>()).collect();
                let mut new = like.clone();
                new.open = strip_ids(&new.open);
                if let Some(q) = new.c_mut("trPr") { q.kids.retain(|k| !matches!(k.name(), "ins" | "del" | "tblHeader" | "trPrChange")) }
                for (c, g, _) in cells(&like) {
                    let mut b = blank(like.at(&c));
                    if runs.contains(&g) {
                        let pre = b.pre();
                        tcpr(&mut b).set(&TCPR, "vMerge", Some(node(&format!("<{pre}vMerge/>"))));
                    }
                    *new.at_mut(&c) = b;
                }
                let (i, up) = rows[from].split_last().unwrap();
                t.at_mut(up).kids.insert(i + below as usize, new);
                goal.0 = if below { from + 1 } else { ri };
            }
            "row-del" => {
                if ri == 0 && last.0 + 1 == rows.len() {
                    return self.drop_table(spot, base);
                }
                // 지운 줄에서 시작한 세로 합치기는 다음 줄에서 다시 시작한다.
                if let Some(next) = rows.get(last.0 + 1) {
                    let heads: Vec<(usize, bool)> = cells(t.at(next)).into_iter().filter(|c| tied(t.at(next).at(&c.0)) == Some(false)).map(|c| {
                        let above = ri.checked_sub(1).is_some_and(|r| cells(t.at(&rows[r])).iter().any(|a| a.1 == c.1 && tied(t.at(&rows[r]).at(&a.0)).is_some()));
                        let cut = (ri..=last.0).any(|r| cells(t.at(&rows[r])).iter().any(|a| a.1 == c.1 && tied(t.at(&rows[r]).at(&a.0)) == Some(true)));
                        (c.1, cut || !above)
                    }).filter(|c| c.1).collect();
                    let row = t.at_mut(next);
                    for (c, g, _) in cells(row) {
                        if heads.iter().any(|h| h.0 == g) {
                            let pre = row.pre();
                            tcpr(row.at_mut(&c)).set(&TCPR, "vMerge", Some(node(&format!("<{pre}vMerge {pre}val=\"restart\"/>"))));
                        }
                    }
                }
                for r in rows[ri..=last.0].iter().rev() {
                    let (i, up) = r.split_last().unwrap();
                    t.at_mut(up).kids.remove(*i);
                }
                goal.0 = ri.min(rows.len() - (last.0 - ri + 1) - 1);
            }
            "col-left" | "col-right" => {
                let edge = if what == "col-left" { grid.0 } else { grid.1 };
                for r in &rows {
                    let row = t.at_mut(r);
                    let l = cells(row);
                    // 새 열이 합친 칸의 가운데를 지나면 그 칸을 넓힌다.
                    if let Some(c) = l.iter().find(|c| c.1 < edge && edge < c.1 + c.2) {
                        span(row.at_mut(&c.0), c.2 + 1);
                        continue;
                    }
                    let near = if what == "col-left" { l.iter().find(|c| c.1 == edge).or(l.last()) } else { l.iter().rfind(|c| c.1 + c.2 == edge).or(l.first()) };
                    let Some(c) = near else { continue };
                    if c.1 != edge && c.1 + c.2 != edge { continue }
                    let old = row.at(&c.0).clone();
                    let mut new = blank(&old);
                    span(&mut new, 1);
                    if let Some(first) = tied(&old) {
                        let pre = new.pre();
                        tcpr(&mut new).set(&TCPR, "vMerge", Some(node(&format!("<{pre}vMerge{}/>", if first { format!(" {pre}val=\"restart\"") } else { String::new() }))));
                    }
                    let (i, up) = c.0.split_last().unwrap();
                    row.at_mut(up).kids.insert(i + (c.1 + c.2 == edge) as usize, new);
                }
                let mut w = widths(&t);
                if !w.is_empty() {
                    let from = if what == "col-left" { edge } else { edge - 1 };
                    let (sum, new) = (w.iter().sum::<f64>(), w[from.min(w.len() - 1)]);
                    w.insert(edge.min(w.len()), new);
                    // 표의 너비는 그대로 둔다.
                    w.iter_mut().for_each(|v| *v *= sum / (sum + new));
                    fit(&mut t, &w);
                }
                goal.1 = edge;
            }
            "col-del" => {
                let (a, b) = grid;
                let all = widths(&t).len().max(rows.iter().filter_map(|r| cells(t.at(r)).last().map(|c| c.1 + c.2)).max().unwrap_or(0));
                if a == 0 && b >= all {
                    return self.drop_table(spot, base);
                }
                for r in rows.iter().rev() {
                    let row = t.at_mut(r);
                    for (c, g, n) in cells(row).into_iter().rev() {
                        let hit = (g + n).min(b).saturating_sub(g.max(a));
                        if hit == n {
                            let (i, up) = c.split_last().unwrap();
                            row.at_mut(up).kids.remove(*i);
                        } else if hit > 0 {
                            span(row.at_mut(&c), n - hit);
                        }
                    }
                    if cells(row).is_empty() {
                        let (i, up) = r.split_last().unwrap();
                        t.at_mut(up).kids.remove(*i);
                    }
                }
                let mut w = widths(&t);
                if !w.is_empty() {
                    w.drain(a.min(w.len())..b.min(w.len()));
                    fit(&mut t, &w);
                }
                goal.1 = a.saturating_sub((b >= all) as usize);
            }
            "del" => return self.drop_table(spot, base),
            "merge" | "split" | "fill" | "edge" => {
                let r = whole(&t, &rows, [ri, grid.0, last.0, grid.1]);
                match what {
                    "merge" => merge(&mut t, &rows, r)?,
                    "split" => { let one = whole(&t, &rows, [ri, list[ci].1, ri, list[ci].1 + list[ci].2]); split(&mut t, &rows, one)? }
                    "fill" => dye(&mut t, &rows, r, hex(ask["color"].as_str())),
                    _ => edge(&mut t, &rows, r, ask["kind"].as_str().unwrap_or("")),
                }
                if what == "merge" || what == "split" { let w = widths(&t); if !w.is_empty() { fit(&mut t, &w) } }
                goal = (r[0], r[1]);
            }
            _ => return Err("알 수 없는 고치기입니다.".into()),
        }
        // 커서를 둘 칸의 첫 문단 번호
        let rows = under(&t, "tr");
        let r = &rows[goal.0.min(rows.len() - 1)];
        let l = cells(t.at(r));
        let c = l.iter().find(|c| c.1 <= goal.1 && goal.1 < c.1 + c.2).or(l.last());
        let to = c.map_or(r.clone(), |c| [&r[..], &c.0].concat());
        fn before(n: &Node, path: &[usize]) -> usize {
            let Some((i, rest)) = path.split_first() else { return 0 };
            n.kids[..*i].iter().map(paras_in).sum::<usize>() + before(&n.kids[*i], rest)
        }
        let no = base + before(&t, &to);
        self.swap_text(spot.a, spot.b, &[t]);
        Ok([(no, 0), (no, 0)])
    }

    /// 표를 없앤다. 칸이나 본문의 끝은 늘 문단이어야 한다.
    fn drop_table(&mut self, spot: Place, base: usize) -> Res<[Pos; 2]> {
        let name = self.text()[spot.a + 1..].split([' ', '>', '/', '\n', '\r', '\t']).next().unwrap_or("");
        let pre = name.strip_suffix("tbl").unwrap_or("").to_string();
        let bare = !self.paras().iter().any(|p| p.a >= spot.b && self.text()[spot.b..p.a].trim().is_empty());
        self.swap_text(spot.a, spot.b, &if bare { vec![node(&format!("<{pre}p></{pre}p>"))] } else { vec![] });
        Ok([(base, 0), (base, 0)])
    }

    fn new_table(&mut self, at: [Pos; 2], rows: usize, cols: usize) -> Res<[Pos; 2]> {
        let (i, off) = at[1];
        let p = self.para(i)?;
        let spot = self.paras()[i];
        let w = p.pre();
        let wide = self.room(i)?[0];
        let each = (wide / cols as f64).floor().max(100.0);
        let cell = format!("<{w}tc><{w}tcPr><{w}tcW {w}w=\"{each}\" {w}type=\"dxa\"/></{w}tcPr><{w}p></{w}p></{w}tc>").repeat(cols);
        let body = format!("<{w}tr>{cell}</{w}tr>").repeat(rows);
        let t = shell(&w, &vec![each; cols], &body);
        // 빈 문단에서는 그 앞에, 글 끝에서는 뒤에, 가운데에서는 문단을 나눠 사이에 넣는다. 표 뒤에는 늘 문단이 있다.
        if p.count() == 0 || off == 0 {
            // 표 둘이 맞닿으면 Word가 하나로 합친다.
            let joined = self.text()[..spot.a].trim_end().ends_with(&format!("</{w}tbl>"));
            let gap = joined.then(|| node(&format!("<{w}p></{w}p>")));
            let no = i + joined as usize;
            self.swap_text(spot.a, spot.a, &gap.into_iter().chain([t]).collect::<Vec<_>>());
            return Ok([(no, 0), (no, 0)]);
        }
        let (a, b) = self.divide(p, off);
        let no = i + paras_in(&a);
        self.swap_text(spot.a, spot.b, &[a, t, b]);
        Ok([(no, 0), (no, 0)])
    }

    /// 문단이 놓인 칸이나 쪽의 글 너비와, 쪽의 글 높이 (트윕)
    pub(super) fn room(&self, i: usize) -> Res<[f64; 2]> {
        let t = self.text();
        let at = self.paras()[i];
        let num = |n: Option<&Node>, k: &str, d: f64| n.and_then(|n| n.a(k)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d);
        let s = places(t, "sectPr")?.into_iter().find(|p| p.b > at.a).map(|p| tree(&t[p.a..p.b])).transpose()?.and_then(|mut n| n.pop()).unwrap_or_default();
        let (size, mar, cols) = (s.c("pgSz"), s.c("pgMar"), s.c("cols"));
        let tall = (num(size, "h", 16838.0) - num(mar, "top", 1440.0).abs() - num(mar, "bottom", 1440.0).abs()).max(1000.0);
        if let Some(c) = places(t, "tc")?.into_iter().rfind(|p| p.a < at.a && at.b <= p.b) {
            let c = tree(&t[c.a..c.b])?.pop().ok_or(ODD)?;
            return Ok([(num(c.c("tcPr").and_then(|p| p.c("tcW")), "w", 4000.0) - 216.0).max(400.0), tall]);
        }
        let wide = num(size, "w", 11906.0) - num(mar, "left", 1440.0) - num(mar, "right", 1440.0) - num(mar, "gutter", 0.0);
        let n = num(cols, "num", 1.0).max(1.0);
        Ok([((wide - (n - 1.0) * num(cols, "space", 720.0)) / n).max(1000.0), tall])
    }
}

/// 가는 실선 표. `body`는 줄들이다.
pub(super) fn shell(w: &str, cols: &[f64], body: &str) -> Node {
    let side = |s: &str| format!("<{w}{s} {w}val=\"single\" {w}sz=\"4\" {w}space=\"0\" {w}color=\"auto\"/>");
    let edges: String = ["top", "left", "bottom", "right", "insideH", "insideV"].map(side).concat();
    let grid: String = cols.iter().map(|c| format!("<{w}gridCol {w}w=\"{c}\"/>")).collect();
    node(&format!("<{w}tbl><{w}tblPr><{w}tblW {w}w=\"{}\" {w}type=\"dxa\"/><{w}tblBorders>{edges}</{w}tblBorders><{w}tblLook {w}val=\"04A0\"/></{w}tblPr><{w}tblGrid>{grid}</{w}tblGrid>{body}</{w}tbl>", cols.iter().sum::<f64>()))
}

/// 합친 칸을 자르지 않게 넓힌 자리: [첫 줄, 첫 열, 끝 줄, 끝 열의 다음]
pub(super) fn whole(t: &Node, rows: &[Vec<usize>], mut g: [usize; 4]) -> [usize; 4] {
    let hit = |r: usize, a: usize, b: usize| cells(t.at(&rows[r])).into_iter().filter(move |c| c.1 < b && a < c.1 + c.2);
    let goes = |r: usize, a: usize, b: usize| hit(r, a, b).any(|c| tied(t.at(&rows[r]).at(&c.0)) == Some(false));
    loop {
        let was = g;
        for r in g[0]..=g[2] { for c in hit(r, was[1], was[3]) { (g[1], g[3]) = (g[1].min(c.1), g[3].max(c.1 + c.2)) } }
        while g[0] > 0 && goes(g[0], g[1], g[3]) { g[0] -= 1 }
        while g[2] + 1 < rows.len() && goes(g[2] + 1, g[1], g[3]) { g[2] += 1 }
        if g == was { return g }
    }
}

fn tie(c: &mut Node, first: Option<bool>) {
    let pre = c.pre();
    let m = first.map(|f| node(&format!("<{pre}vMerge{}/>", if f { format!(" {pre}val=\"restart\"") } else { String::new() })));
    tcpr(c).set(&TCPR, "vMerge", m);
}

fn merge(t: &mut Node, rows: &[Vec<usize>], [r0, a, r1, b]: [usize; 4]) -> Res<()> {
    let (mut all, mut seen) = (vec![], 0);
    for r in r0..=r1 {
        let row = t.at(&rows[r]);
        let l: Vec<_> = cells(row).into_iter().filter(|c| c.1 < b && a < c.1 + c.2).collect();
        if l.iter().map(|c| c.2).sum::<usize>() != b - a { return Err("줄마다 칸의 수가 달라 합칠 수 없습니다.".into()) }
        seen += l.iter().filter(|c| tied(row.at(&c.0)) != Some(false)).count();
        // 빈 문단은 버리고 글이 있는 것만 이어 붙인다.
        all.extend(l.iter().flat_map(|c| &row.at(&c.0).kids).filter(|k| !k.name().is_empty() && k.name() != "tcPr" && (k.name() != "p" || k.count() > 0)).cloned());
    }
    if seen < 2 { return Err("표에서 합칠 칸을 두 개 이상 골라 주세요.".into()) }
    for r in (r0..=r1).rev() {
        let row = t.at_mut(&rows[r]);
        let l: Vec<_> = cells(row).into_iter().filter(|c| c.1 < b && a < c.1 + c.2).collect();
        let mut one = row.at(&l[0].0).clone();
        if r > r0 { one = blank(&one) } else if !all.is_empty() {
            // 칸의 끝은 늘 문단이어야 한다.
            if all.last().is_some_and(|k| k.name() != "p") { all.extend(blank(&one).kids.pop()) }
            one.kids.retain(|k| k.name() == "tcPr");
            one.kids.append(&mut all);
        }
        span(&mut one, b - a);
        tie(&mut one, (r1 > r0).then_some(r == r0));
        *row.at_mut(&l[0].0) = one;
        for c in l[1..].iter().rev() {
            let (i, up) = c.0.split_last().unwrap();
            row.at_mut(up).kids.remove(*i);
        }
    }
    Ok(())
}

/// 합친 칸을 다시 나눈다. 글은 첫 칸에 남는다.
fn split(t: &mut Node, rows: &[Vec<usize>], [r0, a, r1, b]: [usize; 4]) -> Res<()> {
    if r0 == r1 && b - a < 2 { return Err("합친 칸에 커서를 두고 다시 해 주세요. 표에서 합치지 않은 칸은 나눌 수 없습니다.".into()) }
    for r in r0..=r1 {
        let row = t.at_mut(&rows[r]);
        let Some((c, _, n)) = cells(row).into_iter().find(|c| c.1 == a) else { continue };
        let one = row.at_mut(&c);
        span(one, 1);
        tie(one, None);
        let new = blank(one);
        let (i, up) = c.split_last().unwrap();
        row.at_mut(up).kids.splice(i + 1..i + 1, vec![new; n - 1]);
    }
    Ok(())
}

/// 여섯 자리 색. 아니면 없다.
fn hex(c: Option<&str>) -> Option<String> { c.filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_uppercase) }

fn dye(t: &mut Node, rows: &[Vec<usize>], [r0, a, r1, b]: [usize; 4], color: Option<String>) {
    for r in &rows[r0..=r1] {
        let row = t.at_mut(r);
        for c in cells(row).into_iter().filter(|c| c.1 < b && a < c.1 + c.2) {
            let one = row.at_mut(&c.0);
            let pre = one.pre();
            tcpr(one).set(&TCPR, "shd", Some(node(&format!("<{pre}shd {pre}val=\"clear\" {pre}color=\"auto\" {pre}fill=\"{}\"/>", color.as_deref().unwrap_or("auto")))));
        }
    }
}

/// 고른 칸들의 테두리. 맞닿은 옆 칸의 변도 함께 바꿔야 그대로 보인다.
fn edge(t: &mut Node, rows: &[Vec<usize>], [r0, a, r1, b]: [usize; 4], kind: &str) {
    const ORDER: [&str; 10] = ["top", "start", "left", "bottom", "end", "right", "insideH", "insideV", "tl2br", "tr2bl"];
    for r in r0.saturating_sub(1)..=(r1 + 1).min(rows.len() - 1) {
        let row = t.at_mut(&rows[r]);
        for (c, x, n) in cells(row) {
            let (y, end) = (r, x + n);
            let (tall, wide) = ((r0..=r1).contains(&y), x < b && a < end);
            let inside = tall && wide;
            // 바깥쪽 네 변 가운데 어디에 닿는지: 위, 왼쪽, 아래, 오른쪽
            let rim = if inside { [y == r0, x == a, y == r1, end == b] } else { [wide && y == r1 + 1, tall && x == b, wide && y + 1 == r0, tall && end == a] };
            let on = match kind {
                "all" | "none" => if inside { [true; 4] } else { rim },
                "box" | "thick" => rim,
                "top" => if inside { [rim[0], false, false, false] } else { [false, false, rim[2], false] },
                "bottom" => if inside { [false, false, rim[2], false] } else { [rim[0], false, false, false] },
                _ => [false; 4],
            };
            if on == [false; 4] { continue }
            let one = row.at_mut(&c);
            let pre = one.pre();
            let q = tcpr(one);
            if q.c("tcBorders").is_none() { q.set(&TCPR, "tcBorders", Some(node(&format!("<{pre}tcBorders></{pre}tcBorders>")))) }
            let l = q.c_mut("tcBorders").unwrap();
            for (side, old) in ["top", "left", "bottom", "right"].iter().zip(["", "start", "", "end"]).zip(on).filter(|s| s.1).map(|s| s.0) {
                l.kids.retain(|k| k.name() != old || old.is_empty());
                l.set(&ORDER, side, Some(node(&if kind == "none" { format!("<{pre}{side} {pre}val=\"nil\"/>") } else { format!("<{pre}{side} {pre}val=\"single\" {pre}sz=\"{}\" {pre}space=\"0\" {pre}color=\"auto\"/>", if kind == "thick" { 12 } else { 4 }) })));
            }
        }
    }
}

fn span(c: &mut Node, n: usize) {
    let pre = c.pre();
    let one = (n > 1).then(|| node(&format!("<{pre}gridSpan {pre}val=\"{n}\"/>")));
    tcpr(c).set(&TCPR, "gridSpan", one);
}

pub(super) fn widths(t: &Node) -> Vec<f64> {
    t.c("tblGrid").iter().flat_map(|g| &g.kids).filter(|k| k.name() == "gridCol").map(|k| k.a("w").and_then(|v| v.parse().ok()).unwrap_or(0.0)).collect()
}

/// 열의 너비를 적고 칸의 너비도 맞춘다.
fn fit(t: &mut Node, w: &[f64]) {
    let pre = t.pre();
    if let Some(g) = t.c_mut("tblGrid") {
        g.kids = w.iter().map(|w| node(&format!("<{pre}gridCol {pre}w=\"{}\"/>", w.round()))).collect();
    }
    for r in under(t, "tr") {
        let row = t.at_mut(&r);
        for (c, g, n) in cells(row) {
            let sum: f64 = w.iter().skip(g).take(n).sum();
            // 비율로 적힌 칸은 그대로 둔다. 표 전체의 너비에 맞춰 줄어든다.
            let q = tcpr(row.at_mut(&c));
            if sum > 0.0 && q.c("tcW").is_none_or(|w| w.a("type").as_deref() == Some("dxa")) {
                q.set(&TCPR, "tcW", Some(node(&format!("<{pre}tcW {pre}w=\"{}\" {pre}type=\"dxa\"/>", sum.round()))));
            }
        }
    }
}
