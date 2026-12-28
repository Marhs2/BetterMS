//! 시트를 GPU로 바로 그린다. 보이는 칸만 다루므로 시트 크기와 상관없이 한 화면만큼만 일한다.

use crate::paper::Shot;
use crate::pen::Pen;
use crate::prefs::Tone;
use crate::sheet::{col_name, fit_number, Look, Sheet, Side, View};
use gpui::{fill, font, point, px, quad, rgba, size, App, BorderStyle, Bounds, ContentMask, FontStyle, FontWeight, Hsla, Pixels, SharedString, StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, Window};
use std::collections::HashMap;
use std::ops::Range;

/// 행 번호와 열 이름이 차지하는 폭과 높이
pub const HEAD: [f64; 2] = [52.0, 24.0];
#[cfg(windows)]
pub const FONT: &str = "Malgun Gothic";
#[cfg(target_os = "macos")]
pub const FONT: &str = "Apple SD Gothic Neo";
#[cfg(not(any(windows, target_os = "macos")))]
pub const FONT: &str = "NanumGothic";

/// 문서가 바라는 글꼴. 이 컴퓨터에 없으면 우리 것을 쓴다.
fn family(l: &Look) -> SharedString {
    // 문서의 글꼴은 거의 Windows 글꼴이라, 개발용으로 띄우는 Linux에서는 하나로 통일한다.
    let have = |f: &String| {
        #[cfg(target_os = "macos")]
        return crate::os::has_font(f);
        #[cfg(not(target_os = "macos"))]
        { let _ = f; cfg!(windows) }
    };
    l.font.clone().filter(have).map_or(FONT.into(), Into::into)
}

/// 시험에서 쓰는 글자 놓기. 맥의 `bench_text_system`은 첫 스레드에서만 만들 수 있는데 시험은 스레드를 나눠 돈다.
#[cfg(test)]
pub fn test_text() -> std::sync::Arc<dyn gpui::PlatformTextSystem> {
    #[cfg(target_os = "macos")]
    return std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new());
    #[cfg(not(target_os = "macos"))]
    gpui_platform::bench_text_system()
}

#[derive(Clone, Copy)]
pub struct Theme { pub desk: u32, pub bar: u32, pub line: u32, pub surface: u32, pub ink: u32, pub ink2: u32, pub mark: u32, pub pick: u32, pub accent: u32, pub head: u32, pub head_ink: u32, pub head_line: u32, pub head_on: u32, pub head_on_ink: u32, /** 종이 색. 어두운 화면에서도 따로 고르지 않으면 희다. */ pub tone: Tone }

/// 지금 앱의 엑셀 색을 그대로 옮겼다.
const LIGHT: Theme = Theme { desk: 0xd8e8e0ff, bar: 0xb9d6c7ff, line: 0xb0ccc1ff, surface: 0xffffffff, ink: 0x1a1f28ff, ink2: 0x4b5462ff, mark: 0x0e7a48ff, pick: 0xd4ebddff, accent: 0x0e7a48ff, head: 0xf1f3f5ff, head_ink: 0x4c5563ff, head_line: 0xd5d9deff, head_on: 0xc8dad0ff, head_on_ink: 0x0b3d25ff, tone: Tone::White };
const DARK: Theme = Theme { desk: 0x1e2828ff, bar: 0x0f1615ff, line: 0x3c4d4fff, surface: 0x282b32ff, ink: 0xeceff4ff, ink2: 0xb3bbc7ff, mark: 0x96bea4ff, pick: 0x2e463fff, accent: 0x0e7a48ff, head: 0x2d3138ff, head_ink: 0xb3bac5ff, head_line: 0x42474fff, head_on: 0x285c43ff, head_on_ink: 0xffffffff, tone: Tone::White };

/// Word 문서를 열었을 때
const WORD_LIGHT: Theme = Theme { desk: 0xd8e3f7ff, bar: 0xb9cdf0ff, line: 0xb0c4e5ff, mark: 0x1f5fd0ff, pick: 0xd4e4ffff, accent: 0x1f5fd0ff, ..LIGHT };
const WORD_DARK: Theme = Theme { desk: 0x1e2534ff, bar: 0x0f141dff, line: 0x3d4960ff, mark: 0x93b4edff, pick: 0x2f3f5cff, accent: 0x1f5fd0ff, ..DARK };

/// PowerPoint 문서를 열었을 때
const SHOW_LIGHT: Theme = Theme { desk: 0xf5e5dbff, bar: 0xecd0beff, line: 0xddc7b9ff, mark: 0xc4461dff, pick: 0xfee6d4ff, accent: 0xc4461dff, ..LIGHT };
const SHOW_DARK: Theme = Theme { desk: 0x2d2725ff, bar: 0x1a1513ff, line: 0x534b4bff, mark: 0xe9a996ff, pick: 0x544238ff, accent: 0xc4461dff, ..DARK };

