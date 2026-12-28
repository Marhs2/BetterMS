//! 화면 전환과 애니메이션. PowerPoint가 적는 모양 그대로 적고, 있던 것은 건드리지 않는다.

use super::shape::{each, spots, Sheet};
use super::*;

const BOX: [&str; 6] = ["stCondLst", "endCondLst", "endSync", "iterate", "childTnLst", "subTnLst"];

fn wraps(n: &Node, name: &str) -> bool { n.name() == "AlternateContent" && n.kids.iter().any(|k| k.c(name).is_some()) }

/// 전환을 바꾼다. 언제 넘어가는지와 소리는 그대로 둔다.
pub(super) fn trans(s: &mut Sheet, way: &str) -> Res<()> {
    let kind = match way { "" => "", "fade" => "<p:fade/>", "push" => "<p:push dir=\"u\"/>", "wipe" => "<p:wipe/>", "cover" => "<p:cover/>", _ => return Err(ODD.into()) };
    let root = s.root()?;
    let at = root.kids.iter().position(|k| k.name() == "transition" || wraps(k, "transition"));
    let old = at.map(|i| root.kids.remove(i));
    // 새 전환은 두 벌로 적혀 있다. 앞의 것이 온전하다.
    let old = old.and_then(|o| if o.name() == "transition" { Some(o) } else { o.kids.into_iter().find_map(|mut k| Some(k.kids.remove(k.kids.iter().position(|t| t.name() == "transition")?))) });
    let when: String = ["advClick", "advTm"].iter().filter_map(|a| Some(format!(" {a}=\"{}\"", esc(&old.as_ref()?.a(a)?)))).collect();
    let sound = old.and_then(|o| o.kids.into_iter().find(|k| k.name() == "sndAc"));
    if kind.is_empty() && when.is_empty() && sound.is_none() { return Ok(()) }
    let mut new = s.say(&format!("<p:transition spd=\"med\"{when}>{kind}</p:transition>"));
    new.kids.extend(sound);
    let root = s.root()?;
    match at { Some(i) => root.kids.insert(i, new), None => root.set(&["cSld", "clrMapOvr", "transition", "timing", "extLst"], "transition", Some(new)) }
    Ok(())
}

fn deep<'a>(n: &'a mut Node, path: &[&str]) -> Option<&'a mut Node> { path.iter().try_fold(n, |n, k| n.c_mut(k)) }
/// 차례로 일어나는 움직임들이 든 `cTn`
fn main(root: &mut Node) -> Option<&mut Node> {
    deep(root, &["timing", "tnLst", "par", "cTn", "childTnLst"])?.kids.iter_mut().filter(|k| k.name() == "seq").filter_map(|s| s.c_mut("cTn")).find(|c| c.a("nodeType").as_deref() == Some("mainSeq"))
}
/// 도형의 번호. 두 벌로 적은 도형은 앞의 것을 따른다.
fn own(n: &mut Node) -> Option<String> {
    let mut id = None;
    each(n, &mut |n| if id.is_none() { id = n.kids.iter().find_map(|k| k.c("cNvPr")?.a("id")) });
    id
}
fn aims(n: &Node, l: &[String]) -> bool { n.name() == "spTgt" && n.a("spid").is_some_and(|i| l.contains(&i)) || n.kids.iter().any(|k| aims(k, l)) }
/// `cTn`들을 모두 본다.
fn times(n: &Node, f: &mut dyn FnMut(&Node)) {
    if n.name() == "cTn" { f(n) }
    n.kids.iter().for_each(|k| times(k, f));
}
/// 시작하고 끝날 때까지(ms). 눌러야 시작하는 것은 0부터 센다.
fn end(n: &Node) -> f64 {
    let Some(c) = n.c("cTn").or_else(|| n.c("cBhvr")?.c("cTn")) else { return 0.0 };
    let num = |n: &Node, k: &str| n.a(k).and_then(|v| v.parse::<f64>().ok());
    let wait = c.c("stCondLst").and_then(|l| l.kids.iter().find_map(|k| num(k, "delay"))).unwrap_or(0.0);
    let back = if matches!(c.a("autoRev").as_deref(), Some("1" | "true")) { 2.0 } else { 1.0 };
    // 보이고 숨기는 것은 1ms로 적지만 걸리는 시간이 아니다.
    let long = num(c, "dur").filter(|d| *d > 1.0).unwrap_or(0.0) * back * num(c, "repeatCount").map_or(1.0, |r| r / 1000.0);
    wait + c.c("childTnLst").iter().flat_map(|l| &l.kids).map(end).fold(long, f64::max)
}
fn bare(n: &Node) -> bool { n.kids.iter().all(|k| k.name().is_empty()) }

