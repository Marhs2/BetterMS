//! HWPX(OWPML, 압축된 XML)를 읽어 `hwp`의 문서 꼴로 옮긴다.

use crate::hwp::{self, *};
use crate::hwpdraw::{self, arc, crop, drawable, filter, group, settle, Fill, Geo, Grad, Pic, Shape, Seg, Text};
use crate::ooxml::{El, Package, Res, Theme};
use quick_xml::events::Event;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

mod edit;
pub use edit::{alone, Hwpx};
#[cfg(test)]
pub(crate) use edit::tests as shake;

const DEPTH: usize = 400;
const LANGS: [&str; 7] = ["hangul", "latin", "hanja", "japanese", "other", "symbol", "user"];
/// 이름의 순서가 HWP 5.0의 번호다. OWPML의 DASH는 점선, DOT은 파선이다.
const LINES: &str = "NONE SOLID DOT DASH DASH_DOT DASH_DOT_DOT LONG_DASH CIRCLE DOUBLE_SLIM SLIM_THICK THICK_SLIM SLIM_THICK_SLIM WAVE DOUBLE_WAVE";
const NUMBERS: &str = "DIGIT CIRCLED_DIGIT ROMAN_CAPITAL ROMAN_SMALL LATIN_CAPITAL LATIN_SMALL CIRCLED_LATIN_CAPITAL CIRCLED_LATIN_SMALL \
    HANGUL_SYLLABLE CIRCLED_HANGUL_SYLLABLE HANGUL_JAMO CIRCLED_HANGUL_JAMO HANGUL_PHONETIC IDEOGRAPH CIRCLED_IDEOGRAPH DECAGON_CIRCLE DECAGON_CIRCLE_HANJA";

/// 고칠 때 쓰는 문단 번호에서 구역이 시작하는 자리
pub const SEC: u32 = 20;

/// 글(`t`) 안의 것이 차지하는 자리 수. 글자는 하나씩이다.
fn wide(name: &str) -> bool {
    matches!(name, "tab" | "lineBreak" | "nbSpace" | "fwSpace" | "hyphen")
}

/// `run` 안의 것이 자리 하나를 차지하는지. 머리말이나 단 설정처럼 글 사이에 보이지 않는 것은 자리가 없어, 글을 지워도 남는다.
fn takes<'a>(name: &str, mut kids: impl Iterator<Item = &'a str>) -> bool {
    match name {
        "" | "#" | "secPr" => false,
        "ctrl" => kids.any(|k| matches!(k, "fieldBegin" | "fieldEnd" | "footNote" | "endNote" | "autoNum" | "hiddenComment")),
        _ => true,
    }
}

/// 묶음 안의 파일들을 적은 파트
fn listing(pkg: &Package) -> String {
    let root = pkg.xml("META-INF/container.xml").and_then(|c| c.find("rootfile")?.a("full-path").map(String::from));
    root.filter(|p| pkg.xml(p).is_some()).unwrap_or("Contents/content.hpf".into())
}

/// (묶음 안의 파일들, 구역들의 경로)
fn sections(pkg: &Package) -> (HashMap<String, String>, Vec<String>) {
    let hpf = pkg.xml(&listing(pkg)).unwrap_or_default();
    let files: HashMap<String, String> = hpf.at("manifest").iter().flat_map(|m| m.cs("item")).filter_map(|i| Some((i.a("id")?.into(), i.a("href")?.into()))).collect();
    let mut parts: Vec<String> = hpf.at("spine").iter().flat_map(|s| s.cs("itemref")).filter_map(|r| files.get(r.a("idref")?)).filter(|f| f.contains("section")).cloned().collect();
    if parts.is_empty() {
        parts = (0..1000).map(|i| format!("Contents/section{i}.xml")).take_while(|p| pkg.read(p).is_some()).collect();
    }
    (files, parts)
}

/// `seats`이면 글자마다 문서의 어디인지 알 수 있게 `data-o`를 붙인다. 꼴은 `docx::open`과 같다.
pub fn open(pkg: &Package, seats: bool) -> Res<Value> {
    if pkg.text("META-INF/manifest.xml").is_some_and(|m| m.contains("encryption-data")) {
        return Err(hwp::LOCKED.into());
    }
    let (files, parts) = sections(pkg);
    let old = doubled(pkg);
    let head = part(pkg, HEADER).and_then(|t| tree(&t)).map_err(|_| "문서의 글자·문단 모양을 읽을 수 없습니다. 파일이 손상되었을 수 있습니다.")?;
    let mut r = Reader { pkg, files, doc: Doc { id: pkg.id, ..Doc::default() }, old, sec: RefCell::default(), note: RefCell::new([0; 2]), memos: RefCell::default() };
    r.header(&head);
    for (i, p) in parts.iter().enumerate() {
        let mut x = part(pkg, p).and_then(|t| tree(&t)).map_err(|e| format!("{}번째 구역을 읽을 수 없습니다. {e}", i + 1))?;
        if seats {
            crate::docx::seated(&mut x, &mut ((i as u32) << SEC));
        }
        r.sec.replace(Section::default());
        r.memos.borrow_mut().0.clear();
        ends(&x, &mut r.memos.borrow_mut().0);
        let paras = r.paras(&x);
        r.doc.sections.push(Section { paras, ..r.sec.take() });
    }
    if let Some(s) = r.doc.sections.first_mut().filter(|s| s.start.is_none()) {
        s.start = head.c("beginNum").and_then(|b| b.num("page")).map(|n| n as i64).filter(|n| *n > 1);
    }
    let mut v = hwp::view(&r.doc)?;
    if seats {
        let named = head.at("refList/styles").into_iter().flat_map(|l| l.cs("style")).filter(|s| s.a("type") != Some("CHAR")).filter_map(|s| s.a("name"));
        v["styles"] = named.collect();
    }
    Ok(v)
}

pub const HEADER: &str = "Contents/header.xml";

/// 옛 판의 여백 값은 두 배로 적혀 있다.
fn doubled(pkg: &Package) -> bool {
    pkg.xml("version.xml").and_then(|v| v.num("xmlVersion")).is_some_and(|v| v < 1.4)
}

