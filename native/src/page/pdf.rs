//! PDF: 쪽은 hayro가 그림으로 그리고, 찾고 고를 수 있게 보이지 않는 글자를 그 자리에 얹는다.

pub mod ink;

use super::*;
use hayro::hayro_interpret::font::{FontData, FontQuery, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::{BfString, CidFamily, WritingMode};
use hayro::hayro_interpret::{interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask, TransformExt};
use hayro::hayro_syntax::object::{Array, Dict, MaybeRef, Number, Object, ObjectIdentifier};
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::{Affine, BezPath, Point, Rect as Area};
use hayro::vello_cpu::{color::palette::css::WHITE, Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{render_into, RenderCache, RenderSettings};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{LazyLock, Mutex};

/// PDF의 1pt가 화면의 몇 px인지
const PT: f32 = 96.0 / 72.0;

static FONTS: LazyLock<Mutex<fontdb::Database>> = LazyLock::new(|| {
    let mut d = fontdb::Database::new();
    d.load_system_fonts();
    Mutex::new(d)
});

/// 문서에 들어 있지 않은 글꼴을 이 컴퓨터에서 찾는다. 없으면 같은 글자를 가진 글꼴이라도 쓴다.
fn local(q: &FontQuery) -> Option<(FontData, u32)> {
    let f = match q { FontQuery::Standard(s) => return Some(s.get_font_data()), FontQuery::Fallback(f) => f };
    let plain = |s: &str| s.split(',').next().unwrap_or("").chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let names: Vec<_> = [&f.post_script_name, &f.font_name, &f.font_family].into_iter().flatten().map(|s| plain(s)).filter(|s| !s.is_empty()).collect();
    // 한중일 글꼴은 [바탕 계열, 돋움 계열]. 뒤의 둘은 리눅스에서 시험할 때 쓴다.
    let like: &[&str] = match (f.character_collection.as_ref().map(|c| &c.family), f.is_serif) {
        (Some(CidFamily::AdobeKorea1), true) => &["batang", "malgungothic", "notoserifcjkkr", "notosanscjkkr"],
        (Some(CidFamily::AdobeKorea1), _) => &["malgungothic", "notosanscjkkr"],
        (Some(CidFamily::AdobeJapan1), true) => &["yumincho", "msmincho", "msgothic", "notosanscjkjp"],
        (Some(CidFamily::AdobeJapan1), _) => &["yugothic", "msgothic", "notosanscjkjp"],
        (Some(CidFamily::AdobeGB1), true) => &["simsun", "microsoftyahei", "notosanscjksc"],
        (Some(CidFamily::AdobeGB1), _) => &["microsoftyahei", "simsun", "notosanscjksc"],
        (Some(CidFamily::AdobeCNS1), _) => &["microsoftjhenghei", "mingliu", "notosanscjktc"],
        _ => &[],
    };
    let mut d = FONTS.lock().unwrap_or_else(|e| e.into_inner());
    let bold = f.is_bold || f.font_weight >= 600;
    let id = names.iter().map(|s| s.as_str()).chain(like.iter().copied()).find_map(|n| {
        let far = |k: &&fontdb::FaceInfo| ((k.weight.0 >= 600) != bold) as u8 + ((k.style != fontdb::Style::Normal) != f.is_italic) as u8 * 2;
        d.faces().find(|k| plain(&k.post_script_name) == n).or_else(|| d.faces().filter(|k| k.families.iter().any(|(s, _)| plain(s) == n)).min_by_key(far)).map(|k| k.id)
    });
    // SAFETY: 설치된 글꼴 파일은 쓰는 동안 내용이 바뀌지 않는다. 글꼴을 읽는 다른 곳(GPUI)도 이렇게 한다.
    id.and_then(|i| unsafe { d.make_shared_face_data(i) }).or_else(|| Some(f.pick_standard_font().get_font_data()))
}

fn settings() -> InterpreterSettings { InterpreterSettings { font_resolver: Arc::new(local), ..Default::default() } }

/// 쪽의 (x, y)를 (0, 0)으로 옮기고 `k`배로 키우는 변환
fn place(p: &hayro::hayro_syntax::page::Page, x: f32, y: f32, k: [f64; 2]) -> Affine {
    Affine::scale_non_uniform(k[0], k[1]) * Affine::translate((-x as f64, -y as f64)) * Affine::scale(PT as f64) * p.initial_transform(true).to_kurbo()
}

/// 암호를 묻는 말은 엔진이 Office 문서에 하는 말과 같아야 화면이 암호 칸을 띄운다.
fn parse(bytes: Arc<Vec<u8>>, pass: Option<&str>) -> Result<Pdf, String> {
    catch_unwind(|| Pdf::new_with_password(bytes, pass.unwrap_or(""))).unwrap_or(Err(LoadPdfError::Invalid)).map_err(|e| match e {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) if pass.is_none() => "암호가 걸린 문서입니다.",
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => "암호가 맞지 않습니다.",
        LoadPdfError::Decryption(_) => "지원하지 않는 방식으로 잠근 PDF입니다.",
        LoadPdfError::Invalid => "PDF 형식이 아니거나 손상된 파일입니다.",
    }.into())
}

// shortcut: 파일을 통째로 메모리에 둔다. 수백 MB짜리가 흔하면 파일을 메모리에 이어 붙여 읽는다.
pub fn open(bytes: Arc<Vec<u8>>, pass: Option<&str>) -> Result<Doc, String> {
    let pdf = parse(bytes, pass)?;
    let mut doc = Doc::default();
    for (i, p) in pdf.pages().iter().enumerate() {
        let (w, h) = p.render_dimensions();
        let [w, h] = [w, h].map(|n| if n.is_finite() { (n * PT).clamp(1.0, 40000.0) } else { 1.0 });
        doc.canvases.push(Canvas { pics: vec![Pic { x: 0.0, y: 0.0, w, h, src: i as u32 }], ..Default::default() });
        doc.pages.push(Page::new(w, h, vec![Slice { canvas: i as u32, from: f32::MIN, to: f32::MAX, x: 0.0, y: 0.0, lines: 0..0, rects: 0..0, pics: 0..1, body: true, who: 0 }]));
    }
    if doc.pages.is_empty() { return Err("보여 줄 쪽이 없습니다.".into()) }
    doc.stack(false);
    let d = catch_unwind(AssertUnwindSafe(|| { let k = Dests::new(&pdf); k.outline(&pdf) }));
    doc.heads = d.unwrap_or_default();
    (doc.marks, doc.signed) = (ink::read(&pdf), catch_unwind(AssertUnwindSafe(|| ink::signed(&pdf))).unwrap_or(false));
    doc.pdf = Some(Arc::new(pdf));
    Ok(doc)
}

/// 메모와 표시를 고친 `bytes`를 읽어, 쪽과 글은 그대로 두고 바꿔 끼운다.
pub fn again(d: &Doc, bytes: Arc<Vec<u8>>, pass: Option<&str>) -> Option<Doc> {
    let pdf = parse(bytes, pass).ok().filter(|p| p.pages().len() == d.pages.len())?;
    Some(Doc { marks: ink::read(&pdf), pdf: Some(Arc::new(pdf)), ..twin(d) })
}
pub fn twin(d: &Doc) -> Doc { Words { text: d.text.clone(), canvases: d.canvases.clone(), areas: d.areas.clone(), dests: None }.onto(d) }

/// 문서 안에서 이름이나 쪽으로 가리키는 곳을 찾는다.
struct Dests { pages: HashMap<ObjectIdentifier, usize>, names: HashMap<Vec<u8>, Goal> }

/// 고리를 이루거나 끝없이 이어진 손상된 파일은 여기서 멈춘다.
const MANY: usize = 20_000;

impl Dests {
    fn new(pdf: &Pdf) -> Dests {
        let mut d = Dests { pages: pdf.pages().iter().enumerate().filter_map(|(i, p)| Some((p.raw().obj_id()?, i))).collect(), names: HashMap::new() };
        let Some(root) = pdf.xref().get::<Dict>(pdf.xref().root_id()) else { return d };
        let mut put = |k: Vec<u8>, o: Object| { let a = match o { Object::Array(a) => Some(a), Object::Dict(o) => o.get::<Array>("D"), _ => None }; if let Some(g) = a.and_then(|a| d.array(pdf, &a)) { d.names.insert(k, g); } };
        if let Some(l) = root.get::<Dict>("Dests") { for k in l.keys().take(MANY).collect::<Vec<_>>() { if let Some(o) = l.get::<Object>(&*k) { put(k.to_vec(), o) } } }
        // 이름은 나무로 나뉘어 적혀 있다.
        let mut left: Vec<Dict> = root.get::<Dict>("Names").and_then(|n| n.get("Dests")).into_iter().collect();
        let mut n = 0;
        while let Some(t) = left.pop().filter(|_| n < MANY) {
            n += 1;
            if let Some(k) = t.get::<Array>("Kids") { left.extend(k.iter::<Object>().take(MANY - n).filter_map(|o| o.into_dict())) }
            let Some(l) = t.get::<Array>("Names") else { continue };
            let mut l = l.iter::<Object>();
            while let (Some(k), Some(v)) = (l.next(), l.next()) { n += 1; if n > MANY { break } if let Object::String(k) = k { put(k.as_bytes().to_vec(), v) } }
        }
        d
    }

    /// [쪽, 맞추는 방법, 자리…]
    fn array(&self, pdf: &Pdf, a: &Array) -> Option<Goal> {
        let first = a.raw_iter().next()?;
        let page = match first { MaybeRef::Ref(r) => *self.pages.get(&r.into())?, MaybeRef::NotRef(o) => o.into_number()?.as_i64() as usize };
        let p = pdf.pages().get(page)?;
        let l: Vec<Object> = a.iter::<Object>().collect();
        let n = |i: usize| match l.get(i) { Some(Object::Number(n)) => Some(n.as_f64()), _ => None };
        let y = match l.get(1) { Some(Object::Name(k)) => match k.as_str() { "XYZ" => n(3), "FitH" | "FitBH" => n(2), "FitR" => n(5), _ => None }, _ => None };
        let at = y.map_or(0.0, |y| (place(p, 0.0, 0.0, [1.0; 2]) * Point::new(0.0, y)).y as f32);
        Some(Goal::At(page as u32, if at.is_finite() { at.max(0.0) } else { 0.0 }))
    }

    fn goal(&self, pdf: &Pdf, o: Object) -> Option<Goal> {
        match o { Object::Array(a) => self.array(pdf, &a), Object::Name(n) => self.names.get(&*n).cloned(), Object::String(s) => self.names.get(s.as_bytes()).cloned(), _ => None }
    }

    /// 링크나 차례 항목이 가리키는 곳
    fn link(&self, pdf: &Pdf, d: &Dict) -> Option<Goal> {
        if let Some(o) = d.get::<Object>("Dest") { return self.goal(pdf, o) }
        let a = d.get::<Dict>("A")?;
        match a.get::<Object>("S")?.into_name()?.as_str() {
            "GoTo" => self.goal(pdf, a.get("D")?),
            "URI" => Some(Goal::Url(said(a.get::<Object>("URI")?.into_string()?.as_bytes()))),
            _ => None,
        }
    }

    fn outline(&self, pdf: &Pdf) -> Vec<Head> {
        let mut out = vec![];
        let first = |d: &Dict, k: &str| d.get_ref(k).map(ObjectIdentifier::from);
        let Some(root) = pdf.xref().get::<Dict>(pdf.xref().root_id()).and_then(|r| r.get::<Dict>("Outlines")) else { return out };
        let (mut left, mut met) = (vec![(first(&root, "First"), 0u8)], std::collections::HashSet::new());
        while let Some((id, level)) = left.pop() {
            let Some(id) = id.filter(|i| met.len() < MANY && met.insert(*i)) else { continue };
            let Some(d) = pdf.xref().get::<Dict>(id) else { continue };
            let text = d.get::<Object>("Title").and_then(|t| t.into_string()).map(|t| said(t.as_bytes())).unwrap_or_default();
            if let Some(Goal::At(page, y)) = self.link(pdf, &d) { if !text.is_empty() { out.push(Head { page, y, level, text }) } }
            left.push((first(&d, "Next"), level));
            left.push((first(&d, "First"), (level + 1).min(8)));
        }
        out
    }

    fn areas(&self, pdf: &Pdf, i: usize, out: &mut Vec<(u32, [f32; 4], Goal)>) {
        let p = &pdf.pages()[i];
        let Some(l) = p.raw().get::<Array>("Annots") else { return };
        for d in l.iter::<Object>().take(MANY).filter_map(|o| o.into_dict()) {
            if d.get::<Object>("Subtype").and_then(|s| s.into_name()).is_none_or(|s| s.as_str() != "Link") { continue }
            let (Some(r), Some(g)) = (d.get::<Array>("Rect"), self.link(pdf, &d)) else { continue };
            let r: Vec<f64> = r.iter::<Number>().map(|n| n.as_f64()).collect();
            let [a, b, c, e] = r[..] else { continue };
            let r = place(p, 0.0, 0.0, [1.0; 2]).transform_rect_bbox(Area::new(a, b, c, e));
            out.push((i as u32, [r.x0, r.y0, r.x1, r.y1].map(|n| n as f32), g));
        }
    }
}

/// PDF에 적힌 글을 적힌 대로
fn told(b: &[u8]) -> String {
    let s: String = match b {
        [0xfe, 0xff, b @ ..] => String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xef, 0xbb, 0xbf, b @ ..] => String::from_utf8_lossy(b).into(),
        // 정해진 것은 아니지만 UTF-8로 적는 프로그램이 많다.
        _ => std::str::from_utf8(b).map_or_else(|_| b.iter().map(|c| *c as char).collect(), Into::into),
    };
    s.replace("\r\n", "\n").replace('\r', "\n")
}
/// PDF에 적힌 글을 한 줄로 읽는다.
fn said(b: &[u8]) -> String {
    told(b).split(|c: char| c.is_whitespace() || c.is_control()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ").chars().take(2000).collect()
}

/// `at`(쪽 안의 x, y, 너비, 높이)을 `n` 픽셀로 그린다.
pub fn paint(pdf: &Pdf, marks: &[ink::Mark], page: usize, at: [f32; 4], n: [u16; 2], tone: crate::prefs::Tone) -> Option<gpui::RenderImage> {
    let p = &pdf.pages()[page];
    let m = catch_unwind(AssertUnwindSafe(|| {
        // shortcut: 무늬와 투명 가면 안의 그림은 미리 보지 못한다. 그리개가 스스로 크기를 살피게 되면 지운다.
        let mut r = Reader::new([0.0; 2]);
        r.walk(p);
        if r.huge { return None }
        let mut c = RenderContext::new(n[0], n[1]);
        let k = [n[0] as f64 / at[2] as f64, n[1] as f64 / at[3] as f64];
        render_into(p, &RenderCache::new(), &settings(), &RenderSettings::default(), &mut c, place(p, at[0], at[1], k));
        ink::draw(&mut c, marks, page, Affine::scale_non_uniform(k[0], k[1]) * Affine::translate((-at[0] as f64, -at[1] as f64)));
        c.flush();
        let mut m = Pixmap::new(n[0], n[1]);
        c.render_with(&mut m, &mut Resources::default(), RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..Default::default() });
        Some(m)
    })).ok()??;
    let mut b = m.data_as_u8_slice().to_vec();
    // GPUI는 파랑을 먼저 읽는다.
    for p in b.chunks_exact_mut(4) { p.swap(0, 2) }
    tone.wash(&mut b);
    Some(gpui::RenderImage::new(vec![image::Frame::new(image::RgbaImage::from_raw(n[0] as u32, n[1] as u32, b)?)]))
}