/// 효과 하나. `id="@"`에는 나중에 번호를 매긴다.
fn effect(fx: &str, spid: &str, group: &str, start: &str) -> Option<String> {
    let to = format!("<p:tgtEl><p:spTgt spid=\"{}\"/></p:tgtEl>", esc(spid));
    let show = |on: bool, at: u32| format!("<p:set><p:cBhvr><p:cTn id=\"@\" dur=\"1\" fill=\"hold\"><p:stCondLst><p:cond delay=\"{at}\"/></p:stCondLst></p:cTn>{to}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val=\"{}\"/></p:to></p:set>", if on { "visible" } else { "hidden" });
    let blend = |way: &str, look: &str| format!("<p:animEffect transition=\"{way}\" filter=\"{look}\"><p:cBhvr><p:cTn id=\"@\" dur=\"500\"/>{to}</p:cBhvr></p:animEffect>");
    let slide = |axis: &str, a: &str, b: &str| format!("<p:anim calcmode=\"lin\" valueType=\"num\"><p:cBhvr additive=\"base\"><p:cTn id=\"@\" dur=\"500\" fill=\"hold\"/>{to}<p:attrNameLst><p:attrName>{axis}</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm=\"0\"><p:val><p:strVal val=\"{a}\"/></p:val></p:tav><p:tav tm=\"100000\"><p:val><p:strVal val=\"{b}\"/></p:val></p:tav></p:tavLst></p:anim>");
    let scale = |time: &str, by: u32| format!("<p:animScale><p:cBhvr><p:cTn id=\"@\" {time} fill=\"hold\"/>{to}</p:cBhvr><p:by x=\"{by}\" y=\"{by}\"/></p:animScale>");
    let (id, class, side, body) = match fx {
        "in-appear" => (1, "entr", 0, show(true, 0)),
        "in-fade" => (10, "entr", 0, show(true, 0) + &blend("in", "fade")),
        "in-fly" => (2, "entr", 4, [show(true, 0), slide("ppt_x", "#ppt_x", "#ppt_x"), slide("ppt_y", "1+#ppt_h/2", "#ppt_y")].concat()),
        "in-wipe" => (22, "entr", 8, show(true, 0) + &blend("in", "wipe(left)")),
        "out-appear" => (1, "exit", 0, show(false, 0)),
        "out-fade" => (10, "exit", 0, blend("out", "fade") + &show(false, 499)),
        "out-fly" => (2, "exit", 4, [slide("ppt_x", "ppt_x", "ppt_x"), slide("ppt_y", "ppt_y", "1+ppt_h/2"), show(false, 499)].concat()),
        "out-wipe" => (22, "exit", 8, blend("out", "wipe(left)") + &show(false, 499)),
        "em-pulse" => (26, "emph", 0, format!("<p:animEffect transition=\"out\" filter=\"fade\"><p:cBhvr><p:cTn id=\"@\" dur=\"500\" tmFilter=\"0, 0; .2, .5; .8, .5; 1, 0\"/>{to}</p:cBhvr></p:animEffect>") + &scale("dur=\"250\" autoRev=\"1\"", 105_000)),
        "em-grow" => (6, "emph", 0, scale("dur=\"1000\"", 150_000)),
        _ => return None,
    };
    Some(format!("<p:par><p:cTn id=\"@\" presetID=\"{id}\" presetClass=\"{class}\" presetSubtype=\"{side}\" fill=\"hold\"{group} nodeType=\"{start}Effect\"><p:stCondLst><p:cond delay=\"0\"/></p:stCondLst><p:childTnLst>{body}</p:childTnLst></p:cTn></p:par>"))
}

