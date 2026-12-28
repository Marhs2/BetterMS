//! 한글 문서의 채우기·그림·도형·수식을 HTML, SVG, MathML로 그린다.

use crate::hwp::{hex, px, Border, Cx, Line, Obj, Para, Render, Turn, What};
use crate::ooxml::esc;
use std::fmt::Write;

// ───────────────────────── 채우기 ─────────────────────────

#[derive(Default, Clone)]
pub struct Fill {
    pub bg: Option<u32>,
    /// 무늬(0 가로, 1 세로, 2 `\`, 3 `/`, 4 십자, 5 빗십자)와 그 색
    pub hatch: Option<(u8, u32)>,
    pub grad: Option<Grad>,
    /// 그림 주소와 놓는 방식
    pub img: Option<(String, u8)>,
    /// 0 불투명 ~ 1 투명
    pub alpha: f64,
}

#[derive(Default, Clone)]
pub struct Grad {
    /// 1 줄무늬, 2 원형, 3 원뿔형, 4 사각형
    pub kind: u8,
    pub angle: f64,
    pub center: (f64, f64),
    pub colors: Vec<u32>,
}

impl Grad {
    /// 한글의 줄무늬는 중심에서 첫 색으로 시작해 양쪽 끝의 마지막 색으로 번진다.
    fn css(&self) -> String {
        let n = (self.colors.len() - 1).max(1) as f64;
        let out: Vec<(String, f64)> = self.colors.iter().enumerate().map(|(i, c)| (hex(*c), i as f64 / n)).collect();
        let list = |v: Vec<(String, f64)>| v.iter().map(|(c, t)| format!("{c} {:.0}%", t * 100.0)).collect::<Vec<_>>().join(",");
        let (x, y) = self.center;
        if self.kind != 1 {
            let at = format!("at {x:.0}% {y:.0}%");
            return if self.kind == 3 { format!("conic-gradient(from {:.0}deg {at},{})", self.angle, list(out)) } else { format!("radial-gradient(circle {at},{})", list(out)) };
        }
        let (s, c) = (self.angle.to_radians().sin().abs(), self.angle.to_radians().cos().abs());
        let mid = ((x * s + y * c) / (s + c) / 100.0).clamp(0.0, 1.0);
        let mut v: Vec<(String, f64)> = if mid > 0.0 { out.iter().rev().map(|(c, t)| (c.clone(), mid * (1.0 - t))).collect() } else { vec![] };
        if mid < 1.0 {
            v.extend(out.into_iter().map(|(c, t)| (c, mid + (1.0 - mid) * t)));
        }
        format!("linear-gradient({:.0}deg,{})", 180.0 - self.angle, list(v))
    }
}

impl Fill {
    pub fn is_none(&self) -> bool {
        self.bg.is_none() && self.hatch.is_none() && self.grad.is_none() && self.img.is_none()
    }

    fn layers(&self) -> Vec<String> {
        let mut v = vec![];
        if let Some((k, c)) = self.hatch {
            let line = |deg: u32| format!("repeating-linear-gradient({deg}deg,{} 0 1px,#0000 1px 7px)", hex(c));
            v.extend(match k {
                0 => vec![line(0)],
                1 => vec![line(90)],
                2 => vec![line(45)],
                3 => vec![line(135)],
                4 => vec![line(0), line(90)],
                _ => vec![line(45), line(135)],
            });
        }
        if let Some((url, mode)) = &self.img {
            let how = match mode {
                0 => "0 0 repeat",
                1 => "0 0 repeat-x",
                2 => "0 100% repeat-x",
                3 => "0 0 repeat-y",
                4 => "100% 0 repeat-y",
                6 => "50% 50% no-repeat",
                7 => "50% 0 no-repeat",
                8 => "50% 100% no-repeat",
                9 => "0 50% no-repeat",
                10 => "0 0 no-repeat",
                11 => "0 100% no-repeat",
                12 => "100% 50% no-repeat",
                13 => "100% 0 no-repeat",
                14 => "100% 100% no-repeat",
                _ => "0 0/100% 100% no-repeat",
            };
            v.push(format!("url('{url}') {how}"));
        }
        v.extend(self.grad.as_ref().filter(|g| !g.colors.is_empty()).map(Grad::css));
        v
    }

    pub fn css(&self) -> String {
        back(self.layers(), self.bg)
    }

    /// SVG는 한 가지 색으로만 칠한다.
    fn flat(&self) -> String {
        self.bg.map_or("none".into(), hex)
    }
}

fn back(layers: Vec<String>, bg: Option<u32>) -> String {
    let all: Vec<String> = layers.into_iter().chain(bg.map(hex)).collect();
    if all.is_empty() { String::new() } else { format!("background:{};", all.join(",")) }
}

