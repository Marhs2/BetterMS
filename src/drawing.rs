//! DrawingML 렌더러: 도형·그림·표·텍스트 상자를 HTML/SVG로 바꾼다.
//! PowerPoint 슬라이드, Excel 그리기, Word 글상자, SmartArt가 모두 이 코드를 쓴다.

use compact_str::CompactString;
use crate::chart;
use crate::docx::{math, SEAT};
use crate::ooxml::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::OnceLock;

const EMU: f64 = 9525.0;

/// 레이아웃·마스터의 자리표시자에서 물려받는 것들. 앞쪽이 우선한다.
#[derive(Default, Clone)]
pub struct Inherit<'a> {
    pub sp_pr: Vec<&'a El>,
    pub body: Vec<&'a El>,
    pub lst: Vec<&'a El>,
}

pub struct Dc<'a> {
    pub pkg: &'a Package,
    pub theme: &'a Theme,
    pub rels: &'a Rels,
    /// SVG 그라데이션 id가 문서 사이에서 겹치지 않게 하는 카운터.
    pub ids: &'a Cell<u32>,
    pub slide_no: usize,
    pub table_styles: Option<&'a El>,
    pub inherit: &'a dyn Fn(&El) -> Inherit<'a>,
    /// Word 글상자 본문.
    pub text: Option<&'a dyn Fn(&El) -> Option<String>>,
    pub chart_fill: Option<&'a dyn Fn(&mut El)>,
}

impl Dc<'_> {
    fn id(&self) -> String {
        self.ids.set(self.ids.get() + 1);
        format!("g{}-{}", self.pkg.id, self.ids.get())
    }
    fn target(&self, rid: Option<&str>) -> Option<&Rel> {
        self.rels.get(rid?)
    }
}

pub fn first<'a>(chain: &[&'a El], name: &str) -> Option<&'a El> {
    chain.iter().find_map(|e| e.c(name))
}
pub fn attr<'a>(chain: &[&'a El], name: &str) -> Option<&'a str> {
    chain.iter().find_map(|e| e.a(name))
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Xf {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub rot: f64,
    pub fh: bool,
    pub fv: bool,
}

pub fn xfrm(x: &El) -> Option<Xf> {
    let (off, ext) = (x.c("off")?, x.c("ext")?);
    Some(Xf {
        x: off.num("x")? / EMU,
        y: off.num("y")? / EMU,
        w: ext.num("cx")?.max(0.0) / EMU,
        h: ext.num("cy")?.max(0.0) / EMU,
        rot: x.num("rot").unwrap_or(0.0) / 60_000.0,
        fh: is_true(x.a("flipH")),
        fv: is_true(x.a("flipV")),
    })
}

/// 옆으로 누운 도형은 묶음이 늘어날 때 폭과 높이가 뒤바뀌어 늘어난다.
pub fn lying(deg: f64) -> bool { (45.0..135.0).contains(&deg.rem_euclid(180.0)) }

/// 그룹 안쪽 좌표계 → 바깥 좌표계.
#[derive(Clone, Copy)]
struct Tf {
    ox: f64,
    oy: f64,
    sx: f64,
    sy: f64,
}

/// `spTree`·`grpSp` 아래의 모든 도형.
pub fn tree(dc: &Dc, t: &El) -> String {
    tree_in(dc, t, Tf { ox: 0.0, oy: 0.0, sx: 1.0, sy: 1.0 }, None)
}

fn tree_in(dc: &Dc, t: &El, tf: Tf, grp: Option<&El>) -> String {
    let mut o = String::new();
    for k in t.kids.iter().take_while(|_| !dc.pkg.size.full(0)) {
        let s = node(dc, k, tf, grp, None);
        dc.pkg.size.add(s.len());
        o += &s;
    }
    o
}

/// 단독 도형 하나를 (0,0)에 지정한 크기로 그린다 (Word·Excel용).
pub fn single(dc: &Dc, el: &El, w: f64, h: f64) -> String {
    node(dc, el, Tf { ox: 0.0, oy: 0.0, sx: 1.0, sy: 1.0 }, None, Some((w, h)))
}

fn node(dc: &Dc, el: &El, tf: Tf, grp: Option<&El>, fixed: Option<(f64, f64)>) -> String {
    let hidden = el.kids.iter().any(|k| k.c("cNvPr").is_some_and(|c| is_true(c.a("hidden"))));
    if hidden {
        return String::new();
    }
    let place = |x: Option<Xf>| match (fixed, x) {
        (Some((w, h)), x) => Some(Xf { x: 0.0, y: 0.0, w, h, ..x.unwrap_or_default() }),
        (None, x) => x.map(|x| {
            let (sx, sy) = if lying(x.rot) { (tf.sy, tf.sx) } else { (tf.sx, tf.sy) };
            let (w, h) = (x.w * sx, x.h * sy);
            Xf { x: (x.x + x.w / 2.0 - tf.ox) * tf.sx - w / 2.0, y: (x.y + x.h / 2.0 - tf.oy) * tf.sy - h / 2.0, w, h, ..x }
        }),
    };
    match el.name.as_str() {
        "sp" | "wsp" | "pic" | "cxnSp" => {
            let inh = (dc.inherit)(el);
            let mut sp_pr: Vec<&El> = el.c("spPr").into_iter().collect();
            sp_pr.extend(&inh.sp_pr);
            match place(first(&sp_pr, "xfrm").and_then(xfrm)) {
                Some(x) => shape(dc, el, x, &sp_pr, &inh, grp),
                None => String::new(),
            }
        }
        "grpSp" | "wgp" => {
            let pr = el.c("grpSpPr");
            let Some(xe) = pr.and_then(|p| p.c("xfrm")) else {
                return tree_in(dc, el, tf, pr);
            };
            let Some(x) = place(xfrm(xe)) else { return String::new() };
            let ch = |n: &str, a: &str| xe.c(n).and_then(|e| e.num(a)).map(|v| v / EMU);
            let (cw, chh) = (ch("chExt", "cx").unwrap_or(x.w), ch("chExt", "cy").unwrap_or(x.h));
            let inner = Tf {
                ox: ch("chOff", "x").unwrap_or(0.0),
                oy: ch("chOff", "y").unwrap_or(0.0),
                sx: if cw > 0.0 { x.w / cw } else { 1.0 },
                sy: if chh > 0.0 { x.h / chh } else { 1.0 },
            };
            format!("<div class=\"sp\"{} style=\"{}\">{}{}</div>", marks(el), box_css(&x, true), tree_in(dc, el, inner, pr), hot(dc, el))
        }
        "graphicFrame" => {
            let Some(x) = place(el.c("xfrm").and_then(xfrm)) else { return String::new() };
            graphic(dc, el, x)
        }
        "AlternateContent" => {
            let pick = el.c("Choice").filter(|c| c.kids.iter().any(|k| k.name != "contentPart" && k.name != "oleObj"));
            pick.or(el.c("Fallback")).map(|c| c.kids.iter().map(|k| node(dc, k, tf, grp, fixed)).collect()).unwrap_or_default()
        }
        _ => String::new(),
    }
}

fn graphic(dc: &Dc, el: &El, x: Xf) -> String {
    let Some(data) = el.find("graphicData") else { return String::new() };
    let body = if let Some(t) = data.c("tbl") {
        table(dc, t)
    } else if let Some(c) = data.c("chart") {
        dc.target(c.a("r:id")).map(|r| chart::render(dc.pkg, dc.theme, &r.target, x.w, x.h, dc.chart_fill)).unwrap_or_default()
    } else if let Some(ids) = data.c("relIds") {
        smart_art(dc, ids).unwrap_or_default()
    } else if let Some(p) = data.find("pic") {
        // OLE 개체는 저장된 미리보기 그림으로 보여준다.
        single(dc, p, x.w, x.h)
    } else {
        String::new()
    };
    format!("<div class=\"sp\"{} style=\"{}\">{body}</div>", marks(el), box_css(&x, false))
}

