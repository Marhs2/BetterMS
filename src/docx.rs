//! Word: 스타일 상속·번호·표·그림을 풀어 흐름 HTML로 만든다.
//! 쪽 나누기는 화면 쪽에서 CSS 다단(한 단 = 한 쪽)으로 한다.

use crate::chart;
use crate::drawing::{self, first, Dc, Inherit};
use crate::ooxml::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write;

/// 1트윕 = 1/20pt.
const TWIP: f64 = 4.0 / 60.0;

struct Doc<'a> {
    pkg: &'a Package,
    theme: Theme,
    styles: HashMap<String, El>,
    doc_ppr: El,
    doc_rpr: El,
    default_para: String,
    default_table: String,
    /// numId → (abstractNumId, 수준별 정의)
    nums: HashMap<String, (String, Vec<Option<El>>)>,
    counters: RefCell<HashMap<String, [i64; 9]>>,
    ids: Cell<u32>,
    notes: RefCell<Vec<(String, String)>>,
    heads: Cell<u32>,
}

/// 파트마다 다른 관계 목록과, 표 안에서 물려받는 스타일.
#[derive(Clone, Copy)]
struct At<'a> {
    rels: &'a Rels,
    ppr: &'a [&'a El],
    rpr: &'a [&'a El],
}

pub fn open(pkg: &Package) -> Res<Value> {
    let main = pkg.main_part().ok_or("문서 본문을 찾을 수 없습니다.")?;
    let x = pkg.xml(&main).ok_or("문서 본문을 읽을 수 없습니다.")?;
    let rels = pkg.rels(&main);
    let part = |k: &str| rel_of(&rels, k).and_then(|p| pkg.xml(p)).unwrap_or_default();
    let st = part("styles");
    let default_of = |t: &str| {
        let s = st.cs("style").find(|s| s.a("type") == Some(t) && is_true(s.a("default")));
        s.and_then(|s| s.a("styleId")).unwrap_or("").to_string()
    };
    let doc = Doc {
        pkg,
        theme: Theme::load(pkg, rel_of(&rels, "theme")),
        doc_ppr: st.at("docDefaults/pPrDefault/pPr").cloned().unwrap_or_default(),
        doc_rpr: st.at("docDefaults/rPrDefault/rPr").cloned().unwrap_or_default(),
        default_para: default_of("paragraph"),
        default_table: default_of("table"),
        nums: numbering(&part("numbering")),
        styles: st.kids.into_iter().filter(|s| s.name == "style").filter_map(|s| Some((s.a("styleId")?.to_string(), s))).collect(),
        counters: RefCell::default(),
        ids: Cell::new(0),
        notes: RefCell::default(),
        heads: Cell::new(0),
    };
    let body = x.c("body").ok_or("문서 본문이 비어 있습니다.")?;
    let at = At { rels: &rels, ppr: &[], rpr: &[] };

    // 구역 나누기: sectPr을 가진 문단이 그 구역의 마지막 문단이다.
    let mut sections: Vec<Value> = vec![];
    let mut start = 0;
    let mut inherited: HashMap<String, String> = HashMap::new();
    for (i, k) in body.kids.iter().enumerate() {
        let sect = if k.name == "sectPr" { Some(k) } else { k.at("pPr/sectPr") };
        let last = i + 1 == body.kids.len();
        if sect.is_none() && !last {
            continue;
        }
        let empty = El::default();
        let sect = sect.unwrap_or(&empty);
        let html = doc.blocks(&body.kids[start..=i], at);
        start = i + 1;
        section(&doc, sect, html, &rels, &mut inherited, &mut sections);
    }
    if sections.is_empty() {
        return Err("문서에 표시할 내용이 없습니다.".into());
    }

    // shortcut: 각주는 쪽 아래가 아니라 문서 끝에 모은다. 쪽 아래에 두려면 쪽 나누기를 직접 계산해야 한다.
    let mut notes = String::new();
    for (n, (kind, id)) in doc.notes.take().into_iter().enumerate() {
        let part_rels;
        let Some(path) = rel_of(&rels, &kind) else { continue };
        let Some(p) = pkg.xml(path) else { continue };
        part_rels = pkg.rels(path);
        if let Some(note) = p.kids.iter().find(|e| e.a("id") == Some(&id)) {
            let html = doc.blocks(&note.kids, At { rels: &part_rels, ..at });
            let _ = write!(notes, "<div class=\"note\" id=\"n{}-{n}\"><sup>{}</sup>{html}</div>", pkg.id, n + 1);
        }
    }
    if !notes.is_empty() {
        let last = sections.last_mut().unwrap();
        last["html"] = json!(format!("{}<div class=\"notes\">{notes}</div>", last["html"].as_str().unwrap_or("")));
    }
    Ok(json!({ "type": "pages", "sections": sections }))
}

fn section(doc: &Doc, sect: &El, html: String, rels: &Rels, inherited: &mut HashMap<String, String>, out: &mut Vec<Value>) {
    let tw = |path: &str, a: &str, d: f64| sect.c(path).and_then(|e| e.num(a)).unwrap_or(d) * TWIP;
    let (w, h) = (tw("pgSz", "w", 11906.0).clamp(100.0, 6000.0), tw("pgSz", "h", 16838.0).clamp(100.0, 6000.0));
    let side = |a: &str, d: f64| tw("pgMar", a, d).abs();
    let (mut ml, mut mr) = (side("left", 1440.0) + side("gutter", 0.0), side("right", 1440.0));
    let (mut mt, mut mb) = (side("top", 1440.0), side("bottom", 1440.0));
    if ml + mr > w - 40.0 {
        (ml, mr) = (20.0, 20.0);
    }
    if mt + mb > h - 40.0 {
        (mt, mb) = (20.0, 20.0);
    }
    let cols = sect.c("cols").and_then(|c| c.num("num")).unwrap_or(1.0).clamp(1.0, 8.0) as u32;
    let gap = tw("cols", "space", 720.0);
    let html = if cols > 1 { format!("<div class=\"cols\" style=\"columns:{cols};column-gap:{gap:.1}px\">{html}</div>") } else { html };

    for r in sect.kids.iter().filter(|k| matches!(k.name.as_str(), "headerReference" | "footerReference")) {
        let Some(rel) = r.a("r:id").and_then(|i| rels.get(i)) else { continue };
        let part_rels = doc.pkg.rels(&rel.target);
        let body = doc.pkg.xml(&rel.target).map(|x| doc.blocks(&x.kids, At { rels: &part_rels, ppr: &[], rpr: &[] })).unwrap_or_default();
        inherited.insert(format!("{}-{}", &r.name[..6], r.a("type").unwrap_or("default")), body);
    }
    // 이어지는 구역은 새 쪽을 만들지 않고 앞 구역에 붙인다.
    if sect.val("type") == Some("continuous") {
        if let Some(prev) = out.last_mut().filter(|p| p["w"] == json!(w) && p["h"] == json!(h)) {
            prev["html"] = json!(prev["html"].as_str().unwrap_or("").to_string() + &html);
            return;
        }
    }
    let hf: HashMap<&String, &String> = inherited.iter().collect();
    out.push(json!({
        "w": w, "h": h, "mt": mt, "mb": mb, "ml": ml, "mr": mr,
        "hd": side("header", 720.0), "ft": side("footer", 720.0),
        "titlePg": sect.c("titlePg").is_some_and(El::on),
        "start": sect.c("pgNumType").and_then(|p| p.num("start")),
        "hf": hf, "html": html,
    }));
}

