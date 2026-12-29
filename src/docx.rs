//! Word: 스타일 상속·번호·표·그림을 풀어 흐름 HTML로 만든다.
//! 쪽 나누기는 화면 쪽에서 CSS 다단(한 단 = 한 쪽)으로 한다.
//! 바뀐 곳(<ins>·<del class="rv">)과 메모 자리는 늘 함께 내보내고, 보일지 말지는 화면이 정한다. 꼴은 ui/word.js에 적혀 있다.

use compact_str::format_compact;
use crate::chart;
use crate::drawing::{self, first, Dc, Inherit};
use crate::ooxml::*;
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write;

mod edit;
pub use edit::Word;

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
    /// 지운 문단을 빼고 센 번호. 지운 번호 문단이 처음 나올 때 갈라진다.
    after: RefCell<Option<HashMap<String, [i64; 9]>>>,
    ids: Cell<u32>,
    /// (파트, id, 번호). 각주와 미주는 따로 센다.
    notes: RefCell<Vec<(&'static str, String, String)>>,
    note_fmt: [String; 2],
    /// 짝수 쪽 머리글을 따로 쓰는가. 꺼도 예전 머리글은 파일에 남아 있다.
    even: bool,
    heads: Cell<u32>,
    review: RefCell<Review>,
    /// 변경 표시 안에 들어와 있는 깊이
    inside: Cell<u32>,
    /// 문단 사이에 있던 책갈피와 메모 자리. 다음 문단 첫머리에 넣는다.
    pending: RefCell<String>,
    /// 고칠 수 있게 열었을 때, 지금 문단의 번호와 다음 글자의 자리. 본문에만 있다.
    seat: Cell<Option<(u32, u32)>>,
}

/// 형광펜 이름의 색. Word의 이름은 CSS의 같은 이름과 색이 다르다.
pub fn mark(name: &str) -> Option<&'static str> {
    Some(match name {
        "yellow" => "#ffff00",
        "green" => "#00ff00",
        "cyan" => "#00ffff",
        "magenta" => "#ff00ff",
        "blue" => "#0000ff",
        "red" => "#ff0000",
        "darkBlue" => "#000080",
        "darkCyan" => "#008080",
        "darkGreen" => "#008000",
        "darkMagenta" => "#800080",
        "darkRed" => "#800000",
        "darkYellow" => "#808000",
        "darkGray" => "#808080",
        "lightGray" => "#c0c0c0",
        "black" => "#000000",
        "white" => "#ffffff",
        _ => return None,
    })
}

/// 고칠 때 쓰는 문단 번호. `raw::places`가 세는 차례와 같다.
pub const SEAT: &str = "#p";
pub fn seated(x: &mut El, n: &mut u32) {
    if x.name == "p" {
        x.attrs.push((SEAT.into(), format_compact!("{n}")));
        *n += 1;
    }
    x.kids.iter_mut().for_each(|k| seated(k, n));
}

/// 문단 `p`의 `a..b`를 통째로 차지하는 필드의 `data-o`. 끝을 만나면 고쳐 적으므로 길이가 늘 같다.
fn whole(p: u32, a: u32, b: u32) -> String {
    format!("{p},{a:05},{:05}", b - a)
}

/// 조각(run)의 아래 것이 차지하는 자리 수. 글은 글자마다 하나, 나머지는 통째로 하나다. `edit`의 `size`와 같아야 한다.
fn atoms(k: &El) -> u32 {
    match k.name.as_str() {
        "rPr" => 0,
        "t" | "delText" => k.text.chars().count() as u32,
        _ => 1,
    }
}

/// 검토 흔적: 바뀐 곳과 메모.
#[derive(Default)]
struct Review {
    people: Vec<String>,
    /// (종류, 사람 번호, 때). 종류: ins del from to fmt
    changes: Vec<(&'static str, usize, String)>,
    /// 방금 끝난 변경. 같은 사람이 이어서 바꾼 조각은 한 곳으로 센다.
    open: Option<usize>,
    /// 메모 id → 번호. 답글은 자리를 따로 그리지 않으므로 넣지 않는다.
    memos: HashMap<String, usize>,
}
impl Review {
    fn person(&mut self, name: &str) -> usize {
        self.people.iter().position(|p| p == name).unwrap_or_else(|| {
            self.people.push(name.into());
            self.people.len() - 1
        })
    }
}

/// 파트마다 다른 관계 목록과, 표 안에서 물려받는 스타일.
#[derive(Clone, Copy)]
struct At<'a> {
    rels: &'a Rels,
    ppr: &'a [&'a El],
    rpr: &'a [&'a El],
}

/// `seats`이면 글자마다 문서의 어디인지 알 수 있게 `data-o="문단,자리[,통째로 차지한 자리 수]"`를 붙인다.
pub fn open(pkg: &Package, seats: bool) -> Res<Value> {
    let main = pkg.main_part().ok_or("문서 본문을 찾을 수 없습니다.")?;
    let mut x = pkg.xml(&main).ok_or("문서 본문을 읽을 수 없습니다.")?;
    if seats {
        seated(&mut x, &mut 0);
    }
    let rels = pkg.rels(&main);
    let part = |k: &str| rel_of(&rels, k).and_then(|p| pkg.xml(p)).unwrap_or_default();
    let st = part("styles");
    let settings = part("settings");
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
        after: RefCell::default(),
        ids: Cell::new(0),
        notes: RefCell::default(),
        note_fmt: [("footnotePr", "decimal"), ("endnotePr", "lowerRoman")].map(|(n, d)| settings.val(&format!("{n}/numFmt")).unwrap_or(d).to_string()),
        even: settings.c("evenAndOddHeaders").is_some_and(El::on),
        heads: Cell::new(0),
        review: RefCell::default(),
        inside: Cell::new(0),
        pending: RefCell::default(),
        seat: Cell::new(None),
    };
    let memos = memos(&part("comments"), &part("commentsExtended"), &mut doc.review.borrow_mut());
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
        section(&doc, sect, html, &rels, seats, &mut inherited, &mut sections);
        pkg.size.check()?;
    }
    if sections.is_empty() {
        return Err("문서에 표시할 내용이 없습니다.".into());
    }

    // shortcut: 각주는 쪽 아래가 아니라 문서 끝에 모은다. 쪽 아래에 두려면 쪽 나누기를 직접 계산해야 한다.
    let mut notes = String::new();
    let refs = doc.notes.take();
    let parts = ["footnotes", "endnotes"].map(|k| rel_of(&rels, k).filter(|_| refs.iter().any(|r| r.0 == k)).and_then(|p| Some((k, pkg.xml(p)?, pkg.rels(p)))));
    for (n, (kind, id, label)) in refs.into_iter().enumerate() {
        let Some((_, p, part_rels)) = parts.iter().flatten().find(|x| x.0 == kind) else { continue };
        if let Some(note) = p.kids.iter().find(|e| e.a("id") == Some(&id)) {
            let html = doc.blocks(&note.kids, At { rels: part_rels, ..at });
            pkg.size.check()?;
            let _ = write!(notes, "<div class=\"note\" id=\"n{}-{n}\"><sup>{}</sup>{html}</div>", pkg.id, esc(&label));
        }
    }
    if !notes.is_empty() {
        let last = sections.last_mut().unwrap();
        last["html"] = json!(format!("{}<div class=\"notes\">{notes}</div>", last["html"].as_str().unwrap_or("")));
    }
    let mut o = json!({ "type": "pages", "sections": sections });
    let r = doc.review.take();
    if !r.changes.is_empty() || !memos.is_empty() {
        o["review"] = json!({ "people": r.people, "changes": r.changes, "memos": memos });
    }
    if settings.c("trackRevisions").is_some_and(El::on) {
        o["track"] = json!(true);
    }
    Ok(o)
}