/// 문서 정보 창에 보일 값.
pub fn info(pkg: &Package) -> Vec<(&'static str, String)> {
    let hpf = pkg.xml("Contents/content.hpf").unwrap_or_default();
    let Some(m) = hpf.c("metadata") else { return vec![] };
    let meta = |n: &str| m.cs("meta").find(|e| e.a("name") == Some(n)).map(|e| e.text.trim().to_string());
    let list = [
        ("제목", m.c("title").map(|t| t.text.trim().to_string())), ("만든 사람", meta("creator")), ("마지막으로 저장한 사람", meta("lastsaveby")),
        ("만든 때", meta("CreatedDate")), ("고친 때", meta("ModifiedDate")),
    ];
    list.into_iter().filter_map(|(k, v)| Some((k, v.filter(|v| !v.is_empty())?))).collect()
}

fn part(pkg: &Package, path: &str) -> Res<String> {
    pkg.text(path).ok_or("파일이 손상되었거나 일부가 빠져 있습니다.".into())
}

/// `El` 트리. 글(`t`) 안에서는 글자와 표시(탭·줄바꿈 등)의 순서가 뜻을 가지므로 글자도 `#` 요소로 끼워 넣는다.
fn tree(xml: &str) -> Res<El> {
    let mut rd = quick_xml::Reader::from_str(xml);
    let mut stack = vec![El::default()];
    // 한글이 저장해 둔 줄 배치는 양이 많아 줄마다의 세로 자리만 문단의 글로 적어 둔다.
    let mut skip = 0;
    let shut = |stack: &mut Vec<El>| {
        if stack.len() > 1 {
            let e = stack.pop().unwrap();
            stack.last_mut().unwrap().add(e);
        }
    };
    let add = |stack: &mut Vec<El>, t: &str| {
        let e = stack.last_mut().unwrap();
        if e.name != "t" {
            return e.text.push_str(t);
        }
        match e.kids.last_mut().filter(|k| k.name == "#") {
            Some(k) => k.text.push_str(t),
            None => e.add(El { name: "#".into(), text: t.into(), ..El::default() }),
        }
    };
    loop {
        let ev = rd.read_event().map_err(|_| "파일이 손상되었을 수 있습니다.")?;
        match ev {
            Event::Start(s) if skip > 0 || s.local_name().as_ref() == "linesegarray" => skip += 1,
            Event::Empty(s) if skip == 1 => {
                if let Some(v) = s.attributes().flatten().find(|a| a.key.as_ref() == "vertpos") {
                    let p = stack.last_mut().unwrap();
                    p.text.push(' ');
                    p.text += &v.value;
                }
            }
            Event::End(_) if skip > 0 => skip -= 1,
            Event::Eof => break,
            _ if skip > 0 => {}
            Event::Start(s) => {
                if stack.len() > DEPTH {
                    return Err("표나 글상자가 비정상적으로 깊게 겹쳐 있습니다.".into());
                }
                stack.push(el(&s));
            }
            Event::Empty(s) => {
                stack.push(el(&s));
                shut(&mut stack);
            }
            Event::End(_) => shut(&mut stack),
            Event::Text(t) => add(&mut stack, &t),
            Event::CData(t) => add(&mut stack, &t),
            Event::GeneralRef(r) => {
                if let Ok(s) = quick_xml::escape::unescape(&format!("&{};", &*r)) {
                    add(&mut stack, &s);
                }
            }
            _ => {}
        }
    }
    while stack.len() > 1 {
        shut(&mut stack);
    }
    stack.pop().unwrap().kids.into_iter().next().ok_or("내용이 비어 있습니다.".into())
}

fn el(s: &quick_xml::events::BytesStart) -> El {
    let mut attrs: Vec<_> = s.attributes().with_checks(false).flatten().map(|a| {
        let v = quick_xml::escape::unescape(&a.value).unwrap_or_else(|_| (&*a.value).into());
        (a.key.local_name().as_ref().into(), v.into())
    }).collect();
    attrs.shrink_to_fit();
    El { name: s.local_name().as_ref().into(), attrs, ..El::default() }
}

// ───────────────────────── 값 ─────────────────────────

fn id(e: &El, name: &str) -> u32 {
    e.a(name).and_then(|v| v.parse().ok()).unwrap_or(u32::MAX)
}

fn val(e: Option<&El>, name: &str) -> f64 {
    e.and_then(|e| e.num(name)).unwrap_or(0.0)
}

/// 음수를 부호 없는 32비트로 적은 파일이 있다.
fn signed(e: Option<&El>, name: &str) -> f64 {
    e.and_then(|e| e.a(name)?.parse::<i64>().ok()).unwrap_or(0) as i32 as f64
}

fn yes(e: Option<&El>, name: &str) -> bool {
    e.is_some_and(|e| matches!(e.a(name), Some("1" | "true")))
}

/// 빈칸으로 나눈 이름 목록에서의 번호. 없으면 0.
fn code(list: &str, name: Option<&str>) -> u8 {
    list.split_whitespace().position(|n| Some(n) == name).unwrap_or(0) as u8
}

fn color(v: Option<&str>) -> Option<u32> {
    let h = v?.strip_prefix('#')?;
    u32::from_str_radix(h.get(h.len().checked_sub(6)?..)?, 16).ok()
}

/// 왼쪽, 오른쪽, 위, 아래
fn four(e: Option<&El>) -> [f64; 4] {
    ["left", "right", "top", "bottom"].map(|k| signed(e, k))
}

fn letter(e: &El, name: &str) -> String {
    // 글자의 코드값으로 적은 파일과 글자 그대로 적은 파일이 있다.
    let v = e.a(name).unwrap_or("");
    match v.parse::<u32>() {
        Ok(n) if n > 9 => char::from_u32(n).map(String::from).unwrap_or_default(),
        Ok(0) => String::new(),
        _ => v.into(),
    }
}

/// `switch`에서 고른 갈래와, 그 값이 두 배로 적혀 있는지.
fn choose(e: &El) -> Option<(&El, bool)> {
    let new = e.cs("case").find(|c| c.a("required-namespace").is_some_and(|n| n.contains("HwpUnitChar")));
    new.map(|c| (c, false)).or(e.c("default").map(|d| (d, true)))
}

