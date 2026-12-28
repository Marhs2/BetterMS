//! PowerPoint 슬라이드를 놓는다. 도형은 되도록 그림 한 장에 모으고 글은 그 위에 놓는다.
//! 글 위에 다시 도형이 겹칠 때만 장(`Layer`)을 나누므로, 슬라이드 대부분은 그림 한 장이면 된다.

use super::*;
use super::talk::{Bit, Piece, Talk};
use std::fmt::Write;

#[derive(Deserialize)]
struct Slide { html: String, /** 저마다 크기가 다를 때만 있다 */ #[serde(default)] w: Option<f32>, #[serde(default)] h: Option<f32>, #[serde(flatten)] talk: Talk }

#[derive(Deserialize)]
struct Part { name: String, at: usize }

struct Size { w: f32, h: f32 }

#[derive(Deserialize)]
struct Reply { id: u64, w: f32, h: f32, slides: Vec<Slide>, #[serde(default)] sections: Vec<Part>, #[serde(default)] layouts: Option<Vec<String>> }

/// 옮기고 돌리고 뒤집는 셈. SVG의 matrix와 차례가 같다.
type Turn = [f32; 6];
/// 왼쪽, 위, 오른쪽, 아래
type Span = [f32; 4];

const STILL: Turn = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// 장은 여기까지만 나눈다. 마지막 장에서는 글도 그림에 그려 넣어 차례를 지킨다.
const LAST: usize = 11;
/// 움직이는 조각은 저마다 장이 있어야 한다. 이보다 많으면 나머지는 움직이지 않고 처음부터 보인다.
const MOVING: usize = 300;
/// 이보다 많으면 겹치는지 하나하나 보지 않고 맨 위에 놓는다.
const MANY: usize = 3000;

fn mul(a: Turn, b: Turn) -> Turn {
    [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3], a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]]
}

fn moved(x: f32, y: f32) -> Turn { [1.0, 0.0, 0.0, 1.0, x, y] }

/// CSS의 transform. 상자의 가운데를 붙들고 돌린다.
fn spin(css: Option<&str>, w: f32, h: f32) -> Turn {
    let mut m = moved(w / 2.0, h / 2.0);
    for (name, v) in css.unwrap_or("").split(')').filter_map(|f| f.split_once('(')) {
        let n: Vec<f32> = v.trim_end_matches("deg").split(',').filter_map(len).collect();
        match (name.trim(), n.as_slice()) {
            ("rotate", [a]) => { let (s, c) = a.to_radians().sin_cos(); m = mul(m, [c, s, -s, c, 0.0, 0.0]) }
            ("scale", [x, y]) => m = mul(m, [*x, 0.0, 0.0, *y, 0.0, 0.0]),
            _ => {}
        }
    }
    mul(m, moved(-w / 2.0, -h / 2.0))
}

/// 옮긴 상자를 두르는 네모
fn around(m: Turn, [l, t, r, b]: Span) -> Span {
    let p = [(l, t), (r, t), (l, b), (r, b)].map(|(x, y)| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]);
    let pick = |i: usize, f: fn(f32, f32) -> f32| p.iter().map(|p| p[i]).reduce(f).unwrap();
    [pick(0, f32::min), pick(1, f32::min), pick(0, f32::max), pick(1, f32::max)]
}

fn both(a: Span, b: Span) -> Span { [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])] }
fn meets(a: Span, b: Span) -> bool { a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }

#[derive(Default)]
struct Layer { svg: String, drawn: Vec<Span>, said: Vec<Span>, f: Flow, /** 이 장이 통째로 한 조각이면 그 번호 */ who: u32 }

#[derive(Default)]
struct Deck {
    layers: Vec<Layer>,
    count: usize,
    talk: Talk,
    /// 지금 놓는 것이 든 움직이는 도형들과 그 조각
    boxes: Vec<String>,
    who: u32,
}

