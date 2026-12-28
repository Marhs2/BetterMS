//! 도형: 넣고 빼고 옮기고 칠하기, 복사와 붙여 넣기

use super::*;
use crate::parts::{ids, names};

pub const KINDS: [&str; 7] = ["sp", "pic", "cxnSp", "graphicFrame", "grpSp", "AlternateContent", "contentPart"];
const SPPR: [&str; 15] = ["xfrm", "custGeom", "prstGeom", "noFill", "solidFill", "gradFill", "blipFill", "pattFill", "grpFill", "ln", "effectLst", "effectDag", "scene3d", "sp3d", "extLst"];
const LN: [&str; 12] = ["noFill", "solidFill", "gradFill", "pattFill", "prstDash", "custDash", "round", "bevel", "miter", "headEnd", "tailEnd", "extLst"];
const EMU: f64 = 9525.0;

/// 슬라이드 하나를 나무로 풀어 고치고 다시 적는다.
pub(super) struct Sheet {
    pub kids: Vec<Node>,
    /// 이름 앞에 붙는 것: DrawingML, PresentationML, 관계
    pub a: String,
    pub p: String,
    pub r: String,
}

impl Sheet {
    pub fn read(t: &str) -> Res<Sheet> {
        let kids = tree(t)?;
        let root = kids.iter().find(|k| !k.name().is_empty()).ok_or(ODD)?;
        let list = names(&root.open);
        // 엄격한(Strict) 형식은 주소가 다르다.
        let pre = |a: &str, b: &str| list.iter().find(|n| n.1.ends_with(a) || n.1.ends_with(b)).map(|n| if n.0.is_empty() { String::new() } else { format!("{}:", n.0) }).ok_or(ODD);
        Ok(Sheet { a: pre("drawingml/2006/main", "ooxml/drawingml/main")?, p: pre("presentationml/2006/main", "ooxml/presentationml/main")?, r: pre("officeDocument/2006/relationships", "ooxml/officeDocument/relationships")?, kids })
    }
    pub fn root(&mut self) -> Res<&mut Node> {
        self.kids.iter_mut().find(|k| !k.name().is_empty()).ok_or(ODD.into())
    }
    /// 도형들이 놓인 곳
    pub fn floor(&mut self) -> Res<&mut Node> {
        self.root()?.c_mut("cSld").and_then(|c| c.c_mut("spTree")).ok_or(ODD.into())
    }
    pub fn text(&self) -> String {
        let mut o = String::new();
        self.kids.iter().for_each(|k| k.write(&mut o));
        o
    }
    /// 우리가 적은 XML의 `a:` `p:` `r:`를 이 파일의 것으로 바꾼다.
    pub fn say(&self, xml: &str) -> Node {
        fn go(n: &mut Node, s: &Sheet) {
            for t in [&mut n.open, &mut n.end] {
                for (k, v) in [("a:", &s.a), ("p:", &s.p)] {
                    for lead in ["<", "</"] {
                        if let Some(rest) = t.strip_prefix(lead).and_then(|r| r.strip_prefix(k)) { *t = format!("{lead}{v}{rest}"); break }
                    }
                }
                *t = t.replace(" r:", &format!(" {}", s.r));
            }
            n.kids.iter_mut().for_each(|k| go(k, s));
        }
        let mut n = node(xml);
        go(&mut n, self);
        n
    }
}

