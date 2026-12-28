//! 글자 서식과 문단 모양

use super::*;

/// 정해진 차례. 어기면 Word가 파일이 손상되었다고 한다.
pub(super) const PPR: [&str; 36] = [
    "pStyle", "keepNext", "keepLines", "pageBreakBefore", "framePr", "widowControl", "numPr", "suppressLineNumbers", "pBdr", "shd", "tabs", "suppressAutoHyphens", "kinsoku", "wordWrap", "overflowPunct", "topLinePunct",
    "autoSpaceDE", "autoSpaceDN", "bidi", "adjustRightInd", "snapToGrid", "spacing", "ind", "contextualSpacing", "mirrorIndents", "suppressOverlap", "jc", "textDirection", "textAlignment", "textboxTightWrap", "outlineLvl",
    "divId", "cnfStyle", "rPr", "sectPr", "pPrChange",
];
pub(super) const RPR: [&str; 44] = [
    "ins", "del", "moveFrom", "moveTo", "rStyle", "rFonts", "b", "bCs", "i", "iCs", "caps", "smallCaps", "strike", "dstrike", "outline", "shadow", "emboss", "imprint", "noProof", "snapToGrid", "vanish", "webHidden", "color",
    "spacing", "w", "kern", "position", "sz", "szCs", "highlight", "u", "effect", "bdr", "shd", "fitText", "vertAlign", "rtl", "cs", "em", "lang", "eastAsianLayout", "specVanish", "oMath", "rPrChange",
];
/// 들여쓰기 한 단계 (트윕)
const STEP: i64 = 800;

/// 문단의 `pPr`. 없으면 만든다.
pub(super) fn ppr(p: &mut Node) -> &mut Node {
    let pre = p.pre();
    if p.c("pPr").is_none() {
        p.hold().insert(0, node(&format!("<{pre}pPr/>")));
    }
    p.c_mut("pPr").unwrap()
}

/// `rPr`에 서식을 입힌다. `set`에 없는 것은 그대로 둔다.
pub(super) fn dress(rpr: &mut Node, set: &Value, pre: &str) {
    if set["clear"] == true {
        rpr.kids.retain(|k| matches!(k.name(), "ins" | "del" | "moveFrom" | "moveTo" | "lang" | "rPrChange"));
    }
    let mut put = |name: &str, val: Option<&str>| {
        let val = val.map_or(String::new(), |v| format!(" {pre}val=\"{}\"", esc(v)));
        rpr.set(&RPR, name, Some(node(&format!("<{pre}{name}{val}/>"))));
    };
    // 스타일이 켠 것도 꺼야 하므로 끄는 것도 적는다.
    for (key, names) in [("b", ["b", "bCs"]), ("i", ["i", "iCs"])] {
        if let Some(on) = set[key].as_bool() {
            names.into_iter().for_each(|n| put(n, (!on).then_some("0")));
        }
    }
    if let Some(on) = set["u"].as_bool() {
        put("u", Some(if on { "single" } else { "none" }));
    }
    if let Some(on) = set["strike"].as_bool() {
        put("strike", (!on).then_some("0"));
    }
    if let Some(v) = set["up"].as_str() {
        put("vertAlign", Some(match v { "super" => "superscript", "sub" => "subscript", _ => "baseline" }));
    }
    if let Some(n) = set["size"].as_f64().filter(|n| (1.0..=1638.0).contains(n)) {
        let n = ((n * 2.0).round() as i64).to_string();
        put("sz", Some(&n));
        put("szCs", Some(&n));
    }
    if let Some(c) = set["color"].as_str() {
        put("color", Some(if Rgba::hex(c).is_some() { c } else { "auto" }));
    }
    if let Some(m) = set["mark"].as_str() {
        put("highlight", Some(if m.is_empty() { "none" } else { m }));
    }
    if set["strike"] == false {
        rpr.set(&RPR, "dstrike", None);
    }
    if let Some(f) = set["font"].as_str().filter(|f| !f.is_empty()) {
        let f = esc(f);
        rpr.set(&RPR, "rFonts", Some(node(&format!("<{pre}rFonts {pre}ascii=\"{f}\" {pre}hAnsi=\"{f}\" {pre}eastAsia=\"{f}\" {pre}cs=\"{f}\"/>"))));
    }
}

