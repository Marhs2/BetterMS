//! 엔진이 CSS 상자로 적은 한글 도형과 그림을 SVG로 옮긴다. 엔진이 쓰는 모양만 안다.

use crate::html::{px, Tag};
use std::fmt::Write;

/// 왼쪽, 위, 너비, 높이
pub type Area = [f32; 4];

/// 자리를 정해 둔 상자가 바깥 상자의 어디에 놓이는지
pub fn spot(t: &Tag, b: Area) -> Area {
    let n = |k: &str, full: f32| t.get(k).and_then(|v| v.strip_suffix('%').map_or_else(|| px(v), |p| px(p).map(|p| p * full / 100.0)));
    let inset = t.get("inset").map(|_| t.four("inset"));
    let side = |k: &str, i: usize, full: f32| n(k, full).or(inset.map(|s| s[i]));
    let (l, r, u, d) = (side("left", 3, b[2]), side("right", 1, b[2]), side("top", 0, b[3]), side("bottom", 2, b[3]));
    let w = n("width", b[2]).unwrap_or(b[2] - l.unwrap_or(0.0) - r.unwrap_or(0.0)).max(0.0);
    let h = n("height", b[3]).unwrap_or(b[3] - u.unwrap_or(0.0) - d.unwrap_or(0.0)).max(0.0);
    [b[0] + l.unwrap_or(r.map_or(0.0, |r| b[2] - r - w)), b[1] + u.unwrap_or(d.map_or(0.0, |d| b[3] - d - h)), w, h]
}

/// 괄호 밖의 쉼표에서 나눈다.
fn commas(s: &str) -> Vec<&str> {
    let (mut o, mut deep, mut from) = (vec![], 0, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' => deep += 1,
            ')' => deep -= 1,
            ',' if deep == 0 => { o.push(s[from..i].trim()); from = i + 1 }
            _ => {}
        }
    }
    o.push(s[from..].trim());
    o
}