/// 도형이 놓인 자리들 (`spTree`의 아래 것 가운데)
pub(super) fn spots(floor: &Node) -> Vec<usize> {
    floor.kids.iter().enumerate().filter(|k| KINDS.contains(&k.1.name())).map(|k| k.0).collect()
}
/// 호환을 위해 두 벌로 적은 도형은 둘 다 고친다.
pub(super) fn each(n: &mut Node, f: &mut dyn FnMut(&mut Node)) {
    if n.name() != "AlternateContent" { return f(n) }
    for c in n.kids.iter_mut().filter(|k| matches!(k.name(), "Choice" | "Fallback")) {
        c.kids.iter_mut().filter(|k| KINDS.contains(&k.name())).for_each(&mut *f);
    }
}
/// 화면의 상자를 EMU로
pub(super) fn boxed(v: &Value) -> Option<[i64; 4]> {
    let l: Vec<i64> = v.as_array()?.iter().filter_map(|n| Some((n.as_f64()?.clamp(-1e6, 1e6) * EMU).round() as i64)).collect();
    Some([*l.first()?, *l.get(1)?, l.get(2)?.max(&0).to_owned(), l.get(3)?.max(&0).to_owned()])
}
/// 도형을 상자 `[x, y, w, h]`(EMU)에 놓는다.
pub(super) fn place(n: &mut Node, to: [i64; 4], a: &str) {
    let holder = match n.name() { "graphicFrame" => None, "grpSp" => Some("grpSpPr"), _ => Some("spPr") };
    let home = match holder { Some(h) => match n.c_mut(h) { Some(h) => h, None => return }, None => n };
    if home.c("xfrm").is_none() {
        home.set(&SPPR, "xfrm", Some(node(&format!("<{a}xfrm><{a}off x=\"0\" y=\"0\"/><{a}ext cx=\"0\" cy=\"0\"/></{a}xfrm>"))));
    }
    let x = home.c_mut("xfrm").unwrap();
    let mut old = [0; 4];
    for (i, (k, at)) in [("off", "x"), ("off", "y"), ("ext", "cx"), ("ext", "cy")].into_iter().enumerate() {
        let Some(e) = x.c_mut(k) else { return };
        old[i] = e.a(at).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as i64;
        // 화면의 좌표는 소수점 아래에서 자른 것이다. 그만큼의 차이는 옮긴 것이 아니다.
        if (old[i] - to[i]).abs() > 96 { e.open = with_attr(&e.open, at, &to[i].to_string()) }
    }
    // 표의 크기는 행과 열이 정한다.
    if let Some(t) = home.c_mut("graphic").and_then(|g| g.c_mut("graphicData")).and_then(|d| d.c_mut("tbl")) {
        let rate = |i: usize| if old[i] > 0 && (old[i] - to[i]).abs() > 96 { to[i] as f64 / old[i] as f64 } else { 1.0 };
        let (w, h) = (rate(2), rate(3));
        let one = |k: &mut Node, n: &str, r: f64| if let Some(v) = k.a(n).and_then(|v| v.parse::<f64>().ok()).filter(|_| r != 1.0) { k.open = with_attr(&k.open, n, &((v * r).round() as i64).to_string()) };
        for k in &mut t.kids {
            match k.name() { "tblGrid" => k.kids.iter_mut().filter(|c| c.name() == "gridCol").for_each(|c| one(c, "w", w)), "tr" => one(k, "h", h), _ => {} }
        }
    }
}

/// 없어진 도형을 가리키던 움직임을 뺀다. 남겨 두면 PowerPoint가 파일을 고쳐야 한다고 한다.
pub(super) fn still(root: &mut Node, gone: &[String]) {
    fn aims(n: &Node, gone: &[String]) -> bool {
        (n.name() == "spTgt" && n.a("spid").is_some_and(|i| gone.contains(&i))) || n.kids.iter().any(|k| aims(k, gone))
    }
    // 비게 된 묶음은 없앤다.
    fn prune(n: &mut Node, gone: &[String]) -> bool {
        match n.name() {
            "par" | "seq" | "excl" => {
                let Some(c) = n.c_mut("cTn") else { return false };
                if c.c("stCondLst").is_some_and(|s| aims(s, gone)) { return true }
                let Some(l) = c.c_mut("childTnLst") else { return false };
                let had = l.kids.len();
                l.kids.retain_mut(|k| !prune(k, gone));
                had > l.kids.len() && l.kids.iter().all(|k| k.name().is_empty())
            }
            "" => false,
            _ => aims(n, gone),
        }
    }
    super::motion::drop(root, gone);
    let Some(i) = root.kids.iter().position(|k| k.name() == "timing") else { return };
    let t = &mut root.kids[i];
    if let Some(b) = t.c_mut("bldLst") {
        b.kids.retain(|k| !k.a("spid").is_some_and(|i| gone.contains(&i)));
        if b.kids.iter().all(|k| k.name().is_empty()) { t.kids.retain(|k| k.name() != "bldLst") }
    }
    if let Some(l) = t.c_mut("tnLst") {
        l.kids.retain_mut(|k| !prune(k, gone));
        if l.kids.iter().all(|k| k.name().is_empty()) { root.kids.remove(i); }
    }
}

/// 새로 넣는 도형: (이름, 모양)
fn made(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "text" => ("글상자", "rect"),
        "rect" => ("사각형", "rect"),
        "round" => ("둥근 사각형", "roundRect"),
        "ellipse" => ("타원", "ellipse"),
        "triangle" => ("삼각형", "triangle"),
        "right" => ("오른쪽 화살표", "rightArrow"),
        "line" => ("선", "line"),
        "arrow" => ("화살표", "line"),
        _ => return None,
    })
}

