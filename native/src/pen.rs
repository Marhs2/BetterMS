//! 같은 그리기 코드로 화면에도 그리고 인쇄할 쪽도 만드는 펜.

use gpui::{fill, point, px, quad, rgba, App, BorderStyle, Bounds, ContentMask, Edges, Font, FontId, Pixels, Point, ShapedLine, TextAlign, TextSystem, Window, WindowTextSystem, WrappedLine};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// 종이에 찍을 것. 자리와 크기는 모두 1/96인치이고 네모는 [왼쪽, 위, 너비, 높이]다.
#[derive(Clone, Debug)]
pub enum Mark {
    Fill([f32; 4], u32),
    Text(Text),
    Pic([f32; 4], u32),
    /// 다음 `Clip`까지 이 안에만 찍는다. 없으면 종이 전체다.
    Clip(Option<[f32; 4]>),
}
impl Mark {
    /// `k`배로 줄여 이 자리로 옮긴다.
    pub fn at(self, [x, y]: [f32; 2], k: f32) -> Mark {
        let four = |q: [f32; 4]| [x + q[0] * k, y + q[1] * k, q[2] * k, q[3] * k];
        match self {
            Mark::Fill(q, c) => Mark::Fill(four(q), c),
            Mark::Pic(q, n) => Mark::Pic(four(q), n),
            Mark::Text(t) => Mark::Text(Text { x: x + t.x * k, y: y + t.y * k, size: t.size * k, at: t.at.iter().map(|a| a * k).collect(), ..t }),
            m => m,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Text { pub x: f32, /** 기준선 */ pub y: f32, pub size: f32, pub color: u32, pub font: Font, pub text: String, /** `x`에서 글자마다의 거리 */ pub at: Vec<f32> }

/// 글리프 (글에서의 바이트 자리, 가로 자리)를 글자로 되돌린다. `end`는 마지막 글리프의 오른쪽 끝, `stop`은 이 조각의 글이 끝나는 자리.
/// shortcut: 글자 모양은 프린터 쪽 글꼴이 다시 정하므로 아랍 글자처럼 이어 쓰는 글은 끊겨 보일 수 있다. 문제가 되면 글리프 번호로 찍는다.
pub fn spell(glyphs: &[(usize, f32)], text: &str, stop: usize, end: f32) -> (String, Vec<f32>) {
    let mut starts: Vec<usize> = glyphs.iter().map(|g| g.0).collect();
    starts.sort_unstable();
    let (mut o, mut at) = (String::new(), vec![]);
    for (i, (from, x)) in glyphs.iter().enumerate() {
        // 글자 하나를 여러 글리프로 그린 것은 한 번만 찍는다.
        if i > 0 && glyphs[i - 1].0 == *from { continue }
        let to = starts[starts.partition_point(|s| s <= from)..].first().copied().unwrap_or(stop.max(*from));
        let Some(part) = text.get(*from..to) else { continue };
        let next = glyphs[i + 1..].iter().find(|g| g.0 != *from).map_or(end, |g| g.1);
        let n = part.chars().count();
        // "fi"처럼 붙여 그린 로마자는 폭을 나누고, 겹쳐 쓰는 글자는 뒤에 붙인다.
        let step = if part.is_ascii() { (next - x) / n.max(1) as f32 } else { 0.0 };
        for (k, c) in part.chars().enumerate() { o.push(if c.is_control() { ' ' } else { c }); at.push(if k > 0 && step == 0.0 { next } else { x + step * k as f32 }) }
    }
    (o, at)
}

/// 글꼴 번호의 이름. 없는 글자를 채운 글꼴은 이름을 알 수 없어 기본 글꼴로 두면 Windows가 다시 채운다.
pub fn font_of(ts: &TextSystem, id: FontId) -> Font { ts.get_font_for_id(id).unwrap_or_else(|| gpui::font(crate::grid::FONT)) }

/// 한 칸의 글이 모두 따르는 색, 밑줄, 취소선. 화면에는 이미 글에 들어 있어 종이에만 쓴다.
pub type Ink = (u32, bool, bool);

pub enum Pen<'a> { Screen(&'a mut Window, &'a mut App, Rc<WindowTextSystem>), Paper(&'a mut Vec<Mark>, Rc<WindowTextSystem>, Vec<[f32; 4]>) }

fn four(b: Bounds<Pixels>) -> [f32; 4] { [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from) }

impl Pen<'_> {
    pub fn paper(out: &mut Vec<Mark>, ts: Arc<TextSystem>) -> Pen<'_> { Pen::Paper(out, Rc::new(WindowTextSystem::new(ts)), vec![]) }
    pub fn ts(&self) -> &WindowTextSystem { match self { Pen::Screen(_, _, t) | Pen::Paper(_, t, _) => t } }

    pub fn fill(&mut self, b: Bounds<Pixels>, color: u32) {
        match self { Pen::Screen(w, ..) => w.paint_quad(fill(b, rgba(color))), Pen::Paper(out, ..) => out.push(Mark::Fill(four(b), color)) }
    }

