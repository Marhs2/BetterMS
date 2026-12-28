//! 옛 Office가 함께 쓰던 그림 형식(OfficeArt): 도형의 모양, 칠, 선과 담긴 그림을 새 형식의 DrawingML로 바꾼다.

use super::*;
use std::collections::HashMap;

/// 번호 차례의 도형 이름. 글자 도형(24~31, 136~175)은 네모에 글을 담는다.
const SHAPES: &str = "rect rect roundRect ellipse diamond triangle rtTriangle parallelogram trapezoid hexagon octagon plus star5 rightArrow rightArrow homePlate cube wedgeRoundRectCallout star16 arc line plaque can donut \
    rect rect rect rect rect rect rect rect straightConnector1 bentConnector2 bentConnector3 bentConnector4 bentConnector5 curvedConnector2 curvedConnector3 curvedConnector4 curvedConnector5 \
    callout1 callout2 callout3 accentCallout1 accentCallout2 accentCallout3 borderCallout1 borderCallout2 borderCallout3 accentBorderCallout1 accentBorderCallout2 accentBorderCallout3 \
    ribbon ribbon2 chevron pentagon noSmoking star8 star16 star32 wedgeRectCallout wedgeRoundRectCallout wedgeEllipseCallout wave foldedCorner leftArrow downArrow upArrow leftRightArrow upDownArrow \
    irregularSeal1 irregularSeal2 lightningBolt heart rect quadArrow leftArrowCallout rightArrowCallout upArrowCallout downArrowCallout leftRightArrowCallout upDownArrowCallout quadArrowCallout bevel \
    leftBracket rightBracket leftBrace rightBrace leftUpArrow bentUpArrow bentArrow star24 stripedRightArrow notchedRightArrow blockArc smileyFace verticalScroll horizontalScroll circularArrow circularArrow uturnArrow \
    curvedRightArrow curvedLeftArrow curvedUpArrow curvedDownArrow cloudCallout ellipseRibbon ellipseRibbon2 flowChartProcess flowChartDecision flowChartInputOutput flowChartPredefinedProcess flowChartInternalStorage \
    flowChartDocument flowChartMultidocument flowChartTerminator flowChartPreparation flowChartManualInput flowChartManualOperation flowChartConnector flowChartPunchedCard flowChartPunchedTape flowChartSummingJunction \
    flowChartOr flowChartCollate flowChartSort flowChartExtract flowChartMerge flowChartOfflineStorage flowChartOnlineStorage flowChartMagneticTape flowChartMagneticDisk flowChartMagneticDrum flowChartDisplay flowChartDelay \
    rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect rect \
    flowChartAlternateProcess flowChartOffpageConnector borderCallout1 accentCallout1 borderCallout1 accentBorderCallout1 leftRightUpArrow sun moon bracketPair bracePair star4 doubleWave \
    actionButtonBlank actionButtonHome actionButtonHelp actionButtonInformation actionButtonForwardNext actionButtonBackPrevious actionButtonEnd actionButtonBeginning actionButtonReturn actionButtonDocument actionButtonSound actionButtonMovie rect rect";
/// 묶음 안의 묶음을 따라가는 최대 깊이
const DEEP: usize = 24;

