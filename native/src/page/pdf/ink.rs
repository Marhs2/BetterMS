//! PDF의 메모와 표시(주석): 읽고, 모양이 적혀 있지 않은 것을 그리고, 더하고 고칠 객체를 만든다.

use super::*;
use hayro::hayro_syntax::object::{ObjRef, Stream};
use hayro::hayro_syntax::page::Page as Leaf;
use hayro::kurbo::{PathEl, Shape};
use hayro::vello_cpu::peniko::{BlendMode as Blend, Color, Compose, Mix};
use serde_json::{json, Value};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { /** 형광펜 */ Light, Under, Strike, /** 종이에 붙인 메모 */ Note, /** 종이에 바로 적은 글 */ Text, Other }

/// 쓴 이, 때, 글
pub type Word = (String, Option<String>, String);

#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub page: usize,
    pub kind: Kind,
    /// 쪽 안의 [왼쪽, 위, 오른쪽, 아래]와 그 안에서 칠한 자리들
    pub at: [f32; 4],
    pub quads: Vec<[f32; 4]>,
    pub color: Option<[u8; 3]>,
    pub said: Word,
    pub replies: Vec<Word>,
    /// 고치거나 지우지 못하게 잠갔다.
    pub held: bool,
    /// 모양이 적혀 있지 않아 우리가 그린다.
    bare: bool,
    /// 쪽의 몇 번째 주석인지와 객체의 번호
    seat: usize,
    id: Option<ObjectIdentifier>,
}

/// 할 일. 자리는 쪽 안의 것이다.
#[derive(Clone)]
pub enum Do { Add { kind: Kind, color: [u8; 3], quads: Vec<(usize, Vec<[f32; 4]>)>, text: String }, Say(usize, String), Dye(usize, [u8; 3]), Drop(usize) }

const NAMES: [(&str, Kind); 14] = [
    ("Highlight", Kind::Light), ("Underline", Kind::Under), ("Squiggly", Kind::Under), ("StrikeOut", Kind::Strike), ("Text", Kind::Note), ("FreeText", Kind::Text),
    ("Square", Kind::Other), ("Circle", Kind::Other), ("Line", Kind::Other), ("Polygon", Kind::Other), ("PolyLine", Kind::Other), ("Ink", Kind::Other), ("Stamp", Kind::Other), ("Caret", Kind::Other),
];
/// 메모 그림의 한 변(px)
pub const ICON: f32 = 26.0;

fn text(d: &Dict, k: &str) -> String { d.get::<Object>(k).and_then(|o| o.into_string()).map(|s| told(s.as_bytes()).trim().chars().take(20_000).collect()).unwrap_or_default() }
fn name(d: &Dict, k: &str) -> String { d.get::<Object>(k).and_then(|o| o.into_name()).map(|n| n.as_str().to_string()).unwrap_or_default() }
fn nums(d: &Dict, k: &str) -> Vec<f64> { d.get::<Array>(k).map(|a| a.iter::<Number>().take(MANY).map(|n| n.as_f64()).collect()).unwrap_or_default() }
/// `D:20260304102000+09'00'` → `2026-03-04T10:20:00`
fn when(s: &str) -> Option<String> {
    let n: String = s.trim_start_matches("D:").chars().take_while(char::is_ascii_digit).chain("0".repeat(14).chars()).take(14).collect();
    if s.trim_start_matches("D:").len() < 8 { return None }
    Some(format!("{}-{}-{}T{}:{}:{}", &n[..4], &n[4..6], &n[6..8], &n[8..10], &n[10..12], &n[12..]))
}
fn place1(p: &Leaf) -> Affine { place(p, 0.0, 0.0, [1.0; 2]) }
fn hull(l: &[[f32; 4]]) -> [f32; 4] { l.iter().copied().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap_or_default() }

/// 쪽에 붙은 주석들: 차례, 객체의 번호, 내용
fn list<'a>(p: &'a Leaf<'a>) -> Vec<(usize, Option<ObjectIdentifier>, Dict<'a>)> {
    let Some(l) = p.raw().get::<Array>("Annots") else { return vec![] };
    l.raw_iter().take(MANY).enumerate().filter_map(|(i, o)| match o {
        MaybeRef::Ref(r) => Some((i, Some(r.into()), p.xref().get::<Dict>(r.into())?)),
        MaybeRef::NotRef(o) => Some((i, None, o.into_dict()?)),
    }).collect()
}