/// PDF를 열었을 때
const PDF_LIGHT: Theme = Theme { desk: 0xf3e3e5ff, bar: 0xe9cacfff, line: 0xdcc3c7ff, mark: 0xb0213bff, pick: 0xfcdfe3ff, accent: 0xb0213bff, ..LIGHT };
const PDF_DARK: Theme = Theme { desk: 0x2c2627ff, bar: 0x191314ff, line: 0x524a4cff, mark: 0xeba5afff, pick: 0x53373cff, accent: 0xb0213bff, ..DARK };

/// 한글 문서를 열었을 때
const HWP_LIGHT: Theme = Theme { desk: 0xd9e8f2ff, bar: 0xbbd6e8ff, line: 0xb2ccddff, mark: 0x0a6f9eff, pick: 0xd6ebf7ff, accent: 0x0a6f9eff, ..LIGHT };
const HWP_DARK: Theme = Theme { desk: 0x1e2831ff, bar: 0x10161cff, line: 0x3d4d5cff, mark: 0x94b9d1ff, pick: 0x2f4656ff, accent: 0x0a6f9eff, ..DARK };

/// 연 문서가 없을 때
const HOME_LIGHT: Theme = Theme { desk: 0xeceff4ff, bar: 0xdce2eaff, line: 0xd0d6e0ff, mark: 0x3b4a63ff, pick: 0xf2f5faff, accent: 0x3b4a63ff, ..LIGHT };
const HOME_DARK: Theme = Theme { desk: 0x1f222aff, bar: 0x101217ff, line: 0x3f4553ff, mark: 0x9ba4b2ff, pick: 0x323846ff, accent: 0x3b4a63ff, ..DARK };

/// 엔진이 말하는 문서 종류의 색
pub fn theme(kind: &str, dark: bool) -> Theme {
    let [light, night] = match kind {
        "xlsx" => [LIGHT, DARK],
        "docx" => [WORD_LIGHT, WORD_DARK],
        "pptx" => [SHOW_LIGHT, SHOW_DARK],
        "hwp" => [HWP_LIGHT, HWP_DARK],
        "pdf" => [PDF_LIGHT, PDF_DARK],
        _ => [HOME_LIGHT, HOME_DARK],
    };
    if dark { night } else { light }
}

/// 한 화면을 그리는 데 필요한 것
#[derive(Clone, Copy)]
pub struct Frame {
    pub zoom: f64,
    /// 고정하지 않은 부분이 밀린 만큼(화면 px)
    pub scroll: [f64; 2],
    /// 고른 범위: [첫 행, 첫 열, 끝 행, 끝 열]
    pub sel: [u32; 4],
    /// 움직이는 중인 고른 범위의 테두리: 시트 자리의 [왼쪽, 위, 오른쪽, 아래]
    pub ring: [f64; 4],
    /// 옅게 칠할 줄과 열
    pub cross: Option<[u32; 2]>,
    pub theme: Theme,
}

impl Frame {
    /// 시트 자리 → 격자 안의 화면 자리. axis: 0 가로, 1 세로
    pub fn place(&self, s: &Sheet, axis: usize, p: f64) -> f64 {
        let f = s.edge(axis);
        if p < f || f > 0.0 && p == f { p * self.zoom } else { (p * self.zoom - self.scroll[axis]).max(f * self.zoom) }
    }
    /// 화면 자리에 있는 열이나 행
    pub fn hit(&self, s: &Sheet, axis: usize, p: f64) -> u32 {
        let p = if p < s.edge(axis) * self.zoom { p } else { p + self.scroll[axis] };
        let (a, n) = if axis == 0 { (&s.cols, s.count[1]) } else { (&s.lines, s.count[0]) };
        a.at(p.max(0.0) / self.zoom, n)
    }
    /// 칸이 놓인 화면 자리: [왼쪽, 위, 오른쪽, 아래]
    pub fn cell(&self, s: &Sheet, [r0, c0, r1, c1]: [u32; 4]) -> [f64; 4] {
        [self.place(s, 0, s.cols.pos(c0)), self.place(s, 1, s.lines.pos(r0)), self.place(s, 0, s.cols.pos(c1 + 1)), self.place(s, 1, s.lines.pos(r1 + 1))]
    }
    /// 머리글의 필터 단추가 놓인 자리: [왼쪽, 위, 한 변]
    fn knob(&self, s: &Sheet, r: u32, c: u32) -> Option<[f64; 3]> {
        let n = (17.0f64).min(s.lines.size(r) - 3.0).min(s.cols.size(c) - 3.0) * self.zoom;
        let [_, _, x, y] = self.cell(s, [r, c, r, c]);
        (n > 5.0).then_some([x - n - 2.0 * self.zoom, y - n - 2.0 * self.zoom, n])
    }
    /// 이 자리에 있는 필터 단추의 표와 열
    pub fn button(&self, s: &Sheet, p: [f64; 2]) -> Option<(usize, u32)> {
        let (c, r) = (self.hit(s, 0, p[0]), self.hit(s, 1, p[1]));
        let t = s.tables.iter().position(|t| s.shown(t.at[0]) == Some(r) && (t.at[1]..=t.at[3]).contains(&c))?;
        self.knob(s, r, c).filter(|k| p[0] >= k[0] && p[1] >= k[1] && p[0] <= k[0] + k[2] && p[1] <= k[1] + k[2]).map(|_| (t, c))
    }
}

