//! PowerPoint: 슬라이드 → 레이아웃 → 마스터 상속을 풀어 고정 크기 HTML로 만든다.

use compact_str::format_compact;
use crate::drawing::{self, Dc, Inherit};
use crate::ooxml::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

mod edit;
pub use edit::Deck;

/// 레이아웃 또는 마스터 한 장.
struct Sheet {
    x: El,
    rels: Rels,
}

struct Master {
    sheet: Sheet,
    theme: Theme,
}

/// `seats`이면 글자마다 어디인지(`data-o`), 맨 바깥 도형마다 몇 번째인지(`data-i`)를 붙인다. 고칠 때 쓴다.
pub fn open(pkg: &Package, seats: bool) -> Res<Value> {
    let main = pkg.main_part().ok_or("프레젠테이션 본문을 찾을 수 없습니다.")?;
    let pres = pkg.xml(&main).ok_or("프레젠테이션 본문을 읽을 수 없습니다.")?;
    let rels = pkg.rels(&main);
    let size = pres.c("sldSz");
    let dim = |n: &str, d: f64| size.and_then(|s| s.num(n)).unwrap_or(d) / 9525.0;
    let (w, h) = (dim("cx", 12_192_000.0), dim("cy", 6_858_000.0));
    let table_styles = rel_of(&rels, "tableStyles").and_then(|p| pkg.xml(p));
    let default_text = pres.c("defaultTextStyle");

    let who = authors(pkg, &rels);

    let ids = Cell::new(0);
    let mut layouts: HashMap<String, Rc<Sheet>> = HashMap::new();
    let mut masters: HashMap<String, Rc<Master>> = HashMap::new();
    let mut slides = vec![];
    // 구역은 슬라이드를 고유 번호로 가리킨다.
    let mut place = HashMap::new();
    for (i, sid) in pres.c("sldIdLst").iter().flat_map(|l| l.cs("sldId")).enumerate() {
        let Some(path) = sid.a("r:id").and_then(|r| rels.get(r)).map(|r| r.target.clone()) else { continue };
        place.insert(sid.a("id").unwrap_or(""), slides.len());
        let part = path.rsplit('/').next().unwrap_or("");
        let Some(mut x) = pkg.xml(&path) else {
            slides.push(json!({ "html": "<div class=\"noimg\">이 슬라이드는 파일이 손상되어 읽을 수 없습니다.</div>", "title": "읽을 수 없는 슬라이드", "part": part }));
            continue;
        };
        let srels = pkg.rels(&path);
        let layout = rel_of(&srels, "slideLayout").map(|p| {
            layouts.entry(p.into()).or_insert_with(|| Rc::new(Sheet { x: pkg.xml(p).unwrap_or_default(), rels: pkg.rels(p) })).clone()
        });
        let master = layout.as_ref().and_then(|l| rel_of(&l.rels, "slideMaster")).map(|p| {
            masters
                .entry(p.into())
                .or_insert_with(|| {
                    let sheet = Sheet { x: pkg.xml(p).unwrap_or_default(), rels: pkg.rels(p) };
                    let theme = Theme::load(pkg, rel_of(&sheet.rels, "theme")).with_map(sheet.x.c("clrMap"));
                    Rc::new(Master { sheet, theme })
                })
                .clone()
        });
        let (steps, auto) = steps(&mut x);
        if seats {
            seat(&mut x, slides.len(), layout.as_ref().map(|l| &l.x));
        }
        let html = slide(pkg, &x, &srels, layout.as_deref(), master.as_deref(), &ids, i + 1, table_styles.as_ref(), default_text, w, h);
        let mut o = json!({ "html": html, "title": title(&x), "part": part, "hidden": matches!(x.a("show"), Some("0" | "false")) });
        // 있는 것만 보낸다. 대부분의 슬라이드에는 아무것도 없다.
        let mut put = |k: &str, v: Value, on: bool| if on { o[k] = v };
        let notes = notes(pkg, &srels);
        put("notes", json!(notes), !notes.is_empty());
        put("steps", json!(steps), !steps.is_empty());
        put("auto", json!(true), auto);
        let trans = transition(&x);
        put("trans", json!(trans), !trans.is_empty());
        let talk = comments(pkg, &srels, &who);
        put("comments", json!(talk), !talk.is_empty());
        slides.push(o);
        pkg.size.check()?;
    }
    if slides.is_empty() {
        return Err("슬라이드가 없는 프레젠테이션입니다.".into());
    }
    let list = pres.find("sectionLst");
    let sections: Vec<Value> = list
        .iter()
        .flat_map(|l| l.cs("section"))
        .filter_map(|s| {
            let at = s.c("sldIdLst")?.cs("sldId").find_map(|i| place.get(i.a("id")?))?;
            Some(json!({ "name": s.a("name").unwrap_or(""), "at": at }))
        })
        .collect();
    Ok(json!({ "type": "slides", "w": w, "h": h, "slides": slides, "sections": sections }))
}