/// 쪽마다 읽은 글
#[derive(Default)]
pub struct Words { pub text: String, pub canvases: Vec<Canvas>, areas: Vec<(u32, [f32; 4], Goal)>, dests: Option<Dests> }

impl Words {
    pub fn read(&mut self, pdf: &Pdf, page: usize, size: [f32; 2]) {
        let p = &pdf.pages()[page];
        let mut r = Reader { text: std::mem::take(&mut self.text), ..Reader::new(size) };
        let _ = catch_unwind(AssertUnwindSafe(|| r.walk(p)));
        r.end("\n");
        r.c.glyphs.shrink_to_fit();
        r.c.lines.shrink_to_fit();
        r.c.runs.shrink_to_fit();
        self.text = r.text;
        self.canvases.push(r.c);
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let d = self.dests.take().unwrap_or_else(|| Dests::new(pdf));
            d.areas(pdf, page, &mut self.areas);
            self.dests = Some(d);
        }));
    }

    /// 읽은 글을 얹은 문서
    pub fn onto(self, d: &Doc) -> Doc {
        let mut n = Doc::default();
        (n.text, n.canvases, n.pdf, n.areas) = (self.text, self.canvases, d.pdf.clone(), self.areas);
        (n.id, n.open, n.marks, n.signed) = (d.id, d.open.clone(), d.marks.clone(), d.signed);
        n.heads = d.heads.iter().map(|h| Head { text: h.text.clone(), ..*h }).collect();
        for (p, (c, old)) in d.pages.iter().zip(n.canvases.iter_mut().zip(&d.canvases)) {
            let s = &p.slices[0];
            n.pages.push(Page { slices: vec![Slice { lines: 0..c.lines.len() as u32, rects: 0..0, pics: 0..1, ..*s }], ..*p });
            c.pics = old.pics.iter().map(|p| Pic { ..*p }).collect();
        }
        n
    }
}