pub type Box4 = [i64; 4];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ink { Rgb([u8; 3]), Scheme(&'static str) }

impl Ink {
    /// `more`: 색에 거는 것(`<a:alpha …/>`)
    pub fn xml(self, more: &str) -> String {
        match self { Ink::Rgb([r, g, b]) => format!("<a:srgbClr val=\"{r:02X}{g:02X}{b:02X}\">{more}</a:srgbClr>"), Ink::Scheme(n) => format!("<a:schemeClr val=\"{n}\">{more}</a:schemeClr>") }
    }
    pub fn fill(self) -> String { format!("<a:solidFill>{}</a:solidFill>", self.xml("")) }
}
/// 빨강이 맨 아래인 색
pub fn rgb(c: u32) -> Ink { Ink::Rgb([c as u8, (c >> 8) as u8, (c >> 16) as u8]) }

/// 도형을 담은 문서가 아는 것
pub trait Host {
    /// 문서의 색표에 있는 색. 색표를 가리키지 않는 색은 묻지 않는다.
    fn scheme(&self, i: u8) -> Ink;
    /// 그림의 관계 번호
    fn pic(&mut self, i: u32) -> Option<String>;
}

#[derive(Default)]
pub struct Shape<'a> {
    pub kind: u16,
    pub id: u32,
    pub flags: u32,
    props: HashMap<u16, (u32, &'a [u8])>,
    /// 묶음이면 안쪽 자리의 기준
    pub group: Option<Box4>,
    pub kids: Vec<Shape<'a>>,
    /// 묶음 안에서의 자리
    pub child: Option<Box4>,
    pub anchor: &'a [u8],
    pub data: Option<&'a [u8]>,
    pub text: Option<&'a [u8]>,
}

fn four(b: &[u8]) -> Box4 { let v = |i| i32_at(b, i) as i64; [v(0), v(4), v(8) - v(0), v(12) - v(4)] }

/// 그림 한 장(DgContainer)의 바탕과 도형들
pub fn drawing(b: &[u8]) -> (Option<Shape<'_>>, Vec<Shape<'_>>) {
    let Some(dg) = recs(b).find(|r| r.kind == 0xf002) else { return (None, vec![]) };
    let back = dg.kids().filter(|r| r.kind == 0xf004).map(|r| shape(r.body)).next();
    let mut all = dg.find(0xf003).map(|g| members(g.body, 0)).unwrap_or_default();
    // 맨 처음 것은 종이 자체다.
    if !all.is_empty() { all.remove(0); }
    (back, all)
}
fn members(b: &[u8], deep: usize) -> Vec<Shape<'_>> {
    recs(b).filter_map(|r| match r.kind {
        0xf004 => Some(shape(r.body)),
        0xf003 if deep < DEEP => {
            let mut l = members(r.body, deep + 1);
            if l.is_empty() { return None }
            let mut g = l.remove(0);
            g.kids = l;
            Some(g)
        }
        _ => None,
    }).collect()
}
pub fn shape(b: &[u8]) -> Shape<'_> {
    let mut s = Shape::default();
    for r in recs(b) {
        match r.kind {
            0xf00a => (s.kind, s.id, s.flags) = (r.inst, u32_at(r.body, 0), u32_at(r.body, 4)),
            0xf009 => s.group = Some(four(r.body)),
            0xf00f => s.child = Some(four(r.body)),
            0xf010 => s.anchor = r.body,
            0xf011 => s.data = Some(r.body),
            0xf00d => s.text = Some(r.body),
            0xf00b | 0xf121 | 0xf122 => s.props.extend(options(&r)),
            _ => {}
        }
    }
    s
}
fn options<'a>(r: &Rec<'a>) -> Vec<(u16, (u32, &'a [u8]))> {
    let (n, mut more) = (r.inst as usize, r.inst as usize * 6);
    (0..n.min(r.body.len() / 6)).map(|i| {
        let (id, v) = (u16_at(r.body, i * 6), u32_at(r.body, i * 6 + 2));
        // 긴 값은 표 뒤에 차례로 놓인다.
        let long: &[u8] = if id & 0x8000 != 0 { more += v as usize; cut(r.body, more - v as usize, v as usize) } else { &[] };
        (id & 0x3fff, (v, long))
    }).collect()
}

/// 여러 도형이 함께 쓰는 그림들. 처음 쓸 때 꺼낸다.
pub struct Album<'a> { list: Vec<(u32, &'a [u8])>, apart: &'a [u8], dir: &'static str, done: HashMap<u32, Option<String>> }