/// 고칠 때 쓰는 번호를 붙인다. `edit`이 세는 차례와 같다.
fn seat(x: &mut El, no: usize, layout: Option<&El>) {
    crate::docx::seated(x, &mut ((no as u32) << 16));
    let Some(t) = x.kids.iter_mut().find(|k| k.name == "cSld").and_then(|c| c.kids.iter_mut().find(|k| k.name == "spTree")) else { return };
    for (i, k) in t.kids.iter_mut().filter(|k| edit::KINDS.contains(&k.name.as_str())).enumerate() {
        let all = if k.name == "AlternateContent" { k.kids.iter_mut().flat_map(|c| &mut c.kids).collect() } else { vec![k] };
        for k in all {
            let empty = k.c("txBody").is_some_and(|b| plain(b).is_empty());
            let known = ph(k).map(|p| layout.and_then(|l| find_ph(l, p)).and_then(ph).unwrap_or(p));
            let what = known.filter(|_| empty).map(|p| match p.a("type").unwrap_or("body") {
                "title" | "ctrTitle" => "제목을 입력하세요",
                "subTitle" => "부제목을 입력하세요",
                _ => "내용을 입력하세요",
            });
            k.attrs.push(("data-i".into(), format_compact!("{i}")));
            k.attrs.push(("data-kind".into(), k.name.clone()));
            k.attrs.extend(what.map(|w| ("data-ask".into(), w.into())));
        }
    }
}

// ───────────────────────── 노트·메모 ─────────────────────────

/// 발표자 노트. 문단마다 한 줄.
fn notes(pkg: &Package, rels: &Rels) -> String {
    let Some(x) = rel_of(rels, "notesSlide").and_then(|p| pkg.xml(p)) else { return String::new() };
    let Some(tree) = x.at("cSld/spTree") else { return String::new() };
    let body = boxes(tree).filter(|s| ph(s).is_some_and(|p| kind(p) == "body"));
    body.filter_map(|s| s.c("txBody")).map(plain).collect::<Vec<_>>().join("\n").trim().into()
}

fn plain(body: &El) -> String {
    let line = |p: &El| -> String { p.kids.iter().map(|r| said(r, if r.name == "br" { "\n" } else { "" })).collect() };
    body.cs("p").map(line).collect::<Vec<_>>().join("\n")
}

/// 메모를 쓴 사람: 번호 → 이름. 옛 메모와 요즘 메모가 파일을 따로 쓴다.
fn authors(pkg: &Package, rels: &Rels) -> HashMap<String, String> {
    let lists = ["commentAuthors", "authors"].iter().filter_map(|k| pkg.xml(rel_of(rels, k)?));
    lists.flat_map(|x| x.kids).filter_map(|a| Some((a.a("id")?.to_string(), a.a("name")?.to_string()))).collect()
}