pub fn read(pdf: &Pdf) -> Vec<Mark> {
    (0..pdf.pages().len()).flat_map(|i| catch_unwind(AssertUnwindSafe(|| marks(&pdf.pages()[i], i))).unwrap_or_default()).collect()
}
fn marks(p: &Leaf, page: usize) -> Vec<Mark> {
    let (l, m) = (list(p), place1(p));
    let up = |d: &Dict| d.get_ref("IRT").map(ObjectIdentifier::from).filter(|r| l.iter().any(|k| k.1 == Some(*r)));
    let word = |d: &Dict| (text(d, "T"), when(&text(d, "M")).or_else(|| when(&text(d, "CreationDate"))), text(d, "Contents"));
    let mut out: Vec<Mark> = l.iter().filter_map(|(seat, id, d)| {
        let flags = d.get::<Number>("F").map_or(0, |n| n.as_i64());
        let sub = name(d, "Subtype");
        let kind = NAMES.iter().find(|k| k.0 == sub)?.1;
        if flags & 0x22 != 0 || up(d).is_some() { return None }
        let bbox = |l: &[f64]| { let r = l.chunks_exact(2).map(|c| m * Point::new(c[0], c[1])).fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |r, p| [r[0].min(p.x), r[1].min(p.y), r[2].max(p.x), r[3].max(p.y)]); r.iter().all(|n| n.is_finite()).then(|| r.map(|n| n as f32)) };
        let at = bbox(nums(d, "Rect").get(..4)?)?;
        let quads: Vec<_> = if matches!(kind, Kind::Light | Kind::Under | Kind::Strike) { nums(d, "QuadPoints").chunks_exact(8).filter_map(bbox).collect() } else { vec![] };
        let quads = if quads.is_empty() { vec![at] } else { quads };
        let byte = |n: f64| (n.clamp(0.0, 1.0) * 255.0).round() as u8;
        let color = match nums(d, "C")[..] { [g] => Some([byte(g); 3]), [r, g, b] => Some([r, g, b].map(byte)), [c, m, y, k] => Some([c, m, y].map(|n| byte((1.0 - n) * (1.0 - k)))), _ => None };
        let bare = d.get::<Dict>("AP").is_none_or(|a| a.get::<Stream>("N").is_none() && a.get::<Dict>("N").is_none());
        Some(Mark { page, kind, at: hull(&quads.iter().copied().chain([at]).collect::<Vec<_>>()), quads, color, said: word(d), replies: vec![], held: flags & 0x280 != 0, bare, seat: *seat, id: *id })
    }).collect();
    for (_, _, d) in &l {
        // 해결됨 같은 상태도 답글로 적혀 있다.
        let (Some(mut to), true) = (up(d), d.get::<Object>("StateModel").is_none()) else { continue };
        for _ in 0..50 { match l.iter().find(|k| k.1 == Some(to)).and_then(|k| up(&k.2)) { Some(n) => to = n, None => break } }
        let w = word(d);
        if let Some(m) = out.iter_mut().find(|m| m.id == Some(to)).filter(|_| !w.2.is_empty()) { m.replies.push(w) }
    }
    // 도형은 적은 말이 있을 때만 메모로 친다.
    out.retain(|m| m.kind != Kind::Other || !m.said.2.is_empty() || !m.replies.is_empty());
    out
}

/// 서명한 문서인지. 서명 칸만 있고 비었으면 아니다.
pub fn signed(pdf: &Pdf) -> bool {
    let Some(root) = pdf.xref().get::<Dict>(pdf.xref().root_id()) else { return false };
    if root.contains_key("Perms") { return true }
    let mut left: Vec<Dict> = root.get::<Dict>("AcroForm").and_then(|f| f.get::<Array>("Fields")).map(|a| a.iter::<Object>().take(MANY).filter_map(|o| o.into_dict()).collect()).unwrap_or_default();
    let mut n = 0;
    while let Some(f) = left.pop().filter(|_| n < MANY) {
        n += 1;
        if name(&f, "FT") == "Sig" && f.get::<Dict>("V").is_some() { return true }
        if let Some(k) = f.get::<Array>("Kids") { left.extend(k.iter::<Object>().take(MANY - n).filter_map(|o| o.into_dict())) }
    }
    false
}