fn marks(el: &El) -> String {
    ["data-s", "data-i", "data-kind", "data-ask"].map(|n| mark(el, n)).concat()
}
/// 슬라이드 해석기가 움직이는 도형·문단에 달아 둔 표시를 HTML 속성으로 옮긴다.
fn mark(el: &El, name: &str) -> String {
    el.a(name).map(|v| format!(" {name}=\"{}\"", esc(v))).unwrap_or_default()
}

/// 누르면 갈 곳을 `<a>`의 속성으로. 슬라이드 사이의 이동은 `data-go`에 적고 화면이 처리한다.
fn link(dc: &Dc, h: &El) -> Option<String> {
    let jump = match h.a("action").and_then(|a| a.strip_prefix("ppaction://hlinkshowjump?jump=")) {
        Some("nextslide") => "next",
        Some("previousslide") => "prev",
        Some("firstslide") => "first",
        Some("lastslide") => "last",
        Some("lastslideviewed") => "back",
        Some("endshow") => "end",
        _ => "",
    };
    let rel = dc.target(h.a("r:id"));
    let (href, go) = match rel {
        _ if !jump.is_empty() => ("#", jump),
        Some(r) if r.external && !r.target.starts_with('#') => (r.target.as_str(), ""),
        Some(r) if r.kind == "slide" => ("#", r.target.rsplit('/').next()?),
        _ => return None,
    };
    let go = if go.is_empty() { String::new() } else { format!(" data-go=\"{}\"", esc(go)) };
    let tip = h.a("tooltip").filter(|t| !t.is_empty()).unwrap_or(if href == "#" { "" } else { href });
    let tip = if tip.is_empty() { String::new() } else { format!(" title=\"{}\"", esc(tip)) };
    Some(format!("href=\"{}\"{go}{tip}", esc(href)))
}

/// 도형 전체에 걸린 링크: 도형 위에 투명한 `<a>`를 덮는다.
fn hot(dc: &Dc, el: &El) -> String {
    let pr = el.kids.iter().find_map(|k| k.c("cNvPr"));
    let Some(a) = pr.and_then(|p| link(dc, p.c("hlinkClick")?)) else { return String::new() };
    format!("<a class=\"hot\" {a} aria-label=\"{}\"></a>", esc(label(el)))
}

/// 그림 설명, 없으면 도형 이름.
fn label(el: &El) -> &str {
    let pr = el.kids.iter().find_map(|k| k.c("cNvPr"));
    pr.and_then(|p| p.a("descr").filter(|d| !d.is_empty()).or(p.a("name"))).unwrap_or("링크")
}

/// 그림 자리에 든 영상·소리. 그림은 아래에 그대로 두고 재생기를 위에 얹는다.
fn media(dc: &Dc, el: &El) -> Option<String> {
    let nv = el.at("nvPicPr/nvPr")?;
    let f = nv.kids.iter().find(|k| matches!(k.name.as_str(), "videoFile" | "quickTimeFile" | "audioFile" | "wavAudioFile"))?;
    let embed = nv.find("media").and_then(|m| dc.target(m.a("r:embed")));
    let rel = embed.or_else(|| dc.target(f.a("r:link").or(f.a("r:embed"))))?;
    let tag = if f.name.contains("udio") { "audio" } else { "video" };
    let what = if tag == "audio" { "소리" } else { "영상" };
    let name = esc(label(el));
    if rel.external {
        let web = rel.target.starts_with("http://") || rel.target.starts_with("https://");
        return Some(if web {
            format!("<a class=\"hot\" href=\"{0}\" title=\"{0}\" aria-label=\"{name}\"><span class=\"nomedia\">인터넷 {what} 열기</span></a>", esc(&rel.target))
        } else {
            format!("<span class=\"nomedia\">{what} 파일이 문서 안에 들어 있지 않아 재생할 수 없습니다</span>")
        });
    }
    let ext = rel.target.rsplit('.').next().unwrap_or("");
    if crate::media_mime(ext).is_none() {
        // 브라우저가 못 트는 것도 운영체제는 틀 수 있다. 네이티브 화면이 쓴다.
        let src = crate::film_mime(ext).map_or(String::new(), |_| format!(" data-{tag}=\"{}\"", dc.pkg.media_url(&rel.target)));
        return Some(format!("<span class=\"nomedia\"{src} data-app>{} {what}은 여기서 재생할 수 없습니다</span>", esc(&ext.to_uppercase())));
    }
    // 영상은 시작해야 조작 막대가 나온다. 그 전에는 아래의 그림과 재생 단추가 보인다.
    let controls = if tag == "audio" { " controls" } else { "" };
    let src = dc.pkg.media_url(&rel.target);
    Some(format!("<{tag}{controls} preload=\"none\" src=\"{src}\" aria-label=\"{name}\"></{tag}><button class=\"run\" aria-label=\"{what} 재생: {name}\"></button>"))
}

/// SmartArt는 Office가 함께 저장해 둔 도형 버전(`diagramDrawing`)을 그린다.
fn smart_art(dc: &Dc, ids: &El) -> Option<String> {
    const DIAGRAM: &str = "diagramData";
    let data = dc.pkg.xml(&dc.target(ids.a("r:dm")).filter(|r| r.kind == DIAGRAM)?.target)?;
    let rid = data.find("dataModelExt").and_then(|e| e.a("relId"));
    let path = match dc.target(rid) {
        Some(r) => &r.target,
        None => rel_of(dc.rels, "diagramDrawing")?,
    };
    let x = dc.pkg.xml(path)?;
    let mut rels = dc.pkg.rels(path);
    // 그림 안에서 다시 SmartArt를 부르는 손상된 파일은 끝없이 돈다. Office는 여기에 SmartArt를 넣지 않는다.
    rels.retain(|_, r| r.kind != DIAGRAM);
    let none = |_: &El| Inherit::default();
    let sub = Dc { rels: &rels, inherit: &none, text: None, ..*dc };
    Some(tree(&sub, x.c("spTree")?))
}

fn box_css(x: &Xf, flip: bool) -> String {
    let mut s = format!("left:{:.2}px;top:{:.2}px;width:{:.2}px;height:{:.2}px;", x.x, x.y, x.w, x.h);
    let mut t = String::new();
    if x.rot != 0.0 {
        let _ = write!(t, "rotate({:.3}deg)", x.rot);
    }
    if flip && (x.fh || x.fv) {
        let _ = write!(t, " scale({},{})", if x.fh { -1 } else { 1 }, if x.fv { -1 } else { 1 });
    }
    if !t.is_empty() {
        let _ = write!(s, "transform:{t};");
    }
    s
}

// ───────────────────────── 도형 ─────────────────────────

