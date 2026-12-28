//! 표: 만들기, 행과 열을 넣고 빼기, 칸 합치기와 나누기, 배경색과 테두리

use super::*;
use super::look::prefix;

const MOST: u64 = 63;

/// 칸 하나. 자리와 크기는 [세로, 가로]다.
#[derive(Clone)]
pub(super) struct Cell {
    pub node: Node,
    pub at: [usize; 2],
    pub span: [usize; 2],
    size: [f64; 2],
}

fn num(n: Option<&Node>, name: &str) -> Option<f64> {
    n?.a(name)?.parse().ok()
}
const ADDR: [&str; 2] = ["rowAddr", "colAddr"];
const SPAN: [&str; 2] = ["rowSpan", "colSpan"];
const SIZE: [&str; 2] = ["height", "width"];

impl Cell {
    fn end(&self, x: usize) -> usize { self.at[x] + self.span[x] }
    /// 자리(처음과 끝의 다음)에 닿는지
    fn over(&self, (a, b): Rect) -> bool { (0..2).all(|x| self.at[x] < b[x] && a[x] < self.end(x)) }
    fn look(&self) -> String { self.node.a("borderFillIDRef").unwrap_or("0".into()) }
    fn wear(&mut self, id: &str) { self.node.open = with_attr(&self.node.open, "borderFillIDRef", id) }
    /// 바꿀 변: 왼쪽, 오른쪽, 위, 아래. 맞닿은 옆 칸의 변도 함께 바꿔야 그대로 보인다.
    fn rim(&self, (a, b): Rect, kind: &str) -> [bool; 4] {
        let inside = self.over((a, b));
        let near = |x: usize| self.at[x] < b[x] && a[x] < self.end(x);
        let rim = if inside { [self.at[1] == a[1], self.end(1) == b[1], self.at[0] == a[0], self.end(0) == b[0]] }
            else { [near(0) && self.at[1] == b[1], near(0) && self.end(1) == a[1], near(1) && self.at[0] == b[0], near(1) && self.end(0) == a[0]] };
        match kind {
            "all" | "none" => if inside { [true; 4] } else { rim },
            "box" | "thick" => rim,
            "top" => [false, false, inside && rim[2], !inside && rim[3]],
            "bottom" => [false, false, !inside && rim[2], inside && rim[3]],
            _ => [false; 4],
        }
    }
}
/// 새 표에 넣을 칸
pub(super) struct Seat { pub at: [usize; 2], pub span: [usize; 2], pub fill: Option<String>, pub body: Vec<Node> }

type Rect = ([usize; 2], [usize; 2]);

pub(super) struct Grid {
    /// 줄을 뺀 표와, 줄이 있던 자리
    t: Node,
    spot: usize,
    rows: Vec<Node>,
    pub cells: Vec<Cell>,
}

impl Grid {
    pub fn new(mut t: Node) -> Grid {
        let spot = t.kids.iter().position(|k| k.name() == "tr").unwrap_or(t.kids.len());
        let (mut rows, mut cells, mut rest) = (vec![], vec![], vec![]);
        for mut r in std::mem::take(&mut t.kids) {
            if r.name() != "tr" { rest.push(r); continue }
            for (c, n) in std::mem::take(r.hold()).into_iter().filter(|c| c.name() == "tc").enumerate() {
                let two = |of: &str, names: [&str; 2], d: [f64; 2]| [0, 1].map(|i| num(n.c(of), names[i]).unwrap_or(d[i]).max(0.0));
                let (at, span, size) = (two("cellAddr", ADDR, [rows.len() as f64, c as f64]), two("cellSpan", SPAN, [1.0; 2]), two("cellSz", SIZE, [0.0; 2]));
                cells.push(Cell { node: n, at: at.map(|v| v as usize), span: span.map(|v| v.clamp(1.0, 10000.0) as usize), size });
            }
            rows.push(r);
        }
        t.kids = rest;
        Grid { t, spot, rows, cells }
    }
    pub fn count(&self, x: usize) -> usize { self.cells.iter().map(|c| c.at[x] + c.span[x]).max().unwrap_or(0) }
    /// 줄의 높이나 열의 너비. 한 칸짜리가 정하고, 합친 칸은 남은 것을 나눈다.
    fn sizes(&self, x: usize) -> Vec<f64> {
        let mut o: Vec<Option<f64>> = vec![None; self.count(x)];
        let mut l: Vec<&Cell> = self.cells.iter().collect();
        l.sort_by_key(|c| c.span[x]);
        for c in l {
            let part = &mut o[c.at[x]..c.at[x] + c.span[x]];
            let left = part.iter().filter(|v| v.is_none()).count();
            if c.span[x] == 1 { part[0] = Some(part[0].unwrap_or(0.0).max(c.size[x])) } else if left > 0 {
                let each = ((c.size[x] - part.iter().flatten().sum::<f64>()) / left as f64).max(0.0);
                part.iter_mut().filter(|v| v.is_none()).for_each(|v| *v = Some(each));
            }
        }
        o.into_iter().map(|v| v.unwrap_or(0.0)).collect()
    }