/// 고른 도형에 움직임을 하나씩 더한다. 둘째부터는 첫째와 함께 움직인다. `when`: click | with | after
pub(super) fn add(s: &mut Sheet, pick: &[usize], ask: &Value) -> Res<()> {
    let (a, p, r) = (s.a.clone(), s.p.clone(), s.r.clone());
    let say = |xml: &str, next: &mut u64| {
        let mut o = String::new();
        for (i, part) in xml.split("id=\"@\"").enumerate() {
            if i > 0 { o += &format!("id=\"{next}\""); *next += 1 }
            o += part;
        }
        Sheet { kids: vec![], a: a.clone(), p: p.clone(), r: r.clone() }.say(&o)
    };
    let floor = s.floor()?;
    let all = spots(floor);
    let mut who = vec![];
    for i in pick {
        let n = &mut floor.kids[all[*i]];
        let id = own(n).ok_or(ODD)?;
        let (mut text, mut back) = (false, false);
        each(n, &mut |n| {
            text = n.name() == "sp";
            back = n.c("style").is_some() || n.c("spPr").is_some_and(|p| p.kids.iter().any(|k| matches!(k.name(), "ln" | "solidFill" | "gradFill" | "blipFill" | "pattFill")));
        });
        who.push((id, text, back));
    }
    let root = s.root()?;
    if root.kids.iter().any(|k| wraps(k, "timing")) { return Err("이 슬라이드의 애니메이션은 아직 고칠 수 없는 방식입니다.".into()) }
    let mut next = 1;
    root.kids.iter().for_each(|k| times(k, &mut |c| next = next.max(c.a("id").and_then(|i| i.parse::<u64>().ok()).unwrap_or(0) + 1)));
    if main(root).is_none() {
        let edge = |n: &str, e: &str| format!("<p:{n}CondLst><p:cond evt=\"{e}\" delay=\"0\"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:{n}CondLst>");
        let seq = format!("<p:seq concurrent=\"1\" nextAc=\"seek\"><p:cTn id=\"@\" dur=\"indefinite\" nodeType=\"mainSeq\"><p:childTnLst></p:childTnLst></p:cTn>{}{}</p:seq>", edge("prev", "onPrev"), edge("next", "onNext"));
        let whole = format!("<p:tnLst><p:par><p:cTn id=\"@\" dur=\"indefinite\" restart=\"never\" nodeType=\"tmRoot\"><p:childTnLst>{seq}</p:childTnLst></p:cTn></p:par></p:tnLst>");
        if root.c("timing").is_none() { root.set(&["cSld", "clrMapOvr", "transition", "timing", "extLst"], "timing", Some(say("<p:timing></p:timing>", &mut next))) }
        let t = root.c_mut("timing").unwrap();
        if t.c("tnLst").is_none_or(bare) { t.set(&["tnLst", "bldLst", "extLst"], "tnLst", Some(say(&whole, &mut next))) } else {
            // 영상만 있는 슬라이드. 주 순서는 맨 앞에 온다.
            let c = deep(t, &["tnLst", "par", "cTn"]).ok_or(ODD)?;
            if c.c("childTnLst").is_none() { c.set(&BOX, "childTnLst", Some(say("<p:childTnLst></p:childTnLst>", &mut next))) }
            c.c_mut("childTnLst").unwrap().hold().insert(0, say(&seq, &mut next));
        }
    }
    for (k, (id, text, back)) in who.iter().enumerate() {
        let when = if k > 0 { "with" } else { ask["when"].as_str().unwrap_or("click") };
        let m = main(root).ok_or(ODD)?;
        let (seq, mut group) = (m.a("id").unwrap_or_default(), 0);
        times(m, &mut |c| if c.a("presetClass").is_some() && aims(c, std::slice::from_ref(id)) { group = group.max(c.a("grpId").and_then(|g| g.parse::<u32>().ok()).map_or(0, |g| g + 1)) });
        let fx = effect(ask["fx"].as_str().unwrap_or(""), id, &if *text { format!(" grpId=\"{group}\"") } else { String::new() }, when).ok_or(ODD)?;
        let wait = |at: f64, more: &str, inner: &str| format!("<p:par><p:cTn id=\"@\" fill=\"hold\"><p:stCondLst><p:cond delay=\"{}\"/>{more}</p:stCondLst><p:childTnLst>{inner}</p:childTnLst></p:cTn></p:par>", if at < 0.0 { "indefinite".into() } else { at.round().to_string() });
        if m.c("childTnLst").is_none() { m.set(&BOX, "childTnLst", Some(say("<p:childTnLst></p:childTnLst>", &mut next))) }
        let l = m.c_mut("childTnLst").unwrap();
        let last = l.kids.iter_mut().rfind(|k| k.name() == "par").and_then(|p| deep(p, &["cTn", "childTnLst"]));
        match last.filter(|_| when != "click") {
            Some(l) => {
                let at = l.kids.iter().map(end).fold(0.0, f64::max);
                let near = l.kids.iter_mut().rfind(|k| k.name() == "par").and_then(|p| p.c_mut("cTn")).filter(|c| c.a("presetClass").is_none()).and_then(|c| c.c_mut("childTnLst"));
                match near.filter(|_| when == "with") { Some(l) => l.hold().push(say(&fx, &mut next)), None => { let new = say(&wait(at, "", &fx), &mut next); l.hold().push(new) } }
            }
            // 맨 처음의 것이 누르기를 기다리지 않으면 슬라이드가 나올 때 시작한다.
            None => {
                let more = if when == "click" { String::new() } else { format!("<p:cond evt=\"onBegin\" delay=\"0\"><p:tn val=\"{}\"/></p:cond>", esc(&seq)) };
                l.hold().push(say(&wait(-1.0, &more, &wait(0.0, "", &fx)), &mut next));
            }
        }
        if *text {
            let t = root.c_mut("timing").unwrap();
            if t.c("bldLst").is_none() { t.set(&["tnLst", "bldLst", "extLst"], "bldLst", Some(say("<p:bldLst></p:bldLst>", &mut next))) }
            t.c_mut("bldLst").unwrap().hold().push(say(&format!("<p:bldP spid=\"{}\" grpId=\"{group}\"{}/>", esc(id), if *back { " animBg=\"1\"" } else { "" }), &mut next));
        }
    }
    Ok(())
}