/// 앞 글자가 끝난 곳. `flat`이면 왼쪽에서 오른쪽으로 놓은 글자다.
#[derive(Clone, Copy)]
struct Pen { start: Point, end: Point, size: f64, flat: bool }

/// 쪽의 글을 그린 차례대로 읽는다.
// shortcut: 아랍어·히브리어를 눈에 보이는 차례로 적은 PDF는 거꾸로 읽힌다. 그런 문서를 찾아야 하면 줄마다 차례를 되돌린다.
struct Reader { w: f32, h: f32, text: String, c: Canvas, pen: Option<Pen>, /** 메모리가 모자랄 만큼 크다고 적힌 그림이 있다 */ huge: bool }

impl Reader {
    fn new([w, h]: [f32; 2]) -> Reader { Reader { w, h, text: String::new(), c: Canvas::default(), pen: None, huge: false } }

    fn walk(&mut self, p: &hayro::hayro_syntax::page::Page) {
        let cache = InterpreterCache::new();
        let mut c = Context::new(place(p, 0.0, 0.0, [1.0; 2]), Area::new(0.0, 0.0, self.w as f64, self.h as f64), &cache, p.xref(), settings());
        interpret_page(p, &mut c, self);
    }

    /// 지금 줄을 맺는다.
    fn end(&mut self, more: &str) {
        let Some(l) = self.c.lines.last_mut().filter(|_| self.pen.take().is_some()) else { return };
        self.text += more;
        l.text.end = self.text.len() as u32;
        let r = l.runs.start as usize;
        self.c.runs[r].glyphs.end = self.c.glyphs.len() as u32;
        // 오른쪽에서 왼쪽으로 놓은 글자도 화면에서는 왼쪽부터 센다.
        let g = &mut self.c.glyphs[self.c.runs[r].glyphs.start as usize..];
        g.sort_by(|a, b| a.x.total_cmp(&b.x));
        let x = g.first().map_or(0.0, |g| g.x);
        for g in g { g.x -= x }
        (l.x, l.w) = (x, l.w - x);
        // 굵게 보이려고 한 줄을 살짝 옮겨 다시 찍은 것은 한 번만 읽는다.
        let [.., p, l] = &self.c.lines[..] else { return };
        let of = |l: &Line| self.text[l.text.start as usize..l.text.end as usize].trim_end();
        if (p.x - l.x).abs().max((p.y - l.y).abs()) < l.h * 0.12 && of(p) == of(l) {
            self.text.truncate(l.text.start as usize);
            self.c.glyphs.truncate(self.c.runs[r].glyphs.start as usize);
            self.c.runs.pop();
            self.c.lines.pop();
        }
    }