    /// `e`번째 앞에 `like`번째를 닮은 빈 줄이나 열을 넣는다. 그곳을 지나는 합친 칸은 넓힌다.
    fn insert(&mut self, x: usize, e: usize, like: usize) {
        let y = 1 - x;
        let mut size = self.sizes(x);
        let new = size.get(like).copied().unwrap_or(0.0);
        let mut more = vec![];
        for c in &mut self.cells {
            let end = c.at[x] + c.span[x];
            if c.at[x] <= like && like < end && !(c.at[x] < e && e < end) {
                let mut b = blank(c);
                (b.at[x], b.span[x], b.size[x]) = (e, 1, new);
                more.push(b);
            }
            if c.at[x] < e && e < end { c.span[x] += 1; c.size[x] += new } else if c.at[x] >= e { c.at[x] += 1 }
        }
        more.sort_by_key(|c| c.at[y]);
        self.cells.extend(more);
        self.zones(|a, b| if a[x] >= e { a[x] += 1; b[x] += 1 } else if b[x] >= e { b[x] += 1 });
        if x == 0 {
            let r = self.rows.get(like).cloned().unwrap_or_default();
            self.rows.insert(e.min(self.rows.len()), r);
        } else {
            // 표의 너비는 그대로 둔다.
            let sum: f64 = size.iter().sum();
            size.insert(e, new);
            let mut at = vec![0.0];
            for w in &size { at.push(at.last().unwrap() + w * sum / (sum + new)) }
            if sum > 0.0 { for c in &mut self.cells { c.size[1] = at[c.at[1] + c.span[1]].round() - at[c.at[1]].round() } }
        }
    }
    /// `a..b`번째 줄이나 열을 뺀다. 걸친 칸은 줄인다.
    pub fn remove(&mut self, x: usize, a: usize, b: usize) {
        let size = self.sizes(x);
        for c in &mut self.cells {
            let end = c.at[x] + c.span[x];
            let (from, to) = (c.at[x].max(a), end.min(b));
            if from < to { c.span[x] -= to - from; c.size[x] = (c.size[x] - size[from..to].iter().sum::<f64>()).max(0.0) }
            if c.at[x] >= b { c.at[x] -= b - a } else if c.at[x] > a { c.at[x] = a }
        }
        self.cells.retain(|c| c.span[x] > 0);
        self.zones(|p, q| {
            let (from, to) = (p[x], q[x] + 1);
            let fall = |v: usize| if v >= b { v - (b - a) } else { v.min(a) };
            // 끝이 시작보다 앞이면 없어진 것이다.
            (p[x], q[x]) = if fall(to) > fall(from) { (fall(from), fall(to) - 1) } else { (1, 0) };
        });
        if x == 0 { let n = self.rows.len(); self.rows.drain(a.min(n)..b.min(n)); }
    }
    /// 합친 칸을 자르지 않게 넓힌다.
    pub fn whole(&self, mut a: [usize; 2], mut b: [usize; 2]) -> Rect {
        loop {
            let was = (a, b);
            for c in self.cells.iter().filter(|c| c.over(was)) { for x in [0, 1] { (a[x], b[x]) = (a[x].min(c.at[x]), b[x].max(c.end(x))) } }
            if (a, b) == was { return was }
        }
    }
    fn merge(&mut self, r: Rect) -> Res<()> {
        self.cells.sort_by_key(|c| c.at);
        let size = [0, 1].map(|x| self.sizes(x)[r.0[x]..r.1[x]].iter().sum::<f64>());
        let (l, rest): (Vec<Cell>, _) = std::mem::take(&mut self.cells).into_iter().partition(|c| c.over(r));
        if l.len() < 2 { return Err("표에서 합칠 칸을 두 개 이상 골라 주세요.".into()) }
        if l.iter().map(|c| c.span[0] * c.span[1]).sum::<usize>() != (r.1[0] - r.0[0]) * (r.1[1] - r.0[1]) { return Err("표의 줄마다 칸의 수가 달라 합칠 수 없습니다.".into()) }
        let mut one = l[0].clone();
        // 빈 문단은 버리고 글이 있는 것만 이어 붙인다.
        let all: Vec<Node> = l.iter().filter_map(|c| c.node.c("subList")).flat_map(|s| &s.kids).filter(|k| k.name() == "p" && Para::new((*k).clone()).size() > 0).cloned().collect();
        if let Some(s) = one.node.c_mut("subList").filter(|_| !all.is_empty()) { s.kids = all }
        (one.at, one.span, one.size) = (r.0, [0, 1].map(|x| r.1[x] - r.0[x]), size);
        self.cells = rest;
        self.cells.push(one);
        Ok(())
    }
    /// 합친 칸을 다시 나눈다. 글은 첫 칸에 남는다.
    fn split(&mut self, i: usize) -> Res<()> {
        let c = self.cells[i].clone();
        if c.span == [1, 1] { return Err("합친 칸에 커서를 두고 다시 해 주세요. 표에서 합치지 않은 칸은 나눌 수 없습니다.".into()) }
        let size = [0, 1].map(|x| self.sizes(x));
        let new = |of: Cell, r: usize, k: usize| Cell { at: [r, k], span: [1, 1], size: [size[0][r], size[1][k]], ..of };
        for r in c.at[0]..c.end(0) { for k in c.at[1]..c.end(1) { if [r, k] != c.at { self.cells.push(new(blank(&c), r, k)) } } }
        self.cells[i] = new(c.clone(), c.at[0], c.at[1]);
        Ok(())
    }
    /// 여러 칸에 걸친 배경의 자리도 함께 옮긴다.
    fn zones(&mut self, f: impl Fn(&mut [usize; 2], &mut [usize; 2])) {
        const NAMES: [[&str; 2]; 2] = [["startRowAddr", "startColAddr"], ["endRowAddr", "endColAddr"]];
        let Some(l) = self.t.c_mut("cellzoneList") else { return };
        l.kids.retain_mut(|z| {
            if z.name() != "cellzone" { return true }
            let get = |n: [&str; 2]| n.map(|n| num(Some(z), n).unwrap_or(0.0).max(0.0) as usize);
            let (mut a, mut b) = (get(NAMES[0]), get(NAMES[1]));
            f(&mut a, &mut b);
            for (n, v) in NAMES.iter().flatten().zip(a.into_iter().chain(b)) { z.open = with_attr(&z.open, n, &v.to_string()) }
            a[0] <= b[0] && a[1] <= b[1]
        });
        if !l.kids.iter().any(|k| k.name() == "cellzone") { self.t.kids.retain(|k| k.name() != "cellzoneList") }
    }