pub(super) fn off(s: &mut Sheet, pick: &[usize]) -> Res<()> {
    let floor = s.floor()?;
    let all = spots(floor);
    let l: Vec<String> = pick.iter().filter_map(|i| own(&mut floor.kids[all[*i]])).collect();
    drop(s.root()?, &l);
    Ok(())
}

/// 차례에서 도형들의 움직임을 뺀다. 영상과 소리를 트는 일은 남긴다.
pub(super) fn drop(root: &mut Node, gone: &[String]) {
    fn cut(l: &mut Node, gone: &[String]) -> bool {
        let had = l.kids.len();
        let mut hit = false;
        l.kids.retain_mut(|k| {
            let Some(c) = k.c_mut("cTn") else { return true };
            if let Some(class) = c.a("presetClass") { return class == "mediacall" || !aims(c, gone) }
            let Some(l) = c.c_mut("childTnLst") else { return true };
            let now = cut(l, gone);
            hit |= now;
            !now || !bare(l)
        });
        hit || had > l.kids.len()
    }
    fn first(n: &mut Node) -> Option<&mut Node> {
        let c = n.c_mut("cTn")?;
        if c.a("presetClass").is_some() { return Some(c) }
        c.c_mut("childTnLst")?.kids.iter_mut().find_map(first)
    }
    let Some(l) = main(root).and_then(|m| m.c_mut("childTnLst")) else { return };
    let mut hit = false;
    l.kids.retain_mut(|p| {
        let Some(l) = deep(p, &["cTn", "childTnLst"]) else { return true };
        if !cut(l, gone) { return true }
        hit = true;
        if bare(l) { return false }
        // 빠진 만큼 뒤의 것을 당긴다.
        let mut at = 0.0;
        for k in l.kids.iter_mut().filter(|k| k.name() == "par") {
            if let Some(c) = deep(k, &["cTn", "stCondLst"]).filter(|c| c.kids.len() == 1).and_then(|c| c.c_mut("cond")).filter(|c| c.a("delay").is_some_and(|d| d.parse::<f64>().is_ok())) { c.open = with_attr(&c.open, "delay", &f64::round(at).to_string()) }
            at = end(k).max(at);
        }
        // 누를 때 시작하던 것이 빠지면 그다음 것이 누르기를 이어받는다.
        let auto = deep(p, &["cTn", "stCondLst"]).is_some_and(|c| c.kids.iter().any(|k| k.a("evt").is_some()));
        if let Some(c) = first(p).filter(|c| !auto && matches!(c.a("nodeType").as_deref(), Some("withEffect" | "afterEffect"))) { c.open = with_attr(&c.open, "nodeType", "clickEffect") }
        true
    });
    if !hit { return }
    let empty = bare(l);
    let Some(t) = root.c_mut("timing") else { return };
    if let Some(b) = t.c_mut("bldLst") {
        b.kids.retain(|k| !k.a("spid").is_some_and(|i| gone.contains(&i)));
        if bare(b) { t.kids.retain(|k| k.name() != "bldLst") }
    }
    let Some(l) = deep(t, &["tnLst", "par", "cTn", "childTnLst"]).filter(|_| empty) else { return };
    l.kids.retain(|k| k.c("cTn").and_then(|c| c.a("nodeType")).as_deref() != Some("mainSeq"));
    if bare(l) { root.kids.retain(|k| k.name() != "timing") }
}