fn draw(kind: &str, id: u64, [x, y, w, h]: [i64; 4], ask: &Value) -> Res<String> {
    let area = |tag: &str| format!("<{tag}:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></{tag}:xfrm>");
    if kind == "table" {
        let n = |k: &str| ask[k].as_u64().unwrap_or(3).clamp(1, 50) as i64;
        let (rows, cols) = (n("rows"), n("cols"));
        let cell = "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"ko-KR\"/></a:p></a:txBody><a:tcPr/></a:tc>".repeat(cols as usize);
        return Ok(format!(
            "<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{id}\" name=\"표 {id}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"1\" bandRow=\"1\"><a:tableStyleId>{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}</a:tableStyleId></a:tblPr><a:tblGrid>{}</a:tblGrid>{}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>",
            area("p"), format!("<a:gridCol w=\"{}\"/>", w / cols).repeat(cols as usize), format!("<a:tr h=\"{}\">{cell}</a:tr>", h / rows).repeat(rows as usize)
        ));
    }
    let (name, geom) = made(kind).ok_or("넣을 수 없는 도형입니다.")?;
    let body = |inner: &str| format!("{}<a:prstGeom prst=\"{geom}\"><a:avLst/></a:prstGeom>{inner}", area("a"));
    let style = |line: u8, fill: u8, ink: &str| format!("<p:style><a:lnRef idx=\"{line}\"><a:schemeClr val=\"accent1\"/></a:lnRef><a:fillRef idx=\"{fill}\"><a:schemeClr val=\"accent1\"/></a:fillRef><a:effectRef idx=\"0\"><a:schemeClr val=\"accent1\"/></a:effectRef><a:fontRef idx=\"minor\"><a:schemeClr val=\"{ink}\"/></a:fontRef></p:style>");
    Ok(match kind {
        "line" | "arrow" => format!(
            "<p:cxnSp><p:nvCxnSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>{}</p:spPr>{}</p:cxnSp>",
            body(&format!("<a:ln w=\"19050\">{}</a:ln>", if kind == "arrow" { "<a:tailEnd type=\"triangle\"/>" } else { "" })), style(1, 0, "tx1")
        ),
        "text" => format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr>{}</p:spPr><p:txBody><a:bodyPr wrap=\"square\" rtlCol=\"0\"><a:spAutoFit/></a:bodyPr><a:lstStyle/><a:p><a:endParaRPr lang=\"ko-KR\"/></a:p></p:txBody></p:sp>",
            body("<a:noFill/>")
        ),
        _ => format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name} {id}\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}</p:spPr>{}<p:txBody><a:bodyPr rtlCol=\"0\" anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:endParaRPr lang=\"ko-KR\"/></a:p></p:txBody></p:sp>",
            body(""), style(2, 1, "lt1")
        ),
    })
}

fn paint(n: &mut Node, ask: &Value, a: &str) {
    if n.name() == "grpSp" { return n.kids.iter_mut().for_each(|k| paint(k, ask, a)) }
    if !matches!(n.name(), "sp" | "cxnSp" | "pic") { return }
    let fills = !matches!(n.name(), "cxnSp" | "pic");
    let Some(pr) = n.c_mut("spPr") else { return };
    let ink = |v: &Value| v.as_str().map(|c| if Rgba::hex(c).is_some() { solid(c, a) } else { node(&format!("<{a}noFill/>")) });
    if let Some(f) = ink(&ask["fill"]).filter(|_| fills) {
        pr.kids.retain(|k| !FILLS.contains(&k.name()));
        let name = f.name().to_string();
        pr.set(&SPPR, &name, Some(f));
    }
    if ask["line"].is_string() || ask["wide"].is_number() {
        let mut ln = pr.c("ln").cloned().unwrap_or_else(|| node(&format!("<{a}ln/>")));
        if let Some(f) = ink(&ask["line"]) {
            ln.kids.retain(|k| !FILLS.contains(&k.name()));
            let name = f.name().to_string();
            ln.set(&LN, &name, Some(f));
        }
        if let Some(w) = ask["wide"].as_f64().filter(|w| (0.0..=1584.0).contains(w)) { ln.open = with_attr(&ln.open, "w", &((w * 12_700.0).round() as i64).to_string()) }
        pr.set(&SPPR, "ln", Some(ln));
    }
}