struct Reader<'a> {
    pkg: &'a Package,
    files: HashMap<String, String>,
    doc: Doc,
    old: bool,
    sec: RefCell<Section>,
    /// 번호를 적지 않은 각주와 미주를 센다.
    note: RefCell<[i64; 2]>,
    /// 이 구역에서 끝이 적힌 필드들과, 지금까지 나온 메모들의 번호
    memos: RefCell<(HashSet<String>, HashSet<String>)>,
}

fn ends(e: &El, o: &mut HashSet<String>) {
    if e.name == "fieldEnd" { o.extend(e.a("beginIDRef").map(str::to_string)) }
    e.kids.iter().for_each(|k| ends(k, o));
}

impl Reader<'_> {
    // ───────────── 모양 ─────────────

    fn header(&mut self, head: &El) {
        self.doc.word = head.c("compatibleDocument").and_then(|c| c.a("targetProgram")) == Some("MS_WORD");
        let Some(list) = head.c("refList") else { return };
        let all = |a: &'static str, b: &'static str| list.c(a).into_iter().flat_map(move |l| l.cs(b));
        for f in all("fontfaces", "fontface") {
            let lang = LANGS.iter().position(|l| f.a("lang").is_some_and(|v| v.eq_ignore_ascii_case(l))).unwrap_or(0);
            self.doc.fonts[lang] = f.cs("font").map(|f| (id(f, "id"), f.a("face").unwrap_or("").into())).collect();
        }
        self.doc.borders = all("borderFills", "borderFill").map(|b| (id(b, "id"), self.border(b))).collect();
        self.doc.chars = all("charProperties", "charPr").map(|c| (id(c, "id"), char_pr(c))).collect();
        self.doc.paras = all("paraProperties", "paraPr").map(|p| (id(p, "id"), self.para_pr(p))).collect();
        self.doc.tabs = all("tabProperties", "tabPr").map(|t| (id(t, "id"), tab_pr(t))).collect();
        self.doc.nums = all("numberings", "numbering").map(|n| (id(n, "id"), numbering(n))).collect();
        for b in all("bullets", "bullet") {
            let own = b.c("paraHead").map(level).unwrap_or_default();
            // shortcut: 그림 글머리표는 점으로 바꾼다. 그림을 쓰려면 글자 크기에 맞춘 그림을 넣어야 한다.
            let text = if yes(Some(b), "useImage") { "•" } else { b.a("char").unwrap_or("•") };
            self.doc.bullets.insert(id(b, "id"), Level { text: text.into(), ..own });
        }
        self.doc.styles = all("styles", "style").map(|s| (id(s, "id"), (s.a("name").unwrap_or("").into(), id(s, "charPrIDRef")))).collect();
    }

    fn border(&self, b: &El) -> Border {
        let line = |e: Option<&El>| {
            let e = e?;
            let mm: f64 = e.a("width").unwrap_or("").trim_end_matches("mm").trim().parse().unwrap_or(0.1);
            Some(Line { kind: code(LINES, e.a("type")), w: mm.clamp(0.0, 20.0) * 96.0 / 25.4, color: color(e.a("color")).unwrap_or(0) })
        };
        let slash = |n: &str| b.c(n).is_some_and(|s| !matches!(s.a("type"), None | Some("NONE")));
        Border {
            side: ["leftBorder", "rightBorder", "topBorder", "bottomBorder"].map(|n| line(b.c(n)).unwrap_or_default()),
            slash: (slash("slash"), slash("backSlash")), diag: line(b.c("diagonal")).unwrap_or_default(), fill: self.fill(b.c("fillBrush")),
        }
    }

    fn fill(&self, e: Option<&El>) -> Fill {
        let mut f = Fill::default();
        let Some(e) = e else { return f };
        if let Some(w) = e.c("winBrush") {
            f.bg = color(w.a("faceColor"));
            f.hatch = w.a("hatchStyle").and_then(|h| "HORIZONTAL VERTICAL BACK_SLASH SLASH CROSS CROSS_DIAGONAL".split(' ').position(|n| n == h)).zip(color(w.a("hatchColor"))).map(|(k, c)| (k as u8, c));
            f.alpha = val(Some(w), "alpha") / 255.0;
        }
        if let Some(g) = e.c("gradation") {
            let colors: Vec<u32> = g.cs("color").filter_map(|c| color(c.a("value"))).take(64).collect();
            f.grad = (!colors.is_empty()).then(|| Grad { kind: 1 + code("LINEAR RADIAL CONICAL SQUARE", g.a("type")), angle: val(Some(g), "angle"), center: (val(Some(g), "centerX"), val(Some(g), "centerY")), colors });
        }
        if let Some(i) = e.c("imgBrush") {
            const MODES: &str = "TILE TILE_HORZ_TOP TILE_HORZ_BOTTOM TILE_VERT_LEFT TILE_VERT_RIGHT TOTAL CENTER CENTER_TOP CENTER_BOTTOM LEFT_CENTER LEFT_TOP LEFT_BOTTOM RIGHT_CENTER RIGHT_TOP RIGHT_BOTTOM";
            f.img = i.c("img").and_then(|i| self.image(i)).filter(|(_, ext)| drawable(ext)).map(|(p, _)| (self.pkg.media_url(&p), code(MODES, i.a("mode"))));
        }
        f
    }

    /// 그림 참조 → (묶음 안의 경로, 확장자)
    fn image(&self, img: &El) -> Option<(String, String)> {
        let href = self.files.get(img.a("binaryItemIDRef")?).filter(|_| !self.pkg.size.full(0))?;
        self.pkg.size.add(href.len());
        let ext = href.rsplit('.').next().unwrap_or("").to_string();
        Some((href.clone(), ext))
    }

    fn para_pr(&self, e: &El) -> ParaPr {
        // 여백과 줄 간격은 새 단위의 갈래에 있으면 그것을, 없으면 바로 아래의 것을 쓴다.
        let pick = |name: &str| {
            let sw = e.cs("switch").filter_map(choose).find_map(|(c, twice)| Some((c.c(name)?, twice)));
            sw.or(e.c(name).map(|x| (x, false))).map(|(x, twice)| (x, if twice || self.old { 0.5 } else { 1.0 }))
        };
        let mut p = ParaPr { tab: id(e, "tabPrIDRef"), ..ParaPr::default() };
        p.align = code("JUSTIFY LEFT RIGHT CENTER DISTRIBUTE DISTRIBUTE_SPACE", e.c("align").and_then(|a| a.a("horizontal")));
        if let Some(h) = e.c("heading") {
            p.head = code("NONE OUTLINE NUMBER BULLET", h.a("type"));
            p.num = id(h, "idRef");
            p.level = val(Some(h), "level").clamp(0.0, 9.0) as usize;
        }
        if let Some((m, k)) = pick("margin") {
            let v = |n: &str| signed(m.c(n), "value") * k;
            (p.left, p.right, p.indent, p.before, p.after) = (v("left"), v("right"), v("intent"), v("prev"), v("next"));
        }
        if let Some((l, k)) = pick("lineSpacing") {
            let kind = code("PERCENT FIXED BETWEEN_LINES AT_LEAST", l.a("type"));
            p.line = (kind, val(Some(l), "value") * if kind == 0 { 1.0 } else { k });
        }
        let brk = e.c("breakSetting");
        p.by_char = brk.and_then(|b| b.a("breakNonLatinWord")) != Some("BREAK_WORD");
        p.no_orphan = yes(brk, "widowOrphan");
        (p.keep_next, p.keep_lines, p.page_before) = (yes(brk, "keepWithNext"), yes(brk, "keepLines"), yes(brk, "pageBreakBefore"));
        if let Some(b) = e.c("border") {
            p.border = id(b, "borderFillIDRef");
            p.inset = ["offsetLeft", "offsetRight", "offsetTop", "offsetBottom"].map(|k| signed(Some(b), k));
        }
        p
    }

    // ───────────── 본문 ─────────────

    fn paras(&self, list: &El) -> Vec<Para> {
        let mut o = Vec::with_capacity(list.cs("p").count());
        o.extend(list.cs("p").map(|p| self.para(p)));
        o
    }

    fn sub(&self, e: &El) -> Vec<Para> {
        e.c("subList").map(|l| self.paras(l)).unwrap_or_default()
    }

    fn para(&self, e: &El) -> Para {
        let mut p = Para { shape: id(e, "paraPrIDRef"), style: id(e, "styleIDRef"), seat: e.a(crate::docx::SEAT).and_then(|n| n.parse().ok()), ..Para::default() };
        let mut off = 0;
        p.lines = e.text.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        p.brk = (yes(Some(e), "pageBreak") as u8 * 4) | (yes(Some(e), "columnBreak") as u8 * 8);
        for r in e.cs("run") {
            let chr = id(r, "charPrIDRef");
            p.end = chr;
            for k in &r.kids {
                self.item(k, chr, &mut p.runs);
                if k.name == "t" {
                    // `mark`가 버린 것은 자리도 없다.
                    for m in k.kids.iter().filter(|m| mark(m).is_some()) {
                        let n = if m.name == "#" { m.text.chars().filter(|c| !matches!(c, '\n' | '\r')).count() as u32 } else { wide(&m.name) as u32 };
                        p.at.push([off, n]);
                        off += n;
                    }
                    continue;
                }
                let n = takes(&k.name, k.kids.iter().map(|k| k.name.as_str())) as u32;
                // 여럿으로 보이는 것은 첫째가 자리를 맡는다.
                if p.at.len() < p.runs.len() { p.at.push([off, n]) }
                p.at.resize(p.runs.len(), [off + n, 0]);
                off += n;
            }
        }
        p.link();
        p
    }

    fn item(&self, k: &El, chr: u32, out: &mut Vec<(u32, Item)>) {
        let mut put = |i: Item| out.push((chr, i));
        match k.name.as_str() {
            "t" => k.kids.iter().filter_map(mark).for_each(put),
            "secPr" => self.section(k),
            "ctrl" => k.kids.iter().for_each(|c| self.item(c, chr, out)),
            "compose" => put(Item::Over(k.a("composeText").unwrap_or("").into(), code("CHAR SHAPE_CIRCLE SHAPE_REVERSAL_CIRCLE SHAPE_RECTANGLE SHAPE_REVERSAL_RECTANGLE", k.a("circleType")))),
            "dutmal" => {
                let t = |n: &str| k.c(n).map(|e| e.text.clone()).unwrap_or_default();
                put(Item::Ruby(t("mainText"), t("subText")));
            }
            // 양식 개체는 지금 값을 글로 보여 준다.
            "checkBtn" | "radioBtn" | "btn" => {
                let on = matches!(k.a("value"), Some("CHECKED" | "1"));
                let box_ = match (k.name.as_str(), on) {
                    ("checkBtn", true) => "☑ ",
                    ("checkBtn", _) => "☐ ",
                    ("radioBtn", true) => "◉ ",
                    ("radioBtn", _) => "○ ",
                    _ => "",
                };
                put(Item::Text(format!("{box_}{}", k.a("caption").unwrap_or(""))));
            }
            "edit" => put(Item::Text(k.c("text").map(|t| t.text.clone()).unwrap_or_default())),
            "comboBox" | "listBox" => put(Item::Text(k.a("selectedValue").unwrap_or("").into())),
            "switch" => {
                let new = k.cs("case").find(|c| c.kids.iter().any(|e| e.name == "chart")).or(k.c("default"));
                for e in new.iter().flat_map(|c| &c.kids) {
                    self.item(e, chr, out);
                }
            }
            _ => {
                if matches!((k.name.as_str(), k.a("type")), ("hiddenComment", _) | ("fieldBegin", Some("MEMO"))) {
                    let get = |n: &str| k.at("parameters")?.kids.iter().find(|p| p.a("name") == Some(n)).map(|p| p.text.trim().to_string()).filter(|t| !t.is_empty());
                    // 번호가 겹치면 어느 것인지 알 수 없어 고칠 수 없다.
                    let id = k.a("id").filter(|i| k.name == "fieldBegin" && !i.is_empty() && self.memos.borrow_mut().1.insert(i.to_string())).unwrap_or("").to_string();
                    return put(Item::Memo(Box::new(Memo { open: self.memos.borrow().0.contains(&id), id, who: get("Author").unwrap_or_default(), when: get("CreateDateTime"), paras: self.sub(k) })));
                }
                if let Some(i) = self.ctrl(k).or_else(|| Some(Item::Obj(Box::new(self.obj(k)?)))) {
                    out.push((chr, i));
                }
            }
        }
    }

    fn section(&self, e: &El) {
        let mut s = self.sec.borrow_mut();
        s.outline = id(e, "outlineShapeIDRef");
        s.tab = e.num("tabStopVal").unwrap_or(val(Some(e), "tabStop") / 2.0);
        s.start = e.c("startNum").and_then(|n| n.num("page")).map(|n| n as i64).filter(|n| *n > 0);
        if let Some(p) = e.c("pagePr") {
            let (w, h) = (val(Some(p), "width"), val(Some(p), "height"));
            let (w, h) = if p.a("landscape") == Some("NARROWLY") { (h, w) } else { (w, h) };
            let m = |k: &str| signed(p.c("margin"), k);
            s.page = Page { w, h, left: m("left"), right: m("right"), top: m("top"), bottom: m("bottom"), head: m("header"), foot: m("footer"), gutter: m("gutter") };
        }
        if let Some(v) = e.c("visibility") {
            let bits = [("hideFirstHeader", 1), ("hideFirstFooter", 2), ("hideFirstMasterPage", 4), ("hideFirstPageNum", 32)];
            s.hide = bits.iter().filter(|(n, _)| yes(Some(v), n)).map(|b| b.1).sum();
            let frame = |k: &str| [("border", 8), ("fill", 16)].iter().filter(|(n, _)| v.a(n) == Some(k)).map(|b| b.1).sum::<u32>();
            s.hide += frame("HIDE_FIRST");
            s.rest = frame("SHOW_FIRST");
        }
        if let Some(b) = e.cs("pageBorderFill").find(|b| matches!(b.a("type"), None | Some("BOTH"))).or(e.c("pageBorderFill")) {
            // 값의 이름과 반대로 PAPER가 글 영역에서, CONTENT가 종이 끝에서 잰다.
            s.frame = Some((id(b, "borderFillIDRef"), b.a("textBorder") == Some("CONTENT"), four(b.c("offset"))));
        }
        for m in e.cs("masterPage").take(3) {
            let Some(x) = m.a("idRef").and_then(|i| self.files.get(i)).and_then(|p| self.pkg.text(p)).and_then(|t| tree(&t).ok()) else { continue };
            // 바탕쪽이 다시 구역 설정을 담고 있어도 이 구역의 설정은 그대로 둔다.
            drop(s);
            let keep = self.sec.take();
            let list = self.sub(&x);
            s = self.sec.borrow_mut();
            *s = keep;
            s.masters.push((code("BOTH EVEN ODD", x.a("type")), list));
        }
    }

    fn ctrl(&self, c: &El) -> Option<Item> {
        Some(match c.name.as_str() {
            "colPr" => Item::Cols(Cols {
                n: val(Some(c), "colCount").clamp(1.0, 32.0) as u32,
                gap: val(Some(c), "sameGap").max(c.cs("colSz").map(|s| val(Some(s), "gap")).fold(0.0, f64::max)),
                balance: c.a("type") == Some("BALANCED_NEWSPAPER"),
                rule: c.c("colLine").map(|l| Line { kind: code(LINES, l.a("type")), w: l.a("width").unwrap_or("").trim_end_matches("mm").trim().parse().unwrap_or(0.1) * 96.0 / 25.4, color: color(l.a("color")).unwrap_or(0) }).unwrap_or_default(),
            }),
            "header" | "footer" => Item::Band(c.name == "footer", code("BOTH EVEN ODD", c.a("applyPageType")), self.sub(c)),
            "footNote" | "endNote" => {
                let end = c.name == "endNote";
                let form = c.find("autoNum").and_then(|a| a.c("autoNumFormat"));
                let n = {
                    let mut all = self.note.borrow_mut();
                    all[end as usize] = c.num("number").map_or(all[end as usize] + 1, |n| n as i64);
                    all[end as usize]
                };
                let post = if c.a("suffixChar").is_some() { letter(c, "suffixChar") } else { form.map(|f| letter(f, "suffixChar")).unwrap_or(")".into()) };
                Item::Note(Box::new(Note { kind: end as u8, num: Num { kind: 1 + end as u8, n, fmt: code(NUMBERS, form.and_then(|f| f.a("type"))), pre: letter(c, "prefixChar"), post, sup: true }, paras: self.sub(c) }))
            }
            "autoNum" => {
                let f = c.c("autoNumFormat");
                let at = |n: &str| f.map(|f| letter(f, n)).unwrap_or_default();
                Item::Num(Num {
                    kind: code("PAGE FOOTNOTE ENDNOTE PICTURE TABLE EQUATION TOTAL_PAGE", c.a("numType")), n: c.num("num").unwrap_or(1.0) as i64,
                    fmt: code(NUMBERS, f.and_then(|f| f.a("type"))), pre: at("prefixChar"), post: at("suffixChar"), sup: yes(f, "supscript"),
                })
            }
            "newNum" if matches!(c.a("numType"), None | Some("PAGE")) => Item::Restart(c.num("num")? as i64),
            "pageNum" => Item::PageNo(PageNo {
                pos: code("NONE TOP_LEFT TOP_CENTER TOP_RIGHT BOTTOM_LEFT BOTTOM_CENTER BOTTOM_RIGHT OUTSIDE_TOP OUTSIDE_BOTTOM INSIDE_TOP INSIDE_BOTTOM", c.a("pos")),
                fmt: code(NUMBERS, c.a("formatType")), side: letter(c, "sideChar"),
            }),
            "pageHiding" => {
                let bits = [("hideHeader", 1), ("hideFooter", 2), ("hideMasterPage", 4), ("hideBorder", 8), ("hideFill", 16), ("hidePageNum", 32)];
                Item::Hide(bits.iter().filter(|(n, _)| yes(Some(c), n)).map(|b| b.1).sum())
            }
            "bookmark" => Item::Mark(c.a("name")?.into()),
            "fieldBegin" => Item::Open((c.a("type") == Some("HYPERLINK")).then(|| {
                let get = |n: &str| c.at("parameters")?.kids.iter().find(|p| p.a("name") == Some(n)).map(|p| p.text.as_str()).filter(|t| !t.trim().is_empty());
                // 명령과 달리 주소만 적힌 것은 쌍반점에서 끝나지 않는다.
                hwp::address(&get("Path").map(|p| if p.contains('\\') { p.into() } else { p.replace(';', "\\;") }).or(get("Command").map(str::to_string))?)
            }).flatten()),
            "fieldEnd" => match c.a("beginIDRef").filter(|i| self.memos.borrow().1.contains(*i)) { Some(i) => Item::Said(i.into()), None => Item::Close },
            _ => return None,
        })
    }

    // ───────────── 개체 ─────────────

    fn obj(&self, e: &El) -> Option<Obj> {
        let (sz, pos) = (e.c("sz"), e.c("pos"));
        let own = e.c("curSz").filter(|c| val(Some(c), "width") > 0.0).or(e.c("orgSz"));
        let size = |k: &str, rel: &str| if sz.and_then(|s| s.a(rel)).is_some_and(|r| r != "ABSOLUTE") && own.is_some() { val(own, k) } else { val(sz, k) };
        let place = |n: &str| match pos.and_then(|p| p.a(n)) {
            Some("CENTER") => 1,
            Some("RIGHT" | "BOTTOM" | "OUTSIDE") => 2,
            _ => 0,
        };
        let mut o = Obj {
            inline: yes(pos, "treatAsChar"), wrap: code("SQUARE TOP_AND_BOTTOM BEHIND_TEXT IN_FRONT_OF_TEXT", e.a("textWrap")),
            rel: (code("PAPER PAGE COLUMN PARA", pos.and_then(|p| p.a("horzRelTo"))), code("PAPER PAGE PARA", pos.and_then(|p| p.a("vertRelTo")))),
            align: (place("horzAlign"), place("vertAlign")), x: signed(pos, "horzOffset"), y: signed(pos, "vertOffset"),
            w: size("width", "widthRelTo"), h: size("height", "heightRelTo"), z: signed(Some(e), "zOrder") as i32, out: four(e.c("outMargin")), ..Obj::default()
        };
        if let Some(c) = e.c("caption") {
            o.cap = Some((code("LEFT RIGHT TOP BOTTOM", c.a("side")), val(Some(c), "gap"), self.sub(c)));
        }
        let flip = (yes(e.c("flip"), "horizontal"), yes(e.c("flip"), "vertical"));
        let deg = val(e.c("rotationInfo"), "angle");
        // 묶음의 회전은 속 개체의 행렬에 이미 들어 있다.
        if let Some(c) = own.filter(|_| e.name != "container" && (deg != 0.0 || flip != (false, false))) {
            o.turn = Some(Turn { w: val(Some(c), "width"), h: val(Some(c), "height"), deg, flip });
        }
        o.what = match e.name.as_str() {
            "tbl" => What::Table(self.table(e)),
            "pic" => self.pic(e),
            "container" => group(e.kids.iter().filter_map(|k| self.child(k)).collect()),
            "equation" => What::Eq(e.c("script").map(|s| s.text.clone()).unwrap_or_default(), e.num("baseUnit").unwrap_or(1000.0), color(e.a("textColor")).unwrap_or(0)),
            "chart" => {
                let html = crate::chart::render(self.pkg, &Theme::load(self.pkg, None), e.a("chartIDRef")?, px(o.w), px(o.h), None);
                if html.is_empty() { What::Lost("차트를 읽을 수 없음".into()) } else { What::Html(html) }
            }
            "ole" => What::Lost("다른 프로그램의 개체는 표시할 수 없음".into()),
            "video" => What::Lost("동영상은 표시할 수 없음".into()),
            "rect" | "ellipse" | "arc" | "polygon" | "curve" | "line" | "connectLine" | "textart" => self.shape(e),
            _ => return None,
        };
        Some(o)
    }

    fn child(&self, e: &El) -> Option<Obj> {
        let mut o = self.obj(e)?;
        let org = e.c("orgSz").filter(|s| val(Some(s), "width") > 0.0).or(e.c("curSz"));
        let of = |k: &El| ["e1", "e2", "e3", "e4", "e5", "e6"].map(|n| val(Some(k), n));
        let all: Vec<&El> = e.c("renderingInfo").iter().flat_map(|r| &r.kids).take(64).collect();
        let mut list: Vec<[f64; 6]> = all.iter().filter(|k| k.name == "transMatrix").map(|k| of(k)).collect();
        for (s, r) in all.iter().filter(|k| k.name == "scaMatrix").zip(all.iter().filter(|k| k.name == "rotMatrix")) {
            list.extend([of(r), of(s)]);
        }
        settle(&mut o, &list, val(org, "width"), val(org, "height"));
        Some(o)
    }

    fn table(&self, e: &El) -> Table {
        let pad = four(e.c("inMargin"));
        let mut cells = vec![];
        for (r, tr) in e.cs("tr").enumerate() {
            for (c, tc) in tr.cs("tc").enumerate() {
                let (at, span, sz, list) = (tc.c("cellAddr"), tc.c("cellSpan"), tc.c("cellSz"), tc.c("subList"));
                let n = |e: Option<&El>, k: &str, d: usize| e.and_then(|e| e.num(k)).map_or(d, |v| v.max(0.0) as usize);
                cells.push(Td {
                    row: n(at, "rowAddr", r), col: n(at, "colAddr", c), rows: n(span, "rowSpan", 1), cols: n(span, "colSpan", 1), w: val(sz, "width"), h: val(sz, "height"),
                    pad: if yes(Some(tc), "hasMargin") { four(tc.c("cellMargin")) } else { pad }, border: id(tc, "borderFillIDRef"),
                    valign: code("TOP CENTER BOTTOM", list.and_then(|l| l.a("vertAlign"))), upright: code("HORIZONTAL VERTICAL VERTICALALL", list.and_then(|l| l.a("textDirection"))),
                    head: yes(Some(tc), "header"), paras: self.sub(tc),
                });
            }
        }
        let zones = e.c("cellzoneList").iter().flat_map(|l| l.cs("cellzone")).map(|z| (["startRowAddr", "startColAddr", "endRowAddr", "endColAddr"].map(|k| val(Some(z), k) as usize), id(z, "borderFillIDRef"))).collect();
        Table { gap: val(Some(e), "cellSpacing"), split: code("NONE TABLE CELL", e.a("pageBreak")), repeat: yes(Some(e), "repeatHeader"), cells, zones }.tidy()
    }

    fn pic(&self, e: &El) -> What {
        let Some(img) = e.c("img") else { return What::Lost("그림이 없음".into()) };
        let Some((path, ext)) = self.image(img) else { return What::Lost("그림 파일을 찾을 수 없음".into()) };
        if !drawable(&ext) {
            return What::Lost(format!("{} 그림은 표시할 수 없음", ext.to_uppercase()));
        }
        let full = e.c("imgDim").map(|d| (val(Some(d), "dimwidth"), val(Some(d), "dimheight")));
        let [l, r, t, b] = four(e.c("imgClip"));
        What::Pic(Box::new(Pic {
            crop: crop([l, t, r, b], full, || self.pkg.read(&path)), line: line_shape(e),
            filter: filter(val(Some(img), "bright"), val(Some(img), "contrast"), code("REAL_PIC GRAY_SCALE BLACK_WHITE", img.a("effect"))), url: self.pkg.media_url(&path),
        }))
    }

    fn shape(&self, e: &El) -> What {
        let org = e.c("orgSz").filter(|s| val(Some(s), "width") + val(Some(s), "height") > 0.0).or(e.c("curSz")).or(e.c("sz"));
        let (w, h) = (val(org, "width").max(1.0), val(org, "height").max(1.0));
        let pt = |p: Option<&El>, x: &str, y: &str| (signed(p, x) / w, signed(p, y) / h);
        let at = |n: &str| pt(e.c(n), "x", "y");
        let geo = match e.name.as_str() {
            "ellipse" if yes(Some(e), "hasArcPr") => arc(code("NORMAL PIE CHORD", e.a("arcType")), at("center"), at("ax1"), at("ax2"), at("start1"), at("end1")),
            "ellipse" => Geo::Ellipse,
            "line" | "connectLine" => {
                let (a, b) = (at("startPt"), at("endPt"));
                Geo::Path(vec![("M", a.0, a.1), ("L", b.0, b.1)], false)
            }
            "arc" => arc(code("NORMAL PIE CHORD", e.a("type")), at("center"), at("ax1"), at("ax2"), at("ax1"), at("ax2")),
            "polygon" => Geo::Path(e.cs("pt").enumerate().map(|(i, p)| (if i == 0 { "M" } else { "L" }, signed(Some(p), "x") / w, signed(Some(p), "y") / h)).collect(), true),
            "curve" => {
                let seg: Vec<Seg> = e.cs("seg").map(|s| (s.a("type") == Some("CURVE"), pt(Some(s), "x1", "y1"), pt(Some(s), "x2", "y2"))).collect();
                hwpdraw::curve(&seg)
            }
            _ => Geo::Rect(val(Some(e), "ratio").clamp(0.0, 50.0) / 100.0),
        };
        let ends = e.c("lineShape").map_or((0, 0), |l| {
            let k = |n: &str| code("NORMAL ARROW SPEAR CONCAVE_ARROW EMPTY_DIAMOND EMPTY_CIRCLE EMPTY_BOX FILLED_DIAMOND FILLED_CIRCLE FILLED_BOX", l.a(n));
            let tip = |v: u8| if v > 6 { v - 3 } else { v };
            (tip(k("headStyle")), tip(k("tailStyle")))
        });
        let shadow = e.c("shadow").filter(|s| !matches!(s.a("type"), None | Some("NONE"))).and_then(|s| Some((signed(Some(s), "offsetX"), signed(Some(s), "offsetY"), color(s.a("color"))?)));
        let text = match e.name.as_str() {
            // 글맵시는 휘지 않은 글로 보여 준다.
            "textart" => Some(Text { valign: 1, paras: vec![Para { runs: vec![(u32::MAX, Item::Text(e.a("text").unwrap_or("").into()))], ..Para::default() }], ..Text::default() }),
            _ => e.c("drawText").map(|d| {
                let l = d.c("subList");
                Text {
                    pad: four(d.c("textMargin")), valign: code("TOP CENTER BOTTOM", l.and_then(|l| l.a("vertAlign"))),
                    upright: code("HORIZONTAL VERTICAL VERTICALALL", l.and_then(|l| l.a("textDirection"))), paras: self.sub(d),
                }
            }),
        };
        What::Shape(Box::new(Shape { geo, line: line_shape(e), ends, fill: self.fill(e.c("fillBrush")), shadow, text }))
    }
}