/// [{ who, when, text, re }]. `re`는 답글이라는 표시.
fn comments(pkg: &Package, rels: &Rels, who: &HashMap<String, String>) -> Vec<Value> {
    let mut out = vec![];
    let mut paths: Vec<&str> = rels.values().filter(|r| r.kind == "comments").map(|r| r.target.as_str()).collect();
    paths.sort_unstable();
    for x in paths.into_iter().filter_map(|p| pkg.xml(p)) {
        let mut add = |c: &El, re: bool| {
            let text = c.c("text").map(|t| t.text.clone()).or(c.c("txBody").map(plain)).unwrap_or_default();
            let when = c.a("dt").or(c.a("created")).unwrap_or("");
            let who = c.a("authorId").and_then(|a| who.get(a)).map_or("이름 없음", String::as_str);
            let re = re || c.find("parentCm").is_some();
            pkg.size.add(who.len() + 200);
            if !pkg.size.full(0) {
                out.push(json!({ "who": who, "when": when, "text": text.trim(), "re": re }));
            }
        };
        for c in x.cs("cm") {
            add(c, false);
            c.c("replyLst").iter().flat_map(|l| l.cs("reply")).for_each(|r| add(r, true));
        }
    }
    out
}

// ───────────────────────── 움직임 ─────────────────────────

/// 화면이 흉내 낼 수 있는 전환 하나: `cut`, `fade`, `push-방향`(밀기), `over-방향`(덮기), `wipe-방향`(닦기). 비어 있으면 문서에 없는 것이다.
fn transition(x: &El) -> String {
    let alt = |n: &str| x.cs("AlternateContent").find_map(|a| a.c(n)?.c("transition"));
    let Some(t) = x.c("transition").or_else(|| alt("Fallback")).or_else(|| alt("Choice")) else { return String::new() };
    let Some(k) = t.kids.iter().find(|k| !matches!(k.name.as_str(), "sndAc" | "extLst")) else { return "cut".into() };
    match k.name.as_str() {
        "cut" => "cut".into(),
        n @ ("push" | "cover" | "pull" | "wipe") => format!("{}-{}", match n { "cover" => "over", "wipe" => n, _ => "push" }, k.a("dir").and_then(|d| d.chars().next()).filter(|d| "lrud".contains(*d)).unwrap_or('l')),
        _ => "fade".into(),
    }
}

/// 움직임 하나. 화면은 `act`만 정확히 지키고 모양(`fx`)은 네 가지로 줄여 보인다. 커진 채로 남는 강조는 `grow`이고 `to`가 그 배율이다.
struct Fx {
    /// 도형 번호와, 문단만 움직일 때 그 범위
    shape: String,
    part: Value,
    /// in | out | em(강조) | mv(이동) | play | stop | toggle(영상·소리)
    act: &'static str,
    fx: &'static str,
    /// 들어오는 방향 (1 위, 2 오른쪽, 4 아래, 8 왼쪽)
    from: u32,
    at: f64,
    ms: f64,
    to: (f64, f64),
}