impl<'a> Album<'a> {
    /// `b`: 그림 목록이 든 흐름, `apart`: 그림이 따로 놓인 흐름, `dir`: 넣을 폴더
    pub fn new(b: &'a [u8], apart: &'a [u8], dir: &'static str) -> Album<'a> {
        let store = recs(b).find(|r| r.kind == 0xf000).and_then(|d| d.find(0xf001));
        let list = store.iter().flat_map(|s| s.kids()).map(|r| if r.kind == 0xf007 { (u32_at(r.body, 28), cut(r.body, 36 + u8_at(r.body, 33) as usize, usize::MAX)) } else { (u32::MAX, &[][..]) }).collect();
        Album { list, apart, dir, done: HashMap::new() }
    }
    /// 1부터 센 그림의 파트 이름
    pub fn get(&mut self, i: u32, p: &mut Pack) -> Option<String> {
        if let Some(n) = self.done.get(&i) { return n.clone() }
        let &(at, own) = self.list.get((i as usize).checked_sub(1)?)?;
        let name = recs(if own.len() > 8 { own } else { cut(self.apart, at as usize, usize::MAX) }).next().and_then(|r| self.store(&format!("image{i}"), &r, p));
        self.done.insert(i, name.clone());
        name
    }
    pub fn store(&self, name: &str, r: &Rec, p: &mut Pack) -> Option<String> {
        let (ext, b) = blip(r)?;
        let name = format!("{}/media/{name}.{ext}", self.dir);
        p.blob(&name, &b).ok()?;
        Some(name)
    }
}

/// 그림 레코드의 확장자와 내용
pub fn blip(r: &Rec) -> Option<(&'static str, Vec<u8>)> {
    // 그림의 지문(16바이트)이 하나나 둘 앞에 있다.
    let two = matches!((r.kind, r.inst), (0xf01a, 0x3d5) | (0xf01b, 0x217) | (0xf01c, 0x543) | (0xf01d | 0xf02a, 0x46b | 0x6e3) | (0xf01e, 0x6e1) | (0xf01f, 0x7a9) | (0xf029, 0x6e5));
    let at = if two { 32 } else { 16 };
    let b = r.body;
    Some(match r.kind {
        0xf01a | 0xf01b => {
            let raw = cut(b, at + 34, usize::MAX);
            let mut v = if u8_at(b, at + 32) == 0 { inflate(raw) } else { raw.to_vec() };
            if r.kind == 0xf01b && u32_at(&v, 0) != 0x9ac6_cdd7 {
                // 파일로 쓸 때는 크기를 적은 머리가 있어야 한다. 1인치를 1440으로 센다.
                let mut h = [&0x9ac6_cdd7u32.to_le_bytes()[..], &[0; 2]].concat();
                for e in [0, 0, i32_at(b, at + 20) / 635, i32_at(b, at + 24) / 635] { h.extend((e.clamp(0, 32767) as i16).to_le_bytes()) }
                h.extend(1440u16.to_le_bytes());
                h.extend([0; 4]);
                let sum = h.chunks_exact(2).fold(0, |s, w| s ^ u16_at(w, 0));
                h.extend(sum.to_le_bytes());
                v.splice(0..0, h);
            }
            (if r.kind == 0xf01a { "emf" } else { "wmf" }, v)
        }
        0xf01d | 0xf02a => ("jpg", cut(b, at + 1, usize::MAX).to_vec()),
        0xf01e => ("png", cut(b, at + 1, usize::MAX).to_vec()),
        0xf01f => ("bmp", bmp(cut(b, at + 1, usize::MAX))),
        0xf029 => ("tif", cut(b, at + 1, usize::MAX).to_vec()),
        _ => return None,
    }).filter(|p| !p.1.is_empty())
}
/// 머리 없이 적힌 비트맵에 파일 머리를 붙인다.
pub fn bmp(b: &[u8]) -> Vec<u8> {
    let head = u32_at(b, 0) as usize;
    let bits = if head == 12 { u16_at(b, 10) } else { u16_at(b, 14) };
    let used = if head == 12 { 0 } else { u32_at(b, 32) as usize };
    let table = if bits <= 8 { if used > 0 && used <= 256 { used } else { 1 << bits } } else { 0 } * if head == 12 { 3 } else { 4 } + if head == 40 && u32_at(b, 16) == 3 { 12 } else { 0 };
    [&b"BM"[..], &(b.len() as u32 + 14).to_le_bytes(), &[0; 4], &((14 + head.min(1 << 16) + table) as u32).to_le_bytes(), b].concat()
}

fn fixed(v: u32) -> f64 { v as i32 as f64 / 65536.0 }

impl<'a> Shape<'a> {
    pub fn num(&self, id: u16) -> Option<u32> { self.props.get(&id).map(|p| p.0) }
    pub fn long(&self, id: u16) -> Option<&'a [u8]> { self.props.get(&id).map(|p| p.1).filter(|b| !b.is_empty()) }
    pub fn said(&self, id: u16) -> Option<String> { self.long(id).map(|b| wide(b).trim_end_matches('\0').to_string()).filter(|t| !t.is_empty()) }
    /// 켜고 끄는 값. 정했는지는 윗자리에 적혀 있다.
    pub fn on(&self, id: u16, bit: u32) -> Option<bool> { self.num(id).filter(|v| v >> 16 & bit != 0).map(|v| v & bit != 0) }
    pub fn gone(&self) -> bool { self.flags & 8 != 0 }
    pub fn is_pic(&self) -> bool { self.num(0x104).is_some_and(|i| i > 0) }
    pub fn is_line(&self) -> bool { matches!(self.kind, 20 | 32..=40) }
    pub fn hidden(&self) -> bool { self.on(0x3bf, 2) == Some(true) }
    pub fn filled(&self) -> bool { self.on(0x1bf, 0x10).unwrap_or(!self.is_line() && !matches!(self.kind, 75 | 19 | 85..=88 | 185 | 186)) }
    pub fn lined(&self) -> bool { self.on(0x1ff, 8).unwrap_or(self.kind != 75) }
    fn turn(&self) -> f64 { fixed(self.num(4).unwrap_or(0)).rem_euclid(360.0) }