impl Word {
    pub(super) fn look(&mut self, at: [Pos; 2], set: &Value) -> Res<[Pos; 2]> {
        let list = self.among(at)?;
        for i in list.into_iter().rev() {
            let mut p = self.para(i)?;
            let pre = p.pre();
            let end = p.count();
            let (a, b) = (if i == at[0].0 { at[0].1 } else { 0 }, if i == at[1].0 { at[1].1 } else { end });
            split(&mut p, a);
            split(&mut p, b);
            for r in p.bits().iter().filter(|r| r.run && r.from >= a && r.to <= b && r.to > r.from) {
                let run = p.at_mut(&r.path);
                if run.c("rPr").is_none() {
                    run.hold().insert(0, node(&format!("<{pre}rPr/>")));
                }
                dress(run.c_mut("rPr").unwrap(), set, &pre);
            }
            // 문단을 다 골랐으면 문단 끝의 서식도 바꾼다. 번호의 모양과 이어 쓸 글이 이것을 따른다.
            if a == 0 && (b >= end || end == 0) {
                let q = ppr(&mut p);
                let mut mark = q.c("rPr").cloned().unwrap_or_else(|| node(&format!("<{pre}rPr/>")));
                dress(&mut mark, set, &pre);
                q.set(&PPR, "rPr", Some(mark));
            }
            let s = self.paras()[i];
            self.swap_text(s.a, s.b, &[p]);
        }
        Ok(at)
    }