// ── 그리기 ──

/// 표시의 모양: 쪽 안의 자리에 놓은 [칠할 길, 색]
fn shape(kind: Kind, at: [f32; 4], quads: &[[f32; 4]], color: [u8; 3]) -> Vec<(BezPath, [u8; 3])> {
    let area = |x: f32, y: f32, r: f32, b: f32| Area::new(x as f64, y as f64, r as f64, b as f64);
    let bars = |up: f32, wide: f32| quads.iter().flat_map(|[x, y, r, b]| { let (h, y) = (b - y, b - (b - y) * up); area(*x, y - h * wide / 2.0, *r, y + h * wide / 2.0).to_path(0.1) }).collect::<BezPath>();
    match kind {
        Kind::Light => vec![(quads.iter().flat_map(|q| area(q[0], q[1], q[2], q[3]).to_path(0.1)).collect(), color)],
        Kind::Under => vec![(bars(0.1, 0.06), color)],
        Kind::Strike => vec![(bars(0.44, 0.06), color)],
        Kind::Note => {
            let (k, dark) = (((at[2] - at[0]).min(at[3] - at[1]) / 20.0) as f64, color.map(|c| (c as f32 * 0.45) as u8));
            let to = Affine::translate((at[0] as f64, at[1] as f64)) * Affine::scale(k);
            ["M1 2h18v13h-9l-4.5 4v-4H1z", "M2.2 3.2h15.6v10.6H9.5l-2.8 2.5v-2.5H2.2z", "M4.8 5.9h10.4v1.3H4.8zM4.8 9.3h7.6v1.3H4.8z"].iter().zip([dark, color, dark]).filter_map(|(d, c)| Some((to * BezPath::from_svg(d).ok()?, c))).collect()
        }
        Kind::Text => vec![([[at[0], at[1], at[2], at[1] + 1.0], [at[0], at[3] - 1.0, at[2], at[3]], [at[0], at[1], at[0] + 1.0, at[3]], [at[2] - 1.0, at[1], at[2], at[3]]].iter().flat_map(|q| area(q[0], q[1], q[2], q[3]).to_path(0.1)).collect(), color)],
        Kind::Other => vec![],
    }
}
/// 보일 색. 종이에 적은 글에 적힌 색은 바탕의 것이다.
pub fn dye(m: &Mark) -> [u8; 3] { m.color.filter(|_| m.kind != Kind::Text).unwrap_or(match m.kind { Kind::Light | Kind::Note => [255, 224, 74], Kind::Text => [120, 120, 120], _ => [217, 48, 37] }) }

/// 모양이 적혀 있지 않은 것을 그린다. 다른 프로그램들도 저마다 그려 준다.
pub fn draw(c: &mut RenderContext, marks: &[Mark], page: usize, to: Affine) {
    for m in marks.iter().filter(|m| m.page == page && m.bare) {
        c.set_transform(to);
        c.set_blend_mode(Blend::new(if m.kind == Kind::Light { Mix::Multiply } else { Mix::Normal }, Compose::SrcOver));
        for (p, [r, g, b]) in shape(m.kind, m.at, &m.quads, dye(m)) { c.set_paint(Color::from_rgb8(r, g, b)); c.fill_path(&p) }
    }
}

// ── 적기 ──

const ODD: &str = "이 PDF의 구조를 다 알 수 없어 고치지 않았습니다";