    /// 끊긴 선. `flat`이면 가로다.
    pub fn dash(&mut self, b: Bounds<Pixels>, flat: bool, color: u32) {
        match self {
            Pen::Screen(w, ..) => w.paint_quad(quad(b, px(0.0), rgba(0), if flat { Edges { top: b.size.height, ..Default::default() } } else { Edges { left: b.size.width, ..Default::default() } }, rgba(color), BorderStyle::Dashed)),
            Pen::Paper(out, ..) => {
                let [x, y, w, h] = four(b);
                let (n, len) = (w.min(h), w.max(h));
                for i in 0..(len / (n * 3.0)).ceil() as usize {
                    let (at, d) = (i as f32 * n * 3.0, (n * 2.0).min(len - i as f32 * n * 3.0));
                    out.push(Mark::Fill(if flat { [x + at, y, d, h] } else { [x, y + at, w, d] }, color));
                }
            }
        }
    }

    pub fn layer(&mut self, f: impl FnOnce(&mut Pen)) {
        match self { Pen::Screen(w, cx, t) => w.paint_layer(|w| f(&mut Pen::Screen(w, cx, t.clone()))), Pen::Paper(..) => f(self) }
    }

    pub fn clip(&mut self, b: Bounds<Pixels>, f: impl FnOnce(&mut Pen)) {
        match self {
            Pen::Screen(w, cx, t) => w.with_content_mask(Some(ContentMask { bounds: b }), |w| f(&mut Pen::Screen(w, cx, t.clone()))),
            Pen::Paper(out, _, stack) => {
                let [mut x, mut y, w, h] = four(b);
                let (mut r, mut e) = (x + w, y + h);
                if let Some(o) = stack.last() { (x, y, r, e) = (x.max(o[0]), y.max(o[1]), r.min(o[0] + o[2]), e.min(o[1] + o[3])) }
                let now = [x, y, (r - x).max(0.0), (e - y).max(0.0)];
                stack.push(now);
                out.push(Mark::Clip(Some(now)));
                f(self);
                let Pen::Paper(out, _, stack) = self else { return };
                stack.pop();
                out.push(Mark::Clip(stack.last().copied()));
            }
        }
    }