impl Sheet {
    /// 고정한 부분이 끝나는 자리. axis: 0 가로, 1 세로
    pub fn edge(&self, axis: usize) -> f64 {
        if axis == 0 { self.cols.pos(self.freeze[1]) } else { self.lines.pos(self.freeze[0]) }
    }
    /// 칸 하나이거나 합친 칸 하나
    pub fn single(&self, at: [u32; 4]) -> bool {
        (at[0], at[1]) == (at[2], at[3]) || self.merges.contains(&at)
    }
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Bounds<Pixels> {
    Bounds { origin: point(px(x as f32), px(y as f32)), size: size(px(w.max(0.0) as f32), px(h.max(0.0) as f32)) }
}

fn run(len: usize, family: SharedString, l: &Look, color: Hsla) -> TextRun {
    let mut f = font(family);
    if l.bold { f.weight = FontWeight::BOLD }
    if l.italic { f.style = FontStyle::Italic }
    TextRun { len, font: f, color, background_color: None, underline: l.under.then_some(UnderlineStyle { thickness: px(1.0), color: None, wavy: false }), strikethrough: l.strike.then_some(StrikethroughStyle { thickness: px(1.0), color: None }) }
}

/// 글 한 줄의 폭(배율 1)
pub fn measure(text: &str, l: &Look, window: &Window) -> f64 {
    f32::from(shape(window.text_system(), text, l).width()) as f64
}
pub fn shape(ts: &gpui::WindowTextSystem, text: &str, l: &Look) -> gpui::ShapedLine {
    let k = run(text.len(), family(l), l, rgba(0xff).into());
    ts.shape_line(text.to_string().into(), px(l.size), &[k], None)
}

/// 가운데에 놓는 짧은 글
fn label(text: SharedString, at: Bounds<Pixels>, bold: bool, color: u32, window: &mut Window, cx: &mut App) {
    let r = run(text.len(), FONT.into(), &Look { bold, ..Look::default() }, rgba(color).into());
    let line = window.text_system().shape_line(text, px(12.0), &[r], None);
    let x = at.origin.x + (at.size.width - line.width()) / 2.0;
    let _ = line.paint(point(x, at.origin.y), at.size.height, TextAlign::Left, None, window, cx);
}

pub fn paint(s: &Sheet, v: Frame, hits: &[(u32, u32)], shots: &HashMap<u32, Shot>, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (left, top) = (f32::from(b.origin.x) as f64 + HEAD[0], f32::from(b.origin.y) as f64 + HEAD[1]);
    let (w, h) = (f32::from(b.size.width) as f64 - HEAD[0], f32::from(b.size.height) as f64 - HEAD[1]);
    let (mut t, z) = (v.theme, v.zoom);
    // 어두운 종이 위에서는 고른 칸의 테두리가 더 밝아야 보인다.
    if t.tone == Tone::Dark { t = Theme { accent: 0x35c184ff, head: DARK.head, head_ink: DARK.head_ink, head_line: DARK.head_line, head_on: DARK.head_on, head_on_ink: DARK.head_on_ink, ..t } }
    let v = Frame { theme: t, ..v };
    window.paint_quad(fill(b, rgba(t.tone.paper())));
    let [fy, fx] = s.freeze;
    let (ex, ey) = ((s.edge(0) * z).min(w), (s.edge(1) * z).min(h));
    // 고정한 쪽은 밀리지 않고, 나머지는 그 뒤에서 밀린다.
    let xs = [(0..fx, 0.0, 0.0, ex), (v.hit(s, 0, ex)..s.count[1], v.scroll[0], ex, w)];
    let ys = [(0..fy, 0.0, 0.0, ey), (v.hit(s, 1, ey)..s.count[0], v.scroll[1], ey, h)];
    for (cols, sx, x0, x1) in &xs {
        for (rows, sy, y0, y1) in &ys {
            if x1 <= x0 || y1 <= y0 { continue }
            let pane = Pane { s, v, hits, x: left - sx, y: top - sy, cols: cols.start..(s.cols.at((x1 + sx) / z, s.count[1]) + 1).min(cols.end), rows: rows.start..(s.lines.at((y1 + sy) / z, s.count[0]) + 1).min(rows.end), lines: s.grid && z > 0.3 };
            window.with_content_mask(Some(ContentMask { bounds: rect(left + x0, top + y0, x1 - x0, y1 - y0) }), |window| { let ts = window.text_system().clone(); pane.paint(&mut Pen::Screen(window, cx, ts)); pane.figs(shots, rect(left + x0, top + y0, x1 - x0, y1 - y0), window); pane.marks([left, top], window) });
        }
    }
    // 고정선
    let cut = rgba(0xa9b0baff);
    if fx > 0 { window.paint_quad(fill(rect(left + ex - 1.0, top, 1.0, h), cut)) }
    if fy > 0 { window.paint_quad(fill(rect(left, top + ey - 1.0, w, 1.0), cut)) }

    // 고른 칸
    let [x0, y0, x1, y1] = [0, 1, 0, 1].map({ let mut k = 0; move |a| { k += 1; v.place(s, a, v.ring[k - 1]) } });
    let one = s.single(v.sel);
    window.with_content_mask(Some(ContentMask { bounds: rect(left, top, w, h) }), |window| {
        let tint = if one { 0 } else { t.accent & !0xff | 0x18 };
        window.paint_quad(quad(rect(left + x0 - 1.0, top + y0 - 1.0, x1 - x0 + 1.0, y1 - y0 + 1.0), px(2.0), rgba(tint), px(2.0), rgba(t.accent), BorderStyle::Solid));
        // 초록 칸 위에서도 보이도록 안쪽에 흰 선을 하나 더 둔다.
        window.paint_quad(gpui::outline(rect(left + x0 + 1.0, top + y0 + 1.0, x1 - x0 - 3.0, y1 - y0 - 3.0), rgba(0xffffffcc), BorderStyle::Solid));
    });

    heads(s, v, [left, top, w, h], &xs, &ys, b, window, cx);
}

type Span = (Range<u32>, f64, f64, f64);

#[allow(clippy::too_many_arguments)]
fn heads(s: &Sheet, v: Frame, [left, top, w, h]: [f64; 4], xs: &[Span; 2], ys: &[Span; 2], b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let (t, z) = (v.theme, v.zoom);
    let (hw, hh) = (HEAD[0], HEAD[1]);
    let cut: Vec<[u32; 2]> = s.tables.iter().filter(|t| !t.rules.is_empty() || !t.on.is_empty()).map(|t| [t.at[0], t.at[2]]).collect();
    let sorted = s.tables.iter().any(|t| t.sort.is_some());
    window.paint_layer(|window| {
        window.paint_quad(fill(rect(left - hw, top - hh, hw + w, hh), rgba(t.head)));
        window.paint_quad(fill(rect(left - hw, top - hh, hw, hh + h), rgba(t.head)));
    });
    for (axis, spans) in [xs, ys].into_iter().enumerate() {
        let (a, n, on) = if axis == 0 { (&s.cols, s.count[1], v.sel[1]..=v.sel[3]) } else { (&s.lines, s.count[0], v.sel[0]..=v.sel[2]) };
        for (range, scroll, from, to) in spans {
            if to <= from { continue }
            let clip = if axis == 0 { rect(left + from, top - hh, to - from, hh) } else { rect(left - hw, top + from, hw, to - from) };
            window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                // 글자가 겹칠 만큼 작아지면 몇 칸에 하나씩만 적는다.
                let (min, one) = (if axis == 0 { 22.0 } else { 13.0 }, a.size * z);
                let each = [1u32, 2, 5, 10, 20, 50, 100].into_iter().find(|k| *k as f64 * one >= min).unwrap_or(200);
                for i in range.start / each * each..(a.at((to + scroll) / z, n) + 1).min(range.end) {
                    if i % each != 0 { continue }
                    let (p, len) = (a.pos(i) * z - scroll, (a.pos((i + each).min(n)) - a.pos(i)) * z);
                    if len <= 0.0 { continue }
                    let at = if axis == 0 { rect(left + p - 1.0, top - hh, len + 1.0, hh) } else { rect(left - hw, top + p - 1.0, hw, len + 1.0) };
                    let on = *on.start() < i + each && i <= *on.end();
                    let edge = if axis == 0 { gpui::Edges { right: px(1.0), bottom: px(1.0), ..Default::default() } } else { gpui::Edges { bottom: px(1.0), right: px(1.0), ..Default::default() } };
                    window.paint_quad(quad(at, px(0.0), rgba(if on { t.head_on } else { t.head }), edge, rgba(t.head_line), BorderStyle::Solid));
                    let (r, kept) = if axis == 1 { let r = s.file(i); (r, cut.iter().any(|t| r > t[0] && r <= t[1] + 1)) } else { (i, false) };
                    if len > 11.0 { label(if axis == 0 { col_name(i).into() } else { (r + 1).to_string().into() }, at, on, if on { t.head_on_ink } else if kept { t.mark } else { t.head_ink }, window, cx) }
                    // 바로 앞에 숨은 행이나 열이 있다.
                    let gap = each == 1 && if axis == 0 { i > 0 && s.cols.size(i - 1) == 0.0 } else { !kept && !sorted && r != i.checked_sub(1).map_or(0, |i| s.file(i) + 1) };
                    if gap { window.paint_quad(fill(if axis == 0 { rect(left + p - 1.0, top - hh, 2.0, hh) } else { rect(left - hw, top + p - 1.0, hw, 2.0) }, rgba(t.mark))) }
                }
            });
        }
    }
    window.paint_quad(quad(Bounds { origin: b.origin, size: size(px(hw as f32), px(hh as f32)) }, px(0.0), rgba(t.head), gpui::Edges { right: px(1.0), bottom: px(1.0), ..Default::default() }, rgba(t.head_line), BorderStyle::Solid));
}