    /// 색 하나. 도형의 다른 색을 밝히거나 어둡게 한 것일 수 있다.
    pub fn ink(&self, c: u32, h: &dyn Host, deep: usize) -> Ink {
        match c >> 24 {
            8 => h.scheme(c as u8),
            0x10 if deep < 4 => {
                let base = match c & 0xff {
                    0xf0 | 0xf4 | 0xf7 => self.num(0x181).unwrap_or(0xff_ffff),
                    0xf1 | 0xf2 => self.num(0x1c0).unwrap_or(0),
                    0xf3 => self.num(0x201).unwrap_or(0x80_8080),
                    0xf5 => self.num(0x183).unwrap_or(0xff_ffff),
                    // Windows의 색: 창과 단추는 밝고 글자는 어둡다.
                    0x05 | 0x0e | 0x14 | 0x18 => 0xff_ffff, 0x0f | 0x04 | 0x0b | 0x16 => 0xc8_d0d4, 0x10 | 0x11 | 0x0c => 0x80_8080, 0x0d | 0x02 => 0x6a_240a,
                    _ => 0,
                };
                let Ink::Rgb(v) = (match self.ink(base, h, deep + 1) { Ink::Scheme(n) => return Ink::Scheme(n), i => i }) else { return rgb(0) };
                let k = (c >> 16 & 0xff) as f64 / 255.0;
                Ink::Rgb(v.map(|v| match c >> 8 & 15 { 1 => v as f64 * k, 2 => 255.0 - (255.0 - v as f64) * k, _ => v as f64 } as u8))
            }
            _ => rgb(c),
        }
    }
    fn shade(&self, color: u16, dim: u16, usual: u32, h: &dyn Host) -> String {
        let more = self.num(dim).map(|v| fixed(v)).filter(|v| (0.0..0.999).contains(v)).map_or(String::new(), |v| format!("<a:alpha val=\"{:.0}\"/>", v * 100_000.0));
        self.ink(self.num(color).unwrap_or(usual), h, 0).xml(&more)
    }