/// 배경을 칠한다. 앞에 적힌 것이 위에 온다. `clip`은 상자 대신 칠할 모양의 경로.
pub fn paint(css: &str, [x, y, w, h]: Area, round: [f32; 2], clip: Option<&str>, o: &mut String) {
    let form = |fill: &str| match clip {
        Some(d) => format!("<path transform=\"translate({x} {y})\" d=\"{d}\" fill=\"{fill}\"/>"),
        None => format!("<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{}\" ry=\"{}\" fill=\"{fill}\"/>", round[0], round[1]),
    };
    for layer in commas(css).into_iter().rev() {
        let id = format!("g{}", o.len());
        let (name, body) = layer.split_once('(').map_or((layer, ""), |(n, b)| (n, b.rsplit_once(')').map_or(b, |b| b.0)));
        let args = commas(body);
        let stops = |v: &[&str]| v.iter().filter_map(|s| s.rsplit_once(' ')).map(|(c, p)| format!("<stop offset=\"{p}\" stop-color=\"{c}\"/>")).collect::<String>();
        let deg = || args[0].strip_suffix("deg").and_then(px).unwrap_or(180.0);
        match name {
            "linear-gradient" if body.contains("calc(") => {
                // 칸의 대각선
                let mut v = args.get(2).unwrap_or(&"").splitn(2, ' ');
                let (c, n) = (v.next().unwrap_or("#000"), v.next().and_then(|v| px(v.split_once("- ")?.1.split_once(')')?.0)).unwrap_or(0.5));
                let (a, b) = if args[0].ends_with("right") { (y + h, y) } else { (y, y + h) };
                let _ = write!(o, "<path d=\"M{x} {a}L{} {b}\" stroke=\"{c}\" stroke-width=\"{}\"/>", x + w, n * 2.0);
            }
            "linear-gradient" => {
                let (s, c) = deg().to_radians().sin_cos();
                let (n, cx, cy) = (((w * s).abs() + (h * c).abs()) / 2.0, x + w / 2.0, y + h / 2.0);
                let (n, m) = (n * s, -n * c);
                // 경로로 오려 낼 때는 옮긴 자리가 기준이다.
                let (cx, cy) = if clip.is_some() { (cx - x, cy - y) } else { (cx, cy) };
                let _ = write!(o, "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{}</linearGradient>", cx - n, cy - m, cx + n, cy + m, stops(&args[1..]));
                *o += &form(&format!("url(#{id})"));
            }
            "radial-gradient" => {
                let at: Vec<f32> = args[0].split(' ').filter_map(|v| px(v.strip_suffix('%')?)).collect();
                let (a, b) = (at.first().map_or(0.5, |v| v / 100.0) * w, at.get(1).map_or(0.5, |v| v / 100.0) * h);
                let (r, k) = (a.max(w - a).hypot(b.max(h - b)), if clip.is_some() { [0.0; 2] } else { [x, y] });
                let _ = write!(o, "<radialGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{r}\">{}</radialGradient>", a + k[0], b + k[1], stops(&args[1..]));
                *o += &form(&format!("url(#{id})"));
            }
            "repeating-linear-gradient" => {
                let c = args.get(1).and_then(|v| v.split(' ').next()).unwrap_or("#000");
                let _ = write!(o, "<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" width=\"7\" height=\"7\" patternTransform=\"rotate({})\"><rect width=\"7\" height=\"1\" fill=\"{c}\"/></pattern>", deg());
                *o += &form(&format!("url(#{id})"));
            }
            // shortcut: 원뿔형 번짐은 첫 색으로만 칠한다. SVG에는 원뿔형이 없다.
            "conic-gradient" => *o += &form(args.get(1).and_then(|v| v.split(' ').next()).unwrap_or("none")),
            // shortcut: 바둑판식으로 깔거나 한쪽에 둔 바탕 그림도 상자에 맞춰 늘린다. 그런 문서가 나오면 그림의 크기를 읽어 pattern으로 깐다.
            "url" | "center/cover url" => {
                let fit = if name == "url" { "none" } else { "xMidYMid slice" };
                let _ = write!(o, "<clipPath id=\"{id}\">{}</clipPath><image clip-path=\"url(#{id})\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"{fit}\" href=\"{}\"/>", form("#000"), body.trim_matches('\''));
            }
            _ => *o += &form(layer),
        }
    }
}

/// 바탕과 테두리가 있는 상자 하나
pub fn shape(t: &Tag, b: Area, o: &mut String) {
    let round = match t.get("border-radius") { Some("50%") => [b[2] / 2.0, b[3] / 2.0], v => [v.and_then(px).unwrap_or(0.0); 2] };
    let clip = t.get("clip-path").and_then(|v| v.strip_prefix("path('")?.strip_suffix("')"));
    let _ = write!(o, "<g opacity=\"{}\" filter=\"{}\">", t.get("opacity").unwrap_or("1"), t.get("filter").unwrap_or("none"));
    if let Some(v) = t.get("background") { paint(v, b, round, clip, o) }
    let mut edge = t.get("border").unwrap_or("").splitn(3, ' ');
    if let (Some(n), Some(kind), Some(color)) = (edge.next().and_then(px), edge.next(), edge.next()) {
        // 브라우저처럼 가는 줄도 한 점은 되게, 번지지 않게 긋는다.
        let (n, crisp) = (n.max(1.0), if round[0] > 0.0 { "auto" } else { "crispEdges" });
        // 겹줄은 바깥과 안쪽에 하나씩 긋는다.
        let (each, at) = if kind == "double" { (n / 3.0, vec![n / 6.0, n * 5.0 / 6.0]) } else { (n, vec![n / 2.0]) };
        let dash = match kind { "dashed" => format!("{} {}", n * 3.0, n * 2.0), "dotted" => format!("{n} {n}"), _ => "none".into() };
        for i in at {
            let _ = write!(o, "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{each}\" stroke-dasharray=\"{dash}\" shape-rendering=\"{crisp}\"/>",
                b[0] + i, b[1] + i, (b[2] - i * 2.0).max(0.0), (b[3] - i * 2.0).max(0.0), (round[0] - i).max(0.0), (round[1] - i).max(0.0));
        }
    }
    *o += "</g>";
}