/// 흐름만 빼고 PDF의 것을 그대로 옮겨 적는다. 글은 늘 16진수로 적어 엔진이 잠글 수 있게 한다.
fn put(o: &Object, s: &mut String) -> Option<()> {
    match o {
        Object::Null(_) => *s += "null",
        Object::Boolean(b) => { let _ = write!(s, "{b}"); }
        Object::Number(n) => { let _ = if n.as_f64().fract() == 0.0 && n.as_f64().abs() < 1e15 { write!(s, "{}", n.as_i64()) } else { write!(s, "{}", n.as_f64()) }; }
        Object::String(b) => *s += &hex(b.as_bytes()),
        Object::Name(n) => key(n, s),
        Object::Array(a) => { *s += "["; for i in a.raw_iter() { item(&i, s)?; *s += " " } *s += "]" }
        Object::Dict(d) => { *s += "<<"; for (k, v) in d.entries() { key(&k, s); *s += " "; item(&v, s)? } *s += ">>" }
        Object::Stream(_) => return None,
    }
    Some(())
}
fn item(m: &MaybeRef<Object>, s: &mut String) -> Option<()> { match m { MaybeRef::Ref(r) => { *s += &link((*r).into()); Some(()) } MaybeRef::NotRef(o) => put(o, s) } }
fn link(i: ObjectIdentifier) -> String { format!("{} {} R", i.obj_number, i.gen_number) }
fn key(n: &[u8], s: &mut String) { s.push('/'); for b in n { if b.is_ascii_alphanumeric() || b"-_.+*:$@!'\"&,;=?^`|~".contains(b) { s.push(*b as char) } else { let _ = write!(s, "#{b:02X}"); } } }
fn hex(b: &[u8]) -> String { b.iter().fold("<".into(), |mut s: String, b| { let _ = write!(s, "{b:02X}"); s }) + ">" }
/// 어느 말이든 적을 수 있는 UTF-16BE
fn wide(t: &str) -> String { hex(&[0xfe, 0xff].into_iter().chain(t.encode_utf16().flat_map(u16::to_be_bytes)).collect::<Vec<_>>()) }
fn row(l: impl IntoIterator<Item = f64>) -> String { l.into_iter().map(|n| format!("{}", (n * 1000.0).round() / 1000.0)).collect::<Vec<_>>().join(" ") }
fn now() -> String { let t = jiff::Zoned::now(); hex(format!("D:{}{}'", t.strftime("%Y%m%d%H%M%S"), t.strftime("%:z").to_string().replace(':', "'")).as_bytes()) }
fn tint(c: [u8; 3]) -> String { row(c.map(|c| c as f64 / 255.0)) }

/// 사전에서 몇 가지만 바꿔 옮겨 적는다. 값이 비면 뺀다.
fn alter(d: &Dict, new: &[(&str, String)]) -> Option<String> {
    let mut s = String::from("<<");
    for (k, v) in d.entries().filter(|e| !new.iter().any(|n| n.0.as_bytes() == &*e.0)) { key(&k, &mut s); s += " "; item(&v, &mut s)? }
    for (k, v) in new.iter().filter(|n| !n.1.is_empty()) { let _ = write!(s, "/{k} {v}"); }
    Some(s + ">>")
}

/// 엔진에 보낼 객체들
struct Pen<'a> { pdf: &'a Pdf, next: u32, objs: Vec<Value>, /** 쪽마다 새 주석 목록 */ lists: std::collections::BTreeMap<usize, Vec<String>> }