fn shape(dc: &Dc, el: &El, x: Xf, sp_pr: &[&El], inh: &Inherit, grp: Option<&El>) -> String {
    let style = el.c("style");
    let sref = |n: &str| style.and_then(|s| s.c(n));
    let ph = |n: &str| sref(n).and_then(|r| dc.theme.color(r, None));
    let is_pic = el.name == "pic";

    let fill = if is_pic {
        el.c("blipFill").map(|b| picture(dc, b)).unwrap_or(Fill::None)
    } else if el.name == "cxnSp" {
        Fill::None
    } else {
        let direct = sp_pr.iter().find_map(|p| fill_of(dc, p, None, grp));
        direct
            .or_else(|| {
                let r = sref("fillRef")?;
                let idx = r.num("idx")? as usize;
                let list = if idx > 1000 { dc.theme.fmt.c("bgFillStyleLst") } else { dc.theme.fmt.c("fillStyleLst") };
                let f = list?.kids.get((idx % 1000).checked_sub(1)?)?;
                fill_el(dc, f, ph("fillRef"), None)
            })
            .unwrap_or(Fill::None)
    };

    let theme_ln = sref("lnRef").and_then(|r| dc.theme.fmt.c("lnStyleLst")?.kids.get((r.num("idx")? as usize).checked_sub(1)?));
    let mut ln: Vec<&El> = sp_pr.iter().filter_map(|p| p.c("ln")).collect();
    ln.extend(theme_ln);
    let stroke = stroke_of(dc, &ln, ph("lnRef"));

    let geom = geometry(sp_pr, x.w * EMU, x.h * EMU);
    let mut defs = String::new();
    let mut body = String::new();
    let paint = fill.paint(dc, x.w, x.h, &mut defs);
    for p in &geom.paths {
        if p.fill != "none" {
            match &paint {
                Paint::Color(c) => {
                    let _ = write!(body, "<path d=\"{}\" fill=\"{c}\"/>", p.d);
                    let shade = match p.fill.as_str() {
                        "darken" => "#0006",
                        "darkenLess" => "#0003",
                        "lighten" => "#fff6",
                        "lightenLess" => "#fff3",
                        _ => "",
                    };
                    if !shade.is_empty() {
                        let _ = write!(body, "<path d=\"{}\" fill=\"{shade}\"/>", p.d);
                    }
                }
                Paint::Image(tag) => {
                    let id = dc.id();
                    let _ = write!(defs, "<clipPath id=\"{id}\"><path d=\"{}\"/></clipPath>", p.d);
                    let _ = write!(body, "<g clip-path=\"url(#{id})\">{tag}</g>");
                }
                Paint::None => {}
            }
        }
    }
    if let Some(s) = &stroke {
        for p in geom.paths.iter().filter(|p| p.stroke) {
            let _ = write!(body, "<path d=\"{}\" fill=\"none\" {}/>", p.d, s.attrs(dc, &mut defs));
        }
    }

    let shadow = first(sp_pr, "effectLst").and_then(|e| e.c("outerShdw")).and_then(|s| {
        let c = dc.theme.color(s, None)?;
        let (d, a) = (s.num("dist").unwrap_or(0.0) / EMU, (s.num("dir").unwrap_or(0.0) / 60_000.0).to_radians());
        let blur = s.num("blurRad").unwrap_or(0.0) / EMU / 2.0;
        Some(format!("filter:drop-shadow({:.1}px {:.1}px {blur:.1}px {});", d * a.cos(), d * a.sin(), c.css()))
    });
    let flip = match (x.fh, x.fv) {
        (false, false) => String::new(),
        (h, v) => format!("transform:scale({},{});", if h { -1 } else { 1 }, if v { -1 } else { 1 }),
    };

    let mut out = format!("<div class=\"sp\"{} style=\"{}\">", marks(el), box_css(&x, false));
    if !body.is_empty() {
        let alt = el.kids.iter().find_map(|k| k.c("cNvPr")).and_then(|c| c.a("descr")).unwrap_or("");
        let role = if is_pic { format!(" role=\"img\" aria-label=\"{}\"", esc(alt)) } else { " aria-hidden=\"true\"".into() };
        let _ = write!(
            out,
            "<svg viewBox=\"0 0 {w:.2} {h:.2}\" style=\"width:{w:.2}px;height:{h:.2}px;{flip}{}\"{role}><defs>{defs}</defs>{body}</svg>",
            shadow.unwrap_or_default(),
            // 높이가 0인 가로선도 그려지도록 1px을 보장한다.
            w = x.w.max(1.0),
            h = x.h.max(1.0),
        );
    }
    let [l, t, r, b] = geom.rect;
    let area = (l / EMU, t / EMU, x.w - r / EMU, x.h - b / EMU);
    if let Some(html) = dc.text.and_then(|f| f(el)) {
        let body = el.c("bodyPr").into_iter().collect::<Vec<_>>();
        let _ = write!(out, "{}{html}</div></div>", text_box_open(&body, area, x.fv));
    } else if let Some(tx) = el.c("txBody") {
        let mut lst: Vec<&El> = tx.c("lstStyle").into_iter().collect();
        let font_ref = sref("fontRef").and_then(|r| dc.theme.color(r, None)).map(|c| level_color(&c));
        lst.extend(&font_ref);
        lst.extend(&inh.lst);
        let mut bp: Vec<&El> = tx.c("bodyPr").into_iter().collect();
        bp.extend(&inh.body);
        let html = paragraphs(dc, tx, &lst, &bp);
        if !html.is_empty() {
            let _ = write!(out, "{}{html}</div></div>", text_box_open(&bp, area, x.fv));
        }
    }
    out += &hot(dc, el);
    if is_pic {
        out += &media(dc, el).unwrap_or_default();
    }
    out + "</div>"
}

/// 도형 스타일의 글자색을 모든 수준에 적용하는 가상의 `lstStyle`.
fn level_color(c: &Rgba) -> El {
    let hex = format!("{:02X}{:02X}{:02X}", c.r.round() as u8, c.g.round() as u8, c.b.round() as u8);
    let fill = El::new("solidFill", &[], vec![El::new("srgbClr", &[("val", &hex)], vec![])]);
    let lvl = |i| El::new(&format!("lvl{i}pPr"), &[], vec![El::new("defRPr", &[], vec![fill.clone()])]);
    El::new("lstStyle", &[], (1..=9).map(lvl).collect())
}

fn text_box_open(bp: &[&El], (l, t, r, b): (f64, f64, f64, f64), upside_down: bool) -> String {
    let ins = |n: &str, d: f64| attr(bp, n).and_then(num).unwrap_or(d) / EMU;
    let (pl, pt, pr, pb) = (ins("lIns", 91440.0), ins("tIns", 45720.0), ins("rIns", 91440.0), ins("bIns", 45720.0));
    let justify = match attr(bp, "anchor") {
        Some("ctr") => "center",
        Some("b") => "flex-end",
        _ => "flex-start",
    };
    let mut s = format!(
        "<div class=\"tx\" style=\"left:{l:.2}px;top:{t:.2}px;right:{r:.2}px;bottom:{b:.2}px;padding:{pt:.2}px {pr:.2}px {pb:.2}px {pl:.2}px;justify-content:{justify};"
    );
    match attr(bp, "vert") {
        Some("eaVert" | "wordArtVertRtl") => s.push_str("writing-mode:vertical-rl;"),
        Some("vert") => s.push_str("writing-mode:vertical-rl;text-orientation:sideways;"),
        Some("vert270") => s.push_str("writing-mode:sideways-lr;"),
        _ => {}
    }
    let rot = attr(bp, "rot").and_then(num).unwrap_or(0.0) / 60_000.0 + if upside_down { 180.0 } else { 0.0 };
    if rot != 0.0 {
        let _ = write!(s, "transform:rotate({rot}deg);");
    }
    if is_true(attr(bp, "anchorCtr")) {
        s.push_str("align-items:center;");
    }
    let wrap = if attr(bp, "wrap") == Some("none") { " class=\"nw\"" } else { "" };
    let _ = write!(s, "\"><div{wrap}>");
    s
}

// ───────────────────────── 채우기·선 ─────────────────────────

pub enum Fill {
    None,
    Solid(Rgba),
    /// (위치 0..1, 색), 각도(도), 방사형 여부
    Grad(Vec<(f64, Rgba)>, f64, bool),
    /// 주소, 그림이 놓일 비율 상자 [x,y,w,h], 불투명도
    Pic(String, [f64; 4], f64),
    /// 브라우저가 못 그리는 형식 (EMF 등)
    Unsupported(String),
}

enum Paint {
    None,
    Color(String),
    Image(String),
}

/// `spPr`·`tcPr`·`bgPr` 안의 채우기. `Some(None)`은 "채우기 없음"이 명시된 경우다.
pub fn fill_of(dc: &Dc, pr: &El, ph: Option<Rgba>, grp: Option<&El>) -> Option<Fill> {
    pr.kids.iter().find_map(|k| fill_el(dc, k, ph, grp))
}