impl Deck {
    /// `{ slide, pick: [차례], do, … }`
    pub(super) fn shapes(&mut self, ask: &Value) -> Res<(Value, Value)> {
        let no = ask["slide"].as_u64().ok_or(ODD)? as usize;
        let path = self.page(no)?;
        let mut s = Sheet::read(&self.pkg.parts[&path])?;
        let a = s.a.clone();
        let mut pick: Vec<usize> = ask["pick"].as_array().into_iter().flatten().filter_map(|v| Some(v.as_u64()? as usize)).collect();
        pick.sort_unstable();
        pick.dedup();
        let floor = s.floor()?;
        let all = spots(floor);
        if pick.iter().any(|i| *i >= all.len()) || pick.is_empty() && !matches!(ask["do"].as_str(), Some("add" | "paste")) { return Err(ODD.into()) }
        let before = json!({ "slide": no, "shapes": pick });
        let mut after = pick.clone();
        match ask["do"].as_str().unwrap_or("") {
            // `boxes`는 `pick`과 짝을 이룬다.
            "move" => for (i, b) in pick.iter().zip(ask["boxes"].as_array().ok_or(ODD)?) {
                let b = boxed(b).ok_or(ODD)?;
                each(&mut floor.kids[all[*i]], &mut |n| place(n, b, &a));
            },
            "paint" => for i in &pick { each(&mut floor.kids[all[*i]], &mut |n| paint(n, ask, &a)) },
            "turn" | "flip" | "group" | "ungroup" => after = super::turn::go(&mut s, &pick, ask)?,
            "anim" => super::motion::add(&mut s, &pick, ask)?,
            "still" => super::motion::off(&mut s, &pick)?,
            "del" => {
                let mut gone = vec![];
                for i in pick.iter().rev() { ids(&floor.kids.remove(all[*i]), &mut gone) }
                still(s.root()?, &gone.iter().map(u64::to_string).collect::<Vec<_>>());
                after = vec![];
            }
            way @ ("front" | "back") => {
                let mut l = vec![];
                for i in pick.iter().rev() { l.insert(0, floor.kids.remove(all[*i])) }
                let n = l.len();
                let to = if way == "front" { spots(floor).last().map_or(all[0], |i| i + 1) } else { all[0] };
                floor.kids.splice(to..to, l);
                let from = if way == "front" { all.len() - n } else { 0 };
                after = (from..from + n).collect();
            }
            "add" => {
                let kind = ask["kind"].as_str().unwrap_or("");
                let b = boxed(&ask["box"]).ok_or(ODD)?;
                let mut had = vec![];
                ids(floor, &mut had);
                let id = had.iter().max().unwrap_or(&1) + 1;
                let new = if kind == "pic" { let r = self.pkg.picture(&path, "ppt/media/image", ask["path"].as_str().unwrap_or(""))?; photo(id, &r, b) } else { draw(kind, id, b, ask)? };
                let new = s.say(&new);
                after = vec![all.len()];
                let floor = s.floor()?;
                let to = spots(floor).last().map_or_else(|| floor.kids.iter().position(|k| k.name() == "extLst").unwrap_or(floor.kids.len()), |i| i + 1);
                floor.hold().insert(to, new);
            }
            "paste" => {
                let shift = |k: usize| ask["by"][k].as_f64().unwrap_or(0.0) * EMU;
                let by = [shift(0) as i64, shift(1) as i64];
                let mut had = vec![];
                ids(floor, &mut had);
                let next = had.iter().max().unwrap_or(&1) + 1;
                let here = s.root()?.open.clone();
                let mut new = self.pkg.graft(&path, &ask["clip"], &here, next)?;
                for n in &mut new { each(n, &mut |k| shove(k, by)) }
                after = (all.len()..all.len() + new.len()).collect();
                let floor = s.floor()?;
                let to = spots(floor).last().map_or_else(|| floor.kids.iter().position(|k| k.name() == "extLst").unwrap_or(floor.kids.len()), |i| i + 1);
                floor.hold().splice(to..to, new);
            }
            _ => return Err("알 수 없는 고치기입니다.".into()),
        }
        self.pkg.parts.insert(path, s.text());
        Ok((before, json!({ "slide": no, "shapes": after })))
    }

    /// 고른 도형을 다른 슬라이드에 붙일 수 있게 떠 준다. 파일은 바뀌지 않는다.
    pub fn take(&self, ask: &Value) -> Res<Value> {
        self.pkg.size.reset();
        let path = self.paths()?.into_iter().nth(ask["slide"].as_u64().ok_or(ODD)? as usize).ok_or(ODD)?;
        let mut s = Sheet::read(&self.pkg.text(&path).ok_or(ODD)?)?;
        let floor = s.floor()?;
        let all = spots(floor);
        let mut o = String::new();
        for i in ask["pick"].as_array().into_iter().flatten().filter_map(|v| all.get(v.as_u64()? as usize)) { floor.kids[*i].write(&mut o) }
        Ok(json!({ "clip": self.pkg.clip(&path, &s.root()?.open, o) }))
    }

}

fn photo(id: u64, r: &str, [x, y, w, h]: [i64; 4]) -> String {
    format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"그림 {id}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{r}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>")
}

fn shove(n: &mut Node, by: [i64; 2]) {
    let Some(off) = super::turn::home(n).and_then(|h| h.c_mut("xfrm")).and_then(|x| x.c_mut("off")) else { return };
    for (k, d) in ["x", "y"].iter().zip(by) {
        let v = off.a(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
        off.open = with_attr(&off.open, k, &(v + d).to_string());
    }
}