/// `p:timing`의 주 순서를 "누를 때마다 일어나는 일"의 목록으로 바꾸고, 움직이는 도형에 `data-s` 표시를 단다.
/// 두 번째 값은 첫 단계가 누르지 않아도 저절로 시작하는지다.
/// 해석하지 못한 움직임은 버린다. 버려진 도형은 처음부터 보이므로 내용이 숨는 일은 없다.
// shortcut: 도형을 눌러 시작하는 움직임(트리거)은 처음부터 보인다. 퀴즈 문서에 필요해지면 순서를 도형마다 따로 둔다.
fn steps(x: &mut El) -> (Vec<Vec<Value>>, bool) {
    let root = x.at("timing/tnLst/par/cTn/childTnLst");
    let main = root.into_iter().flat_map(|l| l.cs("seq")).filter_map(|s| s.c("cTn")).find(|c| c.a("nodeType") == Some("mainSeq"));
    let Some(list) = main.and_then(|c| c.c("childTnLst")) else { return (vec![], false) };
    let mut auto = false;
    let mut out: Vec<Vec<Fx>> = vec![];
    for (i, p) in list.cs("par").enumerate() {
        let mut one = vec![];
        effects(p, 0.0, &mut one);
        if i == 0 {
            auto = first_effect(p).is_some_and(|c| c.a("nodeType") != Some("clickEffect"));
        }
        out.push(one);
    }
    let ids: HashSet<String> = out.iter().flatten().map(|f| f.shape.clone()).collect();
    let mut found = HashSet::new();
    if let Some(t) = x.kids.iter_mut().find(|k| k.name == "cSld").and_then(|c| c.kids.iter_mut().find(|k| k.name == "spTree")) {
        mark(t, &ids, &mut found);
    }
    // 이미 보이는 것을 또 보이게 하는 일(차트를 나눠 보이기 등)은 뺀다. 눌렀는데 아무 일도 없는 단계가 없어진다.
    let mut shown: HashMap<(String, String), bool> = HashMap::new();
    let mut keep = |f: &Fx| {
        let on = match f.act {
            "in" => true,
            "out" => false,
            _ => return true,
        };
        let was = shown.insert((f.shape.clone(), f.part.to_string()), on);
        was.unwrap_or(!on) != on
    };
    let mut steps: Vec<Vec<Value>> = vec![];
    for (i, one) in out.into_iter().enumerate() {
        let one: Vec<Fx> = one.into_iter().filter(|f| found.contains(&f.shape) && keep(f)).collect();
        if one.is_empty() {
            auto &= i > 0;
            continue;
        }
        steps.push(one.iter().map(|f| json!({ "s": f.shape, "p": f.part, "do": f.act, "fx": f.fx, "from": f.from, "at": f.at, "ms": f.ms, "to": f.to })).collect());
    }
    auto &= !steps.is_empty();
    (steps, auto)
}

fn first_effect(t: &El) -> Option<&El> {
    let c = t.c("cTn")?;
    if c.a("presetClass").is_some() {
        return Some(c);
    }
    c.c("childTnLst")?.kids.iter().find_map(first_effect)
}