    pub fn line(&mut self, l: &ShapedLine, at: Point<Pixels>, high: Pixels, ink: Ink) {
        match self {
            Pen::Screen(w, cx, _) => { let _ = l.paint(at, high, TextAlign::Left, None, w, cx); }
            Pen::Paper(..) => {
                let all: Vec<_> = l.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| (r.font_id, g.index, f32::from(g.position.x)))).collect();
                self.words(&all, &l.text, l.text.len(), f32::from(l.width()), at, high, [l.ascent, l.descent, l.font_size], ink);
            }
        }
    }

    /// 여러 줄로 나뉜 글
    pub fn rows(&mut self, l: &WrappedLine, at: Point<Pixels>, high: Pixels, align: TextAlign, room: Pixels, ink: Ink) {
        match self {
            Pen::Screen(w, cx, _) => { let _ = l.paint(at, high, align, Some(Bounds { origin: at, size: gpui::size(room, high) }), w, cx); }
            Pen::Paper(..) => {
                let k = l.unwrapped_layout.clone();
                let mut all: Vec<Vec<_>> = vec![vec![]];
                for (i, r) in k.runs.iter().enumerate() {
                    for (n, g) in r.glyphs.iter().enumerate() {
                        if l.wrap_boundaries().iter().any(|b| (b.run_ix, b.glyph_ix) == (i, n)) { all.push(vec![]) }
                        all.last_mut().unwrap().push((r.font_id, g.index, f32::from(g.position.x)));
                    }
                }
                for i in 0..all.len() {
                    let next = all.get(i + 1).and_then(|n| n.first()).copied();
                    let (row, end, stop) = (&all[i], next.map_or(f32::from(k.width), |n| n.2), next.map_or(l.text.len(), |n| n.1));
                    let from = row.first().map_or(0.0, |g| g.2);
                    let free = f32::from(room) - (end - from);
                    let x = f32::from(at.x) - from + match align { TextAlign::Left => 0.0, TextAlign::Center => free / 2.0, TextAlign::Right => free };
                    self.words(row, &l.text, stop, end, point(px(x), at.y + high * i as f32), high, [k.ascent, k.descent, k.font_size], ink);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn words(&mut self, glyphs: &[(FontId, usize, f32)], text: &str, stop: usize, end: f32, at: Point<Pixels>, high: Pixels, [up, down, size]: [Pixels; 3], (color, under, strike): Ink) {
        let Pen::Paper(out, ts, _) = self else { return };
        let (x, y) = (f32::from(at.x), f32::from(at.y + (high - up - down) / 2.0 + up));
        let mut i = 0;
        while i < glyphs.len() {
            let (id, _, from) = glyphs[i];
            let n = i + glyphs[i..].iter().take_while(|g| g.0 == id).count();
            let part: Vec<_> = glyphs[i..n].iter().map(|g| (g.1, g.2 - from)).collect();
            let (to, last) = glyphs.get(n).map_or((end, stop), |g| (g.2, g.1));
            let (words, steps) = spell(&part, text, last, to - from);
            out.push(Mark::Text(Text { x: x + from, y, size: f32::from(size), color, font: font_of(ts, id), text: words, at: steps }));
            if under { out.push(Mark::Fill([x + from, y + f32::from(down) * 0.45, to - from, 1.0], color)) }
            if strike { out.push(Mark::Fill([x + from, y - f32::from(size) * 0.28, to - from, 1.0], color)) }
            i = n;
        }
    }
}

/// 색을 흰 종이 위에 놓은 색: [빨강, 초록, 파랑]
pub fn on_white(c: u32) -> [u8; 3] {
    let a = c & 0xff;
    [24, 16, 8].map(|s| (((c >> s & 0xff) * a + 255 * (255 - a) + 127) / 255) as u8)
}

/// 쪽 전체를 덮는 그림판. 투명한 그림이 바탕 위에 제대로 놓이게 한다. 점은 파랑, 초록, 빨강, 빈자리 차례다.
pub struct Board { pub w: usize, pub h: usize, pub px: Vec<u8> }

impl Board {
    pub fn new(w: usize, h: usize) -> Board { Board { w, h, px: vec![255; w * h * 4] } }
    fn span(at: f32, len: f32, max: usize) -> Range<usize> { (at.round().max(0.0) as usize).min(max)..((at + len).round().max(0.0) as usize).min(max) }
    fn mix(&mut self, x: usize, y: usize, [b, g, r]: [u8; 3], a: u32) {
        let i = (y * self.w + x) * 4;
        for (o, c) in self.px[i..i + 3].iter_mut().zip([b, g, r]) { *o = ((c as u32 * a + *o as u32 * (255 - a) + 127) / 255) as u8 }
    }
    pub fn fill(&mut self, [x, y, w, h]: [f32; 4], c: u32) {
        for y in Self::span(y, h.max(1.0), self.h) { for x in Self::span(x, w.max(1.0), self.w) { self.mix(x, y, [c >> 8, c >> 16, c >> 24].map(|n| n as u8), c & 0xff) } }
    }
    /// 이미 놓일 크기로 그린 그림을 옮긴다.
    pub fn put(&mut self, x: f32, y: f32, [w, h]: [usize; 2], px: &[u8], clip: Option<[f32; 4]>) {
        let [l, t, r, b] = clip.map_or([0.0, 0.0, self.w as f32, self.h as f32], |[x, y, w, h]| [x, y, x + w, y + h]).map(|n| n.round() as i64);
        let (across, down) = (l.max(0)..r.min(self.w as i64), t.max(0)..b.min(self.h as i64));
        let (x, y) = (x.round() as i64, y.round() as i64);
        for v in 0..h as i64 { for u in 0..w as i64 {
            let (at, to) = ((v as usize * w + u as usize) * 4, (x + u, y + v));
            if across.contains(&to.0) && down.contains(&to.1) { self.mix(to.0 as usize, to.1 as usize, [px[at], px[at + 1], px[at + 2]], px[at + 3] as u32) }
        } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_glyphs_back() {
        // 붙여 그린 "fi", 조합형 한글, 글리프 둘로 그린 글자
        assert_eq!(spell(&[(0, 0.0), (2, 10.0)], "fix", 3, 15.0), ("fix".into(), vec![0.0, 5.0, 10.0]));
        assert_eq!(spell(&[(0, 0.0), (6, 12.0)], "\u{1100}\u{1161}a", 7, 20.0), ("\u{1100}\u{1161}a".into(), vec![0.0, 12.0, 12.0]));
        assert_eq!(spell(&[(0, 0.0), (0, 3.0), (3, 9.0)], "각b", 4, 14.0), ("각b".into(), vec![0.0, 9.0]));
        // 오른쪽에서 왼쪽으로 놓인 글
        assert_eq!(spell(&[(2, 0.0), (0, 7.0)], "אב", 4, 14.0), ("בא".into(), vec![0.0, 7.0]));
    }

    #[test]
    fn board_blends_over_what_is_there() {
        let mut b = Board::new(4, 2);
        b.fill([0.0, 0.0, 2.0, 2.0], 0xff0000ff);
        b.put(1.0, 0.0, [2, 1], &[0, 0, 0, 0, 0, 255, 0, 128], None);
        assert_eq!((&b.px[..3], &b.px[4..7], &b.px[8..11], &b.px[12..15]), (&[0, 0, 255][..], &[0, 0, 255][..], &[127, 255, 127][..], &[255, 255, 255][..]));
        assert_eq!((on_white(0x00000080), on_white(0x123456ff)), ([127, 127, 127], [0x12, 0x34, 0x56]));
        b.put(-3.0, 9.0, [2, 1], &[0; 8], None);
        b.put(0.0, 1.0, [2, 1], &[255; 8], Some([1.0, 0.0, 3.0, 2.0]));
        assert_eq!((&b.px[16..19], &b.px[20..23]), (&[0, 0, 255][..], &[255; 3][..]));
    }
}