    pub fn fill(&self, h: &mut dyn Host) -> String {
        if !self.filled() { return "<a:noFill/>".into() }
        let kind = self.num(0x180).unwrap_or(0);
        match kind {
            1..=3 => if let Some(r) = self.num(0x186).and_then(|i| h.pic(i)) {
                return format!("<a:blipFill rotWithShape=\"1\"><a:blip r:embed=\"{r}\"/>{}</a:blipFill>", if kind == 3 { "<a:stretch><a:fillRect/></a:stretch>" } else { "<a:tile tx=\"0\" ty=\"0\" sx=\"100000\" sy=\"100000\" flip=\"none\" algn=\"tl\"/>" });
            },
            4..=8 => {
                let (a, b) = (self.shade(0x181, 0x182, 0xff_ffff, h), self.shade(0x183, 0x184, 0xff_ffff, h));
                // 여러 색이 정해져 있으면 그대로 쓰고, 아니면 두 색 사이를 채운다. `focus`는 둘째 색이 놓이는 곳이다.
                let focus = (self.num(0x18c).unwrap_or(0) as i32).clamp(-100, 100);
                let list = self.long(0x197).unwrap_or(&[]);
                let mut stops: Vec<(f64, String)> = if list.len() >= 14 && u16_at(list, 4) == 8 { list[6..].chunks_exact(8).take(64).map(|c| (fixed(u32_at(c, 4)).clamp(0.0, 1.0), self.ink(u32_at(c, 0), h, 0).xml(""))).collect() } else {
                    // 각도가 음수이면 두 색의 자리가 바뀐다. LibreOffice와 같은 규칙이다.
                    let (a, b) = if (focus < 0) != ((self.num(0x18b).unwrap_or(0) as i32) < 0) { (b, a) } else { (a, b) };
                    // 칠은 뒤쪽 색에서 시작한다.
                    match focus.abs() { 100 => vec![(0.0, a), (1.0, b)], 0 => vec![(0.0, b), (1.0, a)], f => vec![(0.0, b.clone()), (f as f64 / 100.0, a), (1.0, b)] }
                };
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                let l: String = stops.iter().map(|(p, c)| format!("<a:gs pos=\"{:.0}\">{c}</a:gs>", p * 100_000.0)).collect();
                let way = if matches!(kind, 5 | 6) { format!("<a:path path=\"{}\"><a:fillToRect l=\"50000\" t=\"50000\" r=\"50000\" b=\"50000\"/></a:path>", if kind == 5 { "rect" } else { "shape" }) } else { format!("<a:lin ang=\"{:.0}\" scaled=\"1\"/>", ((90.0 - fixed(self.num(0x18b).unwrap_or(0))).rem_euclid(360.0) * 60_000.0).round() % 21_600_000.0) };
                return format!("<a:gradFill rotWithShape=\"1\"><a:gsLst>{l}</a:gsLst>{way}</a:gradFill>");
            }
            _ => {}
        }
        format!("<a:solidFill>{}</a:solidFill>", self.shade(0x181, 0x182, 0xff_ffff, h))
    }
    pub fn line(&self, h: &dyn Host) -> String {
        if !self.lined() { return "<a:ln><a:noFill/></a:ln>".into() }
        let dash = ["solid", "sysDash", "sysDot", "sysDashDot", "sysDashDotDot", "dot", "dash", "lgDash", "dashDot", "lgDashDot", "lgDashDotDot"].get(self.num(0x1ce).unwrap_or(0) as usize).copied().unwrap_or("solid");
        let multi = ["sng", "dbl", "thickThin", "thinThick", "tri"].get(self.num(0x1cd).unwrap_or(0) as usize).copied().unwrap_or("sng");
        let end = |tag: &str, id: u16, w: u16, l: u16| {
            let kind = ["", "triangle", "stealth", "diamond", "oval", "arrow"].get(self.num(id).unwrap_or(0) as usize).copied().unwrap_or("");
            let size = |id: u16| ["sm", "med", "lg"].get(self.num(id).unwrap_or(1) as usize).copied().unwrap_or("med");
            if kind.is_empty() { String::new() } else { format!("<a:{tag} type=\"{kind}\" w=\"{}\" len=\"{}\"/>", size(w), size(l)) }
        };
        format!("<a:ln w=\"{}\" cmpd=\"{multi}\"><a:solidFill>{}</a:solidFill><a:prstDash val=\"{dash}\"/>{}{}</a:ln>", self.num(0x1cb).unwrap_or(9525).min(20_116_800), self.shade(0x1c0, 0x1c1, 0, h), end("headEnd", 0x1d0, 0x1d2, 0x1d3), end("tailEnd", 0x1d1, 0x1d4, 0x1d5))
    }
    fn shadow(&self, h: &dyn Host) -> String {
        if self.on(0x23f, 2) != Some(true) || self.is_pic() && !self.lined() { return String::new() }
        let (x, y) = (self.num(0x205).unwrap_or(25_400) as i32 as f64, self.num(0x206).unwrap_or(25_400) as i32 as f64);
        format!("<a:effectLst><a:outerShdw dist=\"{:.0}\" dir=\"{:.0}\" algn=\"ctr\" rotWithShape=\"0\">{}</a:outerShdw></a:effectLst>", x.hypot(y), (y.atan2(x).to_degrees().rem_euclid(360.0) * 60_000.0).round() % 21_600_000.0, self.shade(0x201, 0x204, 0x80_8080, h))
    }

