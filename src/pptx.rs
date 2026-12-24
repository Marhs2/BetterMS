//! PowerPoint: 슬라이드 → 레이아웃 → 마스터 상속을 풀어 고정 크기 HTML로 만든다.

use crate::drawing::{self, Dc, Inherit};
use crate::ooxml::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// 레이아웃 또는 마스터 한 장.
struct Sheet {
    x: El,
    rels: Rels,
}

struct Master {
    sheet: Sheet,
    theme: Theme,
}

pub fn open(pkg: &Package) -> Res<Value> {
    let main = pkg.main_part().ok_or("프레젠테이션 본문을 찾을 수 없습니다.")?;
    let pres = pkg.xml(&main).ok_or("프레젠테이션 본문을 읽을 수 없습니다.")?;
    let rels = pkg.rels(&main);
    let size = pres.c("sldSz");
    let dim = |n: &str, d: f64| size.and_then(|s| s.num(n)).unwrap_or(d) / 9525.0;
    let (w, h) = (dim("cx", 12_192_000.0), dim("cy", 6_858_000.0));
    let table_styles = rel_of(&rels, "tableStyles").and_then(|p| pkg.xml(p));
    let default_text = pres.c("defaultTextStyle");

    let ids = Cell::new(0);
    let mut layouts: HashMap<String, Rc<Sheet>> = HashMap::new();
    let mut masters: HashMap<String, Rc<Master>> = HashMap::new();
    let mut slides = vec![];
    for (i, sid) in pres.c("sldIdLst").iter().flat_map(|l| l.cs("sldId")).enumerate() {
        let Some(path) = sid.a("r:id").and_then(|r| rels.get(r)).map(|r| r.target.clone()) else { continue };
        let Some(x) = pkg.xml(&path) else {
            slides.push(json!({"html": "", "title": "읽을 수 없는 슬라이드"}));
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
        let html = slide(pkg, &x, &srels, layout.as_deref(), master.as_deref(), &ids, i + 1, table_styles.as_ref(), default_text, w, h);
        slides.push(json!({ "html": html, "title": title(&x), "hidden": x.a("show") == Some("0") }));
    }
    if slides.is_empty() {
        return Err("슬라이드가 없는 프레젠테이션입니다.".into());
    }
    Ok(json!({ "type": "slides", "w": w, "h": h, "slides": slides }))
}

fn title(x: &El) -> String {
    let is_title = |s: &&El| ph(s).is_some_and(|p| matches!(p.a("type"), Some("title" | "ctrTitle")));
    let Some(sp) = x.at("cSld/spTree").and_then(|t| t.cs("sp").find(is_title)) else { return String::new() };
    let runs = sp.c("txBody").into_iter().flat_map(|b| b.cs("p")).flat_map(|p| p.kids.iter());
    runs.map(|r| r.c("t").map_or(" ", |t| t.text.as_str())).collect::<String>().trim().into()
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