impl Border {
    /// 셀의 배경. 대각선은 배경 위에 그은 가는 띠다.
    pub fn back(&self) -> String {
        let mut v = vec![];
        for (on, to) in [(self.slash.0, "to bottom right"), (self.slash.1, "to bottom left")] {
            if on && self.diag.kind != 0 {
                let (w, c) = (self.diag.w.max(0.6) / 2.0, hex(self.diag.color));
                v.push(format!("linear-gradient({to},#0000 calc(50% - {w:.1}px),{c} calc(50% - {w:.1}px) calc(50% + {w:.1}px),#0000 calc(50% + {w:.1}px))"));
            }
        }
        v.extend(self.fill.layers());
        back(v, self.fill.bg)
    }
}

// ───────────────────────── 그림 ─────────────────────────

#[derive(Default)]
pub struct Pic {
    pub url: String,
    /// 보이는 부분: 전체를 1로 본 (왼쪽, 위, 너비, 높이)
    pub crop: Option<[f64; 4]>,
    pub line: Line,
    /// CSS 필터 (밝기·대비·흑백)
    pub filter: String,
}

/// 브라우저가 그릴 수 있는 그림인지.
pub fn drawable(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "jfif" | "gif" | "bmp" | "webp" | "svg")
}

/// 잘라 낸 자리(HWPUNIT)를 전체에 대한 비율로 바꾼다. `full`은 그림 전체의 크기, `bytes`는 그것을 모를 때 보는 그림 파일.
pub fn crop(c: [f64; 4], full: Option<(f64, f64)>, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Option<[f64; 4]> {
    let [l, t, r, b] = c;
    if r <= l || b <= t {
        return None;
    }
    let (w, h) = full.filter(|f| f.0 > 0.0 && f.1 > 0.0).or_else(|| {
        let (w, h) = dims(&bytes()?)?;
        // 전체를 보이는 그림은 해상도와 무관하게 끝이 같은 비율로 맞는다. 아니면 1px이 75다.
        let same = (r / w - b / h).abs() < 0.02 * (r / w);
        let one = if l == 0.0 && t == 0.0 && same { r / w } else { 75.0 };
        Some((w * one, h * one))
    })?;
    let v = [l / w, t / h, (r - l) / w, (b - t) / h];
    let whole = v[0].abs() < 0.004 && v[1].abs() < 0.004 && (v[2] - 1.0).abs() < 0.008 && (v[3] - 1.0).abs() < 0.008;
    (!whole && v[2] > 0.001 && v[3] > 0.001).then_some(v)
}

/// 그림 파일의 머리에서 읽은 가로·세로 픽셀 수.
pub fn dims(b: &[u8]) -> Option<(f64, f64)> {
    let be = |i: usize| b.get(i..i + 2).map(|v| u16::from_be_bytes([v[0], v[1]]) as f64);
    let le = |i: usize| b.get(i..i + 2).map(|v| u16::from_le_bytes([v[0], v[1]]) as f64);
    let v = if b.starts_with(b"\x89PNG") {
        (be(18)? + be(16)? * 65536.0, be(22)? + be(20)? * 65536.0)
    } else if b.starts_with(b"GIF8") {
        (le(6)?, le(8)?)
    } else if b.starts_with(b"BM") {
        let i = |at: usize| b.get(at..at + 4).map(|v| i32::from_le_bytes(v.try_into().unwrap()).unsigned_abs() as f64);
        (i(18)?, i(22)?)
    } else if b.starts_with(&[0xff, 0xd8]) {
        let mut i = 2;
        loop {
            let kind = *b.get(i + 1)?;
            if matches!(kind, 0xc0..=0xcf) && !matches!(kind, 0xc4 | 0xc8 | 0xcc) {
                break (be(i + 7)?, be(i + 5)?);
            }
            i += 2 + be(i + 2)?.max(2.0) as usize;
        }
    } else {
        return None;
    };
    (v.0 > 0.0 && v.1 > 0.0).then_some(v)
}

/// 밝기·대비(-100~100)와 효과(1 회색조, 2 흑백) → CSS 필터.
pub fn filter(bright: f64, contrast: f64, effect: u8) -> String {
    let mut v = vec![];
    if bright != 0.0 {
        v.push(format!("brightness({:.2})", 1.0 + bright.clamp(-100.0, 100.0) / 100.0));
    }
    if contrast != 0.0 {
        v.push(format!("contrast({:.2})", 1.0 + contrast.clamp(-100.0, 100.0) / 100.0));
    }
    match effect {
        1 => v.push("grayscale(1)".into()),
        2 => v.push("grayscale(1) contrast(9)".into()),
        _ => {}
    }
    v.join(" ")
}

impl Pic {
    fn html(&self) -> String {
        let css = if self.filter.is_empty() { String::new() } else { format!("filter:{};", self.filter) };
        let img = match self.crop {
            Some([x, y, w, h]) => format!(
                "<span style=\"position:absolute;inset:0;overflow:hidden\"><img loading=\"lazy\" src=\"{}\" alt=\"\" style=\"position:absolute;width:{:.2}%;height:{:.2}%;left:{:.2}%;top:{:.2}%;max-width:none;{css}\"></span>",
                self.url, 100.0 / w, 100.0 / h, -x / w * 100.0, -y / h * 100.0
            ),
            None => format!("<img loading=\"lazy\" src=\"{}\" alt=\"\" style=\"position:absolute;width:100%;height:100%;{css}\">", self.url),
        };
        img + &self.line.css().map(|l| format!("<i style=\"position:absolute;inset:0;border:{l}\"></i>")).unwrap_or_default()
    }
}

// ───────────────────────── 도형 ─────────────────────────

/// 도형의 점은 제 크기를 1로 본 비율이다.
#[derive(Default)]
pub enum Geo {
    /// 모서리의 둥근 정도 0~0.5
    Rect(f64),
    Ellipse,
    /// SVG 경로의 명령과 점. 끝을 이은 도형만 칠한다.
    Path(Vec<(&'static str, f64, f64)>, bool),
    #[default]
    None,
}

#[derive(Default)]
pub struct Shape {
    pub geo: Geo,
    pub line: Line,
    /// 선의 시작과 끝 모양: 0 없음, 1~3 화살표, 4 마름모, 5 원, 6 네모
    pub ends: (u8, u8),
    pub fill: Fill,
    /// (오른쪽, 아래, 색)
    pub shadow: Option<(f64, f64, u32)>,
    pub text: Option<Text>,
}

#[derive(Default)]
pub struct Text {
    pub pad: [f64; 4],
    pub valign: u8,
    pub upright: u8,
    pub paras: Vec<Para>,
}

/// 중심과 두 축의 끝으로 정한 타원에서 `from`부터 `to`까지의 호. `kind`: 0 호, 1 부채꼴, 2 활꼴.
pub fn arc(kind: u8, c: (f64, f64), a: (f64, f64), b: (f64, f64), from: (f64, f64), to: (f64, f64)) -> Geo {
    let (ux, uy, vx, vy) = (a.0 - c.0, a.1 - c.1, b.0 - c.0, b.1 - c.1);
    let area = ux * vy - uy * vx;
    if area.abs() < 1e-9 {
        return Geo::Path(vec![("M", from.0, from.1), ("L", to.0, to.1)], false);
    }
    // 두 축을 단위로 하면 타원은 반지름 1인 원이다.
    let turn = |p: (f64, f64)| ((ux * (p.1 - c.1) - uy * (p.0 - c.0)) / area).atan2(((p.0 - c.0) * vy - (p.1 - c.1) * vx) / area);
    let p = |u: f64, v: f64| (c.0 + ux * u + vx * v, c.1 + uy * u + vy * v);
    let (t0, full) = (turn(from), std::f64::consts::TAU);
    let sweep = (turn(to) - t0).rem_euclid(full);
    let sweep = if sweep < 1e-6 { full } else { sweep };
    let n = (sweep / full * 4.0 - 1e-6).ceil().max(1.0);
    let (step, k) = (sweep / n, 4.0 / 3.0 * (sweep / n / 4.0).tan());
    let start = p(t0.cos(), t0.sin());
    let mut v = vec![("M", start.0, start.1)];
    for i in 0..n as usize {
        let ((s, c), (s2, c2)) = ((t0 + step * i as f64).sin_cos(), (t0 + step * (i + 1) as f64).sin_cos());
        for (t, (x, y)) in [("C", p(c - k * s, s + k * c)), ("", p(c2 + k * s2, s2 - k * c2)), ("", p(c2, s2))] {
            v.push((t, x, y));
        }
    }
    if kind == 1 {
        v.push(("L", c.0, c.1));
    }
    Geo::Path(v, kind != 0)
}

/// 곡선의 한 구간: (굽었는지, 시작, 끝)
pub type Seg = (bool, (f64, f64), (f64, f64));

/// 점을 지나는 부드러운 선.
pub fn curve(seg: &[Seg]) -> Geo {
    let Some(first) = seg.first() else { return Geo::None };
    let mut v = vec![("M", first.1 .0, first.1 .1)];
    let bent = |i: usize| seg.get(i).filter(|s| s.0);
    let shut = seg.len() > 1 && first.1 == seg[seg.len() - 1].2;
    for (i, (bend, a, b)) in seg.iter().enumerate() {
        if *bend {
            // 앞뒤의 점을 잇는 방향이 그 점에서의 기울기다.
            let before = if i > 0 { bent(i - 1) } else { bent(seg.len() - 1).filter(|_| shut) }.map_or(*a, |s| s.1);
            let after = if i + 1 < seg.len() { bent(i + 1) } else { bent(0).filter(|_| shut) }.map_or(*b, |s| s.2);
            v.push(("C", a.0 + (b.0 - before.0) / 6.0, a.1 + (b.1 - before.1) / 6.0));
            v.push(("", b.0 - (after.0 - a.0) / 6.0, b.1 - (after.1 - a.1) / 6.0));
        }
        v.push((if *bend { "" } else { "L" }, b.0, b.1));
    }
    Geo::Path(v, shut)
}

impl Shape {
    fn html(&self, r: &Render, w: f64, h: f64, cx: Cx) -> String {
        let mut o = String::new();
        // 한글은 도형을 가운데로 채운 그림도 도형 크기에 맞춘다.
        let mut fill = self.fill.clone();
        if let Some((_, mode @ 6)) = &mut fill.img {
            *mode = 5;
        }
        let fade = if fill.alpha > 0.0 { format!("opacity:{:.2};", 1.0 - fill.alpha.min(1.0)) } else { String::new() };
        let shade = self.shadow.map(|(x, y, c)| format!("filter:drop-shadow({:.1}px {:.1}px 0 {});", px(x), px(y), hex(c))).unwrap_or_default();
        match &self.geo {
            Geo::Rect(_) | Geo::Ellipse => {
                let round = match self.geo {
                    Geo::Rect(v) if v > 0.0 => format!("border-radius:{:.1}px;", v * w.min(h)),
                    Geo::Ellipse => "border-radius:50%;".into(),
                    _ => String::new(),
                };
                let paint = fill.css();
                if !paint.is_empty() {
                    let _ = write!(o, "<i style=\"position:absolute;inset:0;{round}{fade}{shade}{paint}\"></i>");
                }
                if let Some(l) = self.line.css() {
                    let _ = write!(o, "<i style=\"position:absolute;box-sizing:border-box;inset:-{:.1}px;{round}border:{l}\"></i>", self.line.w / 2.0);
                }
            }
            Geo::Path(p, closed) => {
                // 높이나 너비가 0인 선도 SVG로 그려지려면 1px은 있어야 한다.
                let (vw, vh) = (w.max(1.0), h.max(1.0));
                let mut d = String::new();
                for (op, x, y) in p {
                    let _ = write!(d, "{op}{:.1} {:.1} ", x * w, y * h);
                }
                if *closed {
                    d.push('Z');
                }
                let c = hex(self.line.color);
                let dash = match self.line.kind {
                    2 | 6 => "6 3",
                    3 | 7 => "1.5 2.5",
                    4 => "6 2 1.5 2",
                    5 => "6 2 1.5 2 1.5 2",
                    _ => "",
                };
                // 그림이나 번지는 색으로 채운 도형은 그 모양대로 오려 낸 상자로 그린다.
                let layers = *closed && !fill.layers().is_empty();
                if layers {
                    let _ = write!(o, "<i style=\"position:absolute;inset:0;clip-path:path('{d}');{fade}{}\"></i>", fill.css());
                }
                let lw = if self.line.kind == 0 { 0.0 } else { self.line.w.max(0.5) };
                let _ = write!(
                    o, "<svg aria-hidden=\"true\" viewBox=\"0 0 {vw:.1} {vh:.1}\" style=\"position:absolute;inset:0;width:{vw:.1}px;height:{vh:.1}px;overflow:visible;{shade}\"><path d=\"{d}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{lw:.2}\" stroke-dasharray=\"{dash}\"/>",
                    if *closed && !layers { fill.flat() } else { "none".into() }, if lw > 0.0 { &c } else { "none" }
                );
                if !closed && p.len() > 1 && lw > 0.0 {
                    let at = |i: usize| (p[i].1 * w, p[i].2 * h);
                    o += &tip(self.ends.0, at(1), at(0), lw, &c);
                    o += &tip(self.ends.1, at(p.len() - 2), at(p.len() - 1), lw, &c);
                }
                o += "</svg>";
            }
            Geo::None => {}
        }
        if let Some(t) = &self.text {
            let m = t.pad.map(px);
            let wide = if t.upright > 0 { h - m[2] - m[3] } else { w - m[0] - m[1] };
            let html = r.blocks(&t.paras, Cx { w: wide.max(8.0), deep: cx.deep + 1, boxed: true, ..cx });
            let _ = write!(
                o, "<span style=\"position:absolute;inset:{:.1}px {:.1}px {:.1}px {:.1}px;display:flex;flex-direction:column;justify-content:{}\"><span style=\"display:block{}\">{html}</span></span>",
                m[2], m[1], m[3], m[0], ["flex-start", "center", "flex-end"][t.valign.min(2) as usize],
                ["", ";writing-mode:vertical-rl;height:100%", ";writing-mode:vertical-rl;text-orientation:upright;height:100%"][t.upright.min(2) as usize]
            );
        }
        o
    }
}

/// 선 끝의 화살표. `from`에서 `to` 쪽을 본다.
fn tip(kind: u8, from: (f64, f64), to: (f64, f64), w: f64, color: &str) -> String {
    if kind == 0 {
        return String::new();
    }
    let s = (w * 3.0).max(6.0);
    let deg = (to.1 - from.1).atan2(to.0 - from.0).to_degrees();
    let shape = match kind {
        4 => format!("M0 0L{0:.1} {1:.1}L{2:.1} 0L{0:.1} -{1:.1}Z", -s / 2.0, s / 2.0, -s),
        5 => format!("M0 0a{0:.1} {0:.1} 0 1 0 -{s:.1} 0a{0:.1} {0:.1} 0 1 0 {s:.1} 0Z", s / 2.0),
        6 => format!("M0 {0:.1}H-{s:.1}V-{0:.1}H0Z", s / 2.0),
        _ => format!("M0 0L-{s:.1} {0:.1}L-{s:.1} -{0:.1}Z", s / 2.0),
    };
    format!("<path transform=\"translate({:.1} {:.1}) rotate({deg:.1})\" d=\"{shape}\" fill=\"{color}\"/>", to.0, to.1)
}

/// 묶음 안의 개체는 이동·확대·회전 행렬로 놓인다. 행렬(a b x / c d y)과 원래 크기에서 자리와 크기를 푼다.
pub fn settle(b: &mut Obj, list: &[[f64; 6]], w: f64, h: f64) {
    let m = list.iter().fold([1.0, 0.0, 0.0, 0.0, 1.0, 0.0], |a: [f64; 6], b| {
        let at = |r: usize, c: usize| a[r] * b[c] + a[r + 1] * b[c + 3] + if c == 2 { a[r + 2] } else { 0.0 };
        [at(0, 0), at(0, 1), at(0, 2), at(3, 0), at(3, 1), at(3, 2)]
    });
    let sx = m[0].hypot(m[3]);
    let sy = if sx > 0.0 { (m[0] * m[4] - m[1] * m[3]) / sx } else { m[4] };
    let (cx, cy) = (m[0] * w / 2.0 + m[1] * h / 2.0 + m[2], m[3] * w / 2.0 + m[4] * h / 2.0 + m[5]);
    if ![sx, sy, cx, cy].iter().all(|v| v.is_finite()) {
        return;
    }
    (b.w, b.h) = (w * sx, h * sy.abs());
    (b.x, b.y) = (cx - b.w / 2.0, cy - b.h / 2.0);
    let deg = m[3].atan2(m[0]).to_degrees();
    b.turn = (deg.abs() > 0.1 || sy < 0.0).then_some(Turn { w: b.w, h: b.h, deg, flip: (false, sy < 0.0) });
}

/// 묶음 안의 묶음에 든 개체도 맨 바깥 묶음에서 잰 자리에 놓이므로 한 겹으로 편다.
pub fn group(list: Vec<Obj>) -> What {
    What::Group(list.into_iter().flat_map(|b| if let What::Group(v) = b.what { v } else { vec![b] }).collect())
}

/// 개체의 상자를 채울 내용.
pub fn body(r: &Render, b: &Obj, cx: Cx) -> String {
    let (w, h) = b.turn.map_or((px(b.w), px(b.h)), |t| (px(t.w), px(t.h)));
    let html = match &b.what {
        What::Pic(p) => p.html(),
        What::Shape(s) => s.html(r, w, h, cx),
        What::Group(list) => list
            .iter()
            .map(|c| format!("<span style=\"position:absolute;left:{:.1}px;top:{:.1}px;width:{:.1}px;height:{:.1}px\">{}</span>", px(c.x), px(c.y), px(c.w), px(c.h), body(r, c, cx)))
            .collect(),
        What::Eq(s, size, color) => {
            format!("<span style=\"position:absolute;inset:0;display:grid;place-items:center;font-size:{:.1}px;color:{}\">{}</span>", px(*size), hex(*color), equation(s))
        }
        What::Html(h) => h.clone(),
        What::Lost(m) => return format!("<span class=\"noimg\">{}</span>", esc(m)),
        What::Table(_) | What::None => String::new(),
    };
    let Some(t) = b.turn else { return html };
    let flip = |on: bool| if on { -1 } else { 1 };
    format!(
        "<span style=\"position:absolute;left:{:.1}px;top:{:.1}px;width:{w:.1}px;height:{h:.1}px;transform:rotate({:.1}deg) scale({},{})\">{html}</span>",
        (px(b.w) - w) / 2.0, (px(b.h) - h) / 2.0, t.deg, flip(t.flip.0), flip(t.flip.1)
    )
}

// ───────────────────────── 수식 ─────────────────────────

/// 한글 수식 스크립트 → MathML. 모르는 낱말은 글자 그대로 둔다.
pub fn equation(s: &str) -> String {
    let mut p = Math { t: tokens(s), i: 0, upright: false, deep: 0 };
    let mut o = String::new();
    // 짝이 없는 닫는 괄호에서 멈추지 않는다.
    while p.i < p.t.len() {
        o += &p.list();
        p.i += 1;
    }
    format!("<math title=\"{}\">{o}</math>", esc(s.trim()))
}

struct Math {
    t: Vec<String>,
    i: usize,
    upright: bool,
    deep: usize,
}

fn tokens(s: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        let mut take = |on: fn(char) -> bool| {
            let mut w = c.to_string();
            while let Some(c) = it.next_if(|c| on(*c)) {
                w.push(c);
            }
            w
        };
        if c.is_ascii_alphabetic() {
            v.push(take(|c| c.is_ascii_alphabetic()));
        } else if c.is_ascii_digit() {
            v.push(take(|c| c.is_ascii_digit() || c == '.'));
        } else if c == '"' {
            let w: String = it.by_ref().take_while(|c| *c != '"').collect();
            v.push(format!("\"{w}"));
        } else if !c.is_whitespace() {
            let two = it.peek().map(|n| format!("{c}{n}")).filter(|t| matches!(t.as_str(), "<=" | ">=" | "!=" | "==" | "->" | "<<" | ">>" | "+-" | "-+"));
            if two.is_some() {
                it.next();
            }
            v.push(two.unwrap_or(c.to_string()));
        }
    }
    v
}

const GREEK: &str = "alpha α beta β gamma γ delta δ epsilon ε zeta ζ eta η theta θ iota ι kappa κ lambda λ mu μ nu ν xi ξ omicron ο pi π rho ρ sigma σ tau τ upsilon υ phi φ chi χ psi ψ omega ω";
const SIGNS: &str = "times × div ÷ cdot · pm ± mp ∓ plusminus ± minusplus ∓ inf ∞ infty ∞ partial ∂ nabla ∇ leq ≤ le ≤ geq ≥ ge ≥ neq ≠ ne ≠ approx ≈ sim ∼ simeq ≃ cong ≅ equiv ≡ propto ∝ \
    in ∈ owns ∋ notin ∉ subset ⊂ supset ⊃ subseteq ⊆ supseteq ⊇ cup ∪ cap ∩ union ∪ inter ∩ emptyset ∅ forall ∀ exist ∃ therefore ∴ because ∵ angle ∠ triangle △ bot ⊥ perp ⊥ parallel ∥ \
    rarrow → larrow ← lrarrow ↔ uparrow ↑ downarrow ↓ to → cdots ⋯ ldots … dots … vdots ⋮ ddots ⋱ prime ′ deg ° circ ∘ bullet • ast ∗ star ⋆ oplus ⊕ otimes ⊗ odot ⊙ hbar ℏ ell ℓ aleph ℵ \
    land ∧ lor ∨ wedge ∧ vee ∨ lnot ¬ dagger † vert | mid ∣ lbrace { rbrace } <= ≤ >= ≥ != ≠ == ≡ -> → << ≪ >> ≫ +- ± -+ ∓ - −";
const BIG: &str = "sum ∑ prod ∏ coprod ∐ int ∫ dint ∬ tint ∭ oint ∮ bigcup ⋃ bigcap ⋂ lim lim";
const OVER: &str = "bar ‾ vec → hat ^ dot ˙ ddot ¨ tilde ~ acute ´ grave ` check ˇ dyad ↔ arch ⌒ under _";
const FUNCS: &str = " sin cos tan cot sec csc cosec sinh cosh tanh arcsin arccos arctan log ln lg exp max min det gcd mod dim ker arg sup ";

/// "이름 글자 이름 글자 …" 목록에서 찾는다.
fn find(list: &'static str, name: &str) -> Option<&'static str> {
    let mut it = list.split_whitespace();
    while let (Some(k), Some(v)) = (it.next(), it.next()) {
        if k == name {
            return Some(v);
        }
    }
    None
}

impl Math {
    fn peek(&self) -> &str {
        self.t.get(self.i).map_or("}", String::as_str)
    }

    fn next(&mut self) -> String {
        self.i += 1;
        self.t.get(self.i - 1).cloned().unwrap_or_default()
    }

    fn is(&self, word: &str) -> bool {
        self.peek().eq_ignore_ascii_case(word)
    }

    /// 닫는 괄호나 줄·칸 나눔까지의 항들.
    fn list(&mut self) -> String {
        let mut v: Vec<String> = vec![];
        while self.i < self.t.len() && !matches!(self.peek(), "}" | "#" | "&") && !self.is("right") {
            if self.is("over") || self.is("atop") {
                let line = if self.is("atop") { " linethickness=\"0\"" } else { "" };
                self.i += 1;
                let (a, b) = (v.pop().unwrap_or_default(), self.term());
                v.push(format!("<mfrac{line}><mrow>{a}</mrow><mrow>{b}</mrow></mfrac>"));
            } else {
                let t = self.term();
                v.push(t);
            }
        }
        v.concat()
    }

    /// 위·아래 첨자까지 붙은 항 하나.
    fn term(&mut self) -> String {
        let big = find(BIG, &self.peek().to_ascii_lowercase());
        let base = match big {
            Some(s) => {
                self.i += 1;
                format!("<mo{}>{s}</mo>", if s.chars().count() == 1 { " largeop=\"true\"" } else { "" })
            }
            None => self.atom(),
        };
        let (mut sub, mut sup) = (None, None);
        loop {
            let low = self.is("_") || (big.is_some() && self.is("from"));
            if low && sub.is_none() {
                self.i += 1;
                sub = Some(self.atom());
            } else if (self.is("^") || (big.is_some() && self.is("to"))) && sup.is_none() {
                self.i += 1;
                sup = Some(self.atom());
            } else {
                break;
            }
        }
        let row = |s: String| format!("<mrow>{s}</mrow>");
        // 적분의 끝값은 기호 옆에, 나머지 큰 기호는 위아래에 둔다.
        let tall = big.is_some_and(|s| !"∫∬∭∮".contains(s));
        let tag = |a: &'static str, b: &'static str| if tall { b } else { a };
        match (sub, sup) {
            (None, None) => base,
            (Some(a), None) => format!("<{0}>{1}{2}</{0}>", tag("msub", "munder"), row(base), row(a)),
            (None, Some(b)) => format!("<{0}>{1}{2}</{0}>", tag("msup", "mover"), row(base), row(b)),
            (Some(a), Some(b)) => format!("<{0}>{1}{2}{3}</{0}>", tag("msubsup", "munderover"), row(base), row(a), row(b)),
        }
    }

    fn atom(&mut self) -> String {
        // 괄호만 끝없이 여는 수식이 스택을 다 쓰지 못하게 한다.
        self.deep += 1;
        let o = if self.deep > 200 { format!("<mtext>{}</mtext>", esc(&self.next())) } else { self.one() };
        self.deep -= 1;
        o
    }

    fn one(&mut self) -> String {
        if matches!(self.peek(), "}" | "#" | "&") {
            return String::new();
        }
        let t = self.next();
        let low = t.to_ascii_lowercase();
        if let Some(s) = t.strip_prefix('"') {
            return format!("<mtext>{}</mtext>", esc(s));
        }
        match low.as_str() {
            "{" => {
                let was = self.upright;
                let s = self.list();
                // 짝이 안 맞는 right도 넘어간다.
                while self.is("right") || matches!(self.peek(), "#" | "&") {
                    self.i += 1;
                }
                self.i += (self.peek() == "}") as usize;
                self.upright = was;
                return format!("<mrow>{s}</mrow>");
            }
            "~" => return "<mspace width=\".5em\"/>".into(),
            "`" => return "<mspace width=\".17em\"/>".into(),
            "^" | "_" => return String::new(),
            "rm" | "it" => {
                self.upright = low == "rm";
                return String::new();
            }
            "bold" | "big" | "small" | "size" | "font" => return String::new(),
            "sqrt" => {
                let a = self.atom();
                return format!("<msqrt>{a}</msqrt>");
            }
            "root" => {
                let n = self.atom();
                self.i += self.is("of") as usize;
                let a = self.atom();
                return format!("<mroot><mrow>{a}</mrow><mrow>{n}</mrow></mroot>");
            }
            "left" => {
                let a = self.fence();
                let s = self.list();
                let b = if self.is("right") {
                    self.i += 1;
                    self.fence()
                } else {
                    String::new()
                };
                return format!("<mrow>{a}{s}{b}</mrow>");
            }
            "matrix" | "pmatrix" | "bmatrix" | "dmatrix" | "cases" | "pile" | "lpile" | "rpile" | "eqalign" if self.peek() == "{" => return self.grid(&low),
            _ => {}
        }
        if let Some(s) = find(OVER, &low) {
            let a = self.atom();
            let tag = if s == "_" { "munder" } else { "mover" };
            return format!("<{tag} accent=\"true\"><mrow>{a}</mrow><mo stretchy=\"{}\">{s}</mo></{tag}>", matches!(low.as_str(), "bar" | "vec" | "under" | "arch"));
        }
        if let Some(s) = find(SIGNS, &low) {
            return format!("<mo>{}</mo>", esc(s));
        }
        if let Some(s) = find(GREEK, &low) {
            let up = t.starts_with(|c: char| c.is_ascii_uppercase());
            return format!("<mi>{}</mi>", if up { s.to_uppercase() } else { s.into() });
        }
        let first = t.chars().next().unwrap_or(' ');
        if FUNCS.contains(&format!(" {low} ")) {
            format!("<mi>{low}</mi><mspace width=\".1em\"/>")
        } else if first.is_ascii_digit() {
            format!("<mn>{}</mn>", esc(&t))
        } else if first.is_ascii_alphabetic() {
            // 한 글자짜리 mi는 기울임꼴이 된다. 한글 수식의 로마자도 그렇다.
            let plain = if self.upright { " mathvariant=\"normal\"" } else { "" };
            t.chars().map(|c| format!("<mi{plain}>{c}</mi>")).collect()
        } else if first.is_alphabetic() {
            format!("<mtext>{}</mtext>", esc(&t))
        } else {
            format!("<mo stretchy=\"false\">{}</mo>", esc(&t))
        }
    }

    /// `left`와 `right` 뒤에 오는 괄호. 마침표는 괄호가 없다는 뜻이다.
    fn fence(&mut self) -> String {
        if self.i >= self.t.len() {
            return String::new();
        }
        let t = self.next();
        let s = match t.to_ascii_lowercase().as_str() {
            "." => return String::new(),
            "lbrace" => "{".into(),
            "rbrace" => "}".into(),
            "vert" | "line" => "|".into(),
            "dline" => "‖".into(),
            _ => t,
        };
        format!("<mo stretchy=\"true\">{}</mo>", esc(&s))
    }

    /// `matrix{a & b # c & d}`
    fn grid(&mut self, kind: &str) -> String {
        self.i += 1;
        let mut rows = String::from("<mtr><mtd>");
        while self.i < self.t.len() && self.peek() != "}" {
            rows += &self.list();
            match self.peek() {
                "&" => rows += "</mtd><mtd>",
                "#" => rows += "</mtd></mtr><mtr><mtd>",
                "}" => break,
                _ => {}
            }
            self.i += 1;
        }
        self.i += 1;
        let (a, b) = match kind {
            "pmatrix" => ("(", ")"),
            "bmatrix" => ("[", "]"),
            "dmatrix" => ("|", "|"),
            "cases" => ("{", ""),
            _ => ("", ""),
        };
        let mo = |s: &str| if s.is_empty() { String::new() } else { format!("<mo stretchy=\"true\">{s}</mo>") };
        let left = if matches!(kind, "cases" | "lpile" | "eqalign") { " style=\"text-align:left\"" } else { "" };
        format!("<mrow>{}<mtable{left}>{rows}</mtd></mtr></mtable>{}</mrow>", mo(a), mo(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equations_become_mathml() {
        let plain = |s: &str| {
            let m = equation(s);
            m[m.find('>').unwrap() + 1..].replace(" mathvariant=\"normal\"", "").replace("</math>", "")
        };
        assert_eq!(plain("a over b"), "<mfrac><mrow><mi>a</mi></mrow><mrow><mi>b</mi></mrow></mfrac>");
        assert_eq!(plain("x^2 _i"), "<msubsup><mrow><mi>x</mi></mrow><mrow><mi>i</mi></mrow><mrow><mn>2</mn></mrow></msubsup>");
        assert!(plain("sum from {k=1} to n k").starts_with("<munderover><mrow><mo largeop=\"true\">∑</mo></mrow><mrow><mrow><mi>k</mi>"));
        assert!(plain("LEFT ( matrix{1&2#3&4} RIGHT )").contains("<mtr><mtd><mn>3</mn></mtd><mtd><mn>4</mn></mtd></mtr>"));
        assert!(plain("\"<b>\" Omega").contains("&lt;b&gt;</mtext><mi>Ω</mi>"));
        // 짝이 안 맞거나 끝없이 여는 수식도 글자를 잃지 않고 끝난다.
        assert!(plain("} right ) z").contains("<mi>z</mi>"));
        for s in ["{".repeat(50_000), "sqrt ".repeat(50_000), "left ( ".repeat(20_000), "matrix{".repeat(20_000), "a over over # & ^ _".into()] {
            equation(&s);
        }
    }

    #[test]
    fn grouped_shapes_settle_by_matrix() {
        // 원점에서 두 배로 키우고 90도 돌린 뒤 (100, 50)만큼 옮긴다.
        let mut b = Obj::default();
        settle(&mut b, &[[1.0, 0.0, 100.0, 0.0, 1.0, 50.0], [0.0, -1.0, 0.0, 1.0, 0.0, 0.0], [2.0, 0.0, 0.0, 0.0, 2.0, 0.0]], 40.0, 10.0);
        assert_eq!((b.w.round(), b.h.round(), b.turn.unwrap().deg.round()), (80.0, 20.0, 90.0));
        assert_eq!((b.x.round(), b.y.round()), (50.0, 80.0));
    }

    #[test]
    fn crops_and_sizes() {
        let png = [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &200u32.to_be_bytes(), &100u32.to_be_bytes()].concat();
        assert_eq!(dims(&png), Some((200.0, 100.0)));
        assert_eq!(dims(&[0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 1, 0xff, 0xc0, 0, 17, 8, 0, 50, 0, 80]), Some((80.0, 50.0)));
        // 전체를 보이는 그림은 단위가 달라도 자르지 않은 것이다.
        assert_eq!(crop([0.0, 0.0, 7000.0, 3500.0], None, || Some(png.clone())), None);
        assert_eq!(crop([7500.0, 0.0, 15000.0, 7500.0], None, || Some(png.clone())), Some([0.5, 0.0, 0.5, 1.0]));
        assert_eq!(crop([0.0, 0.0, 50.0, 100.0], Some((100.0, 100.0)), || None), Some([0.0, 0.0, 0.5, 1.0]));
        assert_eq!(crop([0.0, 0.0, 50.0, 100.0], None, || Some(b"BM".to_vec())), None);
    }
}