    /// 다시 엮은 표와, `goal`번째 칸의 첫 문단이 표 안에서 몇 번째인지
    pub fn node(mut self, goal: [usize; 2]) -> (Node, u32) {
        let sums = [0, 1].map(|x| self.sizes(x).iter().sum::<f64>().round() as i64);
        let count = [0, 1].map(|x| self.count(x));
        for (k, v) in [("rowCnt", count[0]), ("colCnt", count[1])] { self.t.open = with_attr(&self.t.open, k, &v.to_string()) }
        if let Some(s) = self.t.c_mut("sz") { for x in [0, 1] { if sums[x] > 0 { s.open = with_attr(&s.open, SIZE[x], &sums[x].to_string()) } } }
        self.cells.sort_by_key(|c| c.at);
        let covers = |c: &Cell| (0..2).all(|x| c.at[x] <= goal[x] && goal[x] < c.at[x] + c.span[x]);
        let mut no = self.t.kids[..self.spot].iter().map(paras_in).sum::<u32>();
        let mut found = no;
        let like = self.rows.last().cloned().unwrap_or_default();
        self.rows.resize(count[0].max(self.rows.len()), like);
        for mut c in self.cells {
            if covers(&c) { found = no }
            no += paras_in(&c.node);
            let pre = c.node.pre();
            for (of, names, v) in [("cellAddr", ADDR, c.at.map(|v| v as i64)), ("cellSpan", SPAN, c.span.map(|v| v as i64)), ("cellSz", SIZE, c.size.map(|v| v.round() as i64))] {
                let old = c.node.c(of).map_or(format!("<{pre}{of}/>"), |n| n.open.clone());
                let new = [1, 0].iter().fold(old, |o, x| with_attr(&o, names[*x], &v[*x].to_string()));
                c.node.set(&["subList", "cellAddr", "cellSpan", "cellSz", "cellMargin"], of, Some(node(&new)));
            }
            self.rows[c.at[0]].kids.push(c.node);
        }
        self.t.hold().splice(self.spot..self.spot, self.rows);
        (self.t, found)
    }
}