fn effects(t: &El, at: f64, out: &mut Vec<Fx>) {
    let Some(c) = t.c("cTn") else { return };
    let wait = c.c("stCondLst").and_then(|l| l.cs("cond").find_map(|c| c.num("delay"))).unwrap_or(0.0);
    let at = at + wait.clamp(0.0, 60_000.0);
    let Some(list) = c.c("childTnLst") else { return };
    let Some(class) = c.a("presetClass") else { return list.kids.iter().for_each(|k| effects(k, at, out)) };
    let target = list.kids.iter().find_map(|k| k.at("cBhvr/tgtEl/spTgt").or(k.at("cMediaNode/tgtEl/spTgt")));
    let Some((target, shape)) = target.and_then(|t| Some((t, t.a("spid")?.to_string()))) else { return };
    let part = match target.kids.first() {
        None => Value::Null,
        Some(k) if k.name == "bg" => json!("bg"),
        Some(k) if k.name == "txEl" => match k.c("pRg").and_then(|r| Some([r.num("st")?, r.num("end")?])) {
            Some(r) => json!(r),
            None => return,
        },
        // 차트·SmartArt의 일부: 처음 나올 때 통째로 보이고, 일부만 사라지는 것은 따르지 않는다.
        Some(_) if class == "entr" => Value::Null,
        Some(_) => return,
    };
    let mut to = (0.0, 0.0);
    let act = match class {
        "entr" => "in",
        "exit" => "out",
        "emph" => "em",
        "path" => {
            // 길의 모양은 버리고 끝나는 자리만 지킨다. 좌표는 슬라이드 크기에 대한 비율이다.
            let path = list.kids.iter().find_map(|k| k.a("path")).unwrap_or("");
            let n: Vec<f64> = path.split(|c: char| c.is_whitespace() || c == ',').filter_map(num).collect();
            let [.., x, y] = n[..] else { return };
            to = if path.contains(['Z', 'z']) { (0.0, 0.0) } else { (x.clamp(-5.0, 5.0), y.clamp(-5.0, 5.0)) };
            "mv"
        }
        "mediacall" => match list.kids.iter().find_map(|k| k.a("cmd")).unwrap_or("") {
            c if c.starts_with("play") => "play",
            "togglePause" => "toggle",
            _ => "stop",
        },
        _ => return,
    };
    let big = list.kids.iter().filter(|k| k.name == "animScale" && class == "emph" && k.at("cBhvr/cTn").is_none_or(|c| c.a("autoRev").is_none())).find_map(|k| Some((k.c("by")?.num("x")? / 1e5, k.c("by")?.num("y")? / 1e5)));
    if let Some((x, y)) = big { to = (x.clamp(0.0, 10.0), y.clamp(0.0, 10.0)) }
    let fx = match c.num("presetID").unwrap_or(0.0) as u32 {
        _ if big.is_some() => "grow",
        _ if act != "in" && act != "out" => "",
        1 => "appear",
        2 | 7 | 12 | 37 | 42 | 47 => "fly",
        3 | 5 | 18 | 22 => "wipe",
        _ => "fade",
    };
    let from = c.num("presetSubtype").unwrap_or(0.0) as u32;
    let ms = list.kids.iter().filter_map(|k| k.at("cBhvr/cTn")?.num("dur")).fold(0.0, f64::max).min(10_000.0);
    out.push(Fx { shape, part, act, fx, from, at, ms, to });
}

/// 움직이는 도형과 그 문단에 표시를 단다. `drawing`이 이 표시를 HTML로 옮긴다.
fn mark(t: &mut El, ids: &HashSet<String>, found: &mut HashSet<String>) {
    for k in &mut t.kids {
        let id = k.kids.iter().find_map(|n| n.c("cNvPr")?.a("id")).filter(|i| ids.contains(*i)).map(String::from);
        if let Some(id) = id {
            let body = k.kids.iter_mut().find(|b| b.name == "txBody");
            for (i, p) in body.into_iter().flat_map(|b| b.kids.iter_mut().filter(|p| p.name == "p")).enumerate() {
                p.attrs.push(("data-p".into(), format_compact!("{i}")));
            }
            k.attrs.push(("data-s".into(), id.as_str().into()));
            found.insert(id);
        }
        mark(k, ids, found);
    }
}

// ───────────────────────── 슬라이드 ─────────────────────────

fn title(x: &El) -> String {
    let is_title = |s: &&El| ph(s).is_some_and(|p| matches!(p.a("type"), Some("title" | "ctrTitle")));
    let Some(sp) = x.at("cSld/spTree").and_then(|t| boxes(t).find(is_title)) else { return String::new() };
    let runs = sp.c("txBody").into_iter().flat_map(|b| b.cs("p")).flat_map(|p| p.kids.iter());
    runs.map(|r| said(r, " ")).collect::<String>().trim().into()
}

/// 시트에 놓인 글상자들. PowerPoint는 수식이 든 글상자를 통째로 `AlternateContent`에 싼다.
fn boxes(tree: &El) -> impl Iterator<Item = &El> {
    tree.kids.iter().flat_map(|k| if k.name == "AlternateContent" { k.c("Choice").map_or(&[][..], |c| &c.kids) } else { std::slice::from_ref(k) }).filter(|k| k.name == "sp")
}