fn fill_el(dc: &Dc, k: &El, ph: Option<Rgba>, grp: Option<&El>) -> Option<Fill> {
    match k.name.as_str() {
        "noFill" => Some(Fill::None),
        "solidFill" => Some(dc.theme.color(k, ph).map_or(Fill::None, Fill::Solid)),
        "gradFill" => {
            let mut stops: Vec<(f64, Rgba)> = k
                .c("gsLst")?
                .cs("gs")
                .filter_map(|g| Some((g.num("pos")? / 100_000.0, dc.theme.color(g, ph)?)))
                .collect();
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            let ang = k.c("lin").and_then(|l| l.num("ang")).unwrap_or(0.0) / 60_000.0;
            (!stops.is_empty()).then(|| Fill::Grad(stops, ang, k.c("path").is_some()))
        }
        // shortcut: 무늬는 전경·배경의 중간색으로 칠한다. 무늬 자체가 필요해지면 SVG pattern으로 바꾼다.
        "pattFill" => {
            let c = |n| k.c(n).and_then(|e| dc.theme.color(e, ph));
            Some(Fill::Solid(c("bgClr")?.mix(c("fgClr")?, 0.4)))
        }
        "blipFill" => Some(picture(dc, k)),
        "grpFill" => fill_of(dc, grp?, ph, None),
        _ => None,
    }
}

fn picture(dc: &Dc, b: &El) -> Fill {
    let blip = b.c("blip");
    let Some(rel) = blip.and_then(|p| dc.target(p.a("r:embed").or(p.a("r:link")))) else { return Fill::None };
    let ext = rel.target.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    // 외부 링크 그림은 불러오지 않는다. 문서를 열었다는 사실이 외부 서버에 알려지기 때문이다.
    if rel.external || !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "webp" | "jfif" | "ico") {
        return Fill::Unsupported(if rel.external { "외부 링크".into() } else { ext.to_uppercase() });
    }
    let side = |e: Option<&El>, n: &str| e.and_then(|e| e.num(n)).unwrap_or(0.0) / 100_000.0;
    let (src, dst) = (b.c("srcRect"), b.at("stretch/fillRect"));
    let (dl, dt) = (side(dst, "l"), side(dst, "t"));
    let (dw, dh) = (1.0 - dl - side(dst, "r"), 1.0 - dt - side(dst, "b"));
    let (sl, st) = (side(src, "l"), side(src, "t"));
    let (sw, sh) = ((1.0 - sl - side(src, "r")).max(0.001), (1.0 - st - side(src, "b")).max(0.001));
    let (w, h) = (dw / sw, dh / sh);
    let alpha = blip.and_then(|p| p.c("alphaModFix")).and_then(|a| a.num("amt")).unwrap_or(100_000.0) / 100_000.0;
    Fill::Pic(dc.pkg.media_url(&rel.target), [dl - sl * w, dt - st * h, w, h], alpha)
}

impl Fill {
    fn paint(&self, dc: &Dc, w: f64, h: f64, defs: &mut String) -> Paint {
        match self {
            Fill::None => Paint::None,
            Fill::Solid(c) => Paint::Color(c.css()),
            Fill::Grad(stops, ang, radial) => {
                let id = dc.id();
                let list: String = stops.iter().fold(String::new(), |mut s, (p, c)| {
                    let _ = write!(s, "<stop offset=\"{p:.4}\" stop-color=\"{}\"/>", c.css());
                    s
                });
                if *radial {
                    let _ = write!(defs, "<radialGradient id=\"{id}\" r=\".71\">{list}</radialGradient>");
                } else {
                    let (s, c) = ang.to_radians().sin_cos();
                    let half = (w * c.abs() + h * s.abs()) / 2.0;
                    let (cx, cy) = (w / 2.0, h / 2.0);
                    let _ = write!(
                        defs,
                        "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\">{list}</linearGradient>",
                        cx - c * half, cy - s * half, cx + c * half, cy + s * half
                    );
                }
                Paint::Color(format!("url(#{id})"))
            }
            Fill::Pic(url, [x, y, iw, ih], alpha) => Paint::Image(format!(
                "<image href=\"{url}\" x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" preserveAspectRatio=\"none\" opacity=\"{alpha}\"/>",
                x * w, y * h, (iw * w).max(0.0), (ih * h).max(0.0)
            )),
            Fill::Unsupported(kind) => Paint::Image(format!(
                "<rect width=\"{w:.1}\" height=\"{h:.1}\" fill=\"#8883\"/><text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" dominant-baseline=\"middle\" font-size=\"12\" fill=\"#777\">{} 그림은 표시할 수 없음</text>",
                w / 2.0, h / 2.0, esc(kind)
            )),
        }
    }

    /// 표 셀·배경에 쓰는 CSS `background` 값.
    pub fn css(&self) -> String {
        match self {
            Fill::Solid(c) => c.css(),
            Fill::Grad(s, ang, _) => {
                let l: Vec<String> = s.iter().map(|(p, c)| format!("{} {:.1}%", c.css(), p * 100.0)).collect();
                format!("linear-gradient({}deg,{})", ang + 90.0, l.join(","))
            }
            Fill::Pic(url, ..) => format!("center/cover url({url})"),
            _ => "none".into(),
        }
    }
}

/// 도형 없이 면 전체를 칠한다 (슬라이드 배경).
pub fn backdrop(dc: &Dc, bg: &El, w: f64, h: f64) -> String {
    let fill = if let Some(pr) = bg.c("bgPr") {
        fill_of(dc, pr, None, None)
    } else if let Some(r) = bg.c("bgRef") {
        let idx = r.num("idx").unwrap_or(0.0) as usize;
        let ph = dc.theme.color(r, None);
        let f = dc.theme.fmt.c("bgFillStyleLst").and_then(|l| l.kids.get(idx.checked_sub(1001)?));
        f.and_then(|f| fill_el(dc, f, ph, None)).or(ph.map(Fill::Solid))
    } else {
        None
    };
    let mut defs = String::new();
    let body = match fill.unwrap_or(Fill::None).paint(dc, w, h, &mut defs) {
        Paint::None => return String::new(),
        Paint::Color(c) => format!("<rect width=\"100%\" height=\"100%\" fill=\"{c}\"/>"),
        Paint::Image(i) => i,
    };
    format!("<svg class=\"bg\" viewBox=\"0 0 {w:.2} {h:.2}\" aria-hidden=\"true\"><defs>{defs}</defs>{body}</svg>")
}

struct Stroke {
    color: String,
    width: f64,
    dash: String,
    cap: &'static str,
    head: Option<String>,
    tail: Option<String>,
}

fn stroke_of(dc: &Dc, ln: &[&El], ph: Option<Rgba>) -> Option<Stroke> {
    let color = ln.iter().find_map(|l| fill_of(dc, l, ph, None))?;
    let color = match color {
        Fill::Solid(c) => c,
        Fill::Grad(s, ..) => s[0].1,
        _ => return None,
    };
    let width = (attr(ln, "w").and_then(num).unwrap_or(EMU) / EMU).max(0.5);
    let units: &[f64] = match first(ln, "prstDash").and_then(|d| d.a("val")) {
        Some("dash") => &[4.0, 3.0],
        Some("dot") => &[1.0, 3.0],
        Some("sysDash") => &[3.0, 1.0],
        Some("sysDot") => &[1.0, 1.0],
        Some("lgDash") => &[8.0, 3.0],
        Some("dashDot" | "sysDashDot") => &[4.0, 3.0, 1.0, 3.0],
        Some("lgDashDot") => &[8.0, 3.0, 1.0, 3.0],
        Some("lgDashDotDot" | "sysDashDotDot") => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
        _ => &[],
    };
    let end = |n: &str| first(ln, n).and_then(|e| e.a("type")).filter(|t| *t != "none").map(String::from);
    Some(Stroke {
        color: color.css(),
        width,
        dash: units.iter().map(|u| format!("{:.1}", u * width)).collect::<Vec<_>>().join(" "),
        cap: match attr(ln, "cap") {
            Some("rnd") => "round",
            Some("sq") => "square",
            _ => "butt",
        },
        head: end("headEnd"),
        tail: end("tailEnd"),
    })
}