fn tables(n: &Node) -> usize {
    (n.name() == "tbl") as usize + n.kids.iter().map(tables).sum::<usize>()
}

/// 같은 모양의 빈 칸
fn blank(c: &Cell) -> Cell {
    let mut c = c.clone();
    for (k, v) in [("header", "0"), ("name", "")] { if c.node.a(k).is_some() { c.node.open = with_attr(&c.node.open, k, v) } }
    if let Some(l) = c.node.c_mut("subList") {
        let like = l.kids.iter().find(|k| k.name() == "p").cloned();
        l.kids = like.map(|p| { let p = Para::new(p); p.bare(&p.look(p.bits.len() - 1)).node() }).into_iter().collect();
    }
    c
}

impl Hwpx {
    /// 문단을 품은 가장 안쪽 표: (자리, 표, 그 문단이 든 칸)
    pub(super) fn table_of(&self, id: u32) -> Res<Option<(Place, Node, usize)>> {
        let (sec, at) = (id >> SEC, self.place(id)?);
        let t = self.text(sec);
        let Some(p) = places(t, "tbl")?.into_iter().rfind(|p| p.a < at.a && at.b <= p.b) else { return Ok(None) };
        let tbl = tree(&t[p.a..p.b])?.pop().ok_or(ODD)?;
        let mut left = (id - self.inner(sec, p)?) as usize;
        let mut cell = 0;
        for k in &tbl.kids {
            for c in if k.name() == "tr" { &k.kids[..] } else { std::slice::from_ref(k) } {
                let n = paras_in(c) as usize;
                if left < n { return Ok((c.name() == "tc").then_some((p, tbl.clone(), cell))) }
                left -= n;
                cell += (c.name() == "tc") as usize;
            }
        }
        Err(ODD.into())
    }
    /// 표 안의 첫 문단
    pub(super) fn inner(&self, sec: u32, p: Place) -> Res<u32> {
        self.list(sec).iter().position(|q| q.a > p.a).map(|i| sec << SEC | i as u32).ok_or(ODD.into())
    }