fn line_shape(e: &El) -> Line {
    let l = e.c("lineShape");
    Line { kind: code(LINES, l.and_then(|l| l.a("style"))), w: px(val(l, "width")).max(0.4), color: color(l.and_then(|l| l.a("color"))).unwrap_or(0) }
}

/// 글 안의 글자와 표시.
fn mark(k: &El) -> Option<Item> {
    Some(match k.name.as_str() {
        // 편집기가 넣은 줄바꿈은 글이 아니다.
        "#" => Item::Text(k.text.replace(['\n', '\r'], "")),
        "tab" => Item::Tab,
        "lineBreak" => Item::Br,
        "nbSpace" => Item::Text("\u{a0}".into()),
        "fwSpace" => Item::Text("\u{2002}".into()),
        "hyphen" => Item::Text("\u{ad}".into()),
        "markpenBegin" => Item::Pen(Some(color(k.a("color")).unwrap_or(0xffff00))),
        "markpenEnd" => Item::Pen(None),
        "deleteBegin" | "deleteEnd" => Item::Del(k.name == "deleteBegin"),
        _ => return None,
    })
}

fn char_pr(e: &El) -> Char {
    let seven = |n: &str, d: f64| LANGS.map(|l| e.c(n).and_then(|f| f.num(l)).unwrap_or(d));
    let shape = |n: &str| e.c(n).filter(|x| !matches!(x.a("type"), None | Some("NONE")));
    let under = shape("underline").filter(|u| u.a("type") != Some("CENTER"));
    // 한글은 취소선이 없는 글자에도 `3D` 같은 자리표시를 남긴다. 아는 선 모양만 취소선이다.
    let strike = e.c("strikeout").map(|s| (code(LINES, s.a("shape")), color(s.a("color")).unwrap_or(0))).filter(|s| s.0 > 0);
    Char {
        size: e.num("height").unwrap_or(1000.0), font: LANGS.map(|l| e.c("fontRef").map_or(0, |f| id(f, l))),
        ratio: seven("ratio", 100.0), gap: seven("spacing", 0.0), rel: seven("relSz", 100.0), up: seven("offset", 0.0),
        bold: e.c("bold").is_some(), italic: e.c("italic").is_some(), sup: e.c("supscript").is_some(), sub: e.c("subscript").is_some(), outline: shape("outline").is_some(),
        shadow: shape("shadow").map(|s| color(s.a("color")).unwrap_or(0xc0c0c0)),
        under: under.map(|u| (u.a("type") == Some("TOP"), code(LINES, u.a("shape")), color(u.a("color")).unwrap_or(0))), strike,
        dot: code("NONE DOT_ABOVE RING_ABOVE CARON TILDE SIDE COLON", e.a("symMark")),
        color: color(e.a("textColor")).unwrap_or(0), shade: color(e.a("shadeColor")), border: id(e, "borderFillIDRef"), space: yes(Some(e), "useFontSpace"),
    }
}