/// 메모 목록. 답글과 해결 여부는 commentsExtended에 문단 번호로 적혀 있다.
fn memos(x: &El, ext: &El, r: &mut Review) -> Vec<Value> {
    let more: HashMap<&str, &El> = ext.cs("commentEx").filter_map(|e| Some((e.a("paraId")?, e))).collect();
    let list: Vec<&El> = x.cs("comment").collect();
    let key = |c: &El| c.kids.iter().rev().find_map(|p| p.a("paraId")).map(str::to_string);
    let by_key: HashMap<String, usize> = list.iter().enumerate().filter_map(|(i, c)| Some((key(c)?, i))).collect();
    let ex = |i: usize| key(list[i]).and_then(|k| more.get(k.as_str()).copied());
    let parent = |i: usize| ex(i)?.a("paraIdParent").and_then(|p| by_key.get(p)).copied().filter(|p| *p != i);
    let mut out: Vec<Value> = vec![];
    let mut place: HashMap<usize, usize> = HashMap::new();
    // 답글이 원래 메모보다 먼저 적힌 파일도 있어 원래 메모부터 놓는다.
    for replies in [false, true] {
        for (i, c) in list.iter().enumerate() {
            // 답글의 답글은 맨 위 메모에 붙인다. 서로를 가리키는 손상된 파일은 횟수로 끊는다.
            let mut root = i;
            for _ in 0..20 {
                root = parent(root).unwrap_or(root);
            }
            let at = place.get(&root).copied();
            if replies != (root != i && parent(root).is_none()) {
                continue;
            }
            let mut text = String::new();
            for p in &c.kids {
                if !text.is_empty() {
                    text.push('\n');
                }
                plain(p, &mut text);
            }
            let mut v = json!({ "id": c.a("id"), "who": r.person(c.a("author").unwrap_or("")), "at": c.a("date"), "text": text });
            match at.filter(|_| replies) {
                Some(at) => out[at]["replies"].as_array_mut().unwrap().push(v),
                None => {
                    v["done"] = json!(ex(i).is_some_and(|e| is_true(e.a("done"))));
                    v["replies"] = json!([]);
                    place.insert(i, out.len());
                    r.memos.insert(c.a("id").unwrap_or("").into(), out.len());
                    out.push(v);
                }
            }
        }
    }
    out
}

/// 서식을 뺀 글자.
fn plain(e: &El, o: &mut String) {
    for k in &e.kids {
        match k.name.as_str() {
            "t" => *o += &k.text,
            "tab" => o.push('\t'),
            "br" | "cr" => o.push('\n'),
            "drawing" | "pict" => *o += "(그림)",
            "del" | "pPr" | "rPr" => {}
            _ => plain(k, o),
        }
    }
}

fn section(doc: &Doc, sect: &El, html: String, rels: &Rels, seats: bool, inherited: &mut HashMap<String, String>, out: &mut Vec<Value>) {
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
        if r.a("type") == Some("even") && !doc.even {
            continue;
        }
        let Some(rel) = r.a("r:id").and_then(|i| rels.get(i)) else { continue };
        let part_rels = doc.pkg.rels(&rel.target);
        let base = edit::page::band_base(rels, &rel.target).filter(|_| seats);
        let body = doc.pkg.xml(&rel.target).map(|mut x| { if let Some(mut n) = base { seated(&mut x, &mut n) } x }).map(|x| doc.blocks(&x.kids, At { rels: &part_rels, ppr: &[], rpr: &[] })).unwrap_or_default();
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
    // 머리글과 쪽 번호 목록은 구역마다 다시 적는다.
    doc.pkg.size.add(hf.values().map(|h| h.len()).sum::<usize>() + (8 << 10));
    let page = sect.c("pgNumType");
    let edge = ["top", "bottom", "left", "right"].map(|k| side(k, 1440.0));
    out.push(json!({
        "w": w, "h": h, "mt": mt, "mb": mb, "ml": ml, "mr": mr,
        "hd": side("header", 720.0), "ft": side("footer", 720.0),
        // 파일에 적힌 여백: 위, 아래, 왼쪽, 오른쪽
        "edge": edge,
        "titlePg": sect.c("titlePg").is_some_and(El::on),
        "start": page.and_then(|p| p.num("start")),
        "nums": page.and_then(|p| p.a("fmt")).filter(|f| *f != "decimal").map(page_numbers),
        "hf": hf, "html": html,
    }));
}

/// 숫자가 아닌 쪽 번호. 쪽은 화면이 나누므로 차례대로 적어 보낸다.
fn page_numbers(fmt: &str) -> Vec<String> {
    // shortcut: 200쪽부터는 숫자로 보인다. 로마 숫자 쪽이 그보다 긴 문서가 나오면 화면에서 만든다.
    (1..200).map(|n| number(n, fmt)).collect()
}