    fn put(&mut self, s: &str, m: Affine, adv: f64, down: bool) {
        let (a, e, up) = (m * Point::ZERO, m * Point::new(adv, 0.0), m * Point::new(0.0, 1000.0));
        let (dir, tall) = (e - a, up - a);
        let size = tall.hypot();
        let all = [a - tall * 0.22, a + tall * 0.88, e - tall * 0.22, e + tall * 0.88];
        let of = |f: fn(f64, f64) -> f64| (all.iter().map(|p| p.x).reduce(f).unwrap(), all.iter().map(|p| p.y).reduce(f).unwrap());
        let (lo, hi) = (of(f64::min), of(f64::max));
        // 종이 밖이나 크기가 없는 글자는 볼 수 없으니 찾아지지도 않게 한다.
        if !(size > 0.1 && hi.0 > 0.0 && hi.1 > 0.0 && lo.0 < self.w as f64 && lo.1 < self.h as f64 && (hi.0 - lo.0).is_finite() && (hi.1 - lo.1).is_finite()) { return }
        let flat = !down && dir.x >= 0.0 && dir.y.abs() <= dir.x * 0.2 && tall.y < 0.0;
        // 글꼴이 다르면 띄어쓰기만 따로 몰아 찍기도 한다. 바로 앞 글자에 붙은 것만 읽고 나머지는 글자 사이의 틈으로 안다.
        let blank = s.chars().all(char::is_whitespace);
        if blank && !self.pen.as_ref().is_some_and(|p| (a - p.end).hypot() < size.max(p.size) * 0.5) { return }
        if let Some(p) = self.pen {
            let big = size.max(p.size);
            // 굵게 보이려고 거의 같은 자리에 두 번 찍은 글자
            if !blank && (a - p.start).hypot() < size * 0.08 && self.text.ends_with(s) { return }
            let gap = a.x - p.end.x;
            let left = s.chars().all(|c| matches!(unicode_bidi::bidi_class(c), unicode_bidi::BidiClass::R | unicode_bidi::BidiClass::AL)) && (e.x - p.start.x).abs() < big;
            let row = flat && p.flat && (a.y - p.end.y).abs() < big * 0.5 && (gap > -big * 0.5 || left) && self.text.len() - (self.c.lines.last().unwrap().text.start as usize) < 60000;
            // 돌리거나 세로로 쓴 글은 글자마다 상자가 따로지만 글은 이어진다.
            let on = !row && !(flat && p.flat) && if down { (a - p.start).hypot() < big * 1.6 } else { (a - p.end).hypot() < big };
            let space = if blank || self.text.ends_with(char::is_whitespace) || left { false } else if row { gap > big * 0.2 } else { on && !down && (a - p.end).hypot() > big * 0.2 };
            if !row { self.end(match (on, space) { (true, true) => " ", (true, _) => "", _ => "\n" }) } else if space {
                let at = self.text.len() as u32 - self.c.lines.last().unwrap().text.start;
                self.c.glyphs.push(Glyph { id: GAP, at: at as u16, x: p.end.x as f32 });
                self.text.push(' ');
            }
        }
        let (n, g) = (self.text.len() as u32, self.c.glyphs.len() as u32);
        let [x, y, r, b] = [lo.0, lo.1, hi.0, hi.1].map(|n| n as f32);
        if self.pen.is_none() {
            self.c.lines.push(Line { x, y, w: r, h: b - y, base: 0.0, runs: self.c.runs.len() as u32..self.c.runs.len() as u32 + 1, text: n..n });
            self.c.runs.push(Run { font: FontId(0), size: size as f32, color: 0, drop: 0.0, emoji: false, glyphs: g..g });
        }
        let l = self.c.lines.last_mut().unwrap();
        // 줄을 맺을 때까지 `w`에는 오른쪽 끝을 둔다.
        let bottom = (l.y + l.h).max(b);
        l.y = l.y.min(y);
        (l.w, l.h) = (l.w.max(r), bottom - l.y);
        self.c.glyphs.push(Glyph { id: GAP, at: (n - l.text.start) as u16, x });
        self.text += s;
        self.pen = Some(Pen { start: a, end: e, size, flat });
    }
}