fn numbering(x: &El) -> HashMap<String, (String, Vec<Option<El>>)> {
    let abs: HashMap<&str, &El> = x.cs("abstractNum").filter_map(|a| Some((a.a("abstractNumId")?, a))).collect();
    let mut m = HashMap::new();
    for n in x.cs("num") {
        let (Some(id), Some(aid)) = (n.a("numId"), n.val("abstractNumId")) else { continue };
        let Some(a) = abs.get(aid) else { continue };
        let mut lv: Vec<Option<El>> = vec![None; 9];
        let mut put = |l: &El| {
            if let Some(i) = l.num("ilvl").filter(|i| (0.0..9.0).contains(i)) {
                lv[i as usize] = Some(l.clone());
            }
        };
        a.cs("lvl").for_each(&mut put);
        n.cs("lvlOverride").filter_map(|o| o.c("lvl")).for_each(&mut put);
        // 시작 번호를 바꾼 목록은 따로 센다.
        let restart = n.c("lvlOverride").is_some_and(|o| o.c("startOverride").is_some());
        for o in n.cs("lvlOverride") {
            if let (Some(i), Some(s)) = (o.num("ilvl"), o.val("startOverride")) {
                if let Some(Some(l)) = lv.get_mut(i as usize) {
                    l.kids.retain(|k| k.name != "start");
                    l.kids.push(El::new("start", &[("val", s)], vec![]));
                }
            }
        }
        m.insert(id.to_string(), (if restart { format!("n{id}") } else { aid.to_string() }, lv));
    }
    m
}