    pub(super) fn table(&mut self, at: [Pos; 2], ask: &Value) -> Res<[Pos; 2]> {
        let what = ask["do"].as_str().unwrap_or("");
        if what == "new" {
            return self.new_table(at[1], ask["rows"].as_u64().unwrap_or(2).clamp(1, 200) as usize, ask["cols"].as_u64().unwrap_or(2).clamp(1, MOST) as usize);
        }
        let sec = at[0].0 >> SEC;
        let (spot, t, one) = self.table_of(at[0].0)?.ok_or("표 안에 커서를 두고 다시 해 주세요.")?;
        let base = self.inner(sec, spot)?;
        let two = self.table_of(at[1].0)?.filter(|t| t.0.a == spot.a && at[1].0 >> SEC == sec).map_or(one, |t| t.2);
        let mut g = Grid::new(t);
        let (a, b) = (g.cells[one].clone(), g.cells[two].clone());
        // 고른 칸들을 모두 품는 줄과 열
        let from = [0, 1].map(|x| a.at[x].min(b.at[x]));
        let to = [0, 1].map(|x| (a.at[x] + a.span[x]).max(b.at[x] + b.span[x]));
        let mut goal = from;
        match what {
            "row-above" => g.insert(0, from[0], from[0]),
            "row-below" => { g.insert(0, to[0], to[0] - 1); goal[0] = to[0] }
            "col-left" => g.insert(1, from[1], from[1]),
            "col-right" => { g.insert(1, to[1], to[1] - 1); goal[1] = to[1] }
            "row-del" | "col-del" => {
                let x = (what == "col-del") as usize;
                if from[x] == 0 && to[x] >= g.count(x) { return self.drop_table(sec, spot) }
                g.remove(x, from[x], to[x]);
                goal[x] = from[x].min(g.count(x) - 1);
            }
            "del" => return self.drop_table(sec, spot),
            "merge" => { let r = g.whole(from, to); g.merge(r)?; goal = r.0 }
            "split" => g.split(one)?,
            "fill" => {
                let color = ask["color"].as_str().filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_uppercase);
                let r = g.whole(from, to);
                for c in g.cells.iter_mut().filter(|c| c.over(r)) { c.wear(&self.head()?.dyed(&c.look(), [None; 4], Some(color.as_deref()))?) }
            }
            "edge" => {
                let (kind, r) = (ask["kind"].as_str().unwrap_or(""), g.whole(from, to));
                let line = match kind { "none" => "type=\"NONE\" width=\"0.1 mm\"", "thick" => "type=\"SOLID\" width=\"0.4 mm\"", _ => "type=\"SOLID\" width=\"0.12 mm\"" };
                for c in &mut g.cells {
                    let on = c.rim(r, kind);
                    if on != [false; 4] { c.wear(&self.head()?.dyed(&c.look(), on.map(|o| o.then_some(line)), None)?) }
                }
            }
            _ => return Err("알 수 없는 고치기입니다.".into()),
        }
        let (t, no) = g.node(goal);
        self.swap(sec, spot.a, spot.b, vec![t]);
        Ok([(base + no, 0); 2])
    }

    /// 표를 없앤다. 표가 있던 문단은 남는다.
    fn drop_table(&mut self, sec: u32, spot: Place) -> Res<[Pos; 2]> {
        let host = self.list(sec).iter().rposition(|p| p.a < spot.a && spot.b <= p.b).map(|i| sec << SEC | i as u32).ok_or(ODD)?;
        let at = self.place(host)?;
        let mut p = self.para(host)?;
        let mut left = places(self.text(sec), "tbl")?.iter().filter(|t| t.a > at.a && t.a < spot.a).count();
        // 앞에 있는 표들과, 그 안에 든 표들을 지나친다.
        let i = p.bits.iter().position(|b| {
            let n = tables(&b.node);
            if n > left { return true }
            left -= n;
            false
        }).filter(|i| p.bits[*i].node.name() == "tbl" && left == 0).ok_or("이 표는 지울 수 없습니다.")?;
        let off = p.bits[..i].iter().map(|b| b.size).sum();
        let b = p.bits.remove(i);
        p.settle(Some(b.run));
        self.swap(sec, at.a, at.b, vec![p.node()]);
        Ok([(host, off); 2])
    }

    fn new_table(&mut self, (id, off): Pos, rows: usize, cols: usize) -> Res<[Pos; 2]> {
        let (sec, at, p) = (id >> SEC, self.place(id)?, self.para(id)?);
        let pre = p.pre();
        let wide = self.room(id)?[0] - 566.0;
        let each = (wide / cols as f64).floor().max(300.0);
        let cells = (0..rows * cols).map(|i| Seat { at: [i / cols, i % cols], span: [1, 1], fill: None, body: vec![] }).collect();
        let t = self.sheet(&pre, rows, &vec![each; cols], cells)?;
        // 글의 처음이나 빈 문단에서는 그 앞에, 글 가운데에서는 문단을 나눠 사이에 넣는다. 표 뒤에는 늘 문단이 있다.
        let (mut a, b) = self.divide(p, off)?;
        // 표를 담은 문단에는 글머리 기호를 두지 않는다.
        let plain = self.head()?.shape(&a.a("paraPrIDRef").unwrap_or("0".into()), &json!({ "list": false }), None)?;
        let table = |p: &mut Para| {
            p.open = with_attr(&p.open, "paraPrIDRef", &plain);
            let run = p.bits.last().map_or(0, |b| b.run);
            p.bits.retain(|b| !b.blank());
            p.bits.push(Bit { run, t: None, node: t.clone(), size: 1 });
        };
        let (new, no) = if a.size() == 0 {
            let no = id + paras_in(&a.clone().node());
            table(&mut a);
            (vec![a.node(), b.node()], no)
        } else {
            let mut mid = a.bare(&a.look(a.bits.len() - 1));
            table(&mut mid);
            let a = a.node();
            let no = id + paras_in(&a) + 1;
            (vec![a, mid.node(), b.node()], no)
        };
        self.swap(sec, at.a, at.b, new);
        Ok([(no, 0); 2])
    }

    /// 가는 실선 표. 본문이 없는 칸에는 빈 문단을 둔다.
    pub(super) fn sheet(&mut self, pre: &str, rows: usize, cols: &[f64], cells: Vec<Seat>) -> Res<Node> {
        let (edge, body) = { let h = self.head()?; (h.solid()?, h.style("0")) };
        let of = |k: &str| body.as_ref().and_then(|s| s.a(k)).unwrap_or("0".into());
        let four = |name: &str, x: u32, y: u32| format!("<{pre}{name} left=\"{x}\" right=\"{x}\" top=\"{y}\" bottom=\"{y}\"/>");
        let mut lines: Vec<Node> = (0..rows).map(|_| node(&format!("<{pre}tr></{pre}tr>"))).collect();
        for Seat { at: [r, c], span: [tall, wide], fill, body } in cells {
            let look = match fill { Some(f) => self.head()?.dyed(&edge, [None; 4], Some(Some(&f)))?, None => edge.clone() };
            let w = cols[c..c + wide].iter().sum::<f64>();
            let mut cell = node(&format!(
                "<{pre}tc name=\"\" header=\"0\" hasMargin=\"0\" protect=\"0\" editable=\"0\" dirty=\"0\" borderFillIDRef=\"{look}\"><{pre}subList id=\"\" textDirection=\"HORIZONTAL\" lineWrap=\"BREAK\" vertAlign=\"CENTER\" linkListIDRef=\"0\" linkListNextIDRef=\"0\" textWidth=\"0\" textHeight=\"0\" hasTextRef=\"0\" hasNumRef=\"0\"></{pre}subList><{pre}cellAddr colAddr=\"{c}\" rowAddr=\"{r}\"/><{pre}cellSpan colSpan=\"{wide}\" rowSpan=\"{tall}\"/><{pre}cellSz width=\"{w}\" height=\"{}\"/>{}</{pre}tc>",
                1282 * tall, four("cellMargin", 510, 141)));
            cell.kids[0].kids = if body.is_empty() { vec![node(&format!("<{pre}p id=\"0\" paraPrIDRef=\"{}\" styleIDRef=\"0\" pageBreak=\"0\" columnBreak=\"0\" merged=\"0\"><{pre}run charPrIDRef=\"{}\"/></{pre}p>", of("paraPrIDRef"), of("charPrIDRef")))] } else { body };
            lines[r].kids.push(cell);
        }
        let mut t = node(&format!(
            "<{pre}tbl id=\"{}\" zOrder=\"0\" numberingType=\"TABLE\" textWrap=\"TOP_AND_BOTTOM\" textFlow=\"BOTH_SIDES\" lock=\"0\" dropcapstyle=\"None\" pageBreak=\"CELL\" repeatHeader=\"1\" rowCnt=\"{rows}\" colCnt=\"{}\" cellSpacing=\"0\" borderFillIDRef=\"{edge}\" noAdjust=\"0\"><{pre}sz width=\"{}\" widthRelTo=\"ABSOLUTE\" height=\"{}\" heightRelTo=\"ABSOLUTE\" protect=\"0\"/><{pre}pos treatAsChar=\"1\" affectLSpacing=\"0\" flowWithText=\"1\" allowOverlap=\"0\" holdAnchorAndSO=\"0\" vertRelTo=\"PARA\" horzRelTo=\"PARA\" vertAlign=\"TOP\" horzAlign=\"LEFT\" vertOffset=\"0\" horzOffset=\"0\"/>{}{}</{pre}tbl>",
            some_id(), cols.len(), cols.iter().sum::<f64>(), 1282 * rows, four("outMargin", 283, 283), four("inMargin", 510, 141)));
        t.kids.extend(lines);
        Ok(t)
    }

    /// 문단이 놓인 칸이나 단의 글 너비와, 쪽의 글 높이
    pub(super) fn room(&self, id: u32) -> Res<[f64; 2]> {
        let (at, t) = (self.place(id)?, self.text(id >> SEC));
        let read = |p: Place| tree(&t[p.a..p.b]).ok().and_then(|mut n| n.pop());
        let v = |n: Option<&Node>, k: &str| num(n, k).unwrap_or(0.0);
        let page = places(t, "pagePr")?.into_iter().next().and_then(read);
        let cell = places(t, "tc")?.into_iter().rfind(|p| p.a < at.a && at.b <= p.b).and_then(read).map(|c| {
            let pad = c.c("cellMargin");
            v(c.c("cellSz"), "width") - v(pad, "left") - v(pad, "right")
        });
        let Some(p) = page else { return Ok([cell.unwrap_or(42520.0), 65000.0]) };
        let (w, h, m) = (v(Some(&p), "width"), v(Some(&p), "height"), p.c("margin"));
        let (w, h) = if p.a("landscape").as_deref() == Some("NARROWLY") { (h, w) } else { (w, h) };
        let tall = (h - ["top", "bottom", "header", "footer"].map(|k| v(m, k)).iter().sum::<f64>()).max(1000.0);
        if let Some(c) = cell { return Ok([c, tall]) }
        let wide = w - v(m, "left") - v(m, "right") - v(m, "gutter");
        let cols = places(t, "colPr")?.into_iter().rfind(|p| p.a < at.b).and_then(read).unwrap_or_default();
        let n = v(Some(&cols), "colCount").max(1.0);
        Ok([((wide - (n - 1.0) * v(Some(&cols), "sameGap")) / n).max(1000.0), tall])
    }
}