impl<'a> Pen<'a> {
    fn fresh(&mut self) -> ObjectIdentifier {
        // 꼬리에 적힌 개수가 틀린 파일이 있다.
        while self.pdf.xref().get::<Object>(ObjectIdentifier::new(self.next, 0)).is_some() { self.next += 1 }
        self.next += 1;
        ObjectIdentifier::new(self.next - 1, 0)
    }
    fn set(&mut self, id: ObjectIdentifier, body: String, flow: Option<String>) { self.objs.push(json!([id.obj_number, id.gen_number, body, flow])) }
    fn cut(&mut self, id: ObjectIdentifier) { self.objs.push(json!([id.obj_number, id.gen_number, null])) }
    fn list(&mut self, page: usize) -> Option<&mut Vec<String>> {
        if !self.lists.contains_key(&page) {
            let l = self.pdf.pages()[page].raw().get::<Array>("Annots").map_or(Some(vec![]), |a| a.raw_iter().map(|i| { let mut s = String::new(); item(&i, &mut s).map(|_| s) }).collect())?;
            self.lists.insert(page, l);
        }
        self.lists.get_mut(&page)
    }
    /// 모양을 적고 그 번호를 준다. `see`는 비치는 정도다.
    fn face(&mut self, page: usize, kind: Kind, at: [f32; 4], quads: &[[f32; 4]], color: [u8; 3], see: f64) -> ObjectIdentifier {
        let back = place1(&self.pdf.pages()[page]).inverse();
        let mut s = String::from("/G gs\n");
        for (p, c) in shape(kind, at, quads, color) {
            s += &format!("{} rg\n", tint(c));
            let mut last = Point::ZERO;
            for e in (back * p).elements() {
                let f = last;
                let mut say = |l: &[Point], k: &str| { last = l[l.len() - 1]; s += &format!("{} {k}\n", row(l.iter().flat_map(|p| [p.x, p.y]))) };
                match *e { PathEl::MoveTo(p) => say(&[p], "m"), PathEl::LineTo(p) => say(&[p], "l"), PathEl::CurveTo(a, b, c) => say(&[a, b, c], "c"), PathEl::QuadTo(a, b) => say(&[f + (a - f) * (2.0 / 3.0), b + (a - b) * (2.0 / 3.0), b], "c"), PathEl::ClosePath => s += "h\n" }
            }
            s += "f\n";
        }
        let id = self.fresh();
        let mix = if kind == Kind::Light { "/BM/Multiply" } else { "" };
        self.set(id, format!("<</Type/XObject/Subtype/Form/BBox[{}]/Resources<</ExtGState<</G<</Type/ExtGState{mix}/ca {}>>>>>>>>", self.rect(page, at), row([see])), Some(s));
        id
    }
    fn rect(&self, page: usize, [x, y, r, b]: [f32; 4]) -> String { let a = place1(&self.pdf.pages()[page]).inverse().transform_rect_bbox(Area::new(x as f64, y as f64, r as f64, b as f64)); row([a.x0, a.y0, a.x1, a.y1]) }
    fn add(&mut self, page: usize, kind: Kind, color: [u8; 3], quads: &[[f32; 4]], text: &str) -> Option<()> {
        let (home, at) = (self.pdf.pages()[page].raw().obj_id()?, hull(quads));
        let back = place1(&self.pdf.pages()[page]).inverse();
        let face = self.face(page, kind, at, quads, color, 1.0);
        let sub = NAMES.iter().find(|k| k.1 == kind)?.0;
        let own = if kind == Kind::Note { "/Name/Note".into() } else {
            // 왼쪽 위, 오른쪽 위, 왼쪽 아래, 오른쪽 아래. 규격과 다르지만 모두 이렇게 적는다.
            format!("/QuadPoints[{}]", row(quads.iter().flat_map(|[x, y, r, b]| [(x, y), (r, y), (x, b), (r, b)]).map(|(x, y)| back * Point::new(*x as f64, *y as f64)).flat_map(|p| [p.x, p.y])))
        };
        let said = if text.is_empty() { String::new() } else { format!("/Contents{}", wide(text)) };
        let id = self.fresh();
        self.set(id, format!("<</Type/Annot/Subtype/{sub}/P {}/Rect[{}]{own}/C[{}]/F 4/M{}{said}/AP<</N {}>>>>", link(home), self.rect(page, at), tint(color), now(), link(face)), None);
        self.list(page)?.push(link(id));
        Some(())
    }
    /// 주석 하나를 고친다. 목록 안에 바로 적힌 것은 따로 떼어 적는다.
    fn change(&mut self, m: &Mark, new: &[(&str, String)]) -> Option<()> {
        let pdf = self.pdf;
        let l = list(&pdf.pages()[m.page]);
        let body = alter(&l.iter().find(|k| k.0 == m.seat)?.2, new)?;
        let id = m.id.unwrap_or_else(|| self.fresh());
        self.set(id, body, None);
        if m.id.is_none() { self.list(m.page)?[m.seat] = link(id) }
        Some(())
    }
    /// 답글과 딸린 창까지 뺀다.
    fn drop(&mut self, m: &Mark) -> Option<()> {
        let pdf = self.pdf;
        let l = list(&pdf.pages()[m.page]);
        let mut out = vec![m.seat];
        let mut n = 0;
        while let Some(at) = out.get(n).copied() {
            n += 1;
            let Some((_, id, d)) = l.iter().find(|k| k.0 == at) else { continue };
            let pop = d.get_ref("Popup").map(ObjectIdentifier::from);
            for (i, k, e) in &l {
                let up = |n: &str| id.is_some() && e.get_ref(n).map(ObjectIdentifier::from) == *id;
                if !out.contains(i) && (up("IRT") || up("Parent") && name(e, "Subtype") == "Popup" || k.is_some() && *k == pop) { out.push(*i) }
            }
            for i in id.iter().copied().chain(pop).chain(d.get::<Dict>("AP").and_then(|a| a.get_ref("N")).map(ObjRef::into)) { self.cut(i) }
        }
        let mut i = 0;
        self.list(m.page)?.retain(|_| { i += 1; !out.contains(&(i - 1)) });
        Some(())
    }
    fn end(mut self) -> Option<Vec<Value>> {
        for (page, l) in std::mem::take(&mut self.lists) {
            let (raw, l) = (self.pdf.pages()[page].raw(), format!("[{}]", l.join(" ")));
            match raw.get_ref("Annots").filter(|_| raw.get::<Array>("Annots").is_some()) {
                Some(r) => self.set(r.into(), l, None),
                None => { let (id, body) = (raw.obj_id()?, alter(raw, &[("Annots", l)])?); self.set(id, body, None) }
            }
        }
        Some(self.objs)
    }
}