impl Stroke {
    fn attrs(&self, dc: &Dc, defs: &mut String) -> String {
        let mut s = format!("stroke=\"{}\" stroke-width=\"{:.2}\" stroke-linecap=\"{}\"", self.color, self.width, self.cap);
        if !self.dash.is_empty() {
            let _ = write!(s, " stroke-dasharray=\"{}\"", self.dash);
        }
        for (kind, at) in [(&self.head, "start"), (&self.tail, "end")] {
            let Some(kind) = kind else { continue };
            let id = dc.id();
            let (d, rx) = match kind.as_str() {
                "oval" => ("M0 5a5 5 0 1 0 10 0a5 5 0 1 0-10 0z", 5),
                "diamond" => ("M0 5L5 0L10 5L5 10z", 5),
                "arrow" => ("M1 0L10 5L1 10L0 9L7 5L0 1z", 9),
                "stealth" => ("M0 0L10 5L0 10L3 5z", 9),
                _ => ("M0 0L10 5L0 10z", 9),
            };
            // 아주 가는 선에서도 화살촉이 보이도록 최소 크기를 둔다.
            let size = 3.0 * (2.0 / self.width).max(1.0);
            let _ = write!(
                defs,
                "<marker id=\"{id}\" viewBox=\"0 0 10 10\" refX=\"{rx}\" refY=\"5\" markerWidth=\"{size:.1}\" markerHeight=\"{size:.1}\" orient=\"auto-start-reverse\"><path d=\"{d}\" fill=\"{}\"/></marker>",
                self.color
            );
            let _ = write!(s, " marker-{at}=\"url(#{id})\"");
        }
        s
    }
}

// ───────────────────────── 기하 ─────────────────────────

struct Path {
    d: String,
    fill: String,
    stroke: bool,
}
struct Geometry {
    paths: Vec<Path>,
    /// 글자가 들어갈 영역 [l,t,r,b] (EMU)
    rect: [f64; 4],
}

/// ECMA-376 표준의 프리셋 도형 정의 전체.
fn presets() -> &'static HashMap<CompactString, El> {
    static P: OnceLock<HashMap<CompactString, El>> = OnceLock::new();
    P.get_or_init(|| {
        let x = parse_xml(include_str!("../assets/shapes.xml")).expect("shapes.xml");
        x.kids.into_iter().map(|k| (k.name.clone(), k)).collect()
    })
}

fn geometry(sp_pr: &[&El], w: f64, h: f64) -> Geometry {
    let own = sp_pr.iter().find_map(|p| p.c("custGeom").or(p.c("prstGeom")));
    let (def, adj) = match own {
        Some(g) if g.name == "custGeom" => (g, None),
        Some(g) => (presets().get(g.a("prst").unwrap_or("rect")).unwrap_or(&presets()["rect"]), g.c("avLst")),
        None => (&presets()["rect"], None),
    };
    let mut v = Vars::new(w, h);
    for gd in [def.c("avLst"), adj, def.c("gdLst")].into_iter().flatten().flat_map(|l| l.cs("gd")) {
        if let (Some(n), Some(f)) = (gd.a("name"), gd.a("fmla")) {
            let r = v.eval(f);
            v.0.insert(n.into(), r);
        }
    }
    let paths = def.c("pathLst").iter().flat_map(|l| l.cs("path")).map(|p| path(&v, p, w, h)).collect();
    let side = |n: &str, d: f64| def.c("rect").and_then(|r| r.a(n)).map(|s| v.get(s)).unwrap_or(d);
    Geometry { paths, rect: [side("l", 0.0), side("t", 0.0), side("r", w), side("b", h)] }
}

struct Vars(HashMap<String, f64>);