impl<'a> Doc<'a> {
    /// 스타일과 그 조상들. 순환 참조는 깊이로 끊는다.
    fn chain<'b>(&'b self, id: Option<&str>) -> Vec<&'b El> {
        let mut out = vec![];
        let mut cur = id.and_then(|i| self.styles.get(i));
        while let Some(s) = cur {
            out.push(s);
            if out.len() > 20 {
                break;
            }
            cur = s.val("basedOn").and_then(|b| self.styles.get(b));
        }
        out
    }

    fn blocks(&self, kids: &[El], at: At) -> String {
        let mut o = String::new();
        let mut prev: Option<(String, bool)> = None;
        for (i, k) in kids.iter().enumerate() {
            match k.name.as_str() {
                "p" => {
                    let next = kids.get(i + 1).filter(|n| n.name == "p").map(|n| self.style_id(n).to_string());
                    let id = self.style_id(k).to_string();
                    let same = (prev.as_ref().is_some_and(|p| p.0 == id), next.as_ref() == Some(&id));
                    self.para(k, at, same, &mut o);
                    prev = Some((id, true));
                    continue;
                }
                "tbl" => self.table(k, at, &mut o),
                "sdt" => o += &k.c("sdtContent").map(|c| self.blocks(&c.kids, at)).unwrap_or_default(),
                "ins" | "customXml" | "smartTag" | "moveTo" => o += &self.blocks(&k.kids, at),
                "AlternateContent" => o += &k.c("Choice").or(k.c("Fallback")).map(|c| self.blocks(&c.kids, at)).unwrap_or_default(),
                _ => {}
            }
            prev = None;
        }
        o
    }

    fn style_id<'b>(&'b self, p: &'b El) -> &'b str {
        p.val("pPr/pStyle").unwrap_or(&self.default_para)
    }

    /// `same`: 앞·뒤 문단과 스타일이 같은지 (contextualSpacing용).
    fn para(&self, p: &El, at: At, same: (bool, bool), o: &mut String) {
        let direct = p.c("pPr");
        let styles = self.chain(Some(self.style_id(p)));
        let mut pp: Vec<&El> = direct.into_iter().collect();
        pp.extend(styles.iter().filter_map(|s| s.c("pPr")));

        // 번호: 스타일에서 올 수도 있다.
        let num_pr = first(&pp, "numPr");
        let num_id = pp.iter().find_map(|e| e.val("numPr/numId"));
        let lvl = num_pr.and_then(|n| n.val("ilvl")).and_then(num).unwrap_or(0.0).clamp(0.0, 8.0) as usize;
        let level = num_id.and_then(|i| self.nums.get(i)).and_then(|(key, l)| Some((key, l, l[lvl].as_ref()?)));
        if let Some((_, _, l)) = level {
            if let Some(lp) = l.c("pPr") {
                // 직접 지정 다음, 스타일 앞에 온다.
                pp.insert(direct.is_some() as usize, lp);
            }
        }
        pp.extend(at.ppr);
        pp.push(&self.doc_ppr);
        let mut rp: Vec<&El> = styles.iter().filter_map(|s| s.c("rPr")).collect();
        rp.extend(at.rpr);
        rp.push(&self.doc_rpr);

        let on = |n: &str| first(&pp, n).is_some_and(El::on);
        let sub = |el: &str, a: &str| pp.iter().find_map(|e| e.c(el)?.num(a));
        let mark_pr = direct.and_then(|d| d.c("rPr"));
        let mut lead: Vec<&El> = p.cs("r").next().and_then(|r| r.c("rPr")).or(mark_pr).into_iter().collect();
        lead.extend(&rp);
        let fs = self.size(&lead);
        let natural = line_factor(self.face(&lead, "ascii").unwrap_or(""), self.face(&lead, "eastAsia").unwrap_or(""));

        let mut css = String::new();
        let auto = |a: &str| pp.iter().find_map(|e| e.c("spacing")?.a(a)).is_some_and(|v| is_true(Some(v)));
        let (mut before, mut after) = (sub("spacing", "before").unwrap_or(0.0) * TWIP, sub("spacing", "after").unwrap_or(0.0) * TWIP);
        if auto("beforeAutospacing") {
            before = 18.7;
        }
        if auto("afterAutospacing") {
            after = 18.7;
        }
        if on("contextualSpacing") {
            if same.0 {
                before = 0.0;
            }
            if same.1 {
                after = 0.0;
            }
        }
        let line = match (sub("spacing", "line"), pp.iter().find_map(|e| e.c("spacing")?.a("lineRule"))) {
            (Some(l), Some("exact")) => format!("{:.2}px", l * TWIP),
            (Some(l), Some("atLeast")) => format!("{:.2}px", (l * TWIP).max(fs * natural)),
            (Some(l), _) => format!("{:.3}", natural * l / 240.0),
            _ => format!("{natural:.3}"),
        };
        let left = sub("ind", "left").or(sub("ind", "start")).unwrap_or(0.0) * TWIP;
        let right = sub("ind", "right").or(sub("ind", "end")).unwrap_or(0.0) * TWIP;
        // 내어쓰기와 들여쓰기는 같은 자리에서 정해져야 한다.
        let hang = pp.iter().find_map(|e| {
            let i = e.c("ind")?;
            i.num("hanging").map(|h| -h).or(i.num("firstLine"))
        });
        let hang = hang.unwrap_or(0.0) * TWIP;
        let _ = write!(css, "margin:{before:.2}px {right:.2}px {after:.2}px {left:.2}px;line-height:{line};font-size:{fs:.2}px;");
        if hang != 0.0 {
            let _ = write!(css, "text-indent:{hang:.2}px;");
        }
        css += match first(&pp, "jc").and_then(|j| j.a("val")) {
            Some("center") => "text-align:center;",
            Some("right" | "end") => "text-align:right;",
            Some("both" | "distribute") => "text-align:justify;",
            _ => "",
        };
        if on("pageBreakBefore") {
            css += "break-before:column;";
        }
        if on("keepNext") {
            css += "break-after:avoid;";
        }
        if on("keepLines") {
            css += "break-inside:avoid;";
        }
        if on("bidi") {
            css += "direction:rtl;";
        }
        if let Some(b) = first(&pp, "pBdr") {
            for s in ["top", "left", "bottom", "right"] {
                if let Some(e) = b.c(s) {
                    if let Some(v) = self.border(e) {
                        let _ = write!(css, "border-{s}:{v};padding-{s}:{:.1}px;", e.num("space").unwrap_or(0.0) * 4.0 / 3.0);
                    }
                }
            }
        }
        if let Some(c) = first(&pp, "shd").and_then(|s| self.shade(s)) {
            let _ = write!(css, "background:{c};");
        }

        let outline = pp.iter().find_map(|e| e.val("outlineLvl")).and_then(num).filter(|l| *l < 9.0);
        let head = match outline {
            Some(l) if at.ppr.is_empty() => {
                self.heads.set(self.heads.get() + 1);
                format!(" id=\"h{}-{}\" data-h=\"{l}\"", self.pkg.id, self.heads.get())
            }
            _ => String::new(),
        };
        let mut body = String::new();
        if let Some((key, levels, l)) = level {
            body += &self.marker(key, levels, l, lvl, mark_pr, &rp, hang);
        }
        let head_len = body.len();
        self.inline(&p.kids, at, &rp, &mut Field::default(), &mut body);
        if body.contains("class=\"ts\"") {
            let mut stops: Vec<(f64, &str, &str)> = vec![];
            for t in pp.iter().rev().filter_map(|e| e.c("tabs")).flat_map(|t| t.cs("tab")) {
                let pos = t.num("pos").unwrap_or(0.0) * TWIP;
                stops.retain(|s| (s.0 - pos).abs() > 0.5);
                if t.a("val") != Some("clear") {
                    stops.push((pos, t.a("val").unwrap_or("left"), t.a("leader").unwrap_or("")));
                }
            }
            if hang < 0.0 {
                stops.push((left, "left", ""));
            }
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            let s: Vec<String> = stops.iter().map(|s| format!("{:.1},{},{}", s.0, esc(s.1), esc(s.2))).collect();
            let _ = write!(css, "\" data-tabs=\"{}\" data-left=\"{left:.1}", s.join(";"));
        }
        if body.len() == head_len && !body.contains("<br") {
            body += "<br>";
        }
        // 문단 안에 글상자·표가 올 수 있어 <p>를 쓰면 브라우저가 문단을 끊어 버린다.
        let role = outline.map(|l| format!(" role=\"heading\" aria-level=\"{}\"", l + 1.0)).unwrap_or_default();
        let _ = write!(o, "<div class=\"p\"{head}{role} style=\"{css}\">{body}</div>");
    }

    #[allow(clippy::too_many_arguments)]
    fn marker(&self, key: &str, levels: &[Option<El>], l: &El, lvl: usize, mark: Option<&El>, rp: &[&El], hang: f64) -> String {
        let mut all = self.counters.borrow_mut();
        let c = all.entry(key.into()).or_insert([i64::MIN; 9]);
        let start = |i: usize| levels[i].as_ref().and_then(|l| l.val("start")).and_then(num).unwrap_or(1.0) as i64;
        c[lvl] = if c[lvl] == i64::MIN { start(lvl) } else { c[lvl] + 1 };
        c[lvl + 1..].fill(i64::MIN);
        let kind = |i: usize| levels[i].as_ref().and_then(|l| l.val("numFmt")).unwrap_or("decimal");
        let tpl = l.val("lvlText").unwrap_or("");
        let mut chain: Vec<&El> = l.c("rPr").into_iter().collect();
        chain.extend(mark);
        chain.extend(rp);
        let text: String = if kind(lvl) == "bullet" {
            let font = l.c("rPr").and_then(|r| r.c("rFonts")).and_then(|f| f.a("ascii").or(f.a("hAnsi"))).unwrap_or("");
            tpl.chars().map(|c| symbol(font, c)).collect()
        } else {
            let mut s = String::new();
            let mut it = tpl.chars().peekable();
            while let Some(ch) = it.next() {
                match it.peek().and_then(|d| d.to_digit(10)).filter(|d| ch == '%' && *d > 0) {
                    Some(d) => {
                        it.next();
                        let i = d as usize - 1;
                        let v = if c[i] == i64::MIN { start(i) } else { c[i] };
                        let f = if l.c("isLgl").is_some_and(El::on) { "decimal" } else { kind(i) };
                        s += &number(v, f);
                    }
                    None => s.push(ch),
                }
            }
            s
        };
        if text.is_empty() {
            return String::new();
        }
        let gap = match l.val("suff") {
            Some("nothing") => "",
            Some("space") => " ",
            _ if hang < 0.0 => "",
            _ => "  ",
        };
        let width = if hang < 0.0 && !matches!(l.val("suff"), Some("nothing" | "space")) { format!("min-width:{:.2}px;", -hang) } else { String::new() };
        format!("<span class=\"bu\" style=\"{}{width}\">{}{gap}</span>", self.run_css(&chain), esc(&text))
    }

    fn inline(&self, kids: &[El], at: At, base: &[&El], fld: &mut Field, o: &mut String) {
        for k in kids {
            match k.name.as_str() {
                "r" => self.run(k, at, base, fld, o),
                "hyperlink" => {
                    let link = k.a("r:id").and_then(|r| at.rels.get(r)).filter(|r| r.external).map(|r| r.target.clone());
                    let href = link.or_else(|| k.a("anchor").map(|a| format!("#{}", self.anchor(a))));
                    let mut inner = String::new();
                    self.inline(&k.kids, at, base, fld, &mut inner);
                    match href {
                        Some(h) => {
                            let _ = write!(o, "<a href=\"{}\">{inner}</a>", esc(&h));
                        }
                        None => *o += &inner,
                    }
                }
                "bookmarkStart" => {
                    if let Some(n) = k.a("name").filter(|n| *n != "_GoBack") {
                        let _ = write!(o, "<i id=\"{}\"></i>", esc(&self.anchor(n)));
                    }
                }
                "fldSimple" => match field_kind(k.a("instr").unwrap_or("")) {
                    Some(c) => {
                        let _ = write!(o, "<span class=\"{c}\"></span>");
                    }
                    None => self.inline(&k.kids, at, base, fld, o),
                },
                "sdt" => self.inline(k.c("sdtContent").map_or(&[], |c| &c.kids), at, base, fld, o),
                "ins" | "smartTag" | "customXml" | "moveTo" | "dir" | "bdo" => self.inline(&k.kids, at, base, fld, o),
                "oMath" => {
                    let _ = write!(o, "<math>{}</math>", math(k));
                }
                "oMathPara" => {
                    for m in k.cs("oMath") {
                        let _ = write!(o, "<math display=\"block\">{}</math>", math(m));
                    }
                }
                _ => {}
            }
        }
    }

    fn anchor(&self, name: &str) -> String {
        format!("b{}-{name}", self.pkg.id)
    }

    fn run(&self, r: &El, at: At, base: &[&El], fld: &mut Field, o: &mut String) {
        let mut chain: Vec<&El> = r.c("rPr").into_iter().collect();
        chain.extend(self.chain(r.val("rPr/rStyle")).iter().filter_map(|s| s.c("rPr")));
        chain.extend(base);
        if first(&chain, "vanish").is_some_and(El::on) {
            return;
        }
        let mut t = String::new();
        for k in &r.kids {
            // 필드 명령(instrText)은 숨기고 결과만 보여준다.
            match k.name.as_str() {
                "fldChar" => match k.a("fldCharType") {
                    Some("begin") => fld.stack.push((String::new(), false)),
                    Some("separate") => {
                        if let Some(f) = fld.stack.last_mut() {
                            f.1 = true;
                            if let Some(c) = field_kind(&f.0) {
                                let _ = write!(t, "<span class=\"{c}\"></span>");
                            }
                        }
                    }
                    Some("end") => {
                        if let Some((instr, false)) = fld.stack.pop() {
                            if let Some(c) = field_kind(&instr) {
                                let _ = write!(t, "<span class=\"{c}\"></span>");
                            }
                        }
                    }
                    _ => {}
                },
                "instrText" => {
                    if let Some(f) = fld.stack.last_mut() {
                        f.0 += &k.text;
                    }
                }
                _ if fld.hidden() => {}
                "t" => t += &esc(&k.text),
                "tab" | "ptab" => t += "<span class=\"ts\"></span>",
                "br" => {
                    t += match k.a("type") {
                        Some("page") => "<br class=\"pb\">",
                        Some("column") => "<br class=\"cb\">",
                        _ => "<br>",
                    }
                }
                "cr" => t += "<br>",
                "noBreakHyphen" => t.push('\u{2011}'),
                "softHyphen" => t.push('\u{ad}'),
                "sym" => {
                    let code = k.a("char").and_then(|c| u32::from_str_radix(c, 16).ok()).and_then(char::from_u32).unwrap_or('•');
                    t.push(symbol(k.a("font").unwrap_or(""), code));
                }
                "footnoteReference" | "endnoteReference" => {
                    let kind = if k.name.starts_with('f') { "footnotes" } else { "endnotes" };
                    let mut n = self.notes.borrow_mut();
                    n.push((kind.into(), k.a("id").unwrap_or("").into()));
                    let _ = write!(t, "<sup><a href=\"#n{}-{}\">{}</a></sup>", self.pkg.id, n.len() - 1, n.len());
                }
                "drawing" => t += &self.drawing(k, at),
                "pict" | "object" => t += &self.vml(k, at),
                "AlternateContent" => {
                    let d = k.at("Choice/drawing");
                    t += &match d {
                        Some(d) => self.drawing(d, at),
                        None => k.at("Fallback/pict").map(|p| self.vml(p, at)).unwrap_or_default(),
                    };
                }
                "ruby" => {
                    let part = |n: &str| {
                        let mut s = String::new();
                        self.inline(k.c(n).map_or(&[], |c| &c.kids), at, base, &mut Field::default(), &mut s);
                        s
                    };
                    let _ = write!(t, "<ruby>{}<rt>{}</rt></ruby>", part("rubyBase"), part("rt"));
                }
                _ => {}
            }
        }
        if !t.is_empty() {
            let _ = write!(o, "<span style=\"{}\">{t}</span>", self.run_css(&chain));
        }
    }

    fn size(&self, c: &[&El]) -> f64 {
        first(c, "sz").and_then(|s| s.num("val")).unwrap_or(20.0) / 2.0 * 4.0 / 3.0
    }

    /// `rFonts`는 속성마다 따로 상속된다. 테마 글꼴이 이름보다 우선한다.
    fn face<'b>(&'b self, c: &[&'b El], slot: &str) -> Option<&'b str> {
        c.iter().filter_map(|e| e.c("rFonts")).find_map(|f| {
            let theme = f.a(&format!("{slot}Theme")).map(|t| {
                let pair = if t.starts_with("major") { &self.theme.major } else { &self.theme.minor };
                if slot == "eastAsia" { pair.ea.as_str() } else { pair.latin.as_str() }
            });
            theme.filter(|t| !t.is_empty()).or(f.a(slot))
        })
    }

    fn run_css(&self, c: &[&El]) -> String {
        let mut s = String::new();
        let on = |n: &str| first(c, n).is_some_and(El::on);
        let mut fs = self.size(c);
        let _ = write!(s, "font-family:{};", font_css(&[self.face(c, "ascii").unwrap_or(""), self.face(c, "eastAsia").unwrap_or("")]));
        match first(c, "vertAlign").and_then(|v| v.a("val")) {
            Some("superscript") => {
                s += "vertical-align:super;line-height:0;";
                fs *= 0.65
            }
            Some("subscript") => {
                s += "vertical-align:sub;line-height:0;";
                fs *= 0.65
            }
            _ => {}
        }
        let _ = write!(s, "font-size:{fs:.2}px;");
        s += if on("b") { "font-weight:700;" } else { "font-weight:400;" };
        if on("i") {
            s += "font-style:italic;";
        }
        let mut deco = vec![];
        if let Some(u) = first(c, "u").and_then(|u| u.a("val")).filter(|u| *u != "none") {
            deco.push(match u {
                "double" => "underline double",
                "dotted" => "underline dotted",
                "dash" | "dashLong" => "underline dashed",
                "wave" => "underline wavy",
                _ => "underline",
            });
        }
        if on("strike") || on("dstrike") {
            deco.push("line-through");
        }
        if !deco.is_empty() {
            let _ = write!(s, "text-decoration:{};", deco.join(" "));
        }
        if let Some(col) = first(c, "color").and_then(|e| self.color(e)) {
            let _ = write!(s, "color:{};", col.css());
        }
        if let Some(h) = first(c, "highlight").and_then(|h| h.a("val")) {
            let v = match h {
                "darkYellow" => "olive",
                "lightGray" => "lightgray",
                "darkGray" => "darkgray",
                "darkBlue" => "darkblue",
                "darkCyan" => "darkcyan",
                "darkGreen" => "darkgreen",
                "darkMagenta" => "darkmagenta",
                "darkRed" => "darkred",
                h @ ("yellow" | "green" | "cyan" | "magenta" | "blue" | "red" | "black" | "white") => h,
                _ => "transparent",
            };
            let _ = write!(s, "background:{v};");
        } else if let Some(v) = first(c, "shd").and_then(|e| self.shade(e)) {
            let _ = write!(s, "background:{v};");
        }
        if let Some(v) = first(c, "spacing").and_then(|e| e.num("val")).filter(|v| *v != 0.0) {
            let _ = write!(s, "letter-spacing:{:.2}px;", v * TWIP);
        }
        if on("caps") {
            s += "text-transform:uppercase;";
        }
        if on("smallCaps") {
            s += "font-variant-caps:small-caps;";
        }
        s
    }

    fn color(&self, e: &El) -> Option<Rgba> {
        if let Some(c) = e.a("themeColor").and_then(|t| self.theme.scheme(t)) {
            let t = |a: &str| e.a(a).and_then(|h| u8::from_str_radix(h, 16).ok()).map(|v| v as f64 / 255.0);
            return Some(match (t("themeTint"), t("themeShade")) {
                (Some(t), _) => c.tint(1.0 - t),
                (_, Some(s)) => c.tint(s - 1.0),
                _ => c,
            });
        }
        Rgba::hex(e.a("val")?)
    }

    fn shade(&self, e: &El) -> Option<String> {
        let get = |hex: &str, theme: &str, tint: &str, shade: &str| {
            let mut a: Vec<(&str, &str)> = vec![];
            for (k, n) in [("val", hex), ("themeColor", theme), ("themeTint", tint), ("themeShade", shade)] {
                a.extend(e.a(n).map(|v| (k, v)));
            }
            self.color(&El::new("c", &a, vec![]))
        };
        let bg = get("fill", "themeFill", "themeFillTint", "themeFillShade");
        let pct = e.a("val").and_then(|v| v.strip_prefix("pct")).and_then(num).unwrap_or(0.0) / 100.0;
        if pct > 0.0 {
            let fg = get("color", "themeColor", "themeTint", "themeShade").or(Rgba::hex("000000"))?;
            return Some(bg.or(Rgba::hex("FFFFFF"))?.mix(fg, pct).css());
        }
        if e.a("val") == Some("solid") {
            return get("color", "themeColor", "themeTint", "themeShade").map(|c| c.css());
        }
        bg.map(|c| c.css())
    }

    fn border(&self, e: &El) -> Option<String> {
        let kind = match e.a("val")? {
            "nil" | "none" => return None,
            "double" => "double",
            "dotted" => "dotted",
            "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => "dashed",
            _ => "solid",
        };
        let w = (e.num("sz").unwrap_or(4.0) / 8.0 * 4.0 / 3.0).clamp(if kind == "double" { 3.0 } else { 0.7 }, 12.0);
        let mut a: Vec<(&str, &str)> = vec![];
        for (k, n) in [("val", "color"), ("themeColor", "themeColor"), ("themeTint", "themeTint"), ("themeShade", "themeShade")] {
            a.extend(e.a(n).map(|v| (k, v)));
        }
        let c = self.color(&El::new("c", &a, vec![])).map_or("#000".into(), |c| c.css());
        Some(format!("{w:.2}px {kind} {c}"))
    }

    // ───────────── 표 ─────────────

    fn table(&self, t: &El, at: At, o: &mut String) {
        let empty = El::default();
        let pr = t.c("tblPr").unwrap_or(&empty);
        let styles = self.chain(Some(pr.val("tblStyle").unwrap_or(&self.default_table)));
        let mut tp: Vec<&El> = vec![pr];
        tp.extend(styles.iter().filter_map(|s| s.c("tblPr")));
        let mut grid: Vec<f64> = t.c("tblGrid").iter().flat_map(|g| g.cs("gridCol")).map(|c| c.num("w").unwrap_or(0.0) * TWIP).collect();
        let rows: Vec<&El> = rows_of(t);

        // 격자 정보가 없는 파일은 첫 줄의 셀 폭을 쓴다.
        if grid.iter().sum::<f64>() < 1.0 {
            grid = rows.first().iter().flat_map(|r| cells_of(r)).map(|c| c.c("tcPr").and_then(|p| p.c("tcW")).and_then(|w| w.num("w")).unwrap_or(1500.0) * TWIP).collect();
        }
        let tw = first(&tp, "tblW");
        let width = match (tw.and_then(|w| w.a("type")), tw.and_then(|w| w.a("w"))) {
            (Some("pct"), Some(w)) => {
                let p = if w.ends_with('%') { num(w).unwrap_or(0.0) / 1000.0 } else { num(w).unwrap_or(0.0) / 50.0 };
                format!("{p:.1}%")
            }
            _ => format!("{:.1}px", grid.iter().sum::<f64>()),
        };
        let mut css = format!("width:{width};");
        match first(&tp, "jc").and_then(|j| j.a("val")) {
            Some("center") => css += "margin-left:auto;margin-right:auto;",
            Some("right" | "end") => css += "margin-left:auto;",
            _ => {
                let _ = write!(css, "margin-left:{:.1}px;", first(&tp, "tblInd").and_then(|i| i.num("w")).unwrap_or(0.0) * TWIP);
            }
        }
        let _ = write!(o, "<table class=\"wt\" style=\"{css}\"><colgroup>");
        for w in &grid {
            let _ = write!(o, "<col style=\"width:{w:.1}px\">");
        }
        o.push_str("</colgroup>");

        let look = first(&tp, "tblLook");
        let bits = look.and_then(|l| l.a("val")).and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(0x04a0);
        let flag = |name: &str, bit: u32| look.and_then(|l| l.a(name)).map_or(bits & bit != 0, |v| is_true(Some(v)));
        let (first_row, last_row) = (flag("firstRow", 0x20), flag("lastRow", 0x40));
        let (first_col, last_col) = (flag("firstColumn", 0x80), flag("lastColumn", 0x100));
        let (h_band, v_band) = (!flag("noHBand", 0x200), !flag("noVBand", 0x400));

        // 세로 병합을 rowspan으로 바꾸려면 셀의 격자 위치가 필요하다.
        let layout: Vec<Vec<(usize, usize, &El)>> = rows
            .iter()
            .map(|r| {
                let skip = r.val("trPr/gridBefore").and_then(num).unwrap_or(0.0) as usize;
                let mut g = skip.min(64);
                cells_of(r)
                    .into_iter()
                    .map(|c| {
                        let span = c.val("tcPr/gridSpan").and_then(num).unwrap_or(1.0).clamp(1.0, 64.0) as usize;
                        g += span;
                        (g - span, span, c)
                    })
                    .collect()
            })
            .collect();
        let merged = |c: &El| c.at("tcPr/vMerge").is_some_and(|m| m.a("val") != Some("restart"));
        let head_rows = rows.iter().take_while(|r| r.at("trPr/tblHeader").is_some_and(El::on)).count();

        for (ri, row) in layout.iter().enumerate() {
            if ri == 0 && head_rows > 0 {
                o.push_str("<thead>");
            }
            let tr = rows[ri];
            let h = tr.c("trPr").and_then(|p| p.c("trHeight")).and_then(|h| h.num("val")).unwrap_or(0.0) * TWIP;
            let _ = write!(o, "<tr style=\"height:{h:.1}px{}\">", if tr.at("trPr/cantSplit").is_some_and(El::on) { ";break-inside:avoid" } else { "" });
            if let Some(&(g, ..)) = row.first().filter(|c| c.0 > 0) {
                let _ = write!(o, "<td colspan=\"{g}\"></td>");
            }
            for &(g, span, c) in row {
                if merged(c) {
                    continue;
                }
                let mut rs = 1;
                if c.at("tcPr/vMerge").is_some() {
                    rs += layout[ri + 1..].iter().take_while(|r| r.iter().any(|&(g2, _, c2)| g2 == g && merged(c2))).count();
                }
                let (last_r, last_c) = (ri + rs >= rows.len(), g + span >= grid.len());

                // 조건부 표 스타일. 우선순위가 높은 것부터.
                let mut kinds: Vec<&str> = vec![];
                let mut add = |on: bool, k| if on { kinds.push(k) };
                add(first_row && ri == 0 && first_col && g == 0, "nwCell");
                add(first_row && ri == 0, "firstRow");
                add(last_row && last_r, "lastRow");
                add(first_col && g == 0, "firstCol");
                add(last_col && last_c, "lastCol");
                let body_r = ri - (first_row && ri > 0) as usize;
                let body_c = g - (first_col && g > 0) as usize;
                add(v_band && body_c % 2 == 0, "band1Vert");
                add(v_band && body_c % 2 == 1, "band2Vert");
                add(h_band && body_r % 2 == 0, "band1Horz");
                add(h_band && body_r % 2 == 1, "band2Horz");
                add(true, "wholeTable");
                let mut parts: Vec<&El> = vec![];
                for k in &kinds {
                    for s in &styles {
                        parts.extend(s.cs("tblStylePr").find(|p| p.a("type") == Some(k)));
                    }
                }
                parts.extend(&styles);

                let mut cp: Vec<&El> = c.c("tcPr").into_iter().collect();
                cp.extend(parts.iter().filter_map(|p| p.c("tcPr")));
                let mut css = String::new();
                if let Some(v) = first(&cp, "shd").and_then(|s| self.shade(s)) {
                    let _ = write!(css, "background:{v};");
                }
                let direct = c.at("tcPr/tcBorders");
                for (side, alt, outer, inner) in [
                    ("top", "top", ri == 0, "insideH"),
                    ("bottom", "bottom", last_r, "insideH"),
                    ("left", "start", g == 0, "insideV"),
                    ("right", "end", last_c, "insideV"),
                ] {
                    let pick = |b: &'_ El| b.c(side).or(b.c(alt)).cloned();
                    let own = direct.and_then(pick);
                    let cond = || parts.iter().find_map(|p| pick(p.at("tcPr/tcBorders")?));
                    let from_table = || {
                        tp.iter().chain(&parts.iter().filter_map(|p| p.c("tblPr")).collect::<Vec<_>>()).find_map(|p| {
                            let b = p.c("tblBorders")?;
                            if outer { pick(b) } else { b.c(inner).cloned() }
                        })
                    };
                    if let Some(v) = own.or_else(cond).or_else(from_table).and_then(|e| self.border(&e)) {
                        let _ = write!(css, "border-{side}:{v};");
                    }
                }
                let mar = |s: &str, alt: &str, d: f64| {
                    let get = |m: &El| m.c(s).or(m.c(alt)).and_then(|e| e.num("w"));
                    let v = c.at("tcPr/tcMar").and_then(get).or_else(|| tp.iter().filter_map(|p| p.c("tblCellMar")).find_map(get));
                    v.unwrap_or(d) * TWIP
                };
                let _ = write!(css, "padding:{:.1}px {:.1}px {:.1}px {:.1}px;", mar("top", "top", 0.0), mar("right", "end", 108.0), mar("bottom", "bottom", 0.0), mar("left", "start", 108.0));
                css += match first(&cp, "vAlign").and_then(|v| v.a("val")) {
                    Some("center") => "vertical-align:middle;",
                    Some("bottom") => "vertical-align:bottom;",
                    _ => "",
                };
                if first(&cp, "textDirection").and_then(|d| d.a("val")).is_some_and(|d| d.starts_with("tbRl")) {
                    css += "writing-mode:vertical-rl;";
                }
                let mut ppr: Vec<&El> = parts.iter().filter_map(|p| p.c("pPr")).collect();
                ppr.extend(at.ppr);
                ppr.push(&empty);
                let mut rpr: Vec<&El> = parts.iter().filter_map(|p| p.c("rPr")).collect();
                rpr.extend(at.rpr);
                let body = self.blocks(&c.kids, At { rels: at.rels, ppr: &ppr, rpr: &rpr });
                let _ = write!(o, "<td colspan=\"{span}\" rowspan=\"{rs}\" style=\"{css}\">{body}</td>");
            }
            o.push_str("</tr>");
            if ri + 1 == head_rows {
                o.push_str("</thead>");
            }
        }
        o.push_str("</table>");
    }

    // ───────────── 그림 ─────────────

    fn drawing(&self, d: &El, at: At) -> String {
        let Some(k) = d.kids.iter().find(|k| matches!(k.name.as_str(), "inline" | "anchor")) else { return String::new() };
        let ext = |n: &str| k.c("extent").and_then(|e| e.num(n)).unwrap_or(0.0).clamp(0.0, 1e8) / 9525.0;
        let (w, h) = (ext("cx"), ext("cy"));
        let Some(data) = k.at("graphic/graphicData") else { return String::new() };
        let none = |_: &El| Inherit::default();
        let text = |sp: &El| {
            let c = sp.at("txbx/txbxContent")?;
            Some(self.blocks(&c.kids, at))
        };
        let dc = Dc { pkg: self.pkg, theme: &self.theme, rels: at.rels, ids: &self.ids, slide_no: 0, table_styles: None, inherit: &none, text: Some(&text), chart_fill: None };
        let body: String = if let Some(c) = data.c("chart") {
            c.a("r:id").and_then(|r| at.rels.get(r)).map(|r| chart::render(self.pkg, &self.theme, &r.target, w, h, None)).unwrap_or_default()
        } else if data.c("relIds").is_some() {
            let frame = El::new("graphicFrame", &[], vec![El::new("xfrm", &[], vec![]), El { name: "graphic".into(), kids: vec![data.clone()], ..El::default() }]);
            drawing::single(&dc, &frame, w, h)
        } else {
            data.kids.iter().map(|e| drawing::single(&dc, e, w, h)).collect()
        };
        let size = format!("width:{w:.1}px;height:{h:.1}px;");
        if k.name == "inline" {
            return format!("<span class=\"im\" style=\"{size}\">{body}</span>");
        }

        let pos = |n: &str| {
            let p = k.c(n);
            let from = p.and_then(|p| p.a("relativeFrom")).unwrap_or("column").to_string();
            let off = p.and_then(|p| p.c("posOffset")).and_then(|o| num(&o.text)).map(|v| v / 9525.0);
            let align = p.and_then(|p| p.c("align")).map(|a| a.text.trim().to_string()).unwrap_or_default();
            (from, off, align)
        };
        let (hx, vy) = (pos("positionH"), pos("positionV"));
        let dist = |n: &str| k.num(n).unwrap_or(0.0) / 9525.0;
        let margin = format!("margin:{:.1}px {:.1}px {:.1}px {:.1}px;", dist("distT"), dist("distR"), dist("distB"), dist("distL"));
        if k.c("wrapTopAndBottom").is_some() {
            return format!("<span class=\"im tb\" style=\"{size}{margin}\">{body}</span>");
        }
        if k.kids.iter().any(|c| matches!(c.name.as_str(), "wrapSquare" | "wrapTight" | "wrapThrough")) {
            let right = matches!(hx.2.as_str(), "right" | "outside") || hx.1.unwrap_or(0.0) > 200.0;
            return format!("<span class=\"im\" style=\"{size}{margin}float:{}\">{body}</span>", if right { "right" } else { "left" });
        }
        let behind = is_true(k.a("behindDoc"));
        format!(
            "<span class=\"im anc\" style=\"{size}z-index:{}\" data-x=\"{:.1}\" data-y=\"{:.1}\" data-fx=\"{}\" data-fy=\"{}\" data-ax=\"{}\" data-ay=\"{}\">{body}</span>",
            if behind { -1 } else { 1 },
            hx.1.unwrap_or(0.0), vy.1.unwrap_or(0.0), esc(&hx.0), esc(&vy.0), esc(&hx.2), esc(&vy.2)
        )
    }

    /// 옛 형식(VML) 그림: 이미지와 글상자만 다룬다.
    fn vml(&self, p: &El, at: At) -> String {
        if let Some(b) = p.find("txbxContent") {
            return format!("<span class=\"im\">{}</span>", self.blocks(&b.kids, at));
        }
        let Some(img) = p.find("imagedata") else { return String::new() };
        let Some(rel) = img.a("r:id").and_then(|r| at.rels.get(r)).filter(|r| !r.external) else { return String::new() };
        let ext = rel.target.rsplit('.').next().unwrap_or("").to_lowercase();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp") {
            return format!("<span class=\"noimg\">{} 그림은 표시할 수 없음</span>", esc(&ext.to_uppercase()));
        }
        let style = p.find("shape").and_then(|s| s.a("style")).unwrap_or("");
        let dim = |n: &str| {
            let v = style.split(';').find_map(|d| d.trim().strip_prefix(n)?.strip_prefix(':'))?.trim();
            let n: f64 = v.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse().ok()?;
            Some(if v.ends_with("in") { n * 96.0 } else if v.ends_with("px") { n } else { n * 4.0 / 3.0 })
        };
        let css = [("width", dim("width")), ("height", dim("height"))].iter().filter_map(|(k, v)| v.map(|v| format!("{k}:{v:.1}px;"))).collect::<String>();
        format!("<img src=\"{}\" alt=\"\" style=\"{css}\">", self.pkg.media_url(&rel.target))
    }
}