/// 글자로만 적는 곳(슬라이드 이름, 노트)에 쓸 글 조각의 글자. 수식은 풀어 쓰면 뜻이 달라지므로 있다는 것만 적는다.
fn said<'a>(r: &'a El, other: &'a str) -> &'a str {
    if r.name == "m" { "[수식]" } else { r.c("t").map_or(other, |t| &t.text) }
}

/// 자리표시자 정보 (`p:nvSpPr/p:nvPr/p:ph`).
fn ph(sp: &El) -> Option<&El> {
    sp.kids.iter().filter(|k| k.name.starts_with("nv")).find_map(|k| k.at("nvPr/ph"))
}

fn kind(p: &El) -> &str {
    match p.a("type").unwrap_or("body") {
        "ctrTitle" => "title",
        "subTitle" | "obj" => "body",
        k => k,
    }
}

/// 같은 자리표시자를 번호(idx)로, 없으면 종류로 찾는다.
fn find_ph<'a>(sheet: &'a El, want: &El) -> Option<&'a El> {
    let all: Vec<&El> = sheet.at("cSld/spTree")?.kids.iter().filter(|s| ph(s).is_some()).collect();
    let idx = want.a("idx").filter(|i| *i != "0");
    let by_idx = idx.and_then(|i| all.iter().find(|s| ph(s).unwrap().a("idx") == Some(i)));
    by_idx.or_else(|| all.iter().find(|s| kind(ph(s).unwrap()) == kind(want))).copied()
}