    pub(super) fn shape(&mut self, at: [Pos; 2], set: &Value) -> Res<[Pos; 2]> {
        let list = self.among(at)?;
        let style = match set["style"].as_str() {
            Some(s) => Some(self.style(s)?),
            None => None,
        };
        let num = match set["list"].as_str() {
            Some(k) => Some(self.list(k, Some(list[0]))?),
            None => None,
        };
        let st = self.styles();
        // 스타일이 목록이면 번호를 뺀다고 따로 적어야 한다.
        let listed = |p: &Node| {
            let mut id = p.c("pPr").and_then(|q| q.val("pStyle"));
            for _ in 0..20 {
                let Some(s) = id.and_then(|i| st.cs("style").find(|s| s.a("styleId") == Some(&i))) else { break };
                if s.at("pPr/numPr").is_some() { return true }
                id = s.val("basedOn").map(str::to_string);
            }
            false
        };
        for i in list.into_iter().rev() {
            let mut p = self.para(i)?;
            let pre = p.pre();
            let from_style = listed(&p);
            let q = ppr(&mut p);
            let one = |name: &str, val: &str| node(&format!("<{pre}{name} {pre}val=\"{}\"/>", esc(val)));
            if let Some(s) = &style {
                q.set(&PPR, "pStyle", s.as_ref().map(|s| one("pStyle", s)));
            }
            if let Some(a) = set["align"].as_str().filter(|a| ["left", "center", "right", "both"].contains(a)) {
                q.set(&PPR, "jc", Some(one("jc", a)));
            }
            if let Some(n) = &num {
                let lvl = q.c("numPr").and_then(|n| n.val("ilvl")).unwrap_or("0".into());
                q.set(&PPR, "numPr", Some(node(&format!("<{pre}numPr><{pre}ilvl {pre}val=\"{lvl}\"/><{pre}numId {pre}val=\"{n}\"/></{pre}numPr>"))));
                q.set(&PPR, "ind", None);
            } else if set["list"] == false {
                let none = from_style.then(|| node(&format!("<{pre}numPr><{pre}numId {pre}val=\"0\"/></{pre}numPr>")));
                q.set(&PPR, "numPr", none);
                q.set(&PPR, "ind", None);
            }
            if let Some(d) = set["indent"].as_i64() {
                if let Some(n) = q.c_mut("numPr").filter(|n| n.val("numId").is_some_and(|v| v != "0")) {
                    let lvl = n.val("ilvl").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) + d.signum();
                    n.set(&["ilvl", "numId"], "ilvl", Some(one("ilvl", &lvl.clamp(0, 8).to_string())));
                } else {
                    // shortcut: 스타일이 정한 들여쓰기는 더하지 않는다. 스타일로 들여 쓴 문단이 튀어 보이면 스타일까지 셈한다.
                    let old = q.c("ind").cloned().unwrap_or_else(|| node(&format!("<{pre}ind/>")));
                    let left = old.a("left").or(old.a("start")).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                    let left = ((left + d.signum() * STEP).clamp(0, 20 * STEP)).to_string();
                    let open = [("start", ""), ("leftChars", ""), ("startChars", "")].iter().fold(old.open.clone(), |o, k| without_attr(&o, k.0));
                    q.set(&PPR, "ind", Some(node(&crate::raw::with_attr(&open, &format!("{pre}left"), &left))));
                }
            }
            let space: Vec<(&str, i64)> = [("line", 240.0), ("before", 20.0), ("after", 20.0)].iter().filter_map(|(k, n)| Some((*k, (set[*k].as_f64().filter(|v| (0.0..=200.0).contains(v))? * n).round() as i64))).collect();
            if !space.is_empty() {
                let mut open = q.c("spacing").map_or_else(|| format!("<{pre}spacing/>"), |s| s.open.clone());
                for (k, v) in space {
                    let auto = [("before", "beforeAutospacing"), ("after", "afterAutospacing"), ("before", "beforeLines"), ("after", "afterLines")];
                    open = auto.iter().filter(|a| a.0 == k).fold(open, |o, a| without_attr(&o, a.1));
                    open = crate::raw::with_attr(&open, &format!("{pre}{k}"), &v.to_string());
                    if k == "line" {
                        open = crate::raw::with_attr(&open, &format!("{pre}lineRule"), "auto");
                    }
                }
                q.set(&PPR, "spacing", Some(node(&open)));
            }
            let s = self.paras()[i];
            self.swap_text(s.a, s.b, &[p]);
        }
        Ok(at)
    }

    /// `heading 1`처럼 이름으로 고른 스타일의 id. 없는 제목은 만든다. 본문이면 None
    pub(super) fn style(&mut self, name: &str) -> Res<Option<String>> {
        let st = self.styles();
        let list: Vec<&El> = st.cs("style").filter(|s| s.a("type") == Some("paragraph")).collect();
        let id = |s: &&El| s.a("styleId").map(str::to_string);
        let base = list.iter().find(|s| is_true(s.a("default"))).and_then(id);
        if name.is_empty() {
            return Ok(None);
        }
        if let Some(s) = list.iter().find(|s| s.val("name").is_some_and(|n| n.eq_ignore_ascii_case(name))) {
            return Ok(id(s).filter(|i| Some(i) != base.as_ref()));
        }
        let level = name.strip_prefix("heading ").and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..10).contains(n));
        if level.is_none() && name != "Title" {
            return Err("이 문서에 없는 스타일입니다.".into());
        }
        let want = level.map_or("Title".into(), |n| format!("Heading{n}"));
        let new = std::iter::once(want.clone()).chain((1..).map(|n| format!("{want}_{n}"))).find(|n| !st.cs("style").any(|s| s.a("styleId") == Some(n))).unwrap();
        let path = self.part("styles", &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"{W}\"></w:styles>"))?;
        let size = level.map_or(56, |n| [32, 28, 26, 24, 22, 22, 22, 22, 22][n - 1]);
        self.add(&path, None, |w| {
            let base = base.as_ref().map(|b| format!("<{w}basedOn {w}val=\"{0}\"/><{w}next {w}val=\"{0}\"/>", esc(b))).unwrap_or_default();
            let shape = level.map_or(format!("<{w}spacing {w}after=\"240\"/><{w}jc {w}val=\"center\"/>"), |n| format!("<{w}keepNext/><{w}spacing {w}before=\"240\" {w}after=\"80\"/><{w}outlineLvl {w}val=\"{}\"/>", n - 1));
            format!("<{w}style {w}type=\"paragraph\" {w}styleId=\"{new}\"><{w}name {w}val=\"{name}\"/>{base}<{w}uiPriority {w}val=\"9\"/><{w}qFormat/><{w}pPr>{shape}</{w}pPr><{w}rPr><{w}b/><{w}bCs/><{w}sz {w}val=\"{size}\"/><{w}szCs {w}val=\"{size}\"/></{w}rPr></{w}style>")
        })?;
        Ok(Some(new))
    }

    /// 파트의 끝에, `before`가 있으면 그것들 앞에 요소를 넣는다. `f`는 이름 앞에 붙는 것을 받는다.
    pub(super) fn add(&mut self, path: &str, before: Option<&str>, f: impl Fn(&str) -> String) -> Res<()> {
        let t = self.pkg.text(path).ok_or(ODD)?;
        let end = t.rfind("</").ok_or(ODD)?;
        let root = t[end + 2..].split('>').next().unwrap_or("").trim();
        let pre = root.split_once(':').map_or(String::new(), |n| format!("{}:", n.0));
        let at = match before {
            Some(b) => places(&t, b)?.first().map_or(end, |p| p.a),
            None => end,
        };
        self.pkg.parts.insert(path.into(), [&t[..at], &f(&pre), &t[at..]].concat());
        Ok(())
    }

    /// 이 문단에 붙일 목록의 번호(numId). `first`가 있고 그 위 문단이 같은 목록이면 이어 간다.
    pub(super) fn list(&mut self, kind: &str, first: Option<usize>) -> Res<String> {
        let path = self.part("numbering", &format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:numbering xmlns:w=\"{W}\"></w:numbering>"))?;
        let x = parse_xml(&self.pkg.text(&path).ok_or(ODD)?)?;
        let bullet = kind == "bullet";
        let abs = |id: &str| x.cs("num").find(|n| n.a("numId") == Some(id)).and_then(|n| n.val("abstractNumId")).and_then(|a| x.cs("abstractNum").find(|b| b.a("abstractNumId") == Some(a)));
        let fmt = |a: &El| a.cs("lvl").find(|l| l.a("ilvl") == Some("0")).and_then(|l| l.val("numFmt")).map(str::to_string);
        let same = |a: &El| fmt(a).is_some_and(|f| (f == "bullet") == bullet && (bullet || f == "decimal"));
        let l = self.paras();
        if let Some(i) = first.and_then(|first| (0..first).rev().find(|i| l[*i].b <= l[first].a && l[*i].inside == l[first].inside)) {
            let above = self.para(i)?.c("pPr").and_then(|q| q.c("numPr")).and_then(|n| n.val("numId"));
            if let Some(n) = above.filter(|n| abs(n).is_some_and(same)) {
                return Ok(n);
            }
        }
        if bullet {
            if let Some(n) = x.cs("num").filter_map(|n| n.a("numId")).find(|n| abs(n).is_some_and(same)) {
                return Ok(n.into());
            }
        }
        let most = |tag: &str, a: &str| x.cs(tag).filter_map(|n| n.a(a)?.parse::<i64>().ok()).max();
        let id = most("num", "numId").unwrap_or(0) + 1;
        // 우리가 만든 목록만 다시 쓴다. 문서에 있던 것은 다른 스타일과 이어져 있을 수 있다.
        const NAME: &str = "BetterMS";
        let had = x.cs("abstractNum").find(|a| a.val("name") == Some(NAME) && same(a)).and_then(|a| a.a("abstractNumId")).map(str::to_string);
        let key = had.clone().unwrap_or_else(|| (most("abstractNum", "abstractNumId").unwrap_or(-1) + 1).to_string());
        if had.is_none() {
            let before = if x.c("num").is_some() { Some("num") } else { x.c("numIdMacAtCleanup").map(|_| "numIdMacAtCleanup") };
            self.add(&path, before, |w| {
                let lvls: String = (0..9).map(|i| {
                    let (fmt, text) = if bullet {
                        ("bullet", ["●", "○", "■"][i % 3].to_string())
                    } else {
                        (["decimal", "lowerLetter", "lowerRoman"][i % 3], format!("%{}.", i + 1))
                    };
                    format!("<{w}lvl {w}ilvl=\"{i}\"><{w}start {w}val=\"1\"/><{w}numFmt {w}val=\"{fmt}\"/><{w}lvlText {w}val=\"{text}\"/><{w}lvlJc {w}val=\"left\"/><{w}pPr><{w}ind {w}left=\"{}\" {w}hanging=\"400\"/></{w}pPr></{w}lvl>", 800 + 400 * i)
                }).collect();
                format!("<{w}abstractNum {w}abstractNumId=\"{key}\"><{w}multiLevelType {w}val=\"hybridMultilevel\"/><{w}name {w}val=\"{NAME}\"/>{lvls}</{w}abstractNum>")
            })?;
        }
        // 새 번호 목록은 1부터 다시 센다.
        self.add(&path, x.c("numIdMacAtCleanup").map(|_| "numIdMacAtCleanup"), |w| {
            let again = if bullet { String::new() } else { format!("<{w}lvlOverride {w}ilvl=\"0\"><{w}startOverride {w}val=\"1\"/></{w}lvlOverride>") };
            format!("<{w}num {w}numId=\"{id}\"><{w}abstractNumId {w}val=\"{key}\"/>{again}</{w}num>")
        })?;
        Ok(id.to_string())
    }
}

pub(super) const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