impl Device<'_> for Reader {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        use hayro::hayro_interpret::font::Glyph::*;
        for g in run.glyphs() {
            let s = match (g.as_unicode(), &**g) {
                (Some(BfString::Char(c)), _) => c.to_string(),
                (Some(BfString::String(s)), _) => s,
                // 옛 LaTeX 문서는 글자 이름을 적지 않지만 번호가 곧 글자다.
                (None, Type3(g)) => char::from_u32(g.char_code()).filter(|c| *c <= 'ÿ').map(String::from).unwrap_or_default(),
                (None, _) => continue,
            };
            let s: String = s.chars().filter(|c| !c.is_control()).collect();
            if s.is_empty() { continue }
            let adv = match &**g { Outline(g) => g.advance_width(), Type3(g) => g.advance_width() }.unwrap_or(500.0);
            self.put(&s, props.transform * g.transform(), adv as f64, run.writing_mode() == WritingMode::Vertical);
        }
    }
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, i: Image<'_, '_>, _: ImageDrawProps<'_>) {
        let (w, h, d) = match &i { Image::Stencil(i) => (i.width(), i.height(), i.stream().dict()), Image::Raster(i) => (i.width(), i.height(), i.stream().dict()) };
        // 압축에 적힌 폭은 그림의 폭과 따로 믿는다.
        let wide = [&b"DecodeParms"[..], b"DP"].iter().flat_map(|k| d.get::<Dict>(*k).into_iter().chain(d.get::<Array>(*k).into_iter().flat_map(|a| a.filter_iter::<Dict>().collect::<Vec<_>>()))).filter_map(|d| d.get::<usize>(&b"Columns"[..])).fold(w as usize, usize::max);
        // A0를 600dpi로 뜬 것까지는 연다.
        self.huge |= wide as u64 * h as u64 > 600_000_000;
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_become_lines() {
        let mut r = Reader::new([600.0, 800.0]);
        // 크기 10의 글자를 폭 5로 놓는다. `_`는 찍힌 띄어쓰기, `turn`은 1/4바퀴 돌릴지
        let mut say = |s: &str, x: f64, y: f64, turn: bool| for (i, c) in s.chars().enumerate() {
            let m = if turn { Affine::translate((x, y - i as f64 * 5.0)) * Affine::rotate(-std::f64::consts::FRAC_PI_2) } else { Affine::translate((x + i as f64 * 5.0, y)) };
            if c != ' ' { r.put(&c.to_string().replace('_', " "), m * Affine::scale_non_uniform(0.01, -0.01), 500.0, false) }
        };
        say("ab cd", 50.0, 100.0, false);
        say("ab cd", 50.3, 100.0, false);
        say("ef", 50.0, 112.0, false);
        // 띄어쓰기를 먼저 찍은 줄
        say("  _", 50.0, 124.0, false);
        say("gh ij", 50.0, 124.0, false);
        say("up", 300.0, 400.0, true);
        say("out", -900.0, 100.0, false);
        r.end("\n");
        assert_eq!(r.text, "ab cd\nef\ngh ij\nup\n");
        assert_eq!(r.c.lines.iter().map(|l| (l.x.round(), l.w.round())).collect::<Vec<_>>(), [(50.0, 25.0), (50.0, 10.0), (50.0, 25.0), (291.0, 11.0), (291.0, 11.0)]);
        assert_eq!(r.c.glyphs[..5].iter().map(|g| (g.at, g.x.round())).collect::<Vec<_>>(), [(0, 0.0), (1, 5.0), (2, 10.0), (3, 15.0), (4, 20.0)]);
    }

    #[test]
    fn opens_a_pdf() {
        let m = Maker::new(Arc::new(TextSystem::new(crate::grid::test_text())));
        let Ok(crate::view::Opened::Pages(d)) = crate::view::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/보고서.pdf"), m) else { panic!() };
        let pdf = d.pdf.clone().unwrap();
        let mut w = Words::default();
        for (i, p) in d.pages.iter().enumerate() { w.read(&pdf, i, [p.w, p.h]) }
        let d = w.onto(&d);
        assert_eq!((d.pages.len(), d.find("하반기 운영 보고서").len()), (5, 1));
        // 찾은 글이 그려진 자리에 있다: 그 줄에는 잉크가 있고 종이 구석에는 없다.
        let (y, h) = d.spot(d.find("하반기 운영 보고서")[0].0).unwrap();
        let ink = |at: [f32; 4]| paint(&pdf, &[], 0, at, [200, 40], Default::default()).unwrap().as_bytes(0).unwrap().iter().any(|b| *b < 128);
        assert!(ink([100.0, y - d.pages[0].y, 300.0, h]) && !ink([0.0, 0.0, 60.0, 20.0]));
    }

    #[test]
    fn reads_the_outline_and_links() {
        // 차례의 두 번째 항목은 이름으로, 링크 하나는 쪽으로 가리킨다. 마지막 항목은 처음으로 돌아가는 고리다.
        let objs = [
            "<</Type/Catalog/Pages 2 0 R/Outlines 5 0 R/Names<</Dests<</Names[(two)[4 0 R/XYZ 0 700 0]]>>>>>>",
            "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Annots[<</Subtype/Link/Rect[60 720 120 740]/Dest[4 0 R/FitH 400]>><</Subtype/Link/Rect[60 600 120 620]/A<</S/URI/URI(https://a.b/c)>>>><</Subtype/Text/Rect[0 0 9 9]>>]>>",
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]>>",
            "<</Type/Outlines/First 6 0 R/Last 7 0 R>>",
            "<</Title(One)/Parent 5 0 R/Dest[3 0 R/Fit]/Next 7 0 R>>",
            "<</Title<FEFFB458>/Parent 5 0 R/A<</S/GoTo/D(two)>>/First 6 0 R/Next 6 0 R>>",
        ];
        let (mut f, mut at) = (String::from("%PDF-1.7\n"), vec![]);
        for (i, o) in objs.iter().enumerate() { at.push(f.len()); f += &format!("{} 0 obj\n{o}\nendobj\n", i + 1) }
        let x = f.len();
        f += &format!("xref\n0 8\n0000000000 65535 f \n{}trailer\n<</Size 8/Root 1 0 R>>\nstartxref\n{x}\n%%EOF", at.iter().map(|n| format!("{n:010} 00000 n \n")).collect::<String>());
        let d = open(Arc::new(f.into_bytes()), None).unwrap();
        assert_eq!(d.heads.iter().map(|h| (h.text.as_str(), h.level, h.page, h.y.round())).collect::<Vec<_>>(), [("One", 0, 0, 0.0), ("둘", 0, 1, 133.0)]);
        let (mut w, pdf) = (Words::default(), d.pdf.clone().unwrap());
        for i in 0..2 { w.read(&pdf, i, [800.0, 1066.7]) }
        let d = w.onto(&d);
        assert_eq!((d.areas.len(), &d.areas[0].2, &d.areas[1].2, d.areas[0].1.map(f32::round)), (2, &Goal::At(1, 400.0 * PT), &Goal::Url("https://a.b/c".into()), [80.0, 80.0, 160.0, 107.0]));
        assert_eq!((d.heads.len(), d.pages[1].y > 1000.0), (2, true));
    }

    #[test]
    fn broken_files_say_so() {
        assert!(open(Arc::new(b"%PDF-1.7 nothing".to_vec()), None).is_err_and(|e| e.contains("손상")));
    }
}