impl Vars {
    fn new(w: f64, h: f64) -> Vars {
        let (ss, ls) = (w.min(h), w.max(h));
        let mut m: HashMap<String, f64> = [
            ("w", w), ("h", h), ("l", 0.0), ("t", 0.0), ("r", w), ("b", h), ("hc", w / 2.0), ("vc", h / 2.0), ("ss", ss), ("ls", ls),
            ("cd2", 10_800_000.0), ("cd4", 5_400_000.0), ("cd8", 2_700_000.0), ("3cd4", 16_200_000.0), ("3cd8", 8_100_000.0),
            ("5cd8", 13_500_000.0), ("7cd8", 18_900_000.0),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .into();
        for n in [2, 3, 4, 5, 6, 8, 10, 12, 16, 32] {
            m.insert(format!("wd{n}"), w / n as f64);
            m.insert(format!("hd{n}"), h / n as f64);
            m.insert(format!("ssd{n}"), ss / n as f64);
        }
        Vars(m)
    }
    fn get(&self, s: &str) -> f64 {
        self.0.get(s).copied().or_else(|| s.parse().ok()).unwrap_or(0.0)
    }
    fn eval(&self, f: &str) -> f64 {
        let t: Vec<&str> = f.split_whitespace().collect();
        let g = |i: usize| t.get(i).map_or(0.0, |s| self.get(s));
        let (x, y, z) = (g(1), g(2), g(3));
        let rad = |a: f64| (a / 60_000.0).to_radians();
        let deg = |a: f64| a.to_degrees() * 60_000.0;
        let r = match t.first().copied().unwrap_or("") {
            "*/" => x * y / z,
            "+-" => x + y - z,
            "+/" => (x + y) / z,
            "?:" => if x > 0.0 { y } else { z },
            "abs" => x.abs(),
            "at2" => deg(y.atan2(x)),
            "cat2" => x * z.atan2(y).cos(),
            "sat2" => x * z.atan2(y).sin(),
            "cos" => x * rad(y).cos(),
            "sin" => x * rad(y).sin(),
            "tan" => x * rad(y).tan(),
            "max" => x.max(y),
            "min" => x.min(y),
            "mod" => (x * x + y * y + z * z).sqrt(),
            "pin" => if y < x { x } else if y > z { z } else { y },
            "sqrt" => x.max(0.0).sqrt(),
            _ => x,
        };
        if r.is_finite() { r } else { 0.0 }
    }
}

fn path(v: &Vars, p: &El, w: f64, h: f64) -> Path {
    let scale = |n: &str, full: f64| p.num(n).filter(|x| *x > 0.0).map_or(1.0, |x| full / x) / EMU;
    let (sx, sy) = (scale("w", w), scale("h", h));
    let mut d = String::new();
    let (mut cx, mut cy) = (0.0, 0.0);
    for c in &p.kids {
        let pts: Vec<(f64, f64)> =
            c.cs("pt").map(|q| (v.get(q.a("x").unwrap_or("0")) * sx, v.get(q.a("y").unwrap_or("0")) * sy)).collect();
        let cmd = match c.name.as_str() {
            "moveTo" => "M",
            "lnTo" => "L",
            "cubicBezTo" => "C",
            "quadBezTo" => "Q",
            "close" => "Z",
            "arcTo" => {
                let g = |n: &str| v.get(c.a(n).unwrap_or("0"));
                let (rx, ry) = (g("wR") * sx, g("hR") * sy);
                let (st, sw) = ((g("stAng") / 60_000.0).to_radians(), (g("swAng") / 60_000.0).to_radians());
                // 각도는 화면상의 각도라서 타원의 매개변수 각으로 바꿔야 한다.
                let param = |a: f64| {
                    let turns = (a / std::f64::consts::TAU).round() * std::f64::consts::TAU;
                    (rx * a.sin()).atan2(ry * a.cos()) + turns
                };
                let t0 = param(st);
                let (ox, oy) = (cx - rx * t0.cos(), cy - ry * t0.sin());
                // SVG 호는 한 바퀴를 그리지 못해서 둘로 나눈다.
                for i in 1..=2 {
                    let t = param(st + sw * i as f64 / 2.0);
                    (cx, cy) = (ox + rx * t.cos(), oy + ry * t.sin());
                    let _ = write!(d, "A{:.2} {:.2} 0 0 {} {cx:.2} {cy:.2}", rx.abs(), ry.abs(), (sw > 0.0) as u8);
                }
                continue;
            }
            _ => continue,
        };
        d.push_str(cmd);
        for (x, y) in &pts {
            let _ = write!(d, "{x:.2} {y:.2} ");
        }
        if let Some(&(x, y)) = pts.last() {
            (cx, cy) = (x, y);
        }
    }
    Path { d, fill: p.a("fill").unwrap_or("norm").into(), stroke: !matches!(p.a("stroke"), Some("0" | "false")) }
}

// ───────────────────────── 텍스트 ─────────────────────────

/// `txBody`의 문단들. 글자가 하나도 없으면 빈 문자열.
fn paragraphs(dc: &Dc, tx: &El, lst: &[&El], bp: &[&El]) -> String {
    let has_text = |p: &El| p.kids.iter().any(|r| matches!(r.name.as_str(), "r" | "fld" | "br" | "m"));
    // 고치는 중이면 빈 글상자에도 커서를 놓을 수 있어야 한다.
    if !tx.cs("p").any(|p| has_text(p) || p.a(SEAT).is_some()) {
        return String::new();
    }
    let fit = bp.iter().find_map(|b| b.c("normAutofit"));
    let scale = fit.and_then(|f| f.num("fontScale")).unwrap_or(100_000.0) / 100_000.0;
    let tight = fit.and_then(|f| f.num("lnSpcReduction")).unwrap_or(0.0) / 100_000.0;
    let mut counters = Default::default();
    let mut out = String::new();
    for p in tx.cs("p").take_while(|_| !dc.pkg.size.full(0)) {
        let ppr = p.c("pPr");
        let from = out.len();
        let lvl = (ppr.and_then(|e| e.num("lvl")).unwrap_or(0.0) as usize).min(8);
        let key = format!("lvl{}pPr", lvl + 1);
        let mut pp: Vec<&El> = ppr.into_iter().collect();
        pp.extend(lst.iter().filter_map(|l| l.c(&key)));
        let base: Vec<&El> = lst.iter().filter_map(|l| l.c(&key)?.c("defRPr")).collect();
        paragraph(dc, p, &pp, &base, scale, tight, lvl, &mut counters, &mut out);
        dc.pkg.size.add(out.len() - from);
    }
    out
}

/// 글자 조각의 서식. 수식은 첫 조각의 것을 쓰는데, 수식용 rPr 뒤에 크기와 색을 담은 rPr이 온다.
fn run_pr(r: &El) -> Option<&El> {
    if r.name == "m" { r.find("r")?.cs("rPr").last() } else { r.c("rPr") }
}

/// `counters`: 수준마다 지금 번호와, 그 번호가 속한 목록(모양과 시작 번호).
#[allow(clippy::too_many_arguments)]
fn paragraph(
    dc: &Dc, p: &El, pp: &[&El], base: &[&El], scale: f64, tight: f64, lvl: usize, counters: &mut [(i64, String); 9], out: &mut String,
) {
    let runs: Vec<&El> = p.kids.iter().filter(|k| matches!(k.name.as_str(), "r" | "fld" | "br" | "m")).collect();
    let seat = p.a(SEAT);
    // 글자마다 차지하는 자리. `edit`의 `room`과 같아야 한다.
    let mut off = 0;
    let mut spot = |r: &El| {
        let from = off;
        let whole = r.name != "r";
        off += if whole { 1 } else { r.c("t").map_or(0, |t| t.text.chars().count()) };
        seat.map_or(String::new(), |p| format!(" data-o=\"{p},{from}{}\"", if whole { ",1" } else { "" }))
    };
    let chain = |r: Option<&'_ El>| -> Vec<El> { r.into_iter().cloned().collect() };
    let lead_pr = runs.iter().find_map(|r| run_pr(r)).or(p.c("endParaRPr"));
    let lead = chain(lead_pr);
    let mut lead_chain: Vec<&El> = lead.iter().collect();
    lead_chain.extend(base);
    let size = |c: &[&El]| attr(c, "sz").and_then(num).unwrap_or(1800.0) / 100.0 * 4.0 / 3.0 * scale;
    let fs = size(&lead_chain);

    let space = |n: &str| {
        first(pp, n).and_then(|e| {
            Some(match e.c("spcPct") {
                Some(p) => p.num("val")? / 100_000.0 * fs * 1.2,
                None => e.c("spcPts")?.num("val")? / 100.0 * 4.0 / 3.0,
            })
        })
    };
    let line = match first(pp, "lnSpc") {
        Some(e) if e.c("spcPts").is_some() => format!("{:.2}px", space("lnSpc").unwrap_or(fs * 1.2)),
        Some(e) => format!("{:.3}", 1.2 * (e.c("spcPct").and_then(|p| p.num("val")).unwrap_or(100_000.0) / 100_000.0 - tight)),
        None => format!("{:.3}", 1.2 * (1.0 - tight)),
    };
    let len = |n: &str| attr(pp, n).and_then(num).unwrap_or(0.0) / EMU;
    let (mar, ind) = (len("marL"), len("indent"));
    let align = match attr(pp, "algn") {
        Some("ctr") => "text-align:center;",
        Some("r") => "text-align:right;",
        Some("just" | "dist") => "text-align:justify;",
        _ => "",
    };
    let _ = write!(
        out,
        "<p{}{} style=\"margin:{:.2}px 0 {:.2}px;padding-left:{mar:.2}px;text-indent:{ind:.2}px;line-height:{line};font-size:{fs:.2}px;{align}{}\">",
        mark(p, "data-p"),
        // 고칠 때는 문단의 목록 모양도 알린다.
        seat.map_or("", |_| match pp.iter().find_map(|e| e.kids.iter().find(|k| matches!(k.name.as_str(), "buNone" | "buChar" | "buAutoNum"))).map(|b| b.name.as_str()) {
            Some("buChar") => " data-s=\"\" data-l=\"bullet\"",
            Some("buAutoNum") => " data-s=\"\" data-l=\"number\"",
            _ => " data-s=\"\"",
        }),
        space("spcBef").unwrap_or(0.0),
        space("spcAft").unwrap_or(0.0),
        if is_true(attr(pp, "rtl")) { "direction:rtl;" } else { "" }
    );

    let bullet = pp.iter().find_map(|e| e.kids.iter().find(|k| matches!(k.name.as_str(), "buNone" | "buChar" | "buAutoNum" | "buBlip")));
    let mark = match bullet {
        _ if runs.is_empty() => None,
        Some(b) if b.name == "buChar" => {
            let font = first(pp, "buFont").and_then(|f| f.a("typeface")).unwrap_or("");
            Some(b.a("char").unwrap_or("•").chars().map(|c| symbol(font, c)).collect::<String>())
        }
        Some(b) if b.name == "buAutoNum" => {
            let kind = b.a("type").unwrap_or("arabicPeriod");
            // 모양이나 시작 번호가 앞 문단과 다르면 새 목록이다.
            let start = b.num("startAt").unwrap_or(1.0).clamp(1.0, 32767.0) as i64;
            let (list, was) = (format!("{kind}{start}"), &mut counters[lvl]);
            *was = (if was.1 == list { was.0 + 1 } else { start }, list);
            let n = number(was.0, kind);
            Some(if kind.ends_with("ParenBoth") {
                format!("({n})")
            } else if kind.ends_with("ParenR") {
                format!("{n})")
            } else if kind.ends_with("Period") {
                format!("{n}.")
            } else {
                n
            })
        }
        Some(b) if b.name == "buBlip" => Some("•".into()),
        _ => None,
    };
    if !bullet.is_some_and(|b| b.name == "buAutoNum") {
        counters[lvl] = Default::default();
    }
    counters[lvl + 1..].fill_with(Default::default);
    if let Some(m) = mark {
        let color = first(pp, "buClr").and_then(|c| dc.theme.color(c, None)).or_else(|| run_color(dc, &lead_chain));
        let pct = first(pp, "buSzPct").and_then(|e| e.num("val")).unwrap_or(100_000.0) / 100_000.0;
        let _ = write!(
            out,
            "<span class=\"bu\" style=\"min-width:{:.2}px;font-size:{pct}em;{}\">{}</span>",
            (-ind).max(0.0),
            color.map(|c| format!("color:{};", c.css())).unwrap_or_default(),
            esc(&m)
        );
    }

    for r in &runs {
        let o = spot(r);
        if r.name == "br" && o.is_empty() {
            out.push_str("<br>");
            continue;
        }
        let mut c: Vec<&El> = run_pr(r).into_iter().collect();
        c.extend(base);
        let mut css = format!("font-size:{:.2}px;", size(&c));
        css += &run_css(dc, &c);
        if r.name == "br" {
            let _ = write!(out, "<span{o} style=\"{css}\"><br></span>");
            continue;
        }
        if r.name == "m" {
            let _ = write!(out, "<span{o} style=\"{css}\">{}</span>", equation(r));
            continue;
        }
        let text = match r.a("type") {
            Some("slidenum") => dc.slide_no.to_string(),
            _ => r.c("t").map(|t| t.text.clone()).unwrap_or_default(),
        };
        match r.at("rPr/hlinkClick").and_then(|h| link(dc, h)) {
            Some(l) => {
                let color = dc.theme.scheme("hlink").map(|c| c.css()).unwrap_or_default();
                let _ = write!(out, "<a {l}{o} style=\"{css}color:{color};text-decoration:underline\">{}</a>", esc(&text));
            }
            None => {
                let _ = write!(out, "<span{o} style=\"{css}\">{}</span>", esc(&text));
            }
        }
    }
    if runs.is_empty() {
        let _ = match seat {
            // 여기서 쓰기 시작할 글의 서식을 알린다.
            Some(p) => write!(out, "<span style=\"{}\"><br data-o=\"{p},0\"></span>", run_css(dc, &lead_chain)),
            None => write!(out, "<br>"),
        };
    }
    out.push_str("</p>");
}

/// 글 속의 수식(`a14:m`). 따로 떨어진 수식(oMathPara)은 한 줄씩, 적힌 쪽으로 붙인다.
fn equation(m: &El) -> String {
    let Some(p) = m.c("oMathPara") else { return m.cs("oMath").map(|e| format!("<math>{}</math>", math(e))).collect() };
    let side = match p.val("oMathParaPr/jc") {
        Some("left") => " style=\"width:fit-content\"",
        Some("right") => " style=\"width:fit-content;margin-left:auto\"",
        _ => "",
    };
    p.cs("oMath").map(|e| format!("<math display=\"block\"{side}>{}</math>", math(e))).collect()
}

fn run_color(dc: &Dc, c: &[&El]) -> Option<Rgba> {
    c.iter().find_map(|p| match fill_of(dc, p, None, None)? {
        Fill::Solid(c) => Some(c),
        Fill::Grad(s, ..) => Some(s[0].1),
        _ => None,
    })
}

fn run_css(dc: &Dc, c: &[&El]) -> String {
    let mut s = String::new();
    let face = |n: &str| first(c, n).and_then(|f| f.a("typeface")).map(|f| dc.theme.font(f));
    let _ = write!(s, "font-family:{};", font_css(&[face("latin").unwrap_or(&dc.theme.minor.latin), face("ea").unwrap_or(&dc.theme.minor.ea)]));
    if is_true(attr(c, "b")) {
        s.push_str("font-weight:700;");
    }
    if is_true(attr(c, "i")) {
        s.push_str("font-style:italic;");
    }
    let mut deco = vec![];
    if attr(c, "u").is_some_and(|u| u != "none") {
        deco.push("underline");
    }
    if attr(c, "strike").is_some_and(|u| u != "noStrike") {
        deco.push("line-through");
    }
    if !deco.is_empty() {
        let _ = write!(s, "text-decoration:{};", deco.join(" "));
    }
    let color = run_color(dc, c).or_else(|| dc.theme.scheme("tx1"));
    if let Some(c) = color {
        let _ = write!(s, "color:{};", c.css());
    }
    if let Some(h) = first(c, "highlight").and_then(|h| dc.theme.color(h, None)) {
        let _ = write!(s, "background:{};", h.css());
    }
    if let Some(sp) = attr(c, "spc").and_then(num).filter(|v| *v != 0.0) {
        let _ = write!(s, "letter-spacing:{:.2}px;", sp / 100.0 * 4.0 / 3.0);
    }
    match attr(c, "cap") {
        Some("all") => s.push_str("text-transform:uppercase;"),
        Some("small") => s.push_str("font-variant-caps:small-caps;"),
        _ => {}
    }
    match attr(c, "baseline").and_then(num) {
        Some(b) if b > 0.0 => s.push_str("vertical-align:super;font-size:66%;"),
        Some(b) if b < 0.0 => s.push_str("vertical-align:sub;font-size:66%;"),
        _ => {}
    }
    s
}

// ───────────────────────── 표 ─────────────────────────

fn table(dc: &Dc, t: &El) -> String {
    let pr = t.c("tblPr").cloned().unwrap_or_default();
    let sid = pr.c("tableStyleId").map(|e| e.text.trim().to_string()).unwrap_or_default();
    let fallback;
    let style = match dc.table_styles.and_then(|s| s.cs("tblStyle").find(|x| x.a("styleId") == Some(&sid))) {
        Some(s) => s,
        None => {
            fallback = builtin_table_style(&sid);
            &fallback
        }
    };
    let flag = |n: &str| is_true(pr.a(n));
    let widths: Vec<f64> = t.c("tblGrid").iter().flat_map(|g| g.cs("gridCol")).map(|c| c.num("w").unwrap_or(0.0) / EMU).collect();
    let rows: Vec<&El> = t.cs("tr").collect();
    let mut o = format!("<table class=\"dt\" style=\"width:{:.1}px\"><colgroup>", widths.iter().sum::<f64>());
    for w in &widths {
        let _ = write!(o, "<col style=\"width:{w:.2}px\">");
    }
    o.push_str("</colgroup>");
    for (ri, tr) in rows.iter().enumerate() {
        let _ = write!(o, "<tr style=\"height:{:.2}px\">", tr.num("h").unwrap_or(0.0) / EMU);
        for (ci, tc) in tr.cs("tc").enumerate() {
            if is_true(tc.a("hMerge")) || is_true(tc.a("vMerge")) || dc.pkg.size.full(o.len()) {
                continue;
            }
            let span = |n: &str| tc.num(n).unwrap_or(1.0).max(1.0) as usize;
            let (cs, rs) = (span("gridSpan"), span("rowSpan"));
            let (last_r, last_c) = (ri + rs >= rows.len(), ci + cs >= widths.len());
            // 뒤쪽 조건이 앞쪽을 이긴다. 우선순위가 높은 것부터 담는다.
            let mut parts: Vec<&El> = vec![];
            let mut add = |on: bool, n: &str| parts.extend(style.c(n).filter(|_| on));
            add(flag("firstRow") && ri == 0, "firstRow");
            add(flag("lastRow") && last_r, "lastRow");
            add(flag("firstCol") && ci == 0, "firstCol");
            add(flag("lastCol") && last_c, "lastCol");
            let odd = |i: usize, head: &str| (i + flag(head) as usize).is_multiple_of(2);
            add(flag("bandRow") && odd(ri, "firstRow"), "band1H");
            add(flag("bandRow") && !odd(ri, "firstRow"), "band2H");
            add(flag("bandCol") && odd(ci, "firstCol"), "band1V");
            add(true, "wholeTbl");

            let tcpr = tc.c("tcPr");
            let mut css = String::new();
            let fill = tcpr
                .and_then(|p| fill_of(dc, p, None, None))
                .or_else(|| parts.iter().find_map(|p| fill_of(dc, p.at("tcStyle/fill")?, None, None)));
            if let Some(f) = fill {
                let _ = write!(css, "background:{};", f.css());
            }
            for (tag, side, outer, inner) in [
                ("lnL", "left", ci == 0, "insideV"),
                ("lnR", "right", last_c, "insideV"),
                ("lnT", "top", ri == 0, "insideH"),
                ("lnB", "bottom", last_r, "insideH"),
            ] {
                let own = tcpr.and_then(|p| p.c(tag)).filter(|l| !l.kids.is_empty());
                let ln = own.or_else(|| {
                    parts.iter().find_map(|p| {
                        let b = p.at("tcStyle/tcBdr")?;
                        b.at(&format!("{side}/ln")).or_else(|| if outer { None } else { b.at(&format!("{inner}/ln")) })
                    })
                });
                if let Some(s) = ln.and_then(|l| stroke_of(dc, &[l], None)) {
                    let kind = if s.dash.is_empty() { "solid" } else { "dashed" };
                    let _ = write!(css, "border-{side}:{:.2}px {kind} {};", s.width, s.color);
                }
            }
            let m = |n: &str, d: f64| tcpr.and_then(|p| p.num(n)).unwrap_or(d) / EMU;
            let _ = write!(css, "padding:{:.1}px {:.1}px {:.1}px {:.1}px;", m("marT", 45720.0), m("marR", 91440.0), m("marB", 45720.0), m("marL", 91440.0));
            css += match tcpr.and_then(|p| p.a("anchor")) {
                Some("ctr") => "vertical-align:middle;",
                Some("b") => "vertical-align:bottom;",
                _ => "vertical-align:top;",
            };
            // 표 스타일의 글자색·굵기를 가상의 lstStyle로 넣는다.
            let color = parts.iter().find_map(|p| dc.theme.color(p.c("tcTxStyle")?, None)).map(|c| level_color(&c));
            let bold = parts.iter().find_map(|p| p.c("tcTxStyle")?.a("b")) == Some("on");
            let bold = bold.then(|| {
                let lvl = |i| El::new(&format!("lvl{i}pPr"), &[], vec![El::new("defRPr", &[("b", "1")], vec![])]);
                El::new("lstStyle", &[], (1..=9).map(lvl).collect())
            });
            let lst: Vec<&El> = color.iter().chain(&bold).collect();
            let body = tc.c("txBody").map(|b| paragraphs(dc, b, &lst, &[])).unwrap_or_default();
            let _ = write!(o, "<td colspan=\"{cs}\" rowspan=\"{rs}\" style=\"{css}\">{body}</td>");
        }
        o.push_str("</tr>");
    }
    o + "</table>"
}

/// 파일에 정의가 빠진 기본 표 스타일. PowerPoint의 기본값 "보통 스타일 2 - 강조 1"을 흉내 낸다.
fn builtin_table_style(id: &str) -> El {
    if id != "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}" {
        return El::default();
    }
    let ln = |n: &str| format!("<{n}><ln w=\"12700\"><solidFill><schemeClr val=\"lt1\"/></solidFill></ln></{n}>");
    let fill = |inner: &str| format!("<fill><solidFill><schemeClr val=\"accent1\">{inner}</schemeClr></solidFill></fill>");
    let bdr: String = ["left", "right", "top", "bottom", "insideH", "insideV"].map(ln).concat();
    let head = format!("<tcTxStyle b=\"on\"><schemeClr val=\"lt1\"/></tcTxStyle><tcStyle>{}</tcStyle>", fill(""));
    parse_xml(&format!(
        "<s><wholeTbl><tcTxStyle><schemeClr val=\"dk1\"/></tcTxStyle><tcStyle><tcBdr>{bdr}</tcBdr>{}</tcStyle></wholeTbl><band1H><tcStyle>{}</tcStyle></band1H><firstRow>{head}</firstRow><lastRow>{head}</lastRow><firstCol>{head}</firstCol><lastCol>{head}</lastCol></s>",
        fill("<tint val=\"20000\"/>"),
        fill("<tint val=\"40000\"/>")
    ))
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_shape_evaluates() {
        assert!(presets().len() > 180);
        for name in presets().keys() {
            let g = parse_xml(&format!("<spPr><prstGeom prst=\"{name}\"/></spPr>")).unwrap();
            let r = geometry(&[&g], 100.0 * EMU, 60.0 * EMU);
            assert!(!r.paths.is_empty(), "{name}");
            assert!(r.paths.iter().all(|p| !p.d.contains("NaN") && !p.d.contains("inf")), "{name}");
        }
    }

    #[test]
    fn full_ellipse_closes_on_itself() {
        let g = parse_xml("<spPr><prstGeom prst=\"ellipse\"/></spPr>").unwrap();
        let d = &geometry(&[&g], 100.0 * EMU, 60.0 * EMU).paths[0].d;
        assert!(d.starts_with("M0.00 30.00 ") && d.contains("50.00 60.00") && d.contains("100.00 30.00"), "{d}");
    }

    /// 문단들을 그린 HTML
    fn text(paras: &str) -> String {
        let zip = zip::ZipWriter::new(std::io::Cursor::new(vec![])).finish().unwrap().into_inner();
        let (pkg, theme, rels) = (Package::open(0, zip).unwrap(), Theme::default(), Rels::default());
        let dc = Dc { pkg: &pkg, theme: &theme, rels: &rels, ids: &Cell::new(0), slide_no: 1, table_styles: None, inherit: &|_| Inherit::default(), text: None, chart_fill: None };
        paragraphs(&dc, &parse_xml(&format!("<txBody>{paras}</txBody>")).unwrap(), &[], &[])
    }

    #[test]
    fn numbering_restarts_with_a_new_list() {
        let p = |lvl: u8, bu: &str| format!("<p><pPr lvl=\"{lvl}\"><buAutoNum {bu}/></pPr><r><t>.</t></r></p>");
        let (dot, five, paren) = ("type=\"arabicPeriod\"", "type=\"arabicPeriod\" startAt=\"5\"", "type=\"arabicParenR\"");
        let html = text(&[p(0, dot), p(1, dot), p(1, dot), p(0, dot), p(0, five), p(0, five), p(0, paren), p(0, paren)].concat());
        let marks: Vec<&str> = html.split("class=\"bu\"").skip(1).filter_map(|s| s.split(['>', '<']).nth(1)).collect();
        assert_eq!(marks, ["1.", "1.", "2.", "2.", "5.", "6.", "1)", "2)"]);
    }

    #[test]
    fn equations_are_drawn_in_their_own_size() {
        let run = |t: &str| format!("<m:r><m:rPr><m:sty val=\"p\"/></m:rPr><a:rPr sz=\"4000\"/><m:t>{t}</m:t></m:r>");
        let html = text(&format!("<a:p><a:r><a:t>넓이는 </a:t></a:r><a14:m><m:oMath>{}</m:oMath></a14:m></a:p>", run("S")));
        assert!(html.contains("넓이는 ") && html.contains("<math><mi>S</mi></math>"), "{html}");
        // 식만 있는 문단
        let html = text(&format!("<a:p><a14:m><m:oMathPara><m:oMath>{}</m:oMath></m:oMathPara></a14:m><a:endParaRPr sz=\"1000\"/></a:p>", run("E")));
        assert!(html.contains("font-size:53.33px") && html.contains("<math display=\"block\"><mi>E</mi></math>") && !html.contains("<br>"), "{html}");
    }
}