impl Deck {
    /// 글을 그림에 그려 넣어야 하는 장
    fn last(&self) -> usize { if self.talk.steps.is_empty() { LAST } else { MOVING + LAST } }
    /// 지금 도형의 문단이나 바탕, 또는 통째를 나타내는 조각
    fn piece(&mut self, para: Option<u32>, back: bool) -> u32 {
        if self.boxes.is_empty() || self.layers.len() > MOVING { return 0 }
        let p = Piece { boxes: self.boxes.clone(), para, back };
        let l = &mut self.talk.pieces;
        l.iter().rposition(|x| *x == p).unwrap_or_else(|| { l.push(p); l.len() - 1 }) as u32 + 1
    }
    /// 지금 도형의 일부만 움직이는 일이 있는지
    fn apart(&self, f: impl Fn(&Bit) -> bool) -> bool { self.boxes.last().is_some_and(|b| self.talk.steps.iter().flatten().any(|x| x.s == *b && x.p.as_ref().is_some_and(&f))) }
    /// 앞서 놓은 것과의 차례를 지키면서 가장 아래에 있는 장
    fn layer(&mut self, b: Span, text: bool) -> usize {
        self.count += 1;
        let last = self.last();
        if self.who > 0 {
            // 따로 움직이는 것은 늘 맨 위의 제 장에만 놓는다.
            let l = self.layers.last_mut().unwrap();
            if l.who != self.who || !text && l.said.iter().any(|s| meets(*s, b)) { self.layers.push(Layer { who: self.who, ..Layer::default() }) }
            let l = self.layers.last_mut().unwrap();
            if text { l.said.push(b) } else { l.drawn.push(b) }
            return self.layers.len() - 1;
        }
        let mut at = if self.count > MANY { self.layers.len() - 1 + (!text && !self.layers.last().unwrap().said.is_empty()) as usize } else {
            self.layers.iter().enumerate().rev().find_map(|(i, l)| {
                let on = |v: &[Span]| v.iter().any(|s| meets(*s, b));
                if on(&l.said) { Some(i + !text as usize) } else { on(&l.drawn).then_some(i) }
            }).unwrap_or(0)
        };
        while self.layers.get(at).is_some_and(|l| l.who > 0) { at += 1 }
        let at = at.min(last);
        if at == self.layers.len() { self.layers.push(Layer::default()) }
        let l = &mut self.layers[at];
        if text && at < last { l.said.push(b) } else { l.drawn.push(b) }
        at
    }
    fn draw(&mut self, m: Turn, b: Span, more: &str, body: &str) {
        let at = self.layer(around(m, b), false);
        self.put(at, m, more, body);
    }
    fn put(&mut self, at: usize, m: Turn, more: &str, body: &str) {
        let _ = write!(self.layers[at].svg, "<g transform=\"matrix({} {} {} {} {} {})\"{more}>{body}</g>", m[0], m[1], m[2], m[3], m[4], m[5]);
    }
}