/// `what`을 하면 바뀔 객체들. `next`부터는 쓰지 않은 번호다.
pub fn change(pdf: &Pdf, marks: &[Mark], next: u32, what: &Do) -> Result<Vec<Value>, String> {
    let mut p = Pen { pdf, next, objs: vec![], lists: Default::default() };
    let find = |i: &usize| marks.get(*i).ok_or(ODD).and_then(|m| if m.held { Err("고치지 못하게 잠근 메모입니다") } else { Ok(m) });
    match what {
        Do::Add { kind, color, quads, text } => quads.iter().enumerate().try_for_each(|(i, (page, q))| p.add(*page, *kind, *color, q, if i == 0 { text } else { "" })),
        // 꾸민 글이 따로 적혀 있으면 다른 프로그램은 그것을 보인다.
        Do::Say(i, t) => p.change(find(i)?, &[("Contents", if t.is_empty() { String::new() } else { wide(t) }), ("RC", String::new()), ("M", now())]),
        Do::Dye(i, c) => {
            let m = find(i)?;
            let l = list(&pdf.pages()[m.page]);
            let Some((_, _, d)) = l.iter().find(|k| k.0 == m.seat) else { return Err(ODD.into()) };
            let see = d.get::<Number>("CA").map_or(1.0, |n| n.as_f64().clamp(0.0, 1.0));
            if let Some(old) = d.get::<Dict>("AP").and_then(|a| a.get_ref("N")) { p.cut(old.into()) }
            let face = p.face(m.page, m.kind, m.at, &m.quads, *c, see);
            p.change(m, &[("C", format!("[{}]", tint(*c))), ("AP", format!("<</N {}>>", link(face))), ("M", now())])
        }
        Do::Drop(i) => p.drop(find(i)?),
    }.and_then(|_| p.end()).ok_or(ODD.into())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::prefs::Tone;

    /// 객체들로 PDF를 만든다. 첫째가 문서의 뿌리다. `tail`은 꼬리에 더 적을 것이다.
    pub fn build(objs: &[&str], tail: &str) -> Vec<u8> {
        let (mut f, mut at) = (String::from("%PDF-1.7\n"), vec![]);
        for (i, o) in objs.iter().enumerate() { at.push(f.len()); f += &format!("{} 0 obj\n{o}\nendobj\n", i + 1) }
        let (x, n) = (f.len(), objs.len() + 1);
        f += &format!("xref\n0 {n}\n0000000000 65535 f \n{}trailer\n<</Size {n}/Root 1 0 R{tail}>>\nstartxref\n{x}\n%%EOF\n", at.iter().map(|a| format!("{a:010} 00000 n \n")).collect::<String>());
        f.into_bytes()
    }
    const NOTED: [&str; 12] = [
        "<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Annots 4 0 R>>",
        "[5 0 R 6 0 R 7 0 R 8 0 R 9 0 R 10 0 R 11 0 R <</Type/Annot/Subtype/Underline/Rect[30 200 90 220]/Contents(plain)>> 12 0 R]",
        "<</Type/Annot/Subtype/Highlight/Rect[30 300 150 320]/QuadPoints[30 320 150 320 30 300 150 300]/C[1 1 0]/T(Lee)/M(D:20260304102000+09'00')/Contents<FEFFAC00B098>/Popup 6 0 R/Odd#20Name[(a\\)b)<</X 1.50>>]>>",
        "<</Type/Annot/Subtype/Popup/Rect[0 0 9 9]/Parent 5 0 R>>",
        "<</Type/Annot/Subtype/Text/Rect[0 0 20 20]/IRT 5 0 R/Contents(yes)/T(Kim)>>",
        "<</Type/Annot/Subtype/Text/Rect[0 0 20 20]/IRT 5 0 R/StateModel(Review)/State(Accepted)/Contents(set)>>",
        "<</Type/Annot/Subtype/Text/Rect[200 350 220 370]/Contents(one\\rtwo)/F 128>>",
        "<</Type/Annot/Subtype/Text/Rect[200 50 220 70]/Contents(unseen)/F 2>>",
        "<</Type/Annot/Subtype/Square/Rect[200 50 220 70]>>",
        "<</Type/Annot/Subtype/FreeText/Rect[30 100 200 140]/Contents(typed)>>",
    ];
    fn doc(f: Vec<u8>) -> Doc { open(Arc::new(f), None).unwrap() }
    /// 엔진처럼 파일 뒤에 덧붙인 것을 다시 읽는다.
    fn done(d: &Doc, f: &[u8], what: Do) -> Doc {
        let p = std::env::temp_dir().join(format!("betterms-ink-{}-{:?}.pdf", std::process::id(), std::thread::current().id()));
        std::fs::write(&p, f).unwrap();
        let ask = |path: &str, v: Value| crate::sheet::ask(path, v).map(|b| serde_json::from_slice::<Value>(&b).unwrap());
        let id = ask("/api/open", json!({ "path": p, "seats": true })).unwrap()["id"].as_u64().unwrap();
        std::fs::remove_file(p).unwrap();
        let objs = change(d.pdf.as_ref().unwrap(), &d.marks, betterms::pdf(id).unwrap().1, &what).unwrap();
        ask("/api/edit", json!({ "id": id, "objs": objs })).unwrap();
        let b = betterms::pdf(id).unwrap().0;
        assert!(b.starts_with(f));
        ask("/api/close", json!({ "id": id })).unwrap();
        again(d, b, None).unwrap()
    }
    /// 쪽 안의 한 점의 색 [r, g, b]
    fn dot(d: &Doc, [x, y]: [f32; 2]) -> [u8; 3] {
        let i = paint(d.pdf.as_ref().unwrap(), &d.marks, 0, [x, y, 1.0, 1.0], [1, 1], Tone::White).unwrap();
        let b = i.as_bytes(0).unwrap();
        [b[2], b[1], b[0]]
    }

    #[test]
    fn notes_by_others_are_read_and_drawn() {
        let d = doc(build(&NOTED, ""));
        let l: Vec<_> = d.marks.iter().map(|m| (m.kind, m.said.2.as_str(), m.replies.len(), m.held)).collect();
        assert_eq!(l, [(Kind::Light, "가나", 1, false), (Kind::Note, "one\ntwo", 0, true), (Kind::Under, "plain", 0, false), (Kind::Text, "typed", 0, false)]);
        assert_eq!((d.marks[0].said.0.as_str(), d.marks[0].said.1.as_deref(), d.marks[0].replies[0].2.as_str()), ("Lee", Some("2026-03-04T10:20:00"), "yes"));
        assert_eq!(d.marks[0].at.map(f32::round), [40.0, 107.0, 200.0, 133.0]);
        // 모양이 적혀 있지 않아도 보인다.
        assert_eq!([dot(&d, [100.0, 120.0]), dot(&d, [100.0, 60.0])], [[255, 255, 0], [255; 3]]);
        assert_ne!(dot(&d, [280.0, 44.0]), [255; 3]);
    }

    #[test]
    fn what_we_do_not_know_stays() {
        let f = build(&NOTED, "");
        let d = doc(f.clone());
        let n = done(&d, &f, Do::Say(0, "새 글\n둘째".into()));
        assert_eq!((n.marks[0].said.2.as_str(), n.marks[0].said.0.as_str(), n.marks[0].replies.len()), ("새 글\n둘째", "Lee", 1));
        let raw = n.pdf.as_ref().unwrap().xref().get::<Dict>(ObjectIdentifier::new(5, 0)).unwrap();
        let odd: Vec<Object> = raw.get::<Array>("Odd Name").unwrap().iter::<Object>().collect();
        assert_eq!(odd[0].clone().into_string().unwrap().as_bytes(), b"a)b");
        assert_eq!(odd[1].clone().into_dict().unwrap().get::<Number>("X").unwrap().as_f64(), 1.5);
        // 목록 안에 바로 적힌 것도 고친다.
        let n = done(&d, &f, Do::Say(2, "밑줄 말".into()));
        assert_eq!(n.marks.iter().map(|m| m.said.2.as_str()).collect::<Vec<_>>(), ["가나", "one\ntwo", "밑줄 말", "typed"]);
        // 지우면 딸린 창과 답글도 빠진다.
        let n = done(&d, &f, Do::Drop(0));
        assert_eq!((n.marks.len(), n.pdf.as_ref().unwrap().pages()[0].raw().get::<Array>("Annots").unwrap().raw_iter().count()), (3, 5));
        let c = done(&d, &f, Do::Dye(0, [0, 0, 255]));
        assert_eq!((c.marks[0].color, c.marks[0].bare, dot(&c, [100.0, 120.0])), (Some([0, 0, 255]), false, [0, 0, 255]));
        assert!(change(d.pdf.as_ref().unwrap(), &d.marks, 13, &Do::Drop(1)).unwrap_err().contains("잠근"));
    }

    #[test]
    fn new_marks_land_where_they_were_put() {
        // 돌리고 잘라 둔 쪽에서도 본 자리에 놓인다.
        for turn in [0, 90, 180, 270] {
            let page = format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/CropBox[20 10 280 390]/Rotate {turn}>>");
            let f = build(&[NOTED[0], NOTED[1], &page], "");
            let mut d = doc(f.clone());
            let (at, note) = ([50.0, 60.0, 150.0, 80.0], [200.0, 100.0, 200.0 + ICON, 100.0 + ICON]);
            for (kind, q, text) in [(Kind::Light, at, "말"), (Kind::Note, note, "한글 메모")] { d = done(&d, &f, Do::Add { kind, color: [255, 235, 59], quads: vec![(0, vec![q])], text: text.into() });
                let m = d.marks.last().unwrap();
                assert_eq!((m.kind, m.said.2.as_str(), m.bare), (kind, text, false), "{turn}");
                assert!(m.at.iter().zip(q).all(|(a, b)| (a - b).abs() < 0.05), "{turn} {:?}", m.at);
                let [r, g, b] = dot(&d, if kind == Kind::Light { [100.0, 70.0] } else { [note[0] + 10.0, note[1] + 10.0] });
                assert!(r > 230 && g > 210 && b < 90, "{turn} {kind:?} {r} {g} {b}");
                assert_eq!(dot(&d, [100.0, 90.0]), [255; 3], "{turn}");
                if kind == Kind::Light { d = doc(f.clone()) }
            }
        }
    }

    #[test]
    fn only_filled_signatures_count() {
        let with = |v: &str| doc(build(&["<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[4 0 R]>>>>", NOTED[1], "<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]>>", &format!("<</FT/Sig/T(a){v}>>")], "")).signed;
        assert_eq!([with("/V<</Type/Sig/Contents<00>>>"), with("")], [true, false]);
    }
}
