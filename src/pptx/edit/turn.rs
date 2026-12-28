//! 도형 돌리고 뒤집기, 묶고 풀기

use super::shape::{each, place, spots, Sheet, KINDS};
use super::*;
use crate::drawing::lying;
use crate::parts::{ids, names};

/// 한 바퀴. 각도는 1/60000도로 적는다.
const ROUND: i64 = 21_600_000;

/// 자리를 적은 `xfrm`이 드는 곳
pub(super) fn home(n: &mut Node) -> Option<&mut Node> {
    match n.name() { "graphicFrame" => Some(n), "grpSp" => n.c_mut("grpSpPr"), _ => n.c_mut("spPr") }
}
fn frame(n: &mut Node) -> Option<&mut Node> { home(n)?.c_mut("xfrm") }

/// 도형의 [x, y, w, h](EMU), 각도, 좌우와 위아래로 뒤집혔는지
#[derive(Clone, Copy)]
struct Pose { at: [f64; 4], rot: i64, flip: [bool; 2] }

fn pair(x: &Node, name: &str, a: [&str; 2]) -> Option<[f64; 2]> {
    let e = x.c(name)?;
    Some([e.a(a[0])?.parse().ok()?, e.a(a[1])?.parse().ok()?])
}
fn pose(x: &Node) -> Option<Pose> {
    let ([a, b], [c, d]) = (pair(x, "off", ["x", "y"])?, pair(x, "ext", ["cx", "cy"])?);
    let on = |n: &str| x.a(n).is_some_and(|v| v == "1" || v == "true");
    Some(Pose { at: [a, b, c, d], rot: x.a("rot").and_then(|r| r.parse().ok()).unwrap_or(0), flip: [on("flipH"), on("flipV")] })
}
/// 각도와 뒤집은 것을 적는다. 없는 것은 속성도 뺀다.
fn lay(x: &mut Node, rot: i64, flip: [bool; 2]) {
    let rot = rot.rem_euclid(ROUND);
    for (n, v) in [("rot", (rot != 0).then(|| rot.to_string())), ("flipH", flip[0].then(|| "1".into())), ("flipV", flip[1].then(|| "1".into()))] {
        x.open = match v { Some(v) => with_attr(&x.open, n, &v), None if x.a(n).is_some() => without_attr(&x.open, n), None => continue };
    }
}
fn is_ph(n: &Node) -> bool { n.kids.iter().any(|k| k.c("nvPr").is_some_and(|p| p.c("ph").is_some())) }
fn is_table(n: &Node) -> bool { n.name() == "graphicFrame" && n.c("graphic").and_then(|g| g.c("graphicData")).is_some_and(|d| d.c("tbl").is_some()) }
fn some(n: &mut Node, f: &dyn Fn(&Node) -> bool) -> bool { let mut hit = false; each(n, &mut |k| hit |= f(k)); hit }

/// `pick`한 도형에 `ask`를 하고 새로 고를 것을 돌려준다. `boxes`와 `turns`는 화면에 보이는 자리와 각도다. 자리를 레이아웃에서 물려받은 도형에만 쓴다.
pub(super) fn go(s: &mut Sheet, pick: &[usize], ask: &Value) -> Res<Vec<usize>> {
    let a = s.a.clone();
    let floor = s.floor()?;
    let all = spots(floor);
    let way = ask["do"].as_str().unwrap_or("");
    if way != "ungroup" {
        for (k, i) in pick.iter().enumerate() {
            let Some(b) = super::shape::boxed(&ask["boxes"][k]) else { continue };
            let rot = (ask["turns"][k].as_f64().unwrap_or(0.0) * 60_000.0).round() as i64;
            each(&mut floor.kids[all[*i]], &mut |n| if n.name() != "graphicFrame" && home(n).is_some_and(|h| h.c("xfrm").is_none()) { place(n, b, &a); if let Some(x) = frame(n) { lay(x, rot, [false; 2]) } });
        }
    }
    match way {
        "turn" | "flip" => {
            let by = (ask["by"].as_f64().filter(|b| b.is_finite()).unwrap_or(0.0).clamp(-3600.0, 3600.0) * 60_000.0).round() as i64;
            let axis = (ask["way"] == "v") as usize;
            let mut done = false;
            for i in pick {
                each(&mut floor.kids[all[*i]], &mut |n| {
                    if n.name() == "graphicFrame" { return }
                    let Some((x, p)) = frame(n).and_then(|x| { let p = pose(x)?; Some((x, p)) }) else { return };
                    let mut flip = p.flip;
                    // 끌어서 돌린 각도는 화면의 셈에서 생긴 끝수를 턴다.
                    let mut rot = p.rot + by;
                    if (rot - (rot as f64 / 60_000.0).round() as i64 * 60_000).abs() < 600 { rot = (rot as f64 / 60_000.0).round() as i64 * 60_000 }
                    if way == "flip" { flip[axis] ^= true; rot = -p.rot }
                    lay(x, rot, flip);
                    done = true;
                });
            }
            if !done { return Err("표와 차트는 돌리거나 뒤집을 수 없습니다.".into()) }
            Ok(pick.to_vec())
        }
        "group" => {
            if pick.len() < 2 { return Err("묶을 도형을 둘 이상 골라 주세요.".into()) }
            if pick.iter().any(|i| some(&mut floor.kids[all[*i]], &|n| is_ph(n) || is_table(n))) { return Err("제목·내용 자리와 표는 묶을 수 없습니다.".into()) }
            let mut hull = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for i in pick {
                each(&mut floor.kids[all[*i]], &mut |n| {
                    let Some(p) = frame(n).and_then(|x| pose(x)) else { return };
                    let ([x, y, w, h], (sin, cos)) = (p.at, (p.rot as f64 / 60_000.0).to_radians().sin_cos());
                    let half = [(w * cos.abs() + h * sin.abs()) / 2.0, (w * sin.abs() + h * cos.abs()) / 2.0];
                    for (k, c) in [x + w / 2.0, y + h / 2.0].into_iter().enumerate() { hull[k] = hull[k].min(c - half[k]); hull[k + 2] = hull[k + 2].max(c + half[k]) }
                });
            }
            if hull[0] > hull[2] { return Err(ODD.into()) }
            let mut had = vec![];
            ids(floor, &mut had);
            let id = had.iter().max().unwrap_or(&1) + 1;
            let mut l: Vec<Node> = pick.iter().rev().map(|i| floor.kids.remove(all[*i])).collect();
            l.reverse();
            let mut gone = vec![];
            l.iter().for_each(|n| ids(n, &mut gone));
            // 묶음은 고른 것 가운데 맨 앞에 있던 자리에 놓인다.
            let to = all[pick[pick.len() - 1]] + 1 - pick.len();
            let [x, y, r, b] = hull.map(|n| n.round() as i64);
            let (w, h) = (r - x, b - y);
            let mut g = s.say(&format!("<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{id}\" name=\"그룹 {id}\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/><a:chOff x=\"{x}\" y=\"{y}\"/><a:chExt cx=\"{w}\" cy=\"{h}\"/></a:xfrm></p:grpSpPr></p:grpSp>"));
            g.kids.extend(l);
            s.floor()?.kids.insert(to, g);
            // 묶음 속의 도형은 따로 움직일 수 없다. PowerPoint도 묶으면 뺀다.
            super::shape::still(s.root()?, &gone.iter().map(u64::to_string).collect::<Vec<_>>());
            Ok(vec![pick[pick.len() - 1] + 1 - pick.len()])
        }
        "ungroup" => {
            let (mut after, mut gone, mut grown, mut done) = (vec![], vec![], 0, false);
            for i in pick {
                let at = all[*i] + grown;
                if floor.kids[at].name() != "grpSp" { after.push(*i + grown); continue }
                let g = floor.kids.remove(at);
                if let Some(id) = g.c("nvGrpSpPr").and_then(|n| n.c("cNvPr")?.a("id")) { gone.push(id) }
                let l = freed(g);
                after.extend(*i + grown..*i + grown + l.len());
                // 빈 묶음이면 하나가 줄어든다.
                let n = l.len();
                floor.kids.splice(at..at, l);
                if n == 0 { return Err("빈 묶음은 풀 것이 없습니다.".into()) }
                (grown, done) = (grown + n - 1, true);
            }
            if !done { return Err("묶은 도형이 아닙니다.".into()) }
            super::shape::still(s.root()?, &gone);
            Ok(after)
        }
        _ => Err(ODD.into()),
    }
}