fn numbering(x: &El) -> HashMap<String, (String, Vec<Option<El>>)> {
    let abs: HashMap<&str, &El> = x.cs("abstractNum").filter_map(|a| Some((a.a("abstractNumId")?, a))).collect();
    let mut m = HashMap::new();
    for n in x.cs("num") {
        let (Some(id), Some(aid)) = (n.a("numId"), n.val("abstractNumId")) else { continue };
        let Some(a) = abs.get(aid) else { continue };
        // 목록 스타일을 쓰는 목록에는 수준이 없고, 수준은 그 스타일을 정한 목록에 적혀 있다.
        let a = a.val("numStyleLink").and_then(|s| x.cs("abstractNum").find(|b| b.val("styleLink") == Some(s))).unwrap_or(a);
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
                "tbl" => {
                    let from = o.len();
                    self.table(k, at, &mut o);
                    self.pkg.size.add(o.len() - from);
                }
                "sdt" => o += &k.c("sdtContent").map(|c| self.blocks(&c.kids, at)).unwrap_or_default(),
                "customXml" | "smartTag" => o += &self.blocks(&k.kids, at),
                "ins" | "del" | "moveFrom" | "moveTo" => self.marked(k, &mut o, |o| *o = self.blocks(&k.kids, at)),
                "bookmarkStart" | "commentRangeStart" | "commentRangeEnd" => {
                    let mut p = self.pending.borrow_mut();
                    self.spot(k, &mut p);
                    continue;
                }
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
        if self.pkg.size.full(0) {
            return;
        }
        let outer = self.seat.replace(p.a(SEAT).and_then(|n| n.parse().ok()).map(|n| (n, 0)));
        let mut info = String::new();
        if self.seat.get().is_some() {
            let name = self.styles.get(self.style_id(p)).and_then(|s| s.val("name")).unwrap_or("");
            let _ = write!(info, " data-s=\"{}\"", esc(name));
        }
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
        // 문단 끝(줄바꿈 자체)을 넣거나 지운 흔적
        let edit = mark_pr.and_then(|m| m.kids.iter().find(|k| matches!(k.name.as_str(), "ins" | "del" | "moveFrom" | "moveTo")));
        let gone = edit.is_some_and(|e| matches!(e.name.as_str(), "del" | "moveFrom"));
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
            if !info.is_empty() {
                let _ = write!(info, " data-l=\"{}\"", if l.val("numFmt") == Some("bullet") { "bullet" } else { "number" });
                if lvl > 0 { let _ = write!(info, " data-lv=\"{lvl}\""); }
            }
            body += &self.marker(key, levels, l, lvl, mark_pr, &rp, hang, gone);
        }
        body += &self.pending.take();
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
        let empty = blank(&body[head_len..]);
        match edit.or(direct.and_then(|d| d.c("pPrChange"))) {
            Some(e) => body += &self.change(e, "pm", ""),
            None if self.inside.get() == 0 => self.review.borrow_mut().open = None,
            None => {}
        }
        if empty {
            body += &match self.seat.get() {
                Some((p, _)) => format!("<br data-o=\"{p},0\">"),
                None => "<br>".into(),
            };
        }
        self.seat.set(outer);
        // 문단 안에 글상자·표가 올 수 있어 <p>를 쓰면 브라우저가 문단을 끊어 버린다.
        self.pkg.size.add(css.len() + head_len);
        let role = outline.map(|l| format!(" role=\"heading\" aria-level=\"{}\"", l + 1.0)).unwrap_or_default();
        let _ = write!(o, "<div class=\"p{}{}\"{head}{role}{info} style=\"{css}\">{body}</div>", if gone { " gone" } else { "" }, if on("pageBreakBefore") { " break" } else { "" });
    }

    #[allow(clippy::too_many_arguments)]
    fn marker(&self, key: &str, levels: &[Option<El>], l: &El, lvl: usize, mark: Option<&El>, rp: &[&El], hang: f64, gone: bool) -> String {
        let start = |i: usize| levels[i].as_ref().and_then(|l| l.val("start")).and_then(num).unwrap_or(1.0) as i64;
        let count = |all: &mut HashMap<String, [i64; 9]>| {
            let c = all.entry(key.into()).or_insert([i64::MIN; 9]);
            c[lvl] = if c[lvl] == i64::MIN { start(lvl) } else { c[lvl].saturating_add(1) };
            for j in lvl + 1..9 {
                // lvlRestart=n이면 n번째까지의 수준이 나올 때만 다시 센다. 0이면 이어서 센다.
                let until = levels[j].as_ref().and_then(|l| l.val("lvlRestart")).and_then(num);
                if until.is_none_or(|n| (lvl as f64) < n) {
                    c[j] = i64::MIN;
                }
            }
            *c
        };
        let mut after = self.after.borrow_mut();
        if gone && after.is_none() {
            *after = Some(self.counters.borrow().clone());
        }
        let c = count(&mut self.counters.borrow_mut());
        let kind = |i: usize| levels[i].as_ref().and_then(|l| l.val("numFmt")).unwrap_or("decimal");
        let tpl = l.val("lvlText").unwrap_or("");
        let mut chain: Vec<&El> = l.c("rPr").into_iter().collect();
        chain.extend(mark);
        chain.extend(rp);
        let write = |c: &[i64; 9]| {
            if kind(lvl) == "bullet" {
                let font = l.c("rPr").and_then(|r| r.c("rFonts")).and_then(|f| f.a("ascii").or(f.a("hAnsi"))).unwrap_or("");
                return tpl.chars().map(|c| symbol(font, c)).collect();
            }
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
        let text: String = write(&c);
        if text.is_empty() {
            return String::new();
        }
        // 지운 문단을 반영하면 번호가 달라지는 곳
        let last = after.as_mut().filter(|_| !gone).map(|a| write(&count(a))).filter(|t| *t != text);
        let gap = match l.val("suff") {
            Some("nothing") => "",
            Some("space") => " ",
            // 폭이 없는 탭: 복사했을 때 번호와 글이 붙지 않는다.
            _ if hang < 0.0 => "\t",
            _ => "  ",
        };
        let last = last.map(|t| format!(" data-f=\"{}{gap}\"", esc(&t))).unwrap_or_default();
        let width = if hang < 0.0 && !matches!(l.val("suff"), Some("nothing" | "space")) { format!("min-width:{:.2}px;", -hang) } else { String::new() };
        format!("<span class=\"bu\"{last} style=\"{}{width}\">{}{gap}</span>", self.run_css(&chain), esc(&text))
    }

    fn inline(&self, kids: &[El], at: At, base: &[&El], fld: &mut Field, o: &mut String) {
        for k in kids {
            if self.pkg.size.full(0) {
                return;
            }
            let from = o.len();
            match k.name.as_str() {
                "r" => {
                    let edit = k.at("rPr/rPrChange").filter(|_| self.inside.get() == 0);
                    self.run(k, at, base, fld, o);
                    if o.len() > from && self.inside.get() == 0 {
                        match edit {
                            Some(e) => {
                                let inner = o.split_off(from);
                                *o += &self.change(e, "", &inner);
                            }
                            None => self.review.borrow_mut().open = None,
                        }
                    }
                }
                "hyperlink" => {
                    // 주소의 # 뒤쪽은 따로 적혀 있다.
                    let link = k.a("r:id").and_then(|r| at.rels.get(r)).filter(|r| r.external).map(|r| match k.a("anchor") {
                        Some(a) => format!("{}#{a}", r.target),
                        None => r.target.clone(),
                    });
                    let href = link.or_else(|| k.a("anchor").map(|a| format!("#{}", self.anchor(a))));
                    let mut inner = String::new();
                    let outer = fld.linked;
                    fld.linked |= href.is_some();
                    self.inline(&k.kids, at, base, fld, &mut inner);
                    fld.linked = outer;
                    match href {
                        Some(h) => {
                            let _ = write!(o, "<a href=\"{}\">{inner}</a>", esc(&h));
                        }
                        None => *o += &inner,
                    }
                }
                "bookmarkStart" | "commentRangeStart" | "commentRangeEnd" => self.spot(k, o),
                "fldSimple" => match k.a("instr").filter(|i| field_kind(i).is_some()) {
                    Some(i) => *o += &self.solid(fld.span(i)),
                    None => self.inline(&k.kids, at, base, fld, o),
                },
                "sdt" => self.inline(k.c("sdtContent").map_or(&[], |c| &c.kids), at, base, fld, o),
                "ins" | "del" | "moveFrom" | "moveTo" => self.marked(k, o, |o| self.inline(&k.kids, at, base, fld, o)),
                "smartTag" | "customXml" | "dir" | "bdo" => self.inline(&k.kids, at, base, fld, o),
                "oMath" => {
                    *o += &self.solid(format!("<math>{}</math>", math(k)));
                }
                "oMathPara" => {
                    *o += &self.solid(k.cs("oMath").map(|m| format!("<math display=\"block\">{}</math>", math(m))).collect());
                }
                _ => {}
            }
            self.pkg.size.add(o.len() - from);
        }
    }

    /// 자리 하나를 통째로 차지하는 것
    fn solid(&self, html: String) -> String {
        let Some((p, n)) = self.seat.get() else { return html };
        self.seat.set(Some((p, n + 1)));
        if html.is_empty() { html } else { format!("<span data-o=\"{p},{n},1\">{html}</span>") }
    }

    /// 넣거나 지운 내용을 감싼다.
    fn marked(&self, e: &El, o: &mut String, f: impl FnOnce(&mut String)) {
        self.inside.set(self.inside.get() + 1);
        let mut inner = String::new();
        f(&mut inner);
        self.inside.set(self.inside.get() - 1);
        if !blank(&inner) {
            *o += &self.change(e, "", &inner);
        } else {
            *o += &inner;
        }
    }

    fn change(&self, e: &El, cls: &str, inner: &str) -> String {
        let (tag, attrs) = self.change_tag(e, cls);
        format!("<{tag}{attrs}>{inner}</{tag}>")
    }

    /// 변경 하나를 적어 두고 (태그, 속성)을 돌려준다.
    fn change_tag(&self, e: &El, cls: &str) -> (&'static str, String) {
        let (tag, kind) = match e.name.as_str() {
            "ins" => ("ins", "ins"),
            "del" => ("del", "del"),
            "moveFrom" => ("del", "from"),
            "moveTo" => ("ins", "to"),
            _ => ("span", "fmt"),
        };
        let mut r = self.review.borrow_mut();
        let who = r.person(e.a("author").unwrap_or(""));
        let new = (kind, who, e.a("date").unwrap_or("").to_string());
        let i = match r.open.filter(|i| r.changes[*i] == new) {
            Some(i) => i,
            None => {
                self.pkg.size.add(new.2.len());
                r.changes.push(new);
                r.changes.len() - 1
            }
        };
        r.open = Some(i);
        (tag, format!(" class=\"rv {kind} w{} {cls}\" data-r=\"{i}\"", who % 6))
    }

    /// 눈에 보이지 않는 자리 표시: 책갈피, 메모가 붙은 글의 처음과 끝.
    fn spot(&self, k: &El, o: &mut String) {
        if k.name == "bookmarkStart" {
            if let Some(n) = k.a("name").filter(|n| *n != "_GoBack") {
                let _ = write!(o, "<i id=\"{}\"></i>", esc(&self.anchor(n)));
            }
        } else if let Some(i) = self.review.borrow().memos.get(k.a("id").unwrap_or("")) {
            let _ = write!(o, "<i class=\"{}\" data-c=\"{i}\"></i>", if k.name.ends_with("Start") { "ca" } else { "cz" });
        }
    }

    fn anchor(&self, name: &str) -> String {
        format!("b{}-{name}", self.pkg.id)
    }

    fn run(&self, r: &El, at: At, base: &[&El], fld: &mut Field, o: &mut String) {
        let mut chain: Vec<&El> = r.c("rPr").into_iter().collect();
        chain.extend(self.chain(r.val("rPr/rStyle")).iter().filter_map(|s| s.c("rPr")));
        chain.extend(base);
        let seat = self.seat.get();
        let size: u32 = r.kids.iter().map(atoms).sum();
        self.seat.set(seat.map(|(p, n)| (p, n + size)));
        if first(&chain, "vanish").is_some_and(El::on) {
            return;
        }
        let mut t = String::new();
        // 자리를 새로 적어야 하는 곳: (`t`에서의 위치, `data-o`)
        let mut cuts: Vec<(usize, String)> = vec![];
        let (mut n, mut next) = (seat.map_or(0, |s| s.1), None);
        for k in &r.kids {
            if self.pkg.size.full(t.len()) {
                break;
            }
            let from = t.len();
            let mut own = None;
            // 필드 명령(instrText)은 숨기고 결과만 보여준다.
            match k.name.as_str() {
                "fldChar" => match k.a("fldCharType") {
                    Some("begin") => fld.stack.push((String::new(), false, seat.map(|s| (s.0, n, n)))),
                    Some("separate") => {
                        if let Some((instr, _, from)) = fld.stack.pop() {
                            t += &fld.span(&instr);
                            own = from.filter(|f| field_kind(&instr).is_some() && seat.is_some_and(|s| s.0 == f.0)).map(|f| whole(f.0, f.1, n + 1));
                            fld.stack.push((instr, true, from.map(|f| (f.0, f.1, n))));
                        }
                    }
                    Some("end") => {
                        if let Some((instr, shown, from)) = fld.stack.pop() {
                            if !shown {
                                t += &fld.span(&instr);
                            }
                            // 우리가 채우는 필드는 처음부터 끝까지가 한 자리다. 그 앞뒤에 쓴 글이 필드 안으로 들어가지 않는다.
                            if let Some((p, a, b)) = from.filter(|f| field_kind(&instr).is_some() && seat.is_some_and(|s| s.0 == f.0)) {
                                let whole = whole(p, a, n + 1);
                                if !shown {
                                    own = Some(whole);
                                } else if let Some(c) = cuts.iter_mut().rev().find(|c| c.1 == self::whole(p, a, b + 1)) {
                                    c.1 = whole;
                                } else if let Some(i) = o.rfind(&self::whole(p, a, b + 1)).filter(|_| n - a < 99999) {
                                    o.replace_range(i..i + whole.len(), &whole);
                                }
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
                "t" | "delText" => t += &esc(&k.text),
                "tab" | "ptab" => t += "<span class=\"ts\">\t</span>",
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
                    let end = k.name.starts_with('e') as usize;
                    let kind = ["footnotes", "endnotes"][end];
                    let mut n = self.notes.borrow_mut();
                    let label = number(n.iter().filter(|x| x.0 == kind).count() as i64 + 1, &self.note_fmt[end]);
                    let _ = write!(t, "<sup><a href=\"#n{}-{}\">{}</a></sup>", self.pkg.id, n.len(), esc(&label));
                    n.push((kind, k.a("id").unwrap_or("").into(), label));
                }
                "commentReference" => {
                    if let Some(i) = self.review.borrow().memos.get(k.a("id").unwrap_or("")) {
                        let _ = write!(t, "<i class=\"cr\" data-c=\"{i}\"></i>");
                    }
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
                    let was = self.seat.take();
                    let _ = write!(t, "<ruby>{}<rt>{}</rt></ruby>", part("rubyBase"), part("rt"));
                    self.seat.set(was);
                }
                _ => {}
            }
            if let Some((p, _)) = seat {
                let has = atoms(k);
                // 화면의 글자 하나가 자리 하나와 맞는 것
                let even = match k.name.as_str() {
                    "t" | "delText" => !k.text.contains(char::is_control),
                    "br" => !matches!(k.a("type"), Some("page" | "column")),
                    n => matches!(n, "tab" | "ptab" | "cr" | "noBreakHyphen" | "softHyphen" | "sym"),
                };
                if t.len() > from {
                    if !even {
                        cuts.push((from, own.unwrap_or_else(|| format!("{p},{n},{has}"))));
                    } else if next != Some(n) {
                        cuts.push((from, format!("{p},{n}")));
                    }
                    next = even.then_some(n + has);
                }
                n += has;
            }
        }
        if !t.is_empty() {
            let link = fld.link().map(|(out, to)| if out { to } else { format!("#{}", self.anchor(&to)) });
            let (a, z) = link.map_or(Default::default(), |h| (format!("<a href=\"{}\">", esc(&h)), "</a>"));
            let css = self.run_css(&chain);
            *o += &a;
            if cuts.is_empty() {
                let _ = write!(o, "<span style=\"{css}\">{t}</span>");
            }
            for (i, (at, seat)) in cuts.iter().enumerate() {
                let _ = write!(o, "<span data-o=\"{seat}\" style=\"{css}\">{}</span>", &t[*at..cuts.get(i + 1).map_or(t.len(), |c| c.0)]);
            }
            *o += z;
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
            let v = mark(h).unwrap_or("transparent");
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

        let from = o.len();
        for (ri, row) in layout.iter().enumerate() {
            if self.pkg.size.full(o.len() - from) {
                break;
            }
            if ri == 0 && head_rows > 0 {
                // 나뉘지 않는 제목 줄이라야 브라우저가 쪽마다 되풀이한다.
                o.push_str("<thead style=\"break-inside:avoid\">");
            }
            let tr = rows[ri];
            let h = tr.c("trPr").and_then(|p| p.c("trHeight")).and_then(|h| h.num("val")).unwrap_or(0.0) * TWIP;
            // shortcut: 칸 하나만 넣거나 지운 흔적(cellIns·cellDel)은 표시하지 않는다. 실제 문서에서 보이면 더한다.
            let edit = tr.c("trPr").and_then(|p| p.c("ins").or(p.c("del")));
            // 줄째 넣거나 지웠으면 칸마다 세지 않고 한 곳으로 센다.
            let changed = edit.is_some() as u32;
            self.inside.set(self.inside.get() + changed);
            let edit = edit.map(|e| self.change_tag(e, "").1).unwrap_or_default();
            let _ = write!(o, "<tr{edit} style=\"height:{h:.1}px{}\">", if tr.at("trPr/cantSplit").is_some_and(El::on) { ";break-inside:avoid" } else { "" });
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
                add(v_band && body_c.is_multiple_of(2), "band1Vert");
                add(v_band && body_c % 2 == 1, "band2Vert");
                add(h_band && body_r.is_multiple_of(2), "band1Horz");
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
            self.inside.set(self.inside.get() - changed);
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
        // 그림 설명은 글상자가 아닐 때만 붙인다. 붙이면 화면 낭독기가 안의 글을 읽지 않는다.
        let alt = k.c("docPr").and_then(|d| d.a("descr")).filter(|t| !t.trim().is_empty() && !body.contains("class=\"tx"));
        let alt = alt.map(|t| format!(" role=\"img\" aria-label=\"{}\"", esc(t))).unwrap_or_default();
        if k.name == "inline" {
            return format!("<span class=\"im\"{alt} style=\"{size}\">{body}</span>");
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
            return format!("<span class=\"im tb\"{alt} style=\"{size}{margin}\">{body}</span>");
        }
        if k.kids.iter().any(|c| matches!(c.name.as_str(), "wrapSquare" | "wrapTight" | "wrapThrough")) {
            let right = matches!(hx.2.as_str(), "right" | "outside") || hx.1.unwrap_or(0.0) > 200.0;
            return format!("<span class=\"im\"{alt} style=\"{size}{margin}float:{}\">{body}</span>", if right { "right" } else { "left" });
        }
        let behind = is_true(k.a("behindDoc"));
        format!(
            "<span class=\"im anc\"{alt} style=\"{size}z-index:{}\" data-x=\"{:.1}\" data-y=\"{:.1}\" data-fx=\"{}\" data-fy=\"{}\" data-ax=\"{}\" data-ay=\"{}\">{body}</span>",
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
        format!("<img loading=\"lazy\" src=\"{}\" alt=\"\" style=\"{css}\">", self.pkg.media_url(&rel.target))
    }
}

#[derive(Default)]
struct Field {
    /// (명령, 결과가 시작됐는지, (문단, 필드가 시작된 자리, 결과가 시작된 자리))
    stack: Vec<(String, bool, Option<(u32, u32, u32)>)>,
    /// 이미 링크 안이라 필드로 링크를 또 만들지 않는다. <a> 안의 <a>는 브라우저가 끊어 버린다.
    linked: bool,
}
impl Field {
    /// 필드로 만든 링크의 (바깥 주소인지, 갈 곳): `HYPERLINK "주소" \l "부분"`, `HYPERLINK \l "책갈피"`, `REF 책갈피 \h`
    fn link(&self) -> Option<(bool, String)> {
        if self.linked {
            return None;
        }
        self.stack.iter().rev().filter(|f| f.1).find_map(|(instr, ..)| {
            // 따옴표 안의 빈칸은 나누지 않는다.
            let mut words: Vec<&str> = vec![];
            for (i, part) in instr.split('"').enumerate() {
                if i % 2 == 1 { words.push(part) } else { words.extend(part.split_whitespace()) }
            }
            let flag = |f: &str| words.iter().position(|w| w.eq_ignore_ascii_case(f));
            match words.first()?.to_ascii_uppercase().as_str() {
                "HYPERLINK" => match (words.get(1).filter(|w| !w.starts_with('\\')), flag("\\l").and_then(|i| words.get(i + 1))) {
                    (Some(url), Some(part)) => Some((true, format!("{url}#{part}"))),
                    (Some(url), None) => Some((true, url.to_string())),
                    (None, part) => part.map(|b| (false, b.to_string())),
                },
                "REF" | "PAGEREF" | "NOTEREF" => flag("\\h").and(words.get(1)).map(|b| (false, b.to_string())),
                _ => None,
            }
        })
    }
    /// 스택에서 뺀 필드의 자리. 다른 필드의 명령 안이면 보이지 않고, 그 명령에 이름만 적는다: `= {PAGE} - 1`
    fn span(&mut self, instr: &str) -> String {
        let hidden = self.hidden();
        if let Some((outer, false, _)) = self.stack.last_mut().filter(|_| field_kind(instr).is_some()) {
            *outer += instr.split_whitespace().next().unwrap_or("");
        }
        if hidden { String::new() } else { field_span(instr).unwrap_or_default() }
    }
    /// 명령 부분이거나, 쪽 번호처럼 우리가 직접 채우는 필드의 옛 결과.
    fn hidden(&self) -> bool {
        self.stack.iter().any(|(i, shown, _)| !shown || field_kind(i).is_some())
    }
}

/// 눈에 보이는 것이 없는 HTML인가. 책갈피만 있는 문단도 한 줄을 차지해야 한다.
fn blank(html: &str) -> bool {
    !html.split('<').enumerate().any(|(i, s)| {
        let (tag, text) = if i == 0 { ("", s) } else { s.split_once('>').unwrap_or((s, "")) };
        !text.is_empty() || !(tag.is_empty() || tag.starts_with('/') || ["i ", "span style", "span class=\"rv", "ins", "del", "a "].iter().any(|t| tag.starts_with(t)))
    })
}

/// 화면이 채우는 필드의 (이름, 더할 수). 계산은 `= PAGE - 1`처럼 수 하나를 더하고 빼는 것까지 하고, 나머지는 저장된 결과를 보인다.
fn field_kind(instr: &str) -> Option<(&'static str, i64)> {
    let sum = instr.trim_start().strip_prefix('=');
    let s = match sum {
        Some(s) => s.split('\\').next()?.split_whitespace().collect::<String>(),
        None => instr.split_whitespace().next()?.into(),
    }
    .to_ascii_uppercase();
    [("SECTIONPAGES", "sn"), ("NUMPAGES", "np"), ("PAGE", "pn")].iter().find_map(|(name, kind)| match s.strip_prefix(name)? {
        "" => Some((*kind, 0)),
        n => Some((*kind, sum.filter(|_| n.starts_with(['+', '-'])).and(n.parse().ok())?)),
    })
}

/// 화면이 쪽을 나눈 뒤에 채우는 자리. 필드에 적힌 번호 모양(`\* roman`)은 구역에서 정한 것보다 앞선다.
fn field_span(instr: &str) -> Option<String> {
    let (kind, add) = field_kind(instr)?;
    let fmt = instr.split("\\*").skip(1).find_map(|s| match s.split_whitespace().next()? {
        "roman" => Some("lowerRoman"),
        "Roman" | "ROMAN" => Some("upperRoman"),
        "alphabetic" => Some("lowerLetter"),
        "Alphabetic" | "ALPHABETIC" => Some("upperLetter"),
        "arabic" | "Arabic" | "ARABIC" => Some("decimal"),
        _ => None,
    });
    let list = fmt.filter(|_| kind == "pn").map(|f| format!(" data-list=\"{}\"", page_numbers(f).join(" "))).unwrap_or_default();
    let add = if add != 0 { format!(" data-add=\"{add}\"") } else { String::new() };
    Some(format!("<span class=\"{kind}\"{list}{add}></span>"))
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
pub(crate) fn math(e: &El) -> String {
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


#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// 본문과 (관계 종류, 파트 이름, 내용)으로 만든 문서. 관계 id는 파트 이름이다.
    fn made(body: &str, parts: &[(&str, &str, &str)]) -> Value {
        load(body, parts).unwrap()
    }

    fn load(body: &str, parts: &[(&str, &str, &str)]) -> Res<Value> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let mut put = |n: &str, t: &str| {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        };
        let rels: String = parts.iter().map(|(k, n, _)| format!("<Relationship Id=\"{n}\" Type=\"x/{k}\" Target=\"{n}\"/>")).collect();
        let rels = format!("<Relationships>{rels}</Relationships>");
        put("_rels/.rels", "<Relationships><Relationship Id=\"a\" Type=\"x/officeDocument\" Target=\"w/doc\"/></Relationships>");
        put("w/doc", &format!("<document xmlns:r=\"x/officeDocument/relationships\"><body>{body}</body></document>"));
        put("w/_rels/doc.rels", &rels);
        for (_, n, t) in parts {
            put(&format!("w/{n}"), t);
            put(&format!("w/_rels/{n}.rels"), &rels);
        }
        open(&Package::open(1, z.finish().unwrap().into_inner()).unwrap(), false)
    }

    #[test]
    fn small_files_that_repeat_a_long_text_end_with_an_error() {
        let long = "가".repeat(40_000);
        let p = format!("<p><r><t>{long}</t></r></p>");
        let notes = format!("<footnotes><footnote id='2'>{p}</footnote></footnotes>");
        let list = format!("<numbering><abstractNum abstractNumId='0'><lvl ilvl='0'><lvlText val='{long}'/></lvl></abstractNum><num numId='1'><abstractNumId val='0'/></num></numbering>");
        let head = format!("<hdr>{p}</hdr>");
        for (body, part) in [
            ("<p><r><footnoteReference id='2'/></r></p>", ("footnotes", "f", notes.as_str())),
            ("<p><pPr><numPr><numId val='1'/></numPr></pPr></p>", ("numbering", "n", &list)),
            ("<p><pPr><sectPr/></pPr></p>", ("header", "h", &head)),
        ] {
            let first = "<p><pPr><sectPr><headerReference r:id='h'/></sectPr></pPr></p>";
            assert!(load(&format!("{first}{}", body.repeat(3)), &[part]).is_ok());
            assert!(load(&format!("{first}{}", body.repeat(100)), &[part]).unwrap_err().contains("너무 커서"), "{}", part.0);
        }
    }

    #[test]
    fn page_counts_can_be_part_of_a_sum() {
        let ch = |k: &str| format!("<r><fldChar fldCharType='{k}'/></r>");
        let field = |code: &str, shown: &str| format!("{}{code}{}<r><t>{shown}</t></r>{}", ch("begin"), ch("separate"), ch("end"));
        let say = |s: &str| format!("<r><instrText>{s}</instrText></r>");
        let html = |f: &str| made(&format!("<p>{f}</p>"), &[])["sections"][0]["html"].as_str().unwrap().to_string();
        let pages = field(&say(" NUMPAGES "), "9");
        let sum = html(&field(&format!("{}{pages}{}", say(" = "), say(" - 1 \\* MERGEFORMAT ")), "8"));
        assert!(sum.contains("<span class=\"np\" data-add=\"-1\"></span>") && !sum.contains(['8', '9']), "{sum}");
        assert!(html(&field(&say("SECTIONPAGES"), "9")).contains("<span class=\"sn\"></span>"));
        // 화면이 셈하지 못하는 식은 저장된 결과를 보인다.
        let more = html(&field(&format!("{}{pages}{}", say(" = 2 * "), say(" ")), "18"));
        assert!(more.contains("18") && !more.contains("class=\"np\""), "{more}");
    }

    #[test]
    fn list_numbers_follow_the_restart_rule_and_the_list_style() {
        let lvl = |i: u32, text: &str, more: &str| format!("<lvl ilvl='{i}'><start val='1'/><numFmt val='decimal'/>{more}<lvlText val='{text}'/></lvl>");
        let numbering = format!(
            "<numbering><abstractNum abstractNumId='0'>{}{}{}{}</abstractNum><abstractNum abstractNumId='1'><numStyleLink val='S'/></abstractNum>
             <abstractNum abstractNumId='2'><styleLink val='S'/>{}{}</abstractNum>
             <num numId='1'><abstractNumId val='0'/></num><num numId='2'><abstractNumId val='1'/></num></numbering>",
            lvl(0, "제%1장", ""), lvl(1, "제%2조", "<lvlRestart val='0'/>"), lvl(2, "%3항", "<lvlRestart val='1'/>"), lvl(3, "%4호", ""), lvl(0, "%1.", ""), lvl(1, "%1.%2", "")
        );
        let numbers = |list: &[(u32, u32)]| {
            let body: String = list.iter().map(|(n, l)| format!("<p><pPr><numPr><ilvl val='{l}'/><numId val='{n}'/></numPr></pPr><r><t>글</t></r></p>")).collect();
            let v = made(&body, &[("numbering", "n", &numbering)]);
            let html = v["sections"][0]["html"].as_str().unwrap().to_string();
            html.split("class=\"bu\"").skip(1).map(|s| s.split(['>', '<']).nth(1).unwrap().trim().to_string()).collect::<Vec<_>>()
        };
        // 조는 장이 바뀌어도 이어 센다. 항은 장이 바뀔 때만, 호는 앞 수준이 나올 때마다 다시 센다.
        assert_eq!(
            numbers(&[(1, 0), (1, 1), (1, 2), (1, 3), (1, 1), (1, 2), (1, 3), (1, 0), (1, 1), (1, 2), (1, 3)]),
            ["제1장", "제1조", "1항", "1호", "제2조", "2항", "1호", "제2장", "제3조", "1항", "1호"]
        );
        assert_eq!(numbers(&[(2, 0), (2, 1), (2, 1), (2, 0), (2, 1)]), ["1.", "1.1", "1.2", "2.", "2.1"]);
    }

    #[test]
    fn web_links_keep_the_part_after_the_hash() {
        let field = |i: &str| format!("<p><r><fldChar fldCharType='begin'/></r><r><instrText>{i}</instrText></r><r><fldChar fldCharType='separate'/></r><r><t>글</t></r><r><fldChar fldCharType='end'/></r></p>");
        let v = made(&[field("HYPERLINK \"https://a.kr/b\" \\l \"c\""), field("HYPERLINK \"https://a.kr/b\" \\o \"설명\"")].concat(), &[]);
        let html = v["sections"][0]["html"].as_str().unwrap();
        assert!(html.contains("href=\"https://a.kr/b#c\"") && html.contains("href=\"https://a.kr/b\""), "{html}");
    }

    #[test]
    fn headers_and_page_numbers_follow_the_settings() {
        let refs = "<headerReference type='default' r:id='odd'/><headerReference type='even' r:id='even'/>";
        let body = format!("<p><pPr><sectPr>{refs}<pgNumType fmt='lowerRoman'/></sectPr></pPr></p><p><r><t>본문</t></r></p><sectPr><pgNumType start='1'/></sectPr>");
        let head = |s: &str| format!("<hdr><p><fldSimple instr='{s}'/></p></hdr>");
        let (odd, even) = (head(" PAGE \\* MERGEFORMAT "), head("PAGE \\* ROMAN \\* MERGEFORMAT"));
        let open = |settings: &str| made(&body, &[("header", "odd", &odd), ("header", "even", &even), ("settings", "s", settings)]);
        let v = open("<settings><evenAndOddHeaders val='0'/></settings>");
        assert_eq!(v["sections"][0]["hf"].as_object().unwrap().keys().collect::<Vec<_>>(), ["header-default"]);
        assert_eq!((&v["sections"][0]["nums"][3], &v["sections"][1]["nums"]), (&json!("iv"), &Value::Null));
        let v = open("<settings><evenAndOddHeaders/></settings>");
        let hf = &v["sections"][1]["hf"];
        assert!(hf["header-default"].as_str().unwrap().contains("<span class=\"pn\"></span>"));
        assert!(hf["header-even"].as_str().unwrap().contains("<span class=\"pn\" data-list=\"I II III IV "));
    }

    #[test]
    fn smart_art_that_points_to_itself_ends() {
        let art = "<graphic><graphicData><relIds r:dm='data'/></graphicData></graphic>";
        let data = "<dataModel><ext><dataModelExt relId='art'/></ext></dataModel>";
        let loops = format!(
            "<drawing xmlns:r=\"x/officeDocument/relationships\"><spTree><sp><spPr><xfrm><off x='0' y='0'/><ext cx='9525' cy='9525'/></xfrm></spPr></sp>
             <graphicFrame><xfrm><off x='0' y='0'/><ext cx='9525' cy='9525'/></xfrm>{art}</graphicFrame></spTree></drawing>"
        );
        let v = made(&format!("<p><r><drawing><inline><extent cx='95250' cy='95250'/>{art}</inline></drawing></r></p>"), &[("diagramData", "data", data), ("diagramDrawing", "art", &loops)]);
        // 바깥 틀, 도형, 그리지 않은 안쪽 틀
        assert_eq!(v["sections"][0]["html"].as_str().unwrap().matches("class=\"sp\"").count(), 3);
    }

    fn sample() -> Value {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/검토.docx");
        open(&Package::open(1, std::fs::read(path).unwrap()).unwrap(), false).unwrap()
    }

    #[test]
    fn tracked_changes_and_comments() {
        let v = sample();
        let (r, html) = (&v["review"], v["sections"][0]["html"].as_str().unwrap());
        assert_eq!(r["people"], json!(["이서연", "김민수"]));
        let kinds: Vec<&str> = r["changes"].as_array().unwrap().iter().map(|c| c[0].as_str().unwrap()).collect();
        // 줄째 지운 표의 한 줄은 칸이 셋이어도 한 곳이다.
        assert_eq!(kinds, ["del", "ins", "del", "fmt", "from", "del", "del", "ins", "to", "ins", "del", "ins", "del", "ins"]);
        assert_eq!(r["memos"][0]["replies"][0]["text"], "어제 다시 받아 대금에 반영했습니다.");
        assert_eq!((&r["memos"][1]["done"], r["memos"].as_array().unwrap().len()), (&json!(true), 3));
        assert!(html.contains("<i class=\"ca\" data-c=\"0\"></i><del class=\"rv del w1 \" data-r=\"0\">"));
        // 앞 번호의 문단을 지웠으므로 반영한 글에서는 3번이 2번이 된다.
        assert!(html.contains("<span class=\"bu\" data-f=\"2.\t\""));
        assert_eq!(html.matches("class=\"p gone\"").count(), 2);
        assert!(!v["sections"][1]["html"].as_str().unwrap().contains("class=\"rv"));
    }

    #[test]
    fn hostile_comments_do_not_loop_or_leak_markup() {
        let c = parse_xml(r#"<comments><comment id="1" author="&lt;img src=x onerror=1&gt;"><p paraId="A"><r><t>가</t></r></p></comment><comment id="2"><p paraId="B"><r><t>나</t></r></p></comment><comment id="3"/></comments>"#).unwrap();
        let ring = parse_xml(r#"<commentsEx><commentEx paraId="A" paraIdParent="B"/><commentEx paraId="B" paraIdParent="A"/></commentsEx>"#).unwrap();
        let mut r = Review::default();
        let m = memos(&c, &ring, &mut r);
        // 서로를 답글로 가리켜도 끝나고, 어느 메모도 사라지지 않는다.
        let all: usize = m.iter().map(|m| 1 + m["replies"].as_array().unwrap().len()).sum();
        assert_eq!(all, 3);
        // 이름은 그대로 넘기고 화면에서 이스케이프한다(JSON 문자열이라 HTML에 섞이지 않는다).
        assert_eq!(r.people[0], "<img src=x onerror=1>");
    }
}