/// 고정선으로 나뉜 넷 가운데 하나
pub struct Pane<'a> {
    pub s: &'a Sheet,
    pub v: Frame,
    pub hits: &'a [(u32, u32)],
    /// 시트의 (0, 0)이 놓이는 화면 자리
    pub x: f64,
    pub y: f64,
    pub cols: Range<u32>,
    pub rows: Range<u32>,
    /// 눈금선을 그린다.
    pub lines: bool,
}

/// 글을 그릴 칸: (칸, 놓을 상자, 넘칠 수 있는 왼쪽 끝과 오른쪽 끝, 링크인지)
struct Put<'a>(View<'a>, [f64; 4], [f64; 2], bool);

impl Pane<'_> {
    /// 화면에서만 보이는 것: 고른 칸의 줄과 열, 메모가 있는 칸, 필터 단추
    fn marks(&self, [left, top]: [f64; 2], window: &mut Window) {
        let (s, v, t) = (self.s, self.v, self.v.theme);
        if let Some([r, c]) = v.cross {
            let (tint, [x0, y0, x1, y1]) = (rgba(t.accent & !0xff | 0x14), self.spot([self.rows.start, self.cols.start, self.rows.end.max(1) - 1, self.cols.end.max(1) - 1]));
            if self.rows.contains(&r) { let [_, a, _, b] = self.spot([r, 0, r, 0]); window.paint_quad(fill(rect(x0, a, x1 - x0, b - a), tint)) }
            if self.cols.contains(&c) { let [a, _, b, _] = self.spot([0, c, 0, c]); window.paint_quad(fill(rect(a, y0, b - a, y1 - y0), tint)) }
        }
        for (r, c) in s.notes.keys() {
            let Some(i) = s.shown(*r).filter(|i| self.rows.contains(i) && self.cols.contains(c) && s.cols.size(*c) > 0.0) else { continue };
            let [_, y, x, _] = self.spot([i, *c, i, *c]);
            let n = (6.0 * v.zoom).clamp(4.0, 10.0) as u32;
            for k in 0..n { window.paint_quad(fill(rect(x - (n - k) as f64 - 1.0, y + k as f64, (n - k) as f64, 1.0), rgba(0xe03e2dff))) }
        }
        for t0 in &s.tables {
            let Some(r) = s.shown(t0.at[0]).filter(|r| self.rows.contains(r)) else { continue };
            for c in t0.at[1].max(self.cols.start)..(t0.at[3] + 1).min(self.cols.end) {
                let Some([x, y, n]) = v.knob(s, r, c) else { continue };
                let (on, sort) = (t0.rules.contains_key(&c) || t0.on.contains(&c), t0.sort.filter(|s| s.0 == c));
                let b = rect(left + x, top + y, n, n);
                window.paint_quad(quad(b, px((n * 0.2) as f32), rgba(if on { t.accent } else { 0xffffffff }), px(1.0), rgba(if on { t.accent } else { 0x8a94a3ff }), BorderStyle::Solid));
                // 거른 열은 깔때기 모양의 줄 셋, 정렬한 열은 화살표, 아니면 아래를 가리키는 세모
                let ink = rgba(if on { 0xffffffff } else if sort.is_some() { t.accent } else { 0x4b5462ff });
                let (mid, u) = (left + x + n / 2.0, n / 17.0);
                let bars: &[(f64, f64)] = match sort { Some((_, false)) => &[(4.5, 1.5), (6.0, 4.5), (7.5, 7.5), (9.0, 1.5), (10.5, 1.5)], Some(_) => &[(5.0, 1.5), (6.5, 1.5), (8.0, 7.5), (9.5, 4.5), (11.0, 1.5)], None if on => &[(4.5, 9.0), (7.5, 6.0), (10.5, 2.5)], None => &[(6.0, 7.5), (7.5, 4.5), (9.0, 1.5)] };
                for (y1, w) in bars { window.paint_quad(fill(rect(mid - w * u / 2.0, top + y + y1 * u, w * u, 1.6 * u), ink)) }
            }
        }
    }

    /// 칸들이 놓인 상자: [왼쪽, 위, 오른쪽, 아래]
    fn spot(&self, [r0, c0, r1, c1]: [u32; 4]) -> [f64; 4] {
        let z = self.v.zoom;
        [self.x + self.s.cols.pos(c0) * z, self.y + self.s.lines.pos(r0) * z, self.x + self.s.cols.pos(c1 + 1) * z, self.y + self.s.lines.pos(r1 + 1) * z]
    }

    /// 이쪽에 보이는 그림: (번호, 놓이는 자리)
    pub fn seen(&self, [l, t, r, b]: [f64; 4]) -> impl Iterator<Item = (usize, [f64; 4])> + '_ {
        let z = self.v.zoom;
        (0..self.s.figs.len()).filter_map(move |i| Some((i, self.s.place(i)?))).map(move |(i, p)| (i, [self.x + p[0] * z, self.y + p[1] * z, self.x + p[2] * z, self.y + p[3] * z]))
            .filter(move |(_, p)| p[0] < r && p[2] > l && p[1] < b && p[3] > t)
    }
    fn figs(&self, shots: &HashMap<u32, Shot>, clip: Bounds<Pixels>, window: &mut Window) {
        let Some(d) = &self.s.art else { return };
        let (o, e) = (clip.origin, clip.bottom_right());
        for (i, p) in self.seen([o.x, o.y, e.x, e.y].map(|n| f32::from(n) as f64)) {
            // 층(`paint_layer`)으로 묶으면 그 안에서는 글자를 먼저, 그림 조각을 나중에 그려 도형의 테두리가 글자를 가린다.
            crate::paper::page(d, &d.pages[i], [p[0] as f32, p[1] as f32], self.v.zoom as f32, self.v.theme, ([0; 2], &[], 0, &[]), shots, clip, window);
        }
    }

    pub fn paint(&self, pen: &mut Pen) {
        let (s, z, cols, rows) = (self.s, self.v.zoom, &self.cols, &self.rows);
        if cols.is_empty() || rows.is_empty() { return }
        let [x0, y0, x1, y1] = self.spot([rows.start, cols.start, rows.end - 1, cols.end - 1]);
        // shortcut: 합친 칸을 매번 모두 훑는다. 수십만 개를 합친 파일이 느리면 행으로 정렬해 둔다.
        let merges: Vec<[u32; 4]> = s.merges.iter().copied().filter(|m| m[0] < rows.end && m[2] >= rows.start && m[1] < cols.end && m[3] >= cols.start).collect();
        let merged = |r: u32, c: u32| merges.iter().find(|m| m[0] <= r && r <= m[2] && m[1] <= c && c <= m[3]).copied();

        let mut puts: Vec<Put> = vec![];
        let mut boxes: Vec<([f64; 4], usize)> = vec![];
        for r in rows.clone().filter(|r| s.lines.size(*r) > 0.0) {
            let row = s.row(r);
            // 화면 밖 칸의 글이 안으로 넘쳐 들어올 수 있어 양옆으로 글이 있는 칸을 하나씩 더 본다.
            let (mut a, mut b) = (s.from(r, cols.start), s.from(r, cols.end));
            while a > row.start { a -= 1; if !s.view(a).text.is_empty() { break } }
            while b < row.end { b += 1; if !s.view(b - 1).text.is_empty() { break } }
            for i in a..b {
                let c = s.view(i);
                if merged(r, c.c).is_some() { continue }
                let at = self.spot([r, c.c, r, c.c]);
                if at[2] <= at[0] { continue }
                boxes.push((at, c.s));
                if c.text.is_empty() || s.look(c.s).turn.is_some() { continue }
                // 옆 칸이 비어 있으면 글이 그 위로 넘친다. 표의 칸이 섞여 보이지 않게 세로 테두리는 넘지 않는다.
                let line = |v: &View, k: usize| s.look(v.s).line[k].is_some();
                let right = (i..row.end).take(41).find_map(|j| { let v = s.view(j); if j > i && (!v.text.is_empty() || line(&v, 0)) { Some(v.c) } else { line(&v, 1).then_some(v.c + 1) } }).unwrap_or(c.c + 40).min(s.count[1]);
                let left = (row.start.max(i.saturating_sub(40))..=i).rev().find_map(|j| { let v = s.view(j); if j < i && (!v.text.is_empty() || line(&v, 1)) { Some(v.c + 1) } else { line(&v, 0).then_some(v.c) } }).unwrap_or(c.c.saturating_sub(40));
                let stop = merges.iter().filter(|m| m[0] <= r && r <= m[2]).fold((left, right), |t, m| if m[1] > c.c { (t.0, t.1.min(m[1])) } else { (t.0.max(m[3] + 1), t.1) });
                let link = s.links.contains_key(&(s.file(r), c.c));
                puts.push(Put(c, at, [self.x + s.cols.pos(stop.0) * z, self.x + s.cols.pos(stop.1) * z], link));
            }
        }
        for m in &merges {
            let at = self.spot(*m);
            // 첫 행이 숨었어도 값은 남은 줄에 보인다.
            let (r, c) = s.base(m[0], m[1]);
            let (link, c) = (s.links.contains_key(&(r, c)), s.at(r, c));
            boxes.push((at, c.as_ref().map_or(usize::MAX, |c| c.s)));
            if let Some(c) = c.filter(|c| !c.text.is_empty() && s.look(c.s).turn.is_none()) { puts.push(Put(c, at, [at[0], at[2]], link)) }
        }

        let paper = |[l, t, r, b]: [f64; 4]| rect(l - 1.0, t - 1.0, r - l + 1.0, b - t + 1.0);
        pen.layer(|pen| {
            if self.lines {
                let ink = self.v.theme.tone.rule();
                for c in cols.clone().filter(|c| s.cols.size(*c) > 0.0) { pen.fill(rect(self.x + s.cols.pos(c + 1) * z - 1.0, y0, 1.0, y1 - y0), ink) }
                for r in rows.clone().filter(|r| s.lines.size(*r) > 0.0) { pen.fill(rect(x0, self.y + s.lines.pos(r + 1) * z - 1.0, x1 - x0, 1.0), ink) }
            }
        });
        pen.layer(|pen| {
            for (a, b, k) in s.col_look.iter().filter(|k| k.0 < cols.end && k.1 >= cols.start) {
                if let Some(bg) = s.look(*k).bg {
                    let [l, _, r, _] = self.spot([0, (*a).max(cols.start), 0, (*b).min(cols.end - 1)]);
                    pen.fill(rect(l - 1.0, y0, r - l + 1.0, y1 - y0), bg);
                }
            }
        });
        // 칸의 채우기와 테두리는 겹치는 자리가 있어 한 겹씩 차례로 놓는다.
        pen.layer(|pen| {
            let lone = boxes.len() - merges.len();
            for (i, (at, k)) in boxes.iter().enumerate() {
                let look = if *k == usize::MAX { None } else { Some(s.look(*k)) };
                match look.and_then(|l| l.bg) {
                    Some(bg) => pen.fill(paper(*at), bg),
                    // 합친 칸은 안쪽 눈금선을 가린다.
                    None if i >= lone => pen.fill(rect(at[0], at[1], at[2] - at[0] - 1.0, at[3] - at[1] - 1.0), self.v.theme.tone.paper()),
                    None => {}
                }
                if let Some((c, w)) = look.and_then(|l| l.bar) { let c = if self.v.theme.tone == Tone::Dark { Tone::Dark.turn(c) } else { c }; pen.fill(rect(at[0], at[1] + 1.0, (at[2] - at[0] - 1.0) * w as f64, at[3] - at[1] - 3.0), c) }
            }
        });
        let found = |r: u32| { let a = self.hits.partition_point(|h| *h < (r, cols.start)); self.hits[a..].iter().take_while(move |h| h.0 == r && h.1 < cols.end) };
        pen.layer(|pen| {
            // 합친 칸은 첫 칸이 화면 밖이어도 통째로 칠한다.
            let whole = merges.iter().filter(|m| self.hits.binary_search(&(m[0], m[1])).is_ok()).copied();
            for at in rows.clone().flat_map(found).filter(|h| merged(h.0, h.1).is_none()).map(|h| [h.0, h.1, h.0, h.1]).chain(whole) { pen.fill(paper(self.spot(at)), if self.v.theme.tone == Tone::Dark { 0x7a5a00ff } else { 0xffe07aff }) }
        });
        pen.layer(|pen| {
            for (at, k) in boxes.iter().filter(|b| b.1 != usize::MAX) {
                let p = paper(*at);
                let (l, t, w, h) = (f32::from(p.origin.x) as f64, f32::from(p.origin.y) as f64, f32::from(p.size.width) as f64, f32::from(p.size.height) as f64);
                for (i, (n, dash, c)) in s.look(*k).line.iter().enumerate().filter_map(|(i, l)| Some((i, (*l)?))) {
                    let c = self.v.theme.tone.lift(c);
                    let n = (n as f64 * z).clamp(1.0, 6.0);
                    let r = match i { 0 => rect(l, t, n, h), 1 => rect(l + w - n, t, n, h), 2 => rect(l, t, w, n), _ => rect(l, t + h - n, w, n) };
                    if dash {
                        pen.dash(r, i >= 2, c);
                    } else {
                        pen.fill(r, c);
                    }
                }
            }
        });
        // 아주 작게 보면 글은 읽을 수 없으니 그리지 않는다.
        if z >= 0.25 { pen.layer(|pen| for p in &puts { self.write(p, pen) }) }
    }

    fn write(&self, Put(c, [l, t, r, b], [far_l, far_r], link): &Put, pen: &mut Pen) {
        let (look, z) = (self.s.look(c.s), self.v.zoom);
        let em = px((look.size as f64 * z) as f32);
        let high = em * 1.25;
        let own = family(look);
        let fg = if *link { 0x0563c1ff } else { look.fg.unwrap_or(0x000000ff) };
        let ink = (if look.bg.is_some() { fg } else { self.v.theme.tone.lift(fg) }, look.under || *link, look.strike);
        let color: Hsla = rgba(ink.0).into();
        let (pl, pr) = (look.pad[0] as f64 * z, look.pad[1] as f64 * z);
        let room = r - l - pl - pr;
        let y = |tall: Pixels| {
            let free = (b - t) - f32::from(tall) as f64;
            // 칸보다 긴 글은 위쪽부터 보인다. 한 줄은 위아래 여백이 먼저 잘리게 가운데에 놓는다.
            (t - 1.0 + match look.v { _ if free < 0.0 => if tall > high { 0.0 } else { free / 2.0 }, Side::Start => 0.0, Side::Mid => free / 2.0, _ => free }) as f32
        };
        let h = if look.h == Side::Auto { if c.num.is_some() { Side::End } else if c.mid { Side::Mid } else { Side::Start } } else { look.h };
        // 글자마다 다른 모양은 굵기와 색, 밑줄만 따른다.
        // shortcut: 크기는 칸의 것을 쓰고, 인쇄할 때 색은 칸의 것을 쓴다. GPUI는 한 줄에 크기 하나만 받는다.
        let runs = |len: usize| {
            let Some(l) = c.rich.filter(|_| c.num.is_none() && !link) else { return vec![run(len, own.clone(), look, color)] };
            let mut left = len;
            l.iter().map(|(n, l)| { let n = (*n).min(left); left -= n; run(n, family(l), l, rgba(l.fg.map_or(ink.0, |c| if look.bg.is_some() { c } else { self.v.theme.tone.lift(c) })).into()) }).filter(|r| r.len > 0).collect()
        };
        let shape = |text: SharedString, pen: &Pen| { let k = runs(text.len()); pen.ts().shape_line(text, em, &k, None) };

        if look.wrap && (c.num.is_none() || c.text.contains('\n')) {
            // 칸 높이를 채우고도 남을 만큼만 배치한다.
            let text: SharedString = c.text.chars().take(4000).collect::<String>().into();
            let k = runs(text.len());
            let Ok(lines) = pen.ts().shape_text(text, em, &k, Some(px(room.max(1.0) as f32)), None) else { return };
            let tall = lines.iter().fold(px(0.0), |h, l| h + l.size(high).height);
            let align = match h { Side::Mid => TextAlign::Center, Side::End => TextAlign::Right, _ => TextAlign::Left };
            let mut at = y(tall);
            pen.clip(rect(*l, *t, r - l, b - t), |pen| {
                for line in &lines {
                    pen.rows(line, point(px((l + pl) as f32), px(at)), high, align, px(room as f32), ink);
                    at += f32::from(line.size(high).height);
                }
            });
            return;
        }
        let text: SharedString = match c.num {
            Some(n) => fit_number(c.text, n, |t| f32::from(shape(t.to_string().into(), pen).width()) as f64 <= room + 1.0).into_owned().into(),
            // 줄 바꿈을 켜지 않은 칸은 엑셀처럼 한 줄로 보인다.
            None => c.text.chars().take(1000).map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect::<String>().into(),
        };
        let line = shape(text, pen);
        let w = f32::from(line.width()) as f64;
        let x = match h { Side::Mid => l + pl + (room - w) / 2.0, Side::End => r - pr - 1.0 - w, _ => l + pl };
        let spill = c.num.is_none() && look.h != Side::Fill && w > room;
        let (from, to) = if spill { (if h == Side::Start { *l } else { *far_l }, if h == Side::End { *r } else { *far_r }) } else { (*l, *r) };
        // 가운데 맞춘 글이 왼쪽으로 잘리면 첫 글자부터 보인다.
        let x = if spill && h == Side::Mid { x.max(from + pl) } else { x };
        pen.clip(rect(from, *t - 1.0, to - from, b - t), |pen| pen.line(&line, point(px(x as f32), px(y(high))), high, ink));
    }
}