impl Head {
    /// `base`에서 변(왼쪽, 오른쪽, 위, 아래)과 배경만 바꾼 테두리의 번호. 배경의 안쪽이 None이면 뺀다.
    pub(super) fn dyed(&mut self, base: &str, side: [Option<&str>; 4], fill: Option<Option<&str>>) -> Res<String> {
        let core = prefix(&self.root()?.open.clone(), "/core").unwrap_or("hc:".into());
        let mut b = match self.find("borderFills", base)? { Some(b) => b, None => { let id = self.solid()?; let mut b = self.find("borderFills", &id)?.ok_or(ODD)?; for k in &mut b.kids { if k.name().ends_with("Border") { k.open = with_attr(&k.open, "type", "NONE") } } b } };
        let pre = b.pre();
        const ORDER: [&str; 8] = ["slash", "backSlash", "leftBorder", "rightBorder", "topBorder", "bottomBorder", "diagonal", "fillBrush"];
        for (n, line) in ORDER[2..6].iter().zip(side) { if let Some(l) = line { b.set(&ORDER, n, Some(node(&format!("<{pre}{n} {l} color=\"#000000\"/>")))) } }
        if let Some(c) = fill { b.set(&ORDER, "fillBrush", c.map(|c| node(&format!("<{core}fillBrush><{core}winBrush faceColor=\"#{c}\" hatchColor=\"#999999\" alpha=\"0\"/></{core}fillBrush>")))) }
        self.add("borderFills", b)
    }
    /// 네 변이 가는 실선인 테두리
    fn solid(&mut self) -> Res<String> {
        let pre = self.style("0").map_or("hh:".into(), |s| s.pre());
        let line = |n: &str| format!("<{pre}{n} type=\"SOLID\" width=\"0.12 mm\" color=\"#000000\"/>");
        let none = |n: &str| format!("<{pre}{n} type=\"NONE\" Crooked=\"0\" isCounter=\"0\"/>");
        self.add("borderFills", node(&format!(
            "<{pre}borderFill id=\"\" threeD=\"0\" shadow=\"0\" centerLine=\"NONE\" breakCellSeparateLine=\"0\">{}{}{}{}{}{}<{pre}diagonal type=\"SOLID\" width=\"0.1 mm\" color=\"#000000\"/></{pre}borderFill>",
            none("slash"), none("backSlash"), line("leftBorder"), line("rightBorder"), line("topBorder"), line("bottomBorder"))))
    }
}