/// 개체 안의 그림과 도형. 글은 `page.rs`가 그 위에 놓는다.
pub fn draw(t: &Tag, b: Area, o: &mut String) {
    for k in t.tags() {
        let own = k.get("position") == Some("absolute");
        let r @ [x, y, w, h] = if own { spot(k, b) } else { b };
        match k.name {
            "svg" => {
                let raw = k.raw.trim_start_matches("<svg");
                if own {
                    let inner = raw.split_once('>').map_or("", |r| r.1).trim_end_matches("</svg>");
                    let _ = write!(o, "<g transform=\"translate({x} {y})\" filter=\"{}\">{inner}</g>", k.get("filter").unwrap_or("none"));
                } else { let _ = write!(o, "<svg x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"{raw}"); }
            }
            "img" => {
                let _ = write!(o, "<svg x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"><image x=\"{}\" y=\"{}\" width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" filter=\"{}\" href=\"{}\"/></svg>",
                    b[0], b[1], b[2], b[3], x - b[0], y - b[1], k.get("filter").unwrap_or("none"), k.a("src").unwrap_or(""));
            }
            "i" => shape(k, r, o),
            "table" | "math" => {}
            _ if k.is("noimg") || k.is("nochart") => paint("#88888822", r, [0.0; 2], None, o),
            _ if matches!(k.get("display"), Some("flex" | "grid")) => {}
            _ => {
                let turn = k.get("transform").map(|v| v.replace("deg", ""));
                let (cx, cy) = (x + w / 2.0, y + h / 2.0);
                if let Some(v) = &turn { let _ = write!(o, "<g transform=\"translate({cx} {cy}) {v} translate({} {})\">", -cx, -cy); }
                draw(k, r, o);
                if turn.is_some() { *o += "</g>" }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::{parse, tags};

    #[test]
    fn boxes_land_where_css_puts_them() {
        let n = parse("<i style=\"inset:1px 2px 3px 4px\"></i><i style=\"width:200%;height:50%;left:-50%;top:10px\"></i><i style=\"right:0;bottom:5px;width:20px;height:10px\"></i>");
        let v: Vec<Area> = tags(&n).map(|t| spot(t, [10.0, 0.0, 100.0, 50.0])).collect();
        assert_eq!(v, [[14.0, 1.0, 94.0, 46.0], [-40.0, 10.0, 200.0, 25.0], [90.0, 35.0, 20.0, 10.0]]);
    }

    #[test]
    fn every_fill_becomes_a_picture() {
        let r = gpui::SvgRenderer::new(std::sync::Arc::new(()));
        for (css, want) in [
            ("#ff0000", [255, 0, 0]), ("linear-gradient(90deg,#00ff00 0%,#00ff00 100%)", [0, 255, 0]), ("radial-gradient(circle at 50% 50%,#0000ff 0%,#0000ff 100%)", [0, 0, 255]),
            ("linear-gradient(to bottom right,#0000 calc(50% - 9.0px),#ff0000 calc(50% - 9.0px) calc(50% + 9.0px),#0000 calc(50% + 9.0px)),#ffffff", [255, 0, 0]), ("conic-gradient(from 0deg at 50% 50%,#00ff00 0%,#ff0000 100%)", [0, 255, 0]),
        ] {
            for clip in ["", "clip-path:path('M0 0L20 0L20 20L0 20Z');"] {
                let (html, mut o) = (format!("<i style=\"background:{css};{clip}\"></i>"), String::new());
                shape(tags(&parse(&html)).next().unwrap(), [20.0, 20.0, 20.0, 20.0], &mut o);
                let i = r.render_single_frame(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"20 20 20 20\" width=\"20\" height=\"20\">{o}</svg>").as_bytes(), 1.0).unwrap();
                let (w, b) = (i.size(0).width.0 as usize, i.as_bytes(0).unwrap());
                let at = (w / 2 * w + w / 2) * 4;
                assert_eq!([b[at + 2], b[at + 1], b[at]], want, "{css} {clip}");
            }
        }
    }
}