#[derive(Default)]
struct Field {
    /// (명령, 결과가 시작됐는지)
    stack: Vec<(String, bool)>,
}
impl Field {
    /// 명령 부분이거나, 쪽 번호처럼 우리가 직접 채우는 필드의 옛 결과.
    fn hidden(&self) -> bool {
        self.stack.iter().any(|(i, shown)| !shown || field_kind(i).is_some())
    }
}

fn field_kind(instr: &str) -> Option<&'static str> {
    match instr.split_whitespace().next()?.to_ascii_uppercase().as_str() {
        "PAGE" => Some("pn"),
        "NUMPAGES" | "SECTIONPAGES" => Some("np"),
        _ => None,
    }
}

/// 내용 컨트롤(sdt)로 감싼 줄·칸까지 모은다.
fn rows_of(t: &El) -> Vec<&El> {
    unwrap_sdt(t, "tr")
}
fn cells_of(t: &El) -> Vec<&El> {
    unwrap_sdt(t, "tc")
}
fn unwrap_sdt<'a>(t: &'a El, name: &str) -> Vec<&'a El> {
    let mut v = vec![];
    for k in &t.kids {
        if k.name == name {
            v.push(k);
        } else if k.name == "sdt" {
            v.extend(k.c("sdtContent").iter().flat_map(|c| unwrap_sdt(c, name)));
        } else if matches!(k.name.as_str(), "ins" | "customXml") {
            v.extend(unwrap_sdt(k, name));
        }
    }
    v
}