fn tab_pr(e: &El) -> Tabs {
    let mut at = vec![];
    let mut add = |list: &El, k: f64| {
        for t in list.cs("tabItem").take(200) {
            at.push((val(Some(t), "pos") * k, code("LEFT RIGHT CENTER DECIMAL", t.a("type")), code(LINES, t.a("leader"))));
        }
    };
    add(e, 0.5);
    for (c, twice) in e.cs("switch").filter_map(choose) {
        add(c, if twice { 0.5 } else { 1.0 });
    }
    Tabs { at, auto_right: yes(Some(e), "autoTabRight") }
}

fn numbering(e: &El) -> Vec<Level> {
    let mut v: Vec<Level> = vec![];
    for h in e.cs("paraHead") {
        let at = (val(Some(h), "level") as usize).clamp(1, 10);
        if v.len() < at {
            v.resize(at, Level { start: 1, ..Level::default() });
        }
        v[at - 1] = level(h);
    }
    v
}

fn level(h: &El) -> Level {
    Level {
        fmt: code(NUMBERS, h.a("numFormat")), text: h.text.trim().into(), start: h.num("start").unwrap_or(1.0) as i64, chr: Some(id(h, "charPrIDRef")).filter(|c| *c != u32::MAX),
        gap: signed(Some(h), "textOffset"), gap_fixed: h.a("textOffsetType") == Some("HWPUNIT"), widen: signed(Some(h), "widthAdjust"), auto: yes(Some(h), "autoIndent"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn pack(files: &[(&str, &str)]) -> Package {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (n, t) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        Package::open(3, z.finish().unwrap().into_inner()).unwrap()
    }

    const HEAD: &str = r##"<hh:head version="1.5"><hh:refList>
        <hh:fontfaces><hh:fontface lang="HANGUL"><hh:font id="0" face="바탕"/></hh:fontface><hh:fontface lang="LATIN"><hh:font id="0" face="바탕"/></hh:fontface></hh:fontfaces>
        <hh:charProperties><hh:charPr id="0" height="1000" textColor="보고서" shadeColor="none"><hh:fontRef hangul="0" latin="0"/><hh:strikeout shape="3D"/></hh:charPr></hh:charProperties>
        <hh:paraProperties><hh:paraPr id="0"><hp:switch><hp:case hp:required-namespace="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar"><hh:margin><hc:left value="750"/></hh:margin></hp:case>
        <hp:default><hh:margin><hc:left value="1500"/></hh:margin></hp:default></hp:switch></hh:paraPr></hh:paraProperties></hh:refList></hh:head>"##;

    fn html(body: &str) -> String {
        let p = pack(&[("Contents/header.xml", HEAD), ("Contents/section0.xml", &format!("<hs:sec>{body}</hs:sec>"))]);
        open(&p, false).unwrap()["sections"][0]["html"].as_str().unwrap().into()
    }

    #[test]
    fn text_keeps_order_around_marks() {
        let h = html(r#"<hp:p paraPrIDRef="0"><hp:run charPrIDRef="0"><hp:t>가<hp:tab/>나&amp;<hp:lineBreak/>다<hp:nbSpace/><hp:markpenBegin color="FF"/>라<hp:markpenEnd/></hp:t></hp:run></hp:p>"#);
        let at = |s: &str| h.find(s).unwrap_or_else(|| panic!("{s}: {h}"));
        assert!(at(">가<") < at("class=\"ts\"") && at("class=\"ts\"") < at("나&amp;") && at("나&amp;") < at("<br>") && at("<br>") < at(">다<") && at(">다<") < at("<mark") && at("<mark") < at(">라<"));
        // 새 단위의 갈래를 고르고, 자리표시 취소선과 엉터리 색은 무시한다.
        assert!(h.contains("0.00px 10.00px;") && !h.contains("line-through") && !h.contains("color:#"), "{h}");
    }

    #[test]
    fn links_open_only_web_addresses() {
        let link = |u: &str| html(&format!(r#"<hp:p><hp:run><hp:ctrl><hp:fieldBegin type="HYPERLINK"><hp:parameters><hp:stringParam name="Command">{u};1;0;0;</hp:stringParam></hp:parameters></hp:fieldBegin></hp:ctrl><hp:t>글</hp:t><hp:ctrl><hp:fieldEnd/></hp:ctrl></hp:run></hp:p>"#));
        assert!(link(r"https\://example.com/a?b=1").contains("<a href=\"https://example.com/a?b=1\">"));
        assert!(!link(r"javascript\:alert(1)").contains("<a "));
    }

    #[test]
    fn says_what_is_wrong() {
        let p = pack(&[("META-INF/manifest.xml", "<m><encryption-data/></m>")]);
        assert!(open(&p, false).unwrap_err().contains("암호"));
        assert!(open(&pack(&[("a", "b")]), false).is_err());
        let deep = format!("<hs:sec>{}</hs:sec>", "<hp:p>".repeat(500));
        assert!(open(&pack(&[("Contents/header.xml", HEAD), ("Contents/section0.xml", &deep)]), false).unwrap_err().contains("구역"));
    }
}