impl Maker {
    pub fn slides(mut self, bytes: Vec<u8>) -> Result<Doc, String> {
        let r: Reply = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        drop(bytes);
        self.doc.id = r.id;
        self.doc.deck = true;
        self.doc.layouts = r.layouts;
        self.doc.parts = r.sections.into_iter().map(|p| (p.name, p.at)).collect();
        for s in r.slides {
            let r = Size { w: s.w.unwrap_or(r.w), h: s.h.unwrap_or(r.h) };
            let mut d = Deck { layers: vec![Layer::default()], talk: s.talk, ..Deck::default() };
            self.shapes(&mut d, &Tag::of("", parse(&s.html)), STILL, [r.w, r.h]);
            let mut slices = vec![];
            for mut l in d.layers {
                // 선의 굵기, 화살표, 그림자는 상자 밖으로 나온다.
                let area = l.drawn.iter().copied().reduce(both).map(|a| [(a[0] - 32.0).max(0.0), (a[1] - 32.0).max(0.0), (a[2] + 32.0).min(r.w), (a[3] + 32.0).min(r.h)]);
                if let Some([x, y, e, b]) = area.filter(|a| !l.svg.is_empty() && a[2] > a[0] && a[3] > a[1]) {
                    let (w, h) = (e - x, b - y);
                    self.doc.pics.push(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{x} {y} {w} {h}\">{}</svg>", l.svg));
                    l.f.c.pics.push(Pic { x, y, w, h, src: self.doc.pics.len() as u32 - 1 });
                }
                slices.push(Slice { who: l.who, ..self.whole(l.f, true) });
            }
            if d.talk.hidden {
                let text = std::mem::take(&mut self.doc.text);
                let f = self.note("숨긴 슬라이드 · 발표에서 건너뜁니다", "color:#ffffff;font-size:19px;line-height:1.5", r.w, [6.0, 16.0], false);
                self.doc.text = text;
                slices.push(self.whole(f, false));
            }
            self.doc.pages.push(Page::new(r.w, r.h, slices));
            self.doc.talk.push(d.talk);
        }
        self.finish()
    }

    fn whole(&mut self, f: Flow, body: bool) -> Slice {
        let c = f.c;
        let n = |n: usize| 0..n as u32;
        let s = Slice { canvas: self.doc.canvases.len() as u32, from: f32::MIN, to: f32::MAX, x: 0.0, y: 0.0, lines: n(c.lines.len()), rects: n(c.rects.len()), pics: n(c.pics.len()), body, who: 0 };
        self.doc.canvases.push(c);
        s
    }

    /// 어두운 띠에 적은 한마디. `full`이면 폭을 다 채우고 가운데에 적는다.
    fn note(&mut self, s: &str, css: &str, w: f32, [v, h]: [f32; 2], full: bool) -> Flow {
        let css = format!("style=\"{css}{}\"", if full { ";text-align:center" } else { "" });
        let mut f = self.apart(|m| { m.f.over = true; m.f.y = v; m.para(&Tag::of(&css, vec![Node::Text(s.into())]), &PLAIN, h, (w - h * 2.0).max(8.0)) });
        let wide = if full { w } else { f.c.lines.iter().map(|l| l.w).fold(0.0, f32::max) + h * 2.0 };
        f.y += v;
        f.c.rects.insert(0, Rect { x: 0.0, y: 0.0, w: wide, h: f.y, color: 0x1b1e24ff, kind: Kind::Fill, over: true });
        f
    }

    /// 슬라이드 바탕의 그림. 여러 장이 같은 바탕을 쓰면 하나만 두고 같이 쓴다.
    fn backdrop(&mut self, body: &str, w: f32, h: f32) -> u32 {
        let mut s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\">{body}</svg>");
        // 엔진은 장마다 다른 이름을 붙인다.
        let names: Vec<&str> = body.split(" id=\"").skip(1).filter_map(|s| s.split('"').next()).collect();
        for (i, n) in names.iter().enumerate() { s = s.replace(&format!("\"{n}\""), &format!("\"b{i}\"")).replace(&format!("#{n})"), &format!("#b{i})")) }
        self.doc.pics.iter().position(|p| *p == s).unwrap_or_else(|| { self.doc.pics.push(s); self.doc.pics.len() - 1 }) as u32
    }

    /// 상자 안의 도형, 글, 표를 차례대로 놓는다.
    fn shapes(&mut self, d: &mut Deck, t: &Tag, m: Turn, [w, h]: [f32; 2]) {
        let first = t.tags().next().map(|k| k.name);
        for k in t.tags() {
            let g = |n: &str| k.px(n).unwrap_or(0.0);
            let area = [0.0, 0.0, w, h];
            // 단색 바탕은 그림으로 만들지 않는다. 화면만 한 그림은 칠하고 옮기는 데 오래 걸린다.
            let plain = (k.is("bg") && d.count == 0).then(|| k.inner().strip_prefix("<defs></defs><rect width=\"100%\" height=\"100%\" fill=\"")?.strip_suffix("\"/>").and_then(color)).flatten().filter(|c| c & 255 == 255);
            if let Some(color) = plain {
                d.layers[0].f.c.rects.push(Rect { x: 0.0, y: 0.0, w, h, color, kind: Kind::Fill, over: false });
            } else if k.is("bg") && d.count == 0 {
                let src = self.backdrop(k.inner(), w, h);
                d.layers[0].f.c.pics.push(Pic { x: 0.0, y: 0.0, w, h, src });
            } else if k.name == "svg" {
                let held = d.who;
                if d.apart(|b| matches!(b, Bit::Back(_))) { d.who = d.piece(None, true) }
                if k.is("chart") || k.is("bg") {
                    d.draw(m, area, "", &k.raw.replacen("<svg", &format!("<svg width=\"{w}\" height=\"{h}\""), 1));
                } else {
                    let more = k.get("filter").map_or(String::new(), |f| format!(" filter=\"{f}\""));
                    // 높이가 0인 선도 겹치는지 볼 수 있게 1은 되게 한다.
                    d.draw(mul(m, spin(k.get("transform"), w, h)), [0.0, 0.0, w.max(1.0), h.max(1.0)], &more, k.inner());
                }
                d.who = held;
            } else if k.is("sp") {
                let (w, h, held, id) = (g("width"), g("height"), d.who, k.a("data-s"));
                if let Some(i) = id { d.boxes.push(unescape(i).into()); d.who = d.piece(None, false) }
                let (turn, text, spots) = (mul(mul(m, moved(g("left"), g("top"))), spin(k.get("transform"), w, h)), self.doc.text.len() as u32, self.doc.spots.len());
                self.shapes(d, k, turn, [w, h]);
                if let Some(n) = k.a("data-i").and_then(|n| n.parse().ok()) {
                    let paras = self.doc.spots[spots..].iter().map(|s| s.para);
                    let paras = paras.clone().min().zip(paras.max()).map(|(a, b)| [a, b]);
                    self.doc.frames.push(Frame { page: self.doc.pages.len(), n, at: [g("left"), g("top"), w, h], turn, ask: unescape(k.a("data-ask").unwrap_or("")).into(), text: text..self.doc.text.len() as u32, solid: k.tags().any(|c| !c.is("tx")), photo: paras.is_none() && k.tags().any(|c| c.raw.contains("<image")), paras, kind: k.a("data-kind").unwrap_or("").into(), who: unescape(id.unwrap_or("")).into() });
                }
                if id.is_some() { d.boxes.pop(); }
                d.who = held;
            } else if k.is("hot") {
                let go = k.a("data-go").map(|g| Goal::Show(unescape(g).into())).or_else(|| Some(Goal::Url(unescape(k.a("href")?).into())));
                if let Some(g) = go { d.talk.hot.push((d.who, around(m, area), g)) }
                self.shapes(d, k, m, [w, h]);
            } else if k.is("tx") {
                self.speech(d, k, m, [w, h]);
            } else if k.name == "table" {
                let f = self.apart(|s| { s.f.over = true; s.table(k, &PLAIN, 0.0, w) });
                let wide = k.px("width").unwrap_or(w);
                let y = f.y;
                self.say(d, f, m, false, Some([0.0, 0.0, wide, y]));
            } else if let Some((src, sound)) = [("video", false), ("audio", true)].iter().find_map(|(n, sound)| Some((k.a(if k.name == *n { "src" } else if *n == "video" { "data-video" } else { "data-audio" })?, *sound))) {
                if !sound {
                    let mut o = String::new();
                    if first == Some(k.name) { let _ = write!(o, "<rect width=\"{w}\" height=\"{h}\" fill=\"#1b1e24\"/>"); }
                    let _ = write!(o, "<g transform=\"translate({} {})\"><circle r=\"38\" fill=\"#1b1e24\" fill-opacity=\".88\"/><path d=\"M-8 -15l25 15-25 15z\" fill=\"#fff\"/></g>", w / 2.0, h / 2.0);
                    d.draw(m, area, "", &o);
                }
                let key = (self.doc.pages.len(), d.talk.hot.len());
                d.talk.hot.push((d.who, around(m, area), Goal::Play(Arc::new(Film { src: unescape(src).into(), sound, key }))));
            } else if k.is("nomedia") {
                if !t.is("hot") { d.talk.hot.push((d.who, around(m, area), Goal::App)) }
                let s: String = k.kids.iter().filter_map(|n| match n { Node::Text(s) => Some(s.as_ref()), _ => None }).collect();
                let f = self.note(&s, "color:#ffffff;font-size:18px;line-height:1.4", w, [10.0, 14.0], true);
                let (y, tall) = (h - f.y, f.y);
                self.say(d, f, mul(m, moved(0.0, y)), false, Some([0.0, 0.0, w, tall]));
            } else if k.is("noimg") || k.is("nochart") {
                d.draw(m, area, "", &format!("<rect width=\"{w}\" height=\"{h}\" fill=\"#888\" fill-opacity=\".13\"/>"));
                let mut f = self.apart(|s| { s.f.over = true; s.para(&Tag::of("style=\"color:#666666;font-size:12px;line-height:1.5;text-align:center\"", k.kids.clone()), &PLAIN, 0.0, w.max(8.0)) });
                f.shift([0; 7], f.mark(), 0.0, (h - f.y) / 2.0);
                self.say(d, f, m, false, None);
            } else if k.name != "button" {
                self.shapes(d, k, m, [w, h]);
            }
        }
    }

    /// 도형 안의 글
    fn speech(&mut self, d: &mut Deck, t: &Tag, m: Turn, [w, h]: [f32; 2]) {
        let g = |n: &str| t.px(n).unwrap_or(0.0);
        let (bw, bh, pad) = (w - g("left") - g("right"), h - g("top") - g("bottom"), t.four("padding"));
        let m = mul(mul(mul(m, moved(g("left"), g("top"))), spin(t.get("transform"), bw, bh)), moved(pad[3], pad[0]));
        let (bw, bh) = ((bw - pad[1] - pad[3]).max(0.0), (bh - pad[0] - pad[2]).max(0.0));
        // 묶음을 뒤집어도 글은 거울에 비친 것처럼 되지 않는다.
        let m = if m[0] * m[3] < m[1] * m[2] { mul(m, [-1.0, 0.0, 0.0, 1.0, bw, 0.0]) } else { m };
        // 세로쓰기는 가로로 놓은 뒤 통째로 돌린다.
        let mode = t.get("writing-mode").unwrap_or("");
        let (m, w, h) = if mode.starts_with("vertical") || mode == "sideways-rl" { (mul(m, [0.0, 1.0, -1.0, 0.0, bw, 0.0]), bh, bw) } else if mode.starts_with("sideways") { (mul(m, [0.0, -1.0, 1.0, 0.0, 0.0, bh]), bh, bw) } else { (m, bw, bh) };
        let stand = mode.starts_with("vertical") && t.get("text-orientation").is_none();
        let w = w.max(8.0);
        let Some(body) = t.tags().next() else { return };
        // 따로 움직이는 문단과, 그 문단까지 놓은 것
        let mut cuts: Vec<(u32, Mark)> = vec![];
        let split = d.apart(|b| matches!(b, Bit::Paras(_)));
        let mut f = self.apart(|s| {
            s.f.over = true;
            // 첫 문단의 위 여백은 두지 않는다.
            s.f.y = -body.tags().next().map_or(0.0, |p| p.four("margin")[0].max(0.0));
            for p in body.tags() {
                // 글머리표는 따로 정하지 않으면 글의 글꼴을 따른다.
                let base = Ink { family: p.tags().filter(|k| !k.is("bu")).find_map(|k| k.get("font-family")).unwrap_or(PLAIN.family), ..PLAIN };
                if split { cuts.push((p.a("data-p").and_then(|n| n.parse().ok()).unwrap_or(u32::MAX), s.f.mark())) }
                if !body.is("nw") { s.para(p, &base, 0.0, w); continue }
                // 줄을 바꾸지 않는 글은 넉넉한 폭에 놓고 맞춘 쪽을 붙든다.
                const WIDE: f32 = 20_000.0;
                let x = match p.get("text-align") { Some("center") => (w - WIDE) / 2.0, Some("right") => w - WIDE, _ => 0.0 };
                s.para(p, &base, x, WIDE);
            }
            s.f.y += s.f.gap;
        });
        let spare = h - f.y;
        let dy = match t.get("justify-content") { Some("center") => spare / 2.0, Some("flex-end") => spare, _ => 0.0 };
        let dx = if t.get("align-items") == Some("center") && !body.is("nw") {
            let (l, r) = f.c.lines.iter().fold((w, 0.0_f32), |(l, r), k| (l.min(k.x), r.max(k.x + k.w)));
            (w - l - r).max(0.0) / 2.0
        } else { 0.0 };
        f.shift([0; 7], f.mark(), dx, dy);
        if !split { return self.say(d, f, m, stand, None) }
        let held = d.who;
        for (i, (p, a)) in cuts.iter().enumerate() {
            d.who = d.piece(Some(*p), false);
            let one = piece(&f.c, *a, cuts.get(i + 1).map_or(f.mark(), |c| c.1));
            self.say(d, one, m, stand, None);
        }
        d.who = held;
    }

    /// 놓은 글을 알맞은 장에 얹는다. 돌렸거나 뒤집힌 글은 그림에 그려 넣는다. GPUI는 글자를 돌려 그리지 못한다.
    fn say(&mut self, d: &mut Deck, f: Flow, m: Turn, stand: bool, area: Option<Span>) {
        let lines = f.c.lines.iter().map(|l| [l.x, l.y, l.x + l.w, l.y + l.h]);
        let Some(b) = area.or_else(|| lines.chain(f.c.rects.iter().map(|r| [r.x, r.y, r.x + r.w, r.y + r.h])).reduce(both)) else { return };
        let plain = (m[0] - 1.0).abs() + m[1].abs() + m[2].abs() + (m[3] - 1.0).abs() < 1e-3;
        let at = d.layer(around(m, b), plain);
        if plain && at < d.last() { return d.layers[at].f.stamp(f, m[4], m[5]) }
        let svg = self.drawn(&f, stand);
        d.put(at, m, "", &svg);
        // 그림에 그린 글도 찾을 수 있게 보이지 않는 줄을 둔다.
        let c = &mut d.layers[at].f.c;
        for l in &f.c.lines {
            let [x, y, e, b] = around(m, [l.x, l.y, l.x + l.w, l.y + l.h]);
            let (g, r, k) = (c.glyphs.len() as u32, c.runs.len() as u32, (e - x) / l.w.max(1.0));
            let all = f.c.runs[l.runs.start as usize..l.runs.end as usize].iter().flat_map(|r| &f.c.glyphs[r.glyphs.start as usize..r.glyphs.end as usize]);
            c.glyphs.extend(all.map(|g| Glyph { id: GAP, at: g.at, x: g.x * k }));
            // 크기는 커서의 높이가 된다.
            c.runs.push(Run { font: FontId(0), size: (b - y) * 0.8, color: 0, drop: 0.0, emoji: false, glyphs: g..c.glyphs.len() as u32 });
            c.lines.push(Line { x, y, w: e - x, h: b - y, base: (b - y) * 0.8, runs: r..r + 1, text: l.text.clone() });
        }
    }

    /// 놓은 글을 SVG로 옮긴다. `stand`면 한글과 한자를 눕히지 않고 세운다.
    // shortcut: 돌린 아랍 글자는 이어 쓰지 않은 모양이 된다. 이으려면 글꼴의 윤곽선을 직접 옮겨야 한다.
    fn drawn(&self, f: &Flow, stand: bool) -> String {
        let mut o = String::new();
        let ink = |c: u32| format!("fill=\"#{:06x}\" fill-opacity=\"{}\"", c >> 8, (c & 255) as f32 / 255.0);
        for r in f.c.rects.iter().filter(|r| r.kind != Kind::Cell) { let _ = write!(o, "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" {}/>", r.x, r.y, r.w, r.h, ink(r.color)); }
        for l in &f.c.lines {
            let text = &self.doc.text[l.text.start as usize..l.text.end as usize];
            for r in &f.c.runs[l.runs.start as usize..l.runs.end as usize] {
                let Some(font) = self.ts.get_font_for_id(r.font) else { continue };
                let lean = if font.style == FontStyle::Normal { "normal" } else { "italic" };
                let _ = write!(o, "<g font-family=\"{}\" font-weight=\"{}\" font-style=\"{lean}\" font-size=\"{}\" {}>", escape(&font.family), font.weight.0, r.size, ink(r.color));
                let g = &f.c.glyphs[r.glyphs.start as usize..r.glyphs.end as usize];
                for (i, k) in g.iter().enumerate().filter(|k| k.1.id != GAP) {
                    let end = g[i + 1..].iter().map(|n| n.at as usize).find(|n| *n > k.at as usize);
                    let rest = text.get(k.at as usize..).unwrap_or("");
                    // 이어진 글자가 다른 글꼴로 넘어가면 어디까지인지 모르므로 한 글자만 쓴다.
                    let s = end.and_then(|e| text.get(k.at as usize..e)).unwrap_or(&rest[..rest.chars().next().map_or(0, char::len_utf8)]);
                    let (x, y) = (l.x + k.x, l.y + l.base + r.drop);
                    let turn = if stand && s.starts_with(|c| c >= '\u{1100}') { format!(" transform=\"rotate(-90 {} {})\"", x + r.size / 2.0, y - r.size * 0.35) } else { String::new() };
                    let _ = write!(o, "<text x=\"{x}\" y=\"{y}\"{turn}>{}</text>", escape(s));
                }
                o += "</g>";
            }
        }
        o
    }
}

/// 띠에서 두 때 사이에 놓은 것만 옮겨 담는다.
fn piece(c: &Canvas, a: Mark, b: Mark) -> Flow {
    let mut f = Flow::default();
    for l in &c.lines[a[0]..b[0]] {
        let from = f.c.runs.len() as u32;
        for r in &c.runs[l.runs.start as usize..l.runs.end as usize] {
            let g = f.c.glyphs.len() as u32;
            f.c.glyphs.extend_from_slice(&c.glyphs[r.glyphs.start as usize..r.glyphs.end as usize]);
            f.c.runs.push(Run { glyphs: g..f.c.glyphs.len() as u32, ..*r });
        }
        f.c.lines.push(Line { runs: from..f.c.runs.len() as u32, text: l.text.clone(), ..*l });
    }
    f.c.rects.extend_from_slice(&c.rects[a[1]..b[1]]);
    f.c.pics.extend(c.pics[a[2]..b[2]].iter().map(|p| Pic { ..*p }));
    f
}

fn escape(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;") }

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(html: &str) -> Doc {
        let m = Maker::new(Arc::new(TextSystem::new(crate::grid::test_text())));
        m.slides(serde_json::json!({ "id": 0, "w": 400, "h": 300, "slides": [{ "html": html }, { "html": "", "hidden": true }] }).to_string().into_bytes()).unwrap()
    }
    fn sp(x: i32, more: &str, kids: &str) -> String { format!("<div class=\"sp\" style=\"left:{x}px;top:50px;width:100px;height:100px;{more}\">{kids}</div>") }
    fn tx(more: &str, s: &str) -> String { format!("<div class=\"tx\" style=\"left:0px;top:0px;right:0px;bottom:0px;padding:10px 10px 10px 10px;justify-content:center;{more}\"><div><p style=\"margin:30px 0 0;line-height:20px;font-size:10px\"><span>{s}</span></p></div></div>") }
    const BOX: &str = "<svg viewBox=\"0 0 100 100\" style=\"width:100px\"><defs></defs><path d=\"M0 0\"/></svg>";

    #[test]
    fn shapes_share_a_picture_until_one_covers_text() {
        let one = |x: i32, s: &str| sp(x, "", &format!("{BOX}{}", tx("", s)));
        let d = deck(&(one(0, "가") + &one(150, "나")));
        assert_eq!((d.pages[0].slices.len(), d.pics.len(), d.pages[1].slices.len()), (1, 1, 2));
        // 글 위에 겹친 도형은 그 글보다 위에 온다.
        let d = deck(&(one(0, "가") + &sp(10, "", BOX) + &one(150, "나")));
        let k: Vec<_> = d.pages[0].slices.iter().map(|s| { let c = &d.canvases[s.canvas as usize]; (c.pics.len(), c.lines.len()) }).collect();
        assert_eq!(k, [(1, 2), (1, 0)]);
        // 단색 바탕은 그림이 되지 않는다.
        let bg = |fill: &str| deck(&format!("<svg class=\"bg\" viewBox=\"0 0 400 300\"><defs></defs><rect width=\"100%\" height=\"100%\" fill=\"{fill}\"/></svg>"));
        assert_eq!((bg("#123456").pics.len(), bg("#123456").canvases[0].rects[0].color, bg("url(#a)").pics.len()), (0, 0x123456ff, 1));
        // 이름만 다른 바탕은 같은 그림이다.
        let mut m = Maker::new(Arc::new(TextSystem::new(crate::grid::test_text())));
        let mut back = |id: &str, c: &str| m.backdrop(&format!("<defs><linearGradient id=\"{id}\"><stop stop-color=\"{c}\"/></linearGradient></defs><rect fill=\"url(#{id})\"/>"), 4.0, 3.0);
        assert_eq!([back("g1-1", "red"), back("g1-10", "red"), back("g1-2", "blue")], [0, 0, 1]);
        // 첫 문단의 위 여백 없이 가운데에 놓인다.
        let l = &d.canvases[d.pages[0].slices[0].canvas as usize].lines[0];
        assert_eq!((l.x, l.y, l.h), (10.0, 90.0, 20.0));
    }

    #[test]
    fn turned_text_is_drawn_into_the_picture_and_still_found() {
        for (css, inner) in [("transform:rotate(90.000deg);", ""), ("", "writing-mode:vertical-rl;")] {
            let d = deck(&sp(0, css, &tx(inner, "나무 A&amp;B")));
            assert!(d.pics[0].contains(">A</text>") && d.pics[0].contains("&amp;"), "{}", d.pics[0]);
            assert_eq!((d.pics[0].contains("rotate(-90"), d.find("A&B").len()), (css.is_empty(), 1));
            assert!(d.spot(d.find("A&B")[0].0).is_some());
        }
        // 180도 돌린 뒤 다시 돌리면 제자리다.
        let d = deck(&sp(0, "transform:rotate(180.000deg);", &sp(0, "transform:rotate(180.000deg);", &tx("", "가"))));
        assert!(d.pics.is_empty() && d.canvases[0].lines.len() == 1);
    }

    #[test]
    fn moving_shapes_and_paragraphs_get_their_own_slices() {
        let show = |html: String, steps: serde_json::Value| {
            let m = Maker::new(Arc::new(TextSystem::new(crate::grid::test_text())));
            m.slides(serde_json::json!({ "id": 0, "w": 400, "h": 300, "slides": [{ "html": html, "steps": steps, "title": "가", "notes": "말할 것" }], "sections": [{ "name": "처음", "at": 0 }] }).to_string().into_bytes()).unwrap()
        };
        let text = "<div class=\"tx\" style=\"left:0px;top:0px;right:0px;bottom:0px;padding:0 0 0 0\"><div><p data-p=\"0\" style=\"line-height:20px\"><span>하나</span></p><p data-p=\"1\" style=\"line-height:20px\"><a data-go=\"next\" href=\"#\">둘</a></p></div></div>";
        let id = |s: String, id: &str| s.replacen("class=\"sp\"", &format!("class=\"sp\" data-s=\"{id}\""), 1);
        let html = id(sp(0, "", &format!("{BOX}{text}<a class=\"hot\" href=\"https://a.b/\"></a>")), "2") + &sp(10, "", BOX) + &sp(200, "", BOX);
        let d = show(html.clone(), serde_json::json!([[{ "s": "2", "p": [1.0, 1.0], "do": "in", "fx": "fade" }]]));
        let t = &d.talk[0];
        assert_eq!((t.title.as_str(), t.notes.as_str(), d.parts[0].0.as_str(), t.pieces.len()), ("가", "말할 것", "처음", 3));
        // 도형, 두 문단, 그 위에 겹친 도형. 겹치지 않는 도형은 맨 아래에 둔다.
        let k: Vec<_> = d.pages[0].slices.iter().map(|s| { let c = &d.canvases[s.canvas as usize]; (s.who, c.pics.len(), c.lines.len()) }).collect();
        assert_eq!(k, [(0, 1, 0), (1, 1, 0), (2, 0, 1), (3, 0, 1), (0, 1, 0)]);
        assert_eq!((t.pieces[2].para, t.pose(3, 0, None).ink, t.pose(2, 0, None).ink, &t.hot[0].2, t.hot[0].1), (Some(1), 0.0, 1.0, &Goal::Url("https://a.b/".into()), [0.0, 50.0, 100.0, 150.0]));
        let y = |i: usize| d.canvases[d.pages[0].slices[i].canvas as usize].lines[0].y;
        assert_eq!((y(2), y(3)), (50.0, 70.0));
        assert!(d.find("둘").len() == 1 && d.pins.iter().any(|p| matches!(&p.1, Pin::Link(Goal::Show(g)) if g == "next")));
        // 이름표는 움직이는 도형에만 붙는다. 없으면 한 장에 모은다.
        assert_eq!(show(html.replace(" data-s=\"2\"", ""), serde_json::json!([])).pages[0].slices.len(), 2);
    }

    #[test]
    fn many_overlaps_stay_within_a_few_pictures() {
        let d = deck(&(sp(0, "", &format!("{BOX}{}", tx("", "가")))).repeat(MANY + 50));
        assert_eq!((d.pages[0].slices.len(), d.pics.len()), (LAST + 1, LAST + 1));
        assert!(d.pics[LAST].contains(">가</text>"));
    }

    #[test]
    fn opens_a_presentation() {
        let m = Maker::new(Arc::new(TextSystem::new(crate::grid::test_text())));
        let Ok(crate::view::Opened::Pages(d)) = crate::view::load(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/samples/발표.pptx"), m) else { panic!() };
        assert_eq!((d.pages.len(), d.deck, d.find("제품 계획").len()), (5, true, 1));
        assert!(d.svg(d.canvases.iter().rev().find_map(|c| c.pics.first()).unwrap().src).contains("data:image/"));
    }
}