#[allow(clippy::too_many_arguments)]
fn slide<'s>(
    pkg: &'s Package, x: &'s El, rels: &'s Rels, layout: Option<&'s Sheet>, master: Option<&'s Master>, ids: &'s Cell<u32>, no: usize,
    table_styles: Option<&'s El>, default_text: Option<&'s El>, w: f64, h: f64,
) -> String {
    let fallback = Theme::default();
    let base = master.map_or(&fallback, |m| &m.theme);
    let over = x.at("clrMapOvr/overrideClrMapping").or(layout.and_then(|l| l.x.at("clrMapOvr/overrideClrMapping")));
    let theme = base.with_map(over);
    let mx = master.map(|m| &m.sheet.x);

    let inherit = move |sp: &El| -> Inherit<'s> {
        let mut i = Inherit::default();
        let styles = mx.and_then(|m| m.c("txStyles"));
        if let Some(p) = ph(sp) {
            let from_layout = layout.and_then(|l| find_ph(&l.x, p));
            // 레이아웃이 종류를 더 정확히 안다 (슬라이드에는 idx만 있을 때가 많다).
            let known = from_layout.and_then(ph).unwrap_or(p);
            let from_master = mx.and_then(|m| find_ph(m, if p.a("type").is_some() { p } else { known }));
            for s in [from_layout, from_master].into_iter().flatten() {
                i.sp_pr.extend(s.c("spPr"));
                i.body.extend(s.at("txBody/bodyPr"));
                i.lst.extend(s.at("txBody/lstStyle"));
            }
            let style = match kind(known) {
                "title" => "titleStyle",
                "body" | "tbl" | "chart" | "dgm" | "pic" => "bodyStyle",
                _ => "otherStyle",
            };
            i.lst.extend(styles.and_then(|s| s.c(style)));
        } else {
            i.lst.extend(styles.and_then(|s| s.c("otherStyle")));
        }
        i.lst.extend(default_text);
        i
    };
    let none = |_: &El| Inherit::default();
    let base = Dc { pkg, theme: &theme, rels, ids, slide_no: no, table_styles, inherit: &none, text: None, chart_fill: None };
    let dc = |rels| Dc { rels, ..base };

    let mut out = String::new();
    let sheets = [Some((x, rels)), layout.map(|l| (&l.x, &l.rels)), master.map(|m| (&m.sheet.x, &m.sheet.rels))];
    if let Some((bg, r)) = sheets.iter().flatten().find_map(|(s, r)| Some((s.at("cSld/bg")?, *r))) {
        out += &drawing::backdrop(&dc(r), bg, w, h);
        pkg.size.add(out.len());
    }
    // 마스터·레이아웃의 장식 도형. 자리표시자는 틀일 뿐이라 그리지 않는다.
    let show = |s: Option<&El>| s.is_none_or(|s| !matches!(s.a("showMasterSp"), Some("0" | "false")));
    if show(Some(x)) {
        let master_layer = sheets[2].filter(|_| show(layout.map(|l| &l.x)));
        for (s, r) in [master_layer, sheets[1]].into_iter().flatten() {
            if let Some(t) = s.at("cSld/spTree") {
                let deco = El { kids: t.kids.iter().filter(|k| ph(k).is_none()).cloned().collect(), ..El::default() };
                out += &drawing::tree(&dc(r), &deco);
            }
        }
    }
    if let Some(t) = x.at("cSld/spTree") {
        out += &drawing::tree(&Dc { inherit: &|sp: &El| inherit(sp), ..base }, t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 단계마다 [효과 종류, 대상, 문단]을 넣어 PowerPoint가 쓰는 모양의 슬라이드를 만든다.
    fn sld(steps: &[&[(&str, &str, &str)]]) -> El {
        let fx = |i: usize, (class, id, inner): &(&str, &str, &str)| {
            let node = if i == 0 { "clickEffect" } else { "withEffect" };
            format!("<par><cTn presetID=\"10\" presetClass=\"{class}\" nodeType=\"{node}\"><stCondLst><cond delay=\"250\"/></stCondLst><childTnLst><set><cBhvr><cTn dur=\"1\"/><tgtEl><spTgt spid=\"{id}\">{inner}</spTgt></tgtEl></cBhvr></set><animEffect><cBhvr><cTn dur=\"500\"/><tgtEl><spTgt spid=\"{id}\"/></tgtEl></cBhvr></animEffect></childTnLst></cTn></par>")
        };
        let step = |s: &&[(&str, &str, &str)]| {
            let all: String = s.iter().enumerate().map(|(i, f)| fx(i, f)).collect();
            format!("<par><cTn><stCondLst><cond delay=\"indefinite\"/></stCondLst><childTnLst><par><cTn><childTnLst>{all}</childTnLst></cTn></par></childTnLst></cTn></par>")
        };
        let list: String = steps.iter().map(step).collect();
        let sp = |id| format!("<sp><nvSpPr><cNvPr id=\"{id}\"/></nvSpPr><txBody><p/><p/></txBody></sp>");
        parse_xml(&format!(
            "<sld><cSld><spTree>{}<grpSp>{}</grpSp></spTree></cSld><timing><tnLst><par><cTn><childTnLst><seq><cTn nodeType=\"mainSeq\"><childTnLst>{list}</childTnLst></cTn></seq></childTnLst></cTn></par></tnLst></timing></sld>",
            sp(2), sp(3)
        ))
        .unwrap()
    }

    #[test]
    fn a_slide_listed_too_often_ends_with_an_error() {
        let made = |n: usize, slide: &str, layout: &str| {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
            for (path, xml) in [
                ("_rels/.rels", "<R><Relationship Id='a' Type='x/officeDocument' Target='p.xml'/></R>".into()),
                ("_rels/p.xml.rels", "<R><Relationship Id='s' Type='x/slide' Target='s.xml'/></R>".into()),
                ("p.xml", format!("<presentation xmlns:r='x/officeDocument/relationships'><sldIdLst>{}</sldIdLst></presentation>", "<sldId r:id='s'/>".repeat(n))),
                ("_rels/s.xml.rels", "<R><Relationship Id='l' Type='x/slideLayout' Target='l.xml'/></R>".into()),
                ("s.xml", format!("<sld><cSld>{slide}</cSld></sld>")),
                ("l.xml", format!("<sldLayout><cSld>{layout}</cSld></sldLayout>")),
            ] {
                z.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
                std::io::Write::write_all(&mut z, xml.as_bytes()).unwrap();
            }
            open(&Package::open(1, z.finish().unwrap().into_inner()).unwrap(), false)
        };
        let text = format!("<spTree><sp><spPr><xfrm><off x='0' y='0'/><ext cx='9' cy='9'/></xfrm></spPr><txBody><p><r><t>{}</t></r></p></txBody></sp></spTree>", "가".repeat(40_000));
        let back = format!("<bg><bgPr><gradFill><gsLst>{}</gsLst></gradFill></bgPr></bg>", "<gs pos='0'><srgbClr val='FF0000'/></gs>".repeat(4000));
        for (slide, layout) in [(text.as_str(), ""), ("", back.as_str())] {
            assert_eq!(made(3, slide, layout).unwrap()["slides"].as_array().unwrap().len(), 3);
            assert!(made(100, slide, layout).unwrap_err().contains("너무 커서"));
        }
    }

    #[test]
    fn clicks_become_steps() {
        let p1 = "<txEl><pRg st=\"1\" end=\"1\"/></txEl>";
        let mut x = sld(&[&[("entr", "2", ""), ("exit", "3", "")], &[("entr", "2", p1)]]);
        let (s, auto) = steps(&mut x);
        assert_eq!((s.len(), auto), (2, false));
        assert_eq!((&s[0][0]["do"], &s[0][1]["do"], &s[0][0]["ms"], &s[0][0]["at"]), (&json!("in"), &json!("out"), &json!(500.0), &json!(250.0)));
        assert_eq!(s[1][0]["p"], json!([1.0, 1.0]));
        assert_eq!(x.at("cSld/spTree/grpSp/sp").unwrap().a("data-s"), Some("3"));
    }

    #[test]
    fn unknown_or_repeated_effects_never_hide_or_stall() {
        let chart = "<graphicEl><chart seriesIdx=\"0\"/></graphicEl>";
        // 없는 도형, 글자 단위, 차트의 일부: 눌러도 아무 일 없는 단계를 만들지 않는다.
        let mut x = sld(&[&[("entr", "99", "")], &[("entr", "2", "<txEl><charRg st=\"0\" end=\"3\"/></txEl>")], &[("entr", "3", chart)], &[("entr", "3", chart)], &[("exit", "3", chart)]]);
        assert_eq!(steps(&mut x).0.len(), 1);
        assert_eq!(steps(&mut parse_xml("<sld><timing/></sld>").unwrap()), (vec![], false));
    }

    #[test]
    fn names_and_notes_tell_where_an_equation_is() {
        let body = "<txBody><p><r><t>넓이는 </t></r><m><oMath><r><t>S</t></r></oMath></m></p><p><r><t>끝</t></r></p></txBody>";
        let sp = format!("<sp><nvSpPr><nvPr><ph type=\"title\"/></nvPr></nvSpPr>{body}</sp>");
        let x = parse_xml(&format!("<sld><cSld><spTree><AlternateContent><Choice>{sp}</Choice><Fallback/></AlternateContent></spTree></cSld></sld>")).unwrap();
        assert_eq!(title(&x), "넓이는 [수식]끝");
        assert_eq!(plain(&parse_xml(body).unwrap()), "넓이는 [수식]\n끝");
    }

    #[test]
    fn transitions_are_reduced() {
        let t = |s: &str| transition(&parse_xml(&format!("<sld><a/>{s}</sld>")).unwrap());
        assert_eq!(t(""), "");
        assert_eq!(t("<transition><cut/></transition>"), "cut");
        assert_eq!(t("<transition><push dir=\"u\"/></transition>"), "push-u");
        assert_eq!(t("<AlternateContent><Choice><transition><vortex/></transition></Choice><Fallback><transition><wipe/></transition></Fallback></AlternateContent>"), "wipe-l");
    }
}