/// 글꼴 고유의 줄 높이 비율. CSS의 `normal`에는 배수를 곱할 수 없어 직접 정한다.
fn line_factor(latin: &str, ea: &str) -> f64 {
    let f = |n: &str| {
        let n = n.to_lowercase();
        match () {
            _ if n.contains("맑은") || n.contains("malgun") => 1.33,
            _ if n.contains("calibri") => 1.22,
            _ if n.contains("aptos") => 1.28,
            _ if n.contains("cambria") => 1.17,
            _ if n.contains("segoe") => 1.33,
            _ if n.contains("times") || n.contains("arial") => 1.15,
            _ => 1.2,
        }
    };
    if ea.is_empty() { f(latin) } else { f(latin).max(f(ea)) }
}

/// Office 수식(OMML) → MathML.
fn math(e: &El) -> String {
    let arg = |n: &str| format!("<mrow>{}</mrow>", e.c(n).map(math).unwrap_or_default());
    let all = || e.kids.iter().map(math).collect::<String>();
    match e.name.as_str() {
        "r" => {
            let t: String = e.cs("t").map(|t| t.text.as_str()).collect();
            let tag = if t.chars().all(|c| c.is_ascii_digit() || c == '.') { "mn" } else if t.chars().any(char::is_alphabetic) { "mi" } else { "mo" };
            format!("<{tag}>{}</{tag}>", esc(&t))
        }
        "f" => format!("<mfrac>{}{}</mfrac>", arg("num"), arg("den")),
        "sSup" => format!("<msup>{}{}</msup>", arg("e"), arg("sup")),
        "sSub" => format!("<msub>{}{}</msub>", arg("e"), arg("sub")),
        "sSubSup" => format!("<msubsup>{}{}{}</msubsup>", arg("e"), arg("sub"), arg("sup")),
        "rad" if e.c("deg").is_some_and(|d| !d.kids.is_empty()) => format!("<mroot>{}{}</mroot>", arg("e"), arg("deg")),
        "rad" => format!("<msqrt>{}</msqrt>", arg("e")),
        "nary" => {
            let op = e.val("naryPr/chr").unwrap_or("∫");
            format!("<munderover><mo>{}</mo>{}{}</munderover>{}", esc(op), arg("sub"), arg("sup"), arg("e"))
        }
        "limLow" => format!("<munder>{}{}</munder>", arg("e"), arg("lim")),
        "limUpp" => format!("<mover>{}{}</mover>", arg("e"), arg("lim")),
        "acc" | "bar" => format!("<mover accent=\"true\">{}<mo>{}</mo></mover>", arg("e"), esc(e.val("accPr/chr").unwrap_or("‾"))),
        "d" => {
            let ch = |n: &str, d: &str| esc(e.val(&format!("dPr/{n}")).unwrap_or(d));
            let sep = format!("<mo>{}</mo>", ch("sepChr", "|"));
            let inner: Vec<String> = e.cs("e").map(math).collect();
            format!("<mrow><mo>{}</mo>{}<mo>{}</mo></mrow>", ch("begChr", "("), inner.join(&sep), ch("endChr", ")"))
        }
        "m" => {
            let rows: String = e.cs("mr").map(|r| format!("<mtr>{}</mtr>", r.cs("e").map(|c| format!("<mtd>{}</mtd>", math(c))).collect::<String>())).collect();
            format!("<mtable>{rows}</mtable>")
        }
        n if n.ends_with("Pr") => String::new(),
        _ => all(),
    }
}

