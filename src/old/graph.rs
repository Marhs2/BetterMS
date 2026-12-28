//! 옛 Excel의 차트. 종류, 값이 있는 자리, 제목, 축, 범례와 색만 옮긴다. 입체와 그림자 같은 꾸밈은 평평하게 그린다.

use super::ptg::error;
use super::xls::{number, Book};
use super::*;

#[derive(Default)]
struct Series { name: (Option<String>, String), vals: Option<String>, cats: Option<String>, size: Option<String>, words: bool, group: usize, fill: Option<Paint>, line: Option<Paint>, mark: Option<(u16, Paint)>, points: BTreeMap<u16, Paint>, label: u16 }
/// 칠이나 선. 색이 없으면 그리지 않는다. 굵기는 EMU
#[derive(Clone, Copy)]
struct Paint { color: Option<[u8; 3]>, wide: u32, dash: &'static str }
struct Group { id: usize, axes: usize, kind: u16, flags: u16, a: i16, b: i16, varied: bool }
#[derive(Default)]
struct Axis { words: bool, scale: [Option<f64>; 3], log: bool, turn: bool, grid: bool, gone: bool, code: Option<String>, title: String }

fn paint(p: &Paint, line: bool) -> String {
    let c = p.color.map_or("<a:noFill/>".into(), |[r, g, b]| format!("<a:solidFill><a:srgbClr val=\"{r:02X}{g:02X}{b:02X}\"/></a:solidFill>"));
    if line { format!("<a:ln w=\"{}\">{c}<a:prstDash val=\"{}\"/></a:ln>", p.wide, p.dash) } else { c }
}

/// `l`: 차트의 레코드들(종류, 내용)
pub fn chart(book: &Book, l: &[(u16, &[u8])]) -> Option<String> {
    let mut series: Vec<Series> = vec![];
    let mut groups: Vec<Group> = vec![];
    let mut axes: [[Axis; 2]; 2] = Default::default();
    let mut had = [[false; 2]; 2];
    let (mut parent, mut axis, mut legend, mut title) = (0, 0, None, String::new());
    // 열린 묶음들과, 방금 읽은 레코드
    let (mut open, mut last): (Vec<u16>, u16) = (vec![], 0);
    let (mut said, mut point, mut which) = (String::new(), 0xffff, 0);
    let mut held: BTreeMap<(u16, u16), Vec<(u16, String)>> = BTreeMap::new();
    let color = |i: usize| book.color(i as u32);
    for &(kind, b) in l {
        let inside = |k: u16| open.contains(&k);
        match kind {
            0x1033 => open.push(last),
            0x1034 => { open.pop(); }
            0x1003 => series.push(Series { words: u16_at(b, 0) == 3, ..Series::default() }),
            0x1051 => {
                let f = (u8_at(b, 1) == 2).then(|| book.names.place(cut(b, 8, u16_at(b, 6) as usize))).flatten();
                if let Some(s) = series.last_mut().filter(|_| inside(0x1003) && !inside(0x1025)) {
                    match u8_at(b, 0) { 0 => s.name.0 = f, 1 => s.vals = f, 2 => s.cats = f, _ => s.size = f }
                }
            }
            0x100d => {
                let t = if book.old { page(949).decode_without_bom_handling(cut(b, 3, u8_at(b, 2) as usize)).0.into_owned() } else { ptg::text(cut(b, 2, usize::MAX), 1).0 };
                if inside(0x1025) { said = t } else if let Some(s) = series.last_mut().filter(|_| inside(0x1003)) { s.name.1 = t }
            }
            0x1006 => point = u16_at(b, 0),
            0x1007 | 0x100a | 0x1009 if inside(0x1006) && inside(0x1003) => {
                let i = series.len() - 1;
                let s = &mut series[i];
                if kind == 0x1007 {
                    let auto = u16_at(b, 8) & 1 != 0;
                    let p = Paint { color: if u16_at(b, 4) == 5 { None } else if auto { color(32 + i % 8) } else { color(u16_at(b, 10) as usize) }, wide: match u16_at(b, 6) { 0xffff => 3175, 0 => 9525, 1 => 25_400, _ => 38_100 }, dash: ["solid", "dash", "sysDot", "dashDot", "lgDashDotDot"].get(u16_at(b, 4) as usize).copied().unwrap_or("solid") };
                    if point == 0xffff && !auto { s.line = Some(p) }
                } else if kind == 0x100a {
                    let p = Paint { color: if u16_at(b, 8) == 0 { None } else { color(u16_at(b, 12) as usize) }, wide: 0, dash: "" };
                    if u16_at(b, 10) & 1 != 0 {} else if point == 0xffff { s.fill = Some(p) } else { s.points.insert(point, p); }
                } else if point == 0xffff && u16_at(b, 10) & 1 == 0 { s.mark = Some((u16_at(b, 8), Paint { color: color(u16_at(b, 14) as usize), wide: 0, dash: "" })) }
            }
            0x100c if inside(0x1003) => if let Some(s) = series.last_mut() { s.label |= u16_at(b, 0) },
            0x1045 => if let Some(s) = series.last_mut() { s.group = u16_at(b, 0) as usize },
            0x1041 => parent = (u16_at(b, 0) & 1) as usize,
            0x101d => { axis = (u16_at(b, 0) & 1) as usize; if u16_at(b, 0) < 2 { had[parent][axis] = true } }
            0x101f if inside(0x101d) => { let f = u16_at(b, 40); let a = &mut axes[parent][axis]; for i in 0..3 { if f >> i & 1 == 0 { a.scale[i] = Some(f64_at(b, i * 8)).filter(|v| v.is_finite()) } } a.log = f & 0x20 != 0; a.turn = f & 0x40 != 0 }
            0x1020 if inside(0x101d) => { axes[parent][axis].words = true; axes[parent][axis].turn = u16_at(b, 6) & 4 != 0 }
            0x101e if inside(0x101d) => axes[parent][axis].gone = u8_at(b, 2) == 0,
            0x104e if inside(0x101d) => axes[parent][axis].code = book.formats.get(&u16_at(b, 0)).cloned(),
            0x1021 if inside(0x101d) && u16_at(b, 0) == 1 => axes[parent][axis].grid = true,
            0x1014 => groups.push(Group { id: u16_at(b, 18) as usize, axes: parent, kind: 0, flags: 0, a: 0, b: 0, varied: u16_at(b, 16) & 1 != 0 }),
            0x1017..=0x101b | 0x103e..=0x1040 => if let Some(g) = groups.last_mut() { g.kind = kind; (g.a, g.b) = (i16_at(b, 0), i16_at(b, 2)); g.flags = u16_at(b, match kind { 0x1018 | 0x101a | 0x103e..=0x1040 => 0, _ => 4 }) },
            0x1015 => legend = Some(["b", "tr", "t", "r", "l"].get(u8_at(b, 16) as usize).copied().unwrap_or("r")),
            0x1025 => said.clear(),
            0x1027 => { let t = std::mem::take(&mut said); match u16_at(b, 0) { 1 => title = t, 2 => axes[parent][1].title = t, 3 => axes[parent][0].title = t, _ => {} } }
            0x1065 => which = u16_at(b, 0),
            0x203 | 0x27e | 0x204 | 0x205 if which > 0 && open.is_empty() => {
                let v = match kind { 0x203 => number(f64_at(b, 6)), 0x204 => if book.old { String::new() } else { ptg::text(cut(b, 6, usize::MAX), 2).0 }, 0x205 if u8_at(b, 7) != 0 => error(u8_at(b, 6)).into(), 0x205 => u8_at(b, 6).to_string(), _ => continue };
                held.entry((which, u16_at(b, 2))).or_default().push((u16_at(b, 0), v));
            }
            _ => {}
        }
        last = kind;
    }
    groups.retain(|g| g.kind != 0);
    if groups.is_empty() || series.is_empty() { return None }

    let held = |which: u16, i: usize| held.get(&(which, i as u16)).map_or(&[][..], |v| &v[..]);
    let cache = |tag: &str, v: &[(u16, String)]| format!("<c:{tag}>{}<c:ptCount val=\"{}\"/>{}</c:{tag}>", if tag == "numCache" { "<c:formatCode>General</c:formatCode>" } else { "" }, v.iter().map(|p| p.0 as usize + 1).max().unwrap_or(0), v.iter().filter(|p| tag != "numCache" || p.1.parse::<f64>().is_ok()).map(|(i, t)| format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(t))).collect::<String>());
    let data = |f: &Option<String>, words: bool, v: &[(u16, String)]| {
        let (a, b) = if words { ("str", "strCache") } else { ("num", "numCache") };
        match f { Some(f) => format!("<c:{a}Ref><c:f>{}</c:f>{}</c:{a}Ref>", esc(f), if v.is_empty() { String::new() } else { cache(b, v) }), None if v.is_empty() => String::new(), None => cache(if words { "strLit" } else { "numLit" }, v) }
    };
    let rich = |t: &str| format!("<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/>{}</c:rich></c:tx><c:overlay val=\"0\"/></c:title>", t.split('\n').map(|t| format!("<a:p><a:r><a:rPr lang=\"ko-KR\"/><a:t>{}</a:t></a:r></a:p>", esc(t))).collect::<String>());
    let mut plot = String::new();
    for g in &groups {
        let (scatter, bubble) = (g.kind == 0x101b, g.kind == 0x101b && g.flags & 1 != 0);
        let round = g.kind == 0x1019;
        let tag = match g.kind { 0x1017 => "barChart", 0x1018 => "lineChart", 0x1019 if g.b > 0 => "doughnutChart", 0x1019 => "pieChart", 0x101a | 0x103f => "areaChart", 0x101b if bubble => "bubbleChart", 0x101b => "scatterChart", _ => "radarChart" };
        let (stack, full) = if g.kind == 0x1017 { (g.flags & 2 != 0, g.flags & 4 != 0) } else { (g.flags & 1 != 0, g.flags & 2 != 0) };
        let sum = if full { "percentStacked" } else if stack { "stacked" } else if g.kind == 0x1017 { "clustered" } else { "standard" };
        let _ = write!(plot, "<c:{tag}>");
        match tag { "barChart" => { let _ = write!(plot, "<c:barDir val=\"{}\"/><c:grouping val=\"{sum}\"/>", if g.flags & 1 != 0 { "bar" } else { "col" }); } "lineChart" | "areaChart" => { let _ = write!(plot, "<c:grouping val=\"{sum}\"/>"); } "scatterChart" => plot += "<c:scatterStyle val=\"lineMarker\"/>", "radarChart" => { let _ = write!(plot, "<c:radarStyle val=\"{}\"/>", if g.kind == 0x1040 { "filled" } else { "marker" }); } _ => {} }
        let _ = write!(plot, "<c:varyColors val=\"{}\"/>", (g.varied || round) as u8);
        for (i, s) in series.iter().enumerate().filter(|s| s.1.group == g.id) {
            let name = if s.name.0.is_none() && s.name.1.is_empty() { String::new() } else { format!("<c:tx>{}</c:tx>", match &s.name.0 { Some(f) => format!("<c:strRef><c:f>{}</c:f>{}</c:strRef>", esc(f), if s.name.1.is_empty() { String::new() } else { cache("strCache", &[(0, s.name.1.clone())]) }), None => format!("<c:v>{}</c:v>", esc(&s.name.1)) }) };
            let line = matches!(g.kind, 0x1018 | 0x101b | 0x103e) && !bubble;
            let auto = Paint { color: color(if line { 32 } else { 24 } + i % 8), wide: 9525, dash: "solid" };
            let look = if round { String::new() } else if line { paint(&s.line.unwrap_or(auto), true) } else { format!("{}{}", paint(&s.fill.unwrap_or(auto), false), s.line.map_or(String::new(), |l| paint(&l, true))) };
            let look = if look.is_empty() { look } else { format!("<c:spPr>{look}</c:spPr>") };
            let _ = write!(plot, "<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/>{name}{look}");
            if line { let (m, c) = s.mark.unwrap_or((if g.kind == 0x103e { 0 } else { [2, 1, 3, 4, 5, 8, 9, 7][i % 8] }, auto)); let _ = write!(plot, "<c:marker><c:symbol val=\"{}\"/><c:size val=\"5\"/><c:spPr>{}</c:spPr></c:marker>", ["none", "square", "diamond", "triangle", "x", "star", "dot", "dash", "circle", "plus"].get(m as usize).unwrap_or(&"none"), paint(&c, false)); }
            for (k, p) in &s.points { let _ = write!(plot, "<c:dPt><c:idx val=\"{k}\"/><c:spPr>{}</c:spPr></c:dPt>", paint(p, false)); }
            if s.label & 0x3f != 0 { let on = |b: u16| (s.label & b != 0) as u8; let _ = write!(plot, "<c:dLbls><c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"{}\"/><c:showSerName val=\"0\"/><c:showPercent val=\"{}\"/><c:showBubbleSize val=\"0\"/></c:dLbls>", on(1), on(0x14), on(6)); }
            let (cats, vals) = (data(&s.cats, s.words || held(2, i).iter().any(|v| v.1.parse::<f64>().is_err()) || held(2, i).is_empty() && !scatter, held(2, i)), data(&s.vals, false, held(1, i)));
            let put = |tag: &str, d: String| if d.is_empty() { d } else { format!("<c:{tag}>{d}</c:{tag}>") };
            plot += &if scatter { put("xVal", cats) + &put("yVal", vals) } else { put("cat", cats) + &put("val", vals) };
            if bubble { plot += &put("bubbleSize", data(&s.size, false, held(3, i))) }
            plot += "</c:ser>";
        }
        match tag { "barChart" => { let _ = write!(plot, "<c:gapWidth val=\"{}\"/><c:overlap val=\"{}\"/>", g.b.clamp(0, 500), (-(g.a as i32)).clamp(-100, 100)); } "lineChart" => plot += "<c:marker val=\"1\"/>", "pieChart" => { let _ = write!(plot, "<c:firstSliceAng val=\"{}\"/>", g.a.clamp(0, 360)); } "doughnutChart" => { let _ = write!(plot, "<c:firstSliceAng val=\"{}\"/><c:holeSize val=\"{}\"/>", g.a.clamp(0, 360), g.b.clamp(10, 90)); } _ => {} }
        if !round { let _ = write!(plot, "<c:axId val=\"{}\"/><c:axId val=\"{}\"/>", g.axes * 2 + 1, g.axes * 2 + 2); }
        let _ = write!(plot, "</c:{tag}>");
    }
    for (n, pair) in axes.iter().enumerate() {
        let Some(g) = groups.iter().find(|g| g.axes == n && g.kind != 0x1019) else { continue };
        let lying = g.kind == 0x1017 && g.flags & 1 != 0;
        for (k, a) in pair.iter().enumerate() {
            let val = k == 1 || g.kind == 0x101b;
            let tag = if val { "valAx" } else { "catAx" };
            let side = match (k == 1, lying, n) { (false, false, 0) => "b", (false, false, _) => "t", (true, false, 0) => "l", (true, false, _) => "r", (false, true, 0) => "l", (false, true, _) => "r", (true, true, 0) => "b", _ => "t" };
            let [lo, hi, step] = a.scale;
            let num = |t: &str, v: Option<f64>| v.filter(|_| val).map_or(String::new(), |v| format!("<c:{t} val=\"{}\"/>", number(v)));
            let _ = write!(plot, "<c:{tag}><c:axId val=\"{}\"/><c:scaling>{}<c:orientation val=\"{}\"/>{}{}</c:scaling><c:delete val=\"{}\"/><c:axPos val=\"{side}\"/>{}{}{}<c:majorTickMark val=\"out\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"{}\"/><c:crossAx val=\"{}\"/><c:crosses val=\"{}\"/>{}</c:{tag}>",
                n * 2 + k + 1, if a.log && val { "<c:logBase val=\"10\"/>" } else { "" }, if a.turn { "maxMin" } else { "minMax" }, num("max", hi), num("min", lo), !had[n][k] as u8, if a.grid { "<c:majorGridlines/>" } else { "" }, if a.title.is_empty() { String::new() } else { rich(&a.title) },
                a.code.as_ref().filter(|_| val).map_or(String::new(), |c| format!("<c:numFmt formatCode=\"{}\" sourceLinked=\"0\"/>", esc(c))), if a.gone { "none" } else { "nextTo" }, n * 2 + 2 - k, if n == 1 && k == 1 { "max" } else { "autoZero" }, num("majorUnit", step));
        }
    }
    // 계열이 하나뿐이면 제목 자리에 계열 이름이 온다.
    let title = if title.is_empty() { String::new() } else { rich(&title) };
    let base = book.fonts.first().map_or(1000.0, |f| f.size * 100.0);
    Some(format!("<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{OFFICE}\"><c:roundedCorners val=\"0\"/><c:chart>{title}<c:autoTitleDeleted val=\"{}\"/><c:plotArea><c:layout/>{plot}</c:plotArea>{}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:spPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"808080\"/></a:solidFill></a:ln></c:spPr><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{base:.0}\"/></a:pPr><a:endParaRPr lang=\"ko-KR\"/></a:p></c:txPr></c:chartSpace>",
        title.is_empty() as u8, legend.map_or(String::new(), |p| format!("<c:legend><c:legendPos val=\"{p}\"/><c:overlay val=\"0\"/></c:legend>"))))
}