    /// 돌리기 전의 자리. 옆으로 누운 도형은 누운 뒤의 자리가 적혀 있다.
    pub fn upright(&self, [x, y, w, h]: Box4) -> Box4 {
        if matches!(self.turn(), 45.0..135.0 | 225.0..315.0) { [x + (w - h) / 2, y + (h - w) / 2, h, w] } else { [x, y, w, h] }
    }
    pub fn xfrm(&self, tag: &str, b: Box4) -> String {
        let [x, y, w, h] = self.upright(b);
        let turn = (self.turn() * 60_000.0).round() as i64 % 21_600_000;
        let at = |n: &str, on: bool| if on { format!(" {n}=\"1\"") } else { String::new() };
        let inner = self.group.filter(|_| !self.kids.is_empty()).map_or(String::new(), |g| format!("<a:chOff x=\"{}\" y=\"{}\"/><a:chExt cx=\"{}\" cy=\"{}\"/>", g[0], g[1], g[2].max(0), g[3].max(0)));
        format!("<{tag}{}{}{}><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{}\" cy=\"{}\"/>{inner}</{tag}>", if turn != 0 { format!(" rot=\"{turn}\"") } else { String::new() }, at("flipH", self.flags & 0x40 != 0), at("flipV", self.flags & 0x80 != 0), w.max(0), h.max(0))
    }
    /// `<…:spPr>` 안에 들어갈 것
    pub fn look(&self, b: Box4, h: &mut dyn Host) -> String {
        let r = self.upright(b);
        format!("{}{}{}{}{}", self.xfrm("a:xfrm", b), self.path().unwrap_or_else(|| self.preset(r)), if self.is_line() { String::new() } else { self.fill(h) }, self.line(h), self.shadow(h))
    }
    pub fn name(&self) -> &'static str { SHAPES.split_ascii_whitespace().nth(self.kind as usize).unwrap_or("rect") }
    fn preset(&self, [_, _, w, h]: Box4) -> String {
        let name = self.name();
        // 옛 값은 도형을 21600으로 나눈 자리이고, 새 값은 짧은 변에 대한 비율이다.
        // 말풍선의 꼬리와 각도 말고는 도형 안에 있어야 한다.
        let free = matches!(self.kind, 17 | 19 | 61..=63 | 106);
        let v = |i: u16| self.num(0x147 + i).map(|v| v as i32 as f64).filter(|v| free || (0.0..=21_600.0).contains(v));
        let (s, w, h) = (w.min(h).max(1) as f64, w.max(1) as f64, h.max(1) as f64);
        let (a, b) = (v(0), v(1));
        let part = |v: f64, side: f64| (v / 21_600.0 * side / s).clamp(0.0, 20.0);
        // 옛 사다리꼴은 위가 넓어 새 도형과 거꾸로다.
        if self.kind == 8 {
            let x = a.unwrap_or(5400.0);
            let l: String = [(21_600.0, 0.0), (21_600.0 - x, 21_600.0), (x, 21_600.0)].iter().map(|(x, y)| format!("<a:lnTo><a:pt x=\"{x:.0}\" y=\"{y:.0}\"/></a:lnTo>")).collect();
            return format!("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst><a:path w=\"21600\" h=\"21600\"><a:moveTo><a:pt x=\"0\" y=\"0\"/></a:moveTo>{l}<a:close/></a:path></a:pathLst></a:custGeom>");
        }
        let l: Vec<f64> = match self.kind {
            2 | 5 | 10 | 11 | 16 | 21 | 23 | 34 | 38 | 57 | 84 => a.map(|a| a / 21_600.0).into_iter().collect(),
            7 | 9 => a.map(|a| part(a, w)).into_iter().collect(),
            15 | 55 => a.map(|a| part(21_600.0 - a, w)).into_iter().collect(),
            22 | 85 | 86 => a.map(|a| part(a, h)).into_iter().collect(),
            65 => a.map(|a| (21_600.0 - a) / 21_600.0).into_iter().collect(),
            87 | 88 if a.or(b).is_some() => vec![part(a.unwrap_or(1800.0), h), b.unwrap_or(10_800.0) / 21_600.0],
            13 | 66..=69 if a.or(b).is_some() => {
                let head = a.unwrap_or(match self.kind { 13 | 67 => 16_200.0, 69 => 4320.0, _ => 5400.0 });
                vec![((10_800.0 - b.unwrap_or(5400.0)) / 10_800.0).clamp(0.0, 1.0), part(if matches!(self.kind, 13 | 67) { 21_600.0 - head } else { head }, if matches!(self.kind, 67 | 68) { h } else { w })]
            }
            61..=63 | 106 | 17 if a.or(b).is_some() => vec![(a.unwrap_or(1400.0) - 10_800.0) / 21_600.0, (b.unwrap_or(25_920.0) - 10_800.0) / 21_600.0],
            // 각도
            19 => [a.unwrap_or(-90.0 * 65536.0), b.unwrap_or(0.0)].map(|v| (v / 65536.0).rem_euclid(360.0) * 0.6).to_vec(),
            _ => vec![],
        };
        let gd: String = l.iter().enumerate().map(|(i, v)| format!("<a:gd name=\"adj{}\" fmla=\"val {:.0}\"/>", if l.len() == 1 && !matches!(self.kind, 34 | 38) { String::new() } else { (i + 1).to_string() }, v * 100_000.0)).collect();
        format!("<a:prstGeom prst=\"{name}\"><a:avLst>{gd}</a:avLst></a:prstGeom>")
    }
    /// 자유롭게 그린 도형. 식으로 자리를 정한 것은 이름 있는 도형으로 그린다.
    fn path(&self) -> Option<String> {
        if self.kind != 0 && self.kind != 100 && !self.name().eq("rect") { return None }
        let (v, seg) = (self.long(0x145)?, self.long(0x146).unwrap_or(&[]));
        let size = u16_at(v, 4);
        let pts: Vec<[i64; 2]> = if size == 0xfff0 || size == 4 { v[6.min(v.len())..].chunks_exact(4).map(|c| [i16_at(c, 0) as i64, i16_at(c, 2) as i64]).collect() } else { v[6.min(v.len())..].chunks_exact(8).map(|c| [i32_at(c, 0) as i64, i32_at(c, 4) as i64]).collect() };
        if pts.is_empty() || pts.iter().flatten().any(|v| *v < i32::MIN as i64 + (1 << 16)) { return None }
        let (l, t) = (self.num(0x140).unwrap_or(0) as i32 as i64, self.num(0x141).unwrap_or(0) as i32 as i64);
        let (w, h) = (self.num(0x142).unwrap_or(21_600) as i32 as i64 - l, self.num(0x143).unwrap_or(21_600) as i32 as i64 - t);
        // 크기를 적지 않는 프로그램이 있다.
        let (w, h) = if w > 0 && h > 0 { (w, h) } else { (pts.iter().map(|p| p[0] - l).max().unwrap_or(1), pts.iter().map(|p| p[1] - t).max().unwrap_or(1)) };
        let pt = |p: &[i64; 2]| format!("<a:pt x=\"{}\" y=\"{}\"/>", p[0] - l, p[1] - t);
        let mut o = String::new();
        let mut it = pts.iter();
        let mut open = false;
        let kind = self.num(0x144).unwrap_or(1);
        let simple: Vec<u16> = match kind { 0 | 1 => vec![0x4000, pts.len().min(0x2000) as u16 - 1, if kind == 1 { 0x6001 } else { 0x8000 }], _ => vec![0x4000, 0x2000 | ((pts.len() - 1) / 3).min(0x1fff) as u16, if kind == 3 { 0x6001 } else { 0x8000 }] };
        let segs: Vec<u16> = if seg.len() > 6 { seg[6..].chunks_exact(2).map(|c| u16_at(c, 0)).collect() } else { simple };
        for s in segs {
            let n = (s & 0x1fff) as usize;
            match s >> 13 {
                0 => for _ in 0..n.max(1) { let Some(p) = it.next() else { break }; if !std::mem::replace(&mut open, true) { o += &format!("<a:moveTo>{}</a:moveTo>", pt(p)); continue } o += &format!("<a:lnTo>{}</a:lnTo>", pt(p)) },
                1 => for _ in 0..n.max(1) { let c: Vec<_> = it.by_ref().take(3).collect(); if c.len() < 3 || !open { break } o += &format!("<a:cubicBezTo>{}</a:cubicBezTo>", c.into_iter().map(pt).collect::<String>()) },
                2 => { let Some(p) = it.next() else { break }; o += &format!("<a:moveTo>{}</a:moveTo>", pt(p)); open = true }
                3 => if open { o += "<a:close/>" },
                4 => {}
                // 칠과 선을 끄는 표시는 지나가고, 호를 그리는 것은 모른다.
                _ => if !matches!(s >> 8 & 0x1f, 0 | 10..=31) { return None },
            }
        }
        Some(format!("<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst><a:path w=\"{}\" h=\"{}\">{o}</a:path></a:pathLst></a:custGeom>", w.max(1), h.max(1)))
    }
    /// 그림에서 잘라 낸 가장자리
    pub fn crop(&self) -> String {
        let [t, b, l, r] = [0x100, 0x101, 0x102, 0x103].map(|i| (fixed(self.num(i).unwrap_or(0)) * 100_000.0) as i64);
        if [t, b, l, r] == [0; 4] { String::new() } else { format!("<a:srcRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>") }
    }
    /// 모양만 옮기고, 정하지 않은 것은 `base`의 것으로 채운다.
    pub fn over(&self, base: Option<&Shape<'a>>) -> Shape<'a> {
        let mut s = Shape { kind: self.kind, id: self.id, flags: self.flags, props: self.props.clone(), ..Shape::default() };
        for (k, v) in base.iter().flat_map(|b| &b.props) { s.props.entry(*k).or_insert(*v); }
        s
    }
    /// 글 상자의 여백과 글이 놓이는 곳. `all`이 아니면 정한 것만 적는다.
    pub fn body(&self, all: bool) -> String {
        let has = |id: u16| all || self.num(id).is_some();
        let m = |tag: &str, id: u16, usual: u32| if has(id) { format!(" {tag}=\"{}\"", self.num(id).unwrap_or(usual).min(20_116_800)) } else { String::new() };
        let (at, mid) = match self.num(0x87).unwrap_or(0) { 1 => ("ctr", 0), 2 => ("b", 0), 3 => ("t", 1), 4 => ("ctr", 1), 5 => ("b", 1), _ => ("t", 0) };
        let way = match self.num(0x88).unwrap_or(0) { 1 | 5 => " vert=\"vert\"", 2 => " vert=\"vert270\"", 3 => " vert=\"eaVert\"", _ => "" };
        let wrap = if has(0x85) { if self.num(0x85) == Some(2) { " wrap=\"none\"" } else { " wrap=\"square\"" } } else { "" };
        format!("<a:bodyPr{way}{wrap}{}{}{}{}{}>{}</a:bodyPr>", m("lIns", 0x81, 91_440), m("tIns", 0x82, 45_720), m("rIns", 0x83, 91_440), m("bIns", 0x84, 45_720), if has(0x87) { format!(" anchor=\"{at}\" anchorCtr=\"{mid}\"") } else { String::new() }, if self.on(0xbf, 2) == Some(true) { "<a:spAutoFit/>" } else if all { "<a:noAutofit/>" } else { "" })
    }
    /// 글자 도형(WordArt)의 글과 글꼴
    pub fn art_text(&self) -> Option<(String, Option<String>)> { Some((self.said(0xc0)?, self.said(0xc5))) }
}

/// 이름과 숨은 상태를 적은 `cNvPr`. `tag`는 앞에 붙는 것까지의 이름이다.
pub fn named(s: &Shape, tag: &str, id: usize, usual: &str) -> String {
    let alt = s.said(0x381).map_or(String::new(), |t| format!(" descr=\"{}\"", esc(&t)));
    format!("<{tag} id=\"{id}\" name=\"{}\"{alt}{}", esc(&s.said(0x380).unwrap_or_else(|| format!("{usual} {id}"))), if s.hidden() { " hidden=\"1\"" } else { "" })
}