/// 묶음을 풀어 보이던 자리에 놓은 도형들
fn freed(mut g: Node) -> Vec<Node> {
    let pr = g.c("grpSpPr").cloned().unwrap_or_default();
    let (own, fill) = (names(&g.open), pr.kids.iter().find(|k| FILLS.contains(&k.name()) && k.name() != "grpFill").cloned());
    let x = pr.c("xfrm").cloned();
    let area = x.as_ref().and_then(|x| Some((pose(x)?, pair(x, "chOff", ["x", "y"])?, pair(x, "chExt", ["cx", "cy"])?)));
    let mut l: Vec<Node> = std::mem::take(&mut g.kids).into_iter().filter(|k| KINDS.contains(&k.name())).collect();
    for n in &mut l {
        // 묶음에 적혀 있던 이름 공간은 도형이 물려받는다.
        let had = names(&n.open);
        for (k, v) in own.iter().filter(|o| !had.iter().any(|h| h.0 == o.0)) { n.open = with_attr(&n.open, &if k.is_empty() { "xmlns".into() } else { format!("xmlns:{k}") }, v) }
        each(n, &mut |n| {
            if let (Some(f), Some(h)) = (&fill, home(n).filter(|h| h.name() != "graphicFrame")) { for k in &mut h.kids { if k.name() == "grpFill" { *k = f.clone() } } }
            let Some((g, off, ext)) = area else { return };
            let Some(p) = frame(n).and_then(|x| pose(x)) else { return };
            let rate = [0, 1].map(|i| if ext[i] > 0.0 { g.at[i + 2] / ext[i] } else { 1.0 });
            let mut mid = [0, 1].map(|i| (p.at[i] + p.at[i + 2] / 2.0 - off[i]) * rate[i] + g.at[i]);
            let turn = lying(p.rot as f64 / 60_000.0) && n.name() != "graphicFrame";
            let size = [0, 1].map(|i| p.at[i + 2] * rate[i ^ turn as usize]);
            let (pivot, mut rot, mut flip) = ([0, 1].map(|i| g.at[i] + g.at[i + 2] / 2.0), p.rot, p.flip);
            for i in [0, 1] { if g.flip[i] { mid[i] = 2.0 * pivot[i] - mid[i]; flip[i] ^= true; rot = -rot } }
            let ((sin, cos), [x, y]) = ((g.rot as f64 / 60_000.0).to_radians().sin_cos(), [0, 1].map(|i| mid[i] - pivot[i]));
            mid = [pivot[0] + x * cos - y * sin, pivot[1] + x * sin + y * cos];
            place(n, [mid[0] - size[0] / 2.0, mid[1] - size[1] / 2.0, size[0], size[1]].map(|v| v.round() as i64), "");
            if n.name() != "graphicFrame" { if let Some(x) = frame(n) { lay(x, rot + g.rot, flip) } }
        });
    }
    l
}
