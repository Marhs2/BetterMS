//! 차트: 파일에 저장된 캐시 값으로 막대·선·영역·원·도넛·분산형을 SVG로 그린다.

use crate::numfmt;
use crate::ooxml::*;
use std::collections::HashMap;
use std::fmt::Write;

struct Series<'a> {
    x: &'a El,
    name: String,
    vals: Vec<Option<f64>>,
    xs: Vec<Option<f64>>,
    color: Rgba,
    fmt: String,
}

struct Group<'a> {
    kind: &'static str,
    x: &'a El,
    series: Vec<Series<'a>>,
    secondary: bool,
}

#[derive(Clone, Copy)]
struct Scale {
    lo: f64,
    hi: f64,
    /// 눈금 사이의 간격. 로그 축에서는 다음 눈금까지의 배수.
    step: f64,
    log: bool,
    /// 큰 값이 아래(왼쪽)로 가는 축
    flip: bool,
}

impl Scale {
    /// 축 위의 자리. 아래(왼쪽) 끝이 0, 위(오른쪽) 끝이 1.
    fn at(self, v: f64) -> f64 {
        let on = |v: f64| if self.log { v.max(self.lo).ln() } else { v };
        let f = (on(v) - on(self.lo)) / (on(self.hi) - on(self.lo));
        if self.flip { 1.0 - f } else { f }
    }
    fn ticks(self) -> impl Iterator<Item = f64> {
        let n = if self.log { (self.hi.ln() - self.lo.ln()) / self.step.ln() } else { (self.hi - self.lo) / self.step };
        (0..=(n + 1e-6).min(200.0) as i32).map(move |i| if self.log { self.lo * self.step.powi(i) } else { self.lo + self.step * i as f64 })
    }
}

/// `fill`은 캐시 값 없이 저장된 참조를 채워 넣을 기회를 준다 (Excel이 아닌 도구로 만든 파일).
pub fn render(pkg: &Package, theme: &Theme, path: &str, w: f64, h: f64, fill: Option<&dyn Fn(&mut El)>) -> String {
    let Some(mut x) = pkg.xml(path) else { return String::new() };
    if let Some(f) = fill {
        f(&mut x);
    }
    draw(&x, theme, w, h).unwrap_or_else(|| "<div class=\"nochart\">이 종류의 차트는 아직 그릴 수 없습니다.</div>".into())
}

fn draw(x: &El, theme: &Theme, w: f64, h: f64) -> Option<String> {
    let chart = x.c("chart")?;
    let plot = chart.c("plotArea")?;
    let axes: Vec<&El> = plot.kids.iter().filter(|k| k.name.ends_with("Ax")).collect();
    let ax_ids = |g: &El| g.cs("axId").filter_map(|a| a.a("val")).map(String::from).collect::<Vec<_>>();
    let axis = |ids: &[String], val: bool| {
        axes.iter().copied().filter(|a| a.val("axId").is_some_and(|i| ids.iter().any(|x| x == i))).filter(|a| (a.name == "valAx") == val).collect::<Vec<_>>()
    };

    let mut groups: Vec<Group> = vec![];
    let mut cats: Vec<String> = vec![];
    let mut n = 0;
    let vary = |g: &El| g.c("varyColors").is_none_or(El::on);
    for g in &plot.kids {
        let kind = match g.name.as_str() {
            "barChart" | "bar3DChart" => "bar",
            "lineChart" | "line3DChart" | "stockChart" => "line",
            "areaChart" | "area3DChart" => "area",
            "pieChart" | "pie3DChart" | "ofPieChart" => "pie",
            "doughnutChart" => "doughnut",
            "scatterChart" | "bubbleChart" => "scatter",
            "radarChart" => "radar",
            _ => continue,
        };
        let mut series = vec![];
        for s in g.cs("ser") {
            let idx = s.val("idx").and_then(num).unwrap_or(n as f64) as usize;
            let (vals, fmt) = numbers(s.c("val").or(s.c("yVal")));
            if cats.is_empty() {
                cats = strings(s.c("cat"));
            }
            let own = s.c("spPr").and_then(|p| if matches!(kind, "line" | "scatter" | "radar") { p.at("ln/solidFill") } else { p.c("solidFill") });
            let mark = s.at("marker/spPr/solidFill");
            series.push(Series {
                x: s,
                name: strings(s.c("tx")).first().cloned().unwrap_or_else(|| format!("계열{}", n + 1)),
                xs: numbers(s.c("xVal")).0,
                vals,
                color: own.or(mark).and_then(|f| theme.color(f, None)).unwrap_or_else(|| accent(theme, idx)),
                fmt,
            });
            n += 1;
        }
        let secondary = axis(&ax_ids(g), true).iter().any(|a| a.val("crosses") == Some("max"));
        groups.push(Group { kind, x: g, series, secondary });
    }
    if groups.iter().all(|g| g.series.is_empty()) {
        return None;
    }
    let count = groups.iter().flat_map(|g| &g.series).map(|s| s.vals.len()).max().unwrap_or(0).max(cats.len());
    while cats.len() < count {
        cats.push((cats.len() + 1).to_string());
    }

    let ink = "#595959";
    // 파일에 적힌 크기(1/100pt)를 px로. 축, 범례, 차트 전체 순으로 처음 적힌 것을 함께 쓴다.
    // shortcut: 축과 범례의 크기가 서로 달라도 하나로 그린다. 크기를 따로 준 차트가 어긋나 보이면 나눈다.
    let size = |e: Option<&El>| e?.a("sz").and_then(num).map(|s| s / 75.0);
    let own = |e: &El| size(e.at("txPr/p/pPr/defRPr"));
    let most = (w.min(h) / 9.0).max(6.0);
    let fs = axes.iter().copied().chain(chart.c("legend")).chain([x]).find_map(own).unwrap_or((w.min(h * 1.6) / 36.0).clamp(9.0, 13.0)).clamp(6.0, most);
    let mut o = format!(
        "<svg class=\"chart\" viewBox=\"0 0 {w:.1} {h:.1}\" font-family=\"{}\" font-size=\"{fs:.1}\" fill=\"{ink}\">",
        font_css(&[&theme.minor.latin, &theme.minor.ea])
    );
    if let Some(c) = x.at("spPr/solidFill").and_then(|f| theme.color(f, None)) {
        let _ = write!(o, "<rect width=\"100%\" height=\"100%\" fill=\"{}\"/>", c.css());
    }
    let (mut l, mut t, mut r, mut b) = (fs, fs, w - fs, h - fs);

    // 제목
    let title = chart.c("title").map(rich_text).filter(|s| !s.is_empty()).or_else(|| {
        // 제목을 지웠다는 표시가 없으면 Office는 계열 하나짜리 차트에 계열 이름을 붙인다.
        let auto = !chart.c("autoTitleDeleted").map_or(chart.c("title").is_none(), El::on);
        (auto && n == 1).then(|| groups[0].series[0].name.clone())
    });
    if let Some(s) = title {
        let rich = chart.at("title/tx/rich/p");
        let ts = rich.and_then(|p| size(p.at("r/rPr")).or(size(p.at("pPr/defRPr")))).or(chart.c("title").and_then(own)).unwrap_or(fs * 1.35).clamp(6.0, most * 1.5);
        let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" font-size=\"{ts:.1}\">{}</text>", w / 2.0, t + ts * 0.8, esc(&s));
        t += ts * 1.2 + fs * 0.8;
    }

    // 범례
    let round = matches!(groups[0].kind, "pie" | "doughnut");
    let by_point = round && vary(groups[0].x);
    let items: Vec<(String, String)> = if by_point {
        cats.iter().enumerate().map(|(i, c)| (c.clone(), point_color(theme, &groups[0].series[0], i, true).css())).collect()
    } else {
        groups.iter().flat_map(|g| &g.series).map(|s| (s.name.clone(), s.color.css())).collect()
    };
    if let Some(lg) = chart.c("legend") {
        let pos = lg.val("legendPos").unwrap_or("r");
        let width = |s: &str| text_w(s) * fs + fs * 2.2;
        if matches!(pos, "b" | "t") {
            let mut rows: Vec<(f64, Vec<&(String, String)>)> = vec![(0.0, vec![])];
            for it in &items {
                let iw = width(&it.0);
                if rows.last().unwrap().0 + iw > r - l && !rows.last().unwrap().1.is_empty() {
                    rows.push((0.0, vec![]));
                }
                let row = rows.last_mut().unwrap();
                row.0 += iw;
                row.1.push(it);
            }
            rows.truncate(3);
            let lh = fs * 1.6;
            let mut y = if pos == "b" { b - lh * rows.len() as f64 + fs } else { t + fs };
            for (rw, row) in &rows {
                let mut cx = (w - rw) / 2.0;
                for it in row {
                    legend_item(&mut o, cx, y, fs, it);
                    cx += width(&it.0);
                }
                y += lh;
            }
            if pos == "b" { b -= lh * rows.len() as f64 + fs * 0.4 } else { t += lh * rows.len() as f64 + fs * 0.4 }
        } else {
            let lw = items.iter().map(|i| width(&i.0)).fold(0.0, f64::max).min(w * 0.4);
            let lh = fs * 1.6;
            let show = items.len().min(((b - t) / lh) as usize);
            let x0 = if pos == "l" { l } else { r - lw };
            let y0 = (t + b) / 2.0 - lh * show as f64 / 2.0 + fs;
            for (i, it) in items.iter().take(show).enumerate() {
                legend_item(&mut o, x0, y0 + lh * i as f64, fs, it);
            }
            if pos == "l" { l += lw + fs * 0.5 } else { r -= lw + fs * 0.5 }
        }
    }

    if round {
        pie(&mut o, theme, &groups[0], &cats, (l, t, r, b), fs, vary(groups[0].x));
        return Some(o + "</svg>");
    }
    if groups[0].kind == "radar" {
        radar(&mut o, &groups[0], &cats, (l, t, r, b), fs);
        return Some(o + "</svg>");
    }

    let horizontal = groups.iter().any(|g| g.kind == "bar" && g.x.val("barDir") == Some("bar"));
    let scatter = groups.iter().all(|g| g.kind == "scatter");
    let main = groups.iter().find(|g| !g.secondary).unwrap_or(&groups[0]);
    let val_ax = axis(&ax_ids(main.x), true);
    let (x_ax, y_ax) = if scatter {
        (val_ax.iter().find(|a| matches!(a.val("axPos"), Some("b" | "t"))).copied(), val_ax.iter().find(|a| matches!(a.val("axPos"), Some("l" | "r"))).copied())
    } else {
        (axis(&ax_ids(main.x), false).first().copied(), val_ax.first().copied())
    };
    let scale1 = scale_for(groups.iter().filter(|g| !g.secondary || std::ptr::eq(*g, main)), y_ax);
    let second = groups.iter().find(|g| g.secondary && !std::ptr::eq(*g, main));
    let sec_ax = second.and_then(|g| axis(&ax_ids(g.x), true).first().copied());
    let scale2 = second.map(|_| scale_for(groups.iter().filter(|g| g.secondary), sec_ax));

    let shown = |a: Option<&El>| a.is_some_and(|a| !a.c("delete").is_some_and(El::on) && a.val("tickLblPos") != Some("none"));
    let percent = |g: &Group| g.x.val("grouping") == Some("percentStacked");
    let label = |v: f64, a: Option<&El>, pct: bool, src: &str| {
        numfmt::format(v, own_format(a.and_then(|a| a.c("numFmt"))).unwrap_or(if pct { "0%" } else { src }), false).0
    };
    let src_fmt = main.series.first().map_or("General", |s| s.fmt.as_str());
    let y_labels: Vec<String> = scale1.ticks().map(|v| label(v, y_ax, percent(main), src_fmt)).collect();
    let widest = |v: &[String]| v.iter().map(|s| text_w(s)).fold(0.0, f64::max) * fs;

    // 축 제목
    let ax_title = |a: Option<&El>| a.and_then(|a| a.c("title")).map(rich_text).filter(|s| !s.is_empty());
    let (left_title, bottom_title) = if horizontal { (ax_title(x_ax), ax_title(y_ax)) } else { (ax_title(y_ax), ax_title(x_ax)) };
    if let Some(s) = left_title {
        let (tx, ty) = (l + fs * 0.6, (t + b) / 2.0);
        let _ = write!(o, "<text transform=\"translate({tx:.1} {ty:.1}) rotate(-90)\" text-anchor=\"middle\">{}</text>", esc(&s));
        l += fs * 1.5;
    }
    if let Some(s) = bottom_title {
        let _ = write!(o, "<text x=\"{:.1}\" y=\"{b:.1}\" text-anchor=\"middle\">{}</text>", (l + r) / 2.0, esc(&s));
        b -= fs * 1.5;
    }

    let x_scale = scatter.then(|| {
        let all = groups.iter().flat_map(|g| &g.series).flat_map(|s| s.xs.iter().flatten().copied());
        nice(all.clone().fold(f64::MAX, f64::min), all.fold(f64::MIN, f64::max), x_ax)
    });
    // 항목 이름은 값이 시작하는 쪽에 붙고, 정해 두었으면 값의 끝 쪽에 붙는다. 뒤집은 축에서는 시작이 위(오른쪽)이다.
    let place = |n: &str| x_ax.and_then(|a| a.val(n));
    let far = scale1.flip != (place("tickLblPos") == Some("high") || place("crosses") == Some("max") && place("tickLblPos") != Some("low"));
    if horizontal {
        if shown(x_ax) {
            let names = (widest(&cats) + fs * 0.6).min(w * 0.4);
            if far { r -= names } else { l += names }
        }
        if shown(y_ax) {
            b -= fs * 1.5;
        }
    } else {
        if shown(y_ax) {
            l += widest(&y_labels) + fs * 0.6;
        }
        if shown(x_ax) {
            if far { t += fs * 1.6 } else { b -= fs * 1.6 }
        }
        if let (Some(s), true) = (scale2, shown(sec_ax)) {
            let v: Vec<String> = s.ticks().map(|v| label(v, sec_ax, second.is_some_and(percent), second.map_or("", |g| &g.series[0].fmt))).collect();
            r -= widest(&v) + fs * 0.6;
            for (v, s2) in s.ticks().zip(&v) {
                let y = b - s.at(v) * (b - t);
                let _ = write!(o, "<text x=\"{:.1}\" y=\"{:.1}\">{}</text>", r + fs * 0.5, y + fs * 0.35, esc(s2));
            }
        }
    }
    let (pw, ph) = ((r - l).max(1.0), (b - t).max(1.0));

    // 값 축과 눈금선
    let grid = y_ax.is_some_and(|a| a.c("majorGridlines").is_some());
    for (v, s) in scale1.ticks().zip(&y_labels) {
        let f = scale1.at(v);
        let (gx, gy) = (l + f * pw, b - f * ph);
        if grid {
            let d = if horizontal { format!("M{gx:.1} {t:.1}V{b:.1}") } else { format!("M{l:.1} {gy:.1}H{r:.1}") };
            let _ = write!(o, "<path d=\"{d}\" stroke=\"#d9d9d9\"/>");
        }
        if shown(y_ax) {
            let (x, y, a) = if horizontal { (gx, b + fs * 1.3, "middle") } else { (l - fs * 0.5, gy + fs * 0.35, "end") };
            let _ = write!(o, "<text x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"{a}\">{}</text>", esc(s));
        }
    }

    // 항목 축
    let reverse = x_ax.and_then(|a| a.val("scaling/orientation")) == Some("maxMin");
    let edge = groups.iter().all(|g| matches!(g.kind, "area")) && count > 1;
    let slots = if edge { count - 1 } else { count }.max(1) as f64;
    let at = |i: usize| {
        let f = if edge { i as f64 / slots } else { (i as f64 + 0.5) / slots };
        match (horizontal, reverse) {
            // 가로 막대는 아래에서 위로 쌓인다.
            (true, false) => b - f * ph,
            (true, true) => t + f * ph,
            (false, false) => l + f * pw,
            (false, true) => r - f * pw,
        }
    };
    if shown(x_ax) {
        let row = if far { t - fs * 0.6 } else { b + fs * 1.4 };
        if let Some(s) = x_scale {
            for v in s.ticks() {
                let _ = write!(o, "<text x=\"{:.1}\" y=\"{row:.1}\" text-anchor=\"middle\">{}</text>", l + s.at(v) * pw, esc(&label(v, x_ax, false, "General")));
            }
        } else {
            let slot = if horizontal { ph } else { pw } / slots;
            let need = if horizontal { fs * 1.2 } else { widest(&cats).min((slot * 1.6).max(fs * 6.0)) + fs * 0.4 };
            let every = (need / slot).ceil().max(1.0) as usize;
            for (i, c) in cats.iter().enumerate().step_by(every) {
                let room = if horizontal { (w * 0.4) / fs } else { slot * every as f64 / fs };
                let (x, y, a) = match (horizontal, far) {
                    (true, false) => (l - fs * 0.5, at(i) + fs * 0.35, "end"),
                    (true, true) => (r + fs * 0.5, at(i) + fs * 0.35, "start"),
                    _ => (at(i), row, "middle"),
                };
                let _ = write!(o, "<text x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"{a}\">{}</text>", esc(&clip(c, room)));
            }
        }
    }

    // 계열
    let mut labels = String::new();
    for g in &groups {
        let s = if g.secondary { scale2.unwrap_or(scale1) } else { scale1 };
        let pos = |v: f64| {
            let f = s.at(v).clamp(0.0, 1.0);
            if horizontal { l + f * pw } else { b - f * ph }
        };
        let stacked = matches!(g.x.val("grouping"), Some("stacked" | "percentStacked"));
        let pct = percent(g);
        let total: Vec<f64> = (0..count).map(|i| g.series.iter().filter_map(|s| s.vals.get(i).copied().flatten()).map(f64::abs).sum()).collect();
        let (mut up, mut down) = (vec![0.0; count], vec![0.0; count]);
        let zero = 0.0f64.clamp(s.lo, s.hi);
        let gap = g.x.val("gapWidth").and_then(num).unwrap_or(150.0) / 100.0;
        let overlap = if stacked { 1.0 } else { g.x.val("overlap").and_then(num).unwrap_or(0.0) / 100.0 };
        let k = g.series.len() as f64;
        let slot = if horizontal { ph } else { pw } / slots;
        let bar = slot / (k - (k - 1.0) * overlap + gap);
        for (si, se) in g.series.iter().enumerate() {
            let say = point_labels(g, se);
            let mut put = |x: f64, y: f64, text: String, ink: &str| {
                if !text.is_empty() {
                    // 끝점에 적은 긴 글이 차트 밖으로 잘리지 않게 안으로 당긴다.
                    let half = text_w(&text) / 2.0 * fs;
                    let x = x.min(w - half).max(half);
                    let _ = write!(labels, "<text x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"middle\" fill=\"{ink}\">{}</text>", esc(&text));
                }
            };
            let mut pts: Vec<Option<(f64, f64, f64)>> = vec![];
            for i in 0..count.max(se.vals.len()) {
                let Some(v) = se.vals.get(i).copied().flatten() else {
                    pts.push(None);
                    continue;
                };
                let text = say(i, v, cats.get(i).map_or("", String::as_str), None);
                if g.kind == "scatter" {
                    let xs = x_scale.unwrap_or(Scale { lo: 0.0, hi: count as f64 + 1.0, step: 1.0, log: false, flip: false });
                    let xv = se.xs.get(i).copied().flatten().unwrap_or(i as f64 + 1.0);
                    let x = l + xs.at(xv) * pw;
                    pts.push(Some((x, pos(v), v)));
                    put(x, pos(v) - fs * 0.6, text, ink);
                    continue;
                }
                let sv = if pct && total[i] > 0.0 { v / total[i] } else { v };
                let from = if stacked {
                    let acc = if sv >= 0.0 { &mut up[i] } else { &mut down[i] };
                    *acc += sv;
                    *acc - sv
                } else {
                    zero
                };
                let to = if stacked { from + sv } else { sv };
                if g.kind == "bar" {
                    let order = if horizontal && !reverse { k - 1.0 - si as f64 } else { si as f64 };
                    let c0 = at(i) - slot / 2.0 + bar * gap / 2.0 + order * bar * (1.0 - overlap);
                    let (p0, p1) = (pos(from), pos(to));
                    let (lo, len) = (p0.min(p1), (p0 - p1).abs());
                    let c = point_color(theme, se, i, vary(g.x) && n == 1 && g.x.c("varyColors").is_some());
                    let light = c.luma() < 0.6;
                    if horizontal {
                        let away = fs * (text_w(&text) / 2.0 + 0.4).max(1.4);
                        let _ = write!(o, "<rect x=\"{lo:.1}\" y=\"{c0:.1}\" width=\"{len:.1}\" height=\"{bar:.1}\" fill=\"{}\"/>", c.css());
                        let (x, i) = if stacked { (lo + len / 2.0, if light { "#fff" } else { ink }) } else { (if s.flip { lo - away } else { lo + len + away }, ink) };
                        put(x, c0 + bar / 2.0 + fs * 0.35, text, i);
                    } else {
                        let _ = write!(o, "<rect x=\"{c0:.1}\" y=\"{lo:.1}\" width=\"{bar:.1}\" height=\"{len:.1}\" fill=\"{}\"/>", c.css());
                        let (y, i) = if stacked { (lo + len / 2.0 + fs * 0.35, if light { "#fff" } else { ink }) } else { (if s.flip { lo + len + fs * 1.1 } else { lo - fs * 0.4 }, ink) };
                        put(c0 + bar / 2.0, y, text, i);
                    }
                    continue;
                }
                pts.push(Some((at(i), pos(to), v)));
                put(at(i), pos(to) - fs * 0.6, text, ink);
                if g.kind == "area" {
                    // 영역의 아랫변을 만들기 위해 시작 위치를 뒤에 붙여 둔다.
                    down[i] = from;
                }
            }
            if g.kind == "bar" {
                continue;
            }
            let smooth = se.x.c("smooth").is_some_and(El::on);
            let line = polyline(&pts, smooth);
            if g.kind == "area" {
                let base: Vec<String> = (0..pts.len()).rev().filter(|i| pts[*i].is_some()).map(|i| format!("L{:.1} {:.1}", at(i), pos(down[i]))).collect();
                let _ = write!(o, "<path d=\"{line}{}Z\" fill=\"{}\"/>", base.concat(), se.color.css());
                down.fill(0.0);
                continue;
            }
            // 거품의 넓이가 값이고, 가장 큰 거품의 지름은 그림판의 1/4이다.
            if let Some(size) = se.x.c("bubbleSize").map(|b| numbers(Some(b)).0) {
                let most = g.series.iter().flat_map(|s| numbers(s.x.c("bubbleSize")).0).flatten().fold(0.0, f64::max);
                let k = g.x.val("bubbleScale").and_then(num).unwrap_or(100.0) / 800.0 * pw.min(ph);
                for ((x, y, _), v) in pts.iter().zip(&size).filter_map(|(p, v)| (*p).zip(v.filter(|v| *v > 0.0))) {
                    let _ = write!(o, "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{:.1}\" fill=\"{}\" fill-opacity=\".8\"/>", k * (v / most).sqrt(), se.color.css());
                }
                continue;
            }
            let no_line = se.x.at("spPr/ln/noFill").is_some() || g.x.val("scatterStyle") == Some("marker");
            if !no_line {
                let lw = se.x.at("spPr/ln").and_then(|l| l.num("w")).map_or(2.2, |w| w / 9525.0);
                let _ = write!(o, "<path d=\"{line}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{lw:.1}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>", se.color.css());
            }
            let marks = match se.x.val("marker/symbol") {
                Some("none") => false,
                Some(_) => true,
                None => g.kind == "scatter" || g.x.c("marker").is_some_and(El::on),
            };
            if marks {
                for (x, y, _) in pts.iter().flatten() {
                    let _ = write!(o, "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{:.1}\" fill=\"{}\"/>", fs * 0.3, se.color.css());
                }
            }
        }
        if s.lo < 0.0 && s.hi > 0.0 || g.kind == "bar" {
            let p = pos(zero);
            let d = if horizontal { format!("M{p:.1} {t:.1}V{b:.1}") } else { format!("M{l:.1} {p:.1}H{r:.1}") };
            let _ = write!(o, "<path d=\"{d}\" stroke=\"#bfbfbf\"/>");
        }
    }
    Some(o + &labels + "</svg>")
}

fn pie(o: &mut String, theme: &Theme, g: &Group, cats: &[String], (l, t, r, b): (f64, f64, f64, f64), fs: f64, vary: bool) {
    let (cx, cy, rad) = ((l + r) / 2.0, (t + b) / 2.0, ((r - l).min(b - t) / 2.0 - fs * 0.5).max(1.0));
    let hole = if g.kind == "doughnut" { g.x.val("holeSize").and_then(num).unwrap_or(50.0) / 100.0 } else { 0.0 };
    let rings = if g.kind == "doughnut" { g.series.len().max(1) } else { 1 };
    // 떼어 놓은 조각이 있으면 그만큼 원을 줄인다.
    let away = |s: &Series, i: usize| {
        let own = s.x.cs("dPt").find(|d| d.val("idx").and_then(num) == Some(i as f64)).and_then(|d| d.val("explosion"));
        own.or(s.x.val("explosion")).and_then(num).unwrap_or(0.0).clamp(0.0, 400.0) / 100.0
    };
    let far = g.series.iter().take(rings).flat_map(|s| (0..s.vals.len()).map(move |i| away(s, i))).fold(0.0, f64::max);
    let rad = rad / (1.0 + far);
    let thick = rad * (1.0 - hole) / rings as f64;
    let start = g.x.val("firstSliceAng").and_then(num).unwrap_or(0.0).to_radians();
    let mut labels = String::new();
    for (ri, s) in g.series.iter().take(rings).enumerate() {
        let sum: f64 = s.vals.iter().flatten().map(|v| v.abs()).sum();
        if sum <= 0.0 {
            continue;
        }
        let (r0, r1) = (rad * hole + thick * ri as f64, rad * hole + thick * (ri + 1) as f64);
        let mut a = start;
        let say = point_labels(g, s);
        for (i, v) in s.vals.iter().enumerate() {
            let Some(v) = v.map(f64::abs).filter(|v| *v > 0.0) else { continue };
            let sweep = (v / sum * std::f64::consts::TAU).min(std::f64::consts::TAU - 1e-4);
            let (mid, off) = (a + sweep / 2.0, rad * away(s, i));
            let (cx, cy) = (cx + off * mid.sin(), cy - off * mid.cos());
            let p = |a: f64, r: f64| format!("{:.2} {:.2}", cx + r * a.sin(), cy - r * a.cos());
            let big = (sweep > std::f64::consts::PI) as u8;
            let e = a + sweep;
            let inner = if r0 > 0.0 { format!("L{}A{r0:.2} {r0:.2} 0 {big} 0 {}Z", p(e, r0), p(a, r0)) } else { format!("L{cx:.2} {cy:.2}Z") };
            let c = point_color(theme, s, i, vary);
            let _ = write!(o, "<path d=\"M{}A{r1:.2} {r1:.2} 0 {big} 1 {}{inner}\" fill=\"{}\" stroke=\"#fff\" stroke-width=\"1.5\"/>", p(a, r1), p(e, r1), c.css());
            let text = say(i, v, cats.get(i).map_or("", String::as_str), Some(v / sum));
            if !text.is_empty() && sweep > 0.12 {
                let (m, lr) = (mid, if r0 > 0.0 { (r0 + r1) / 2.0 } else { r1 * 0.68 });
                let ink = if c.luma() < 0.62 { "#fff" } else { "#333" };
                let _ = write!(labels, "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{ink}\">{}</text>", cx + lr * m.sin(), cy - lr * m.cos() + fs * 0.35, esc(&text));
            }
            a = e;
        }
    }
    o.push_str(&labels);
}

fn radar(o: &mut String, g: &Group, cats: &[String], (l, t, r, b): (f64, f64, f64, f64), fs: f64) {
    let (cx, cy, rad) = ((l + r) / 2.0, (t + b) / 2.0, ((r - l).min(b - t) / 2.0 - fs * 1.8).max(1.0));
    let s = scale_for(std::iter::once(g), None);
    let n = cats.len().max(3);
    let p = |i: usize, f: f64| {
        let a = i as f64 / n as f64 * std::f64::consts::TAU;
        (cx + rad * f * a.sin(), cy - rad * f * a.cos())
    };
    let ring = |f: &dyn Fn(usize) -> f64| (0..n).map(|i| p(i, f(i))).map(|(x, y)| format!("{x:.1},{y:.1}")).collect::<Vec<_>>().join(" ");
    for k in 1..=4 {
        let _ = write!(o, "<polygon points=\"{}\" fill=\"none\" stroke=\"#d9d9d9\"/>", ring(&|_| k as f64 / 4.0));
    }
    for (i, c) in cats.iter().enumerate() {
        let (x, y) = p(i, 1.0 + fs * 1.1 / rad);
        let _ = write!(o, "<text x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"middle\">{}</text>", y + fs * 0.35, esc(c));
    }
    let filled = g.x.val("radarStyle") == Some("filled");
    for se in &g.series {
        let c = se.color.css();
        let pts = ring(&|i| s.at(se.vals.get(i).copied().flatten().unwrap_or(0.0)).clamp(0.0, 1.0));
        let _ = write!(o, "<polygon points=\"{pts}\" fill=\"{}\" fill-opacity=\".5\" stroke=\"{c}\" stroke-width=\"2\"/>", if filled { &c } else { "none" });
    }
}

fn legend_item(o: &mut String, x: f64, y: f64, fs: f64, (name, color): &(String, String)) {
    let _ = write!(o, "<rect x=\"{x:.1}\" y=\"{:.1}\" width=\"{s:.1}\" height=\"{s:.1}\" rx=\"1.5\" fill=\"{color}\"/><text x=\"{:.1}\" y=\"{y:.1}\">{}</text>", y - fs * 0.75, x + fs * 1.2, esc(name), s = fs * 0.75);
}

fn polyline(pts: &[Option<(f64, f64, f64)>], smooth: bool) -> String {
    let mut d = String::new();
    for run in pts.split(|p| p.is_none()) {
        let q: Vec<(f64, f64)> = run.iter().flatten().map(|p| (p.0, p.1)).collect();
        for (i, (x, y)) in q.iter().enumerate() {
            if i == 0 {
                let _ = write!(d, "M{x:.1} {y:.1}");
            } else if smooth {
                // Catmull-Rom → 베지에
                let (p0, p1, p3) = (q[i.saturating_sub(2)], q[i - 1], *q.get(i + 1).unwrap_or(&q[i]));
                let _ = write!(d, "C{:.1} {:.1} {:.1} {:.1} {x:.1} {y:.1}", p1.0 + (x - p0.0) / 6.0, p1.1 + (y - p0.1) / 6.0, x - (p3.0 - p1.0) / 6.0, y - (p3.1 - p1.1) / 6.0);
            } else {
                let _ = write!(d, "L{x:.1} {y:.1}");
            }
        }
    }
    d
}

fn accent(theme: &Theme, i: usize) -> Rgba {
    let c = theme.scheme(&format!("accent{}", i % 6 + 1)).unwrap_or(Rgba { r: 68.0, g: 114.0, b: 196.0, a: 1.0 });
    match i / 6 % 3 {
        0 => c,
        1 => c.tint(-0.35),
        _ => c.tint(0.4),
    }
}

fn point_color(theme: &Theme, s: &Series, i: usize, vary: bool) -> Rgba {
    let own = s.x.cs("dPt").find(|d| d.val("idx").and_then(num) == Some(i as f64)).and_then(|d| theme.color(d.at("spPr/solidFill")?, None));
    own.unwrap_or_else(|| if vary { accent(theme, i) } else { s.color })
}

/// 원본을 따르지 않고 따로 정한 숫자 서식
fn own_format(nf: Option<&El>) -> Option<&str> {
    nf.filter(|n| !is_true(n.a("sourceLinked")))?.a("formatCode")
}

/// 점마다 적을 글을 만드는 함수. (몇 번째, 값, 항목 이름, 전체에서 차지하는 몫) → 글. 적지 않을 점은 빈 글이다.
/// 한 점에만 따로 정한 것(dLbl)이 계열이나 차트 전체의 것보다 앞선다.
fn point_labels<'a>(g: &Group<'a>, s: &'a Series<'a>) -> impl Fn(usize, f64, &str, Option<f64>) -> String + 'a {
    let all = s.x.c("dLbls").or(g.x.c("dLbls"));
    let each: HashMap<usize, &El> = all.iter().flat_map(|d| d.cs("dLbl")).filter_map(|d| Some((d.val("idx").and_then(num)? as usize, d))).collect();
    move |i, v, cat, share| {
        let own = each.get(&i).copied();
        if own.or(all).is_none_or(|d| d.c("delete").is_some_and(El::on)) {
            return String::new();
        }
        let get = |n: &str| own.and_then(|d| d.c(n)).or(all?.c(n));
        let show = |n: &str| get(n).is_some_and(El::on);
        // 값과 백분율을 함께 적으면 백분율 서식은 백분율에만 쓴다.
        let (code, both) = (own_format(get("numFmt")), share.is_some() && show("showVal") && show("showPercent"));
        let part = |n: &str| match n {
            "SERIESNAME" | "showSerName" => Some(s.name.clone()),
            "CATEGORYNAME" | "XVALUE" | "showCatName" => Some(s.xs.get(i).copied().flatten().map_or(cat.into(), |x| numfmt::format(x, "General", false).0)),
            "VALUE" | "YVALUE" | "showVal" => Some(numfmt::format(v, code.filter(|c| !(both && c.contains('%'))).unwrap_or(&s.fmt), false).0),
            "PERCENTAGE" | "showPercent" => share.map(|p| numfmt::format(p, code.filter(|c| c.contains('%')).unwrap_or("0%"), false).0),
            _ => None,
        };
        // 직접 적은 글. 값이 들어갈 자리를 모두 알 때만 쓴다.
        let line = |p: &El| {
            let one = |k: &El| match k.name.as_str() {
                "fld" => part(k.a("type")?),
                "br" => Some(" ".into()),
                _ => Some(k.c("t").map_or("", |t| t.text.as_str()).into()),
            };
            p.kids.iter().map(one).collect::<Option<String>>()
        };
        let typed = match own.and_then(|d| d.at("tx/rich")) {
            Some(r) => r.cs("p").map(line).collect::<Option<Vec<_>>>().map(|l| l.join(" ")),
            None => own.map(rich_text),
        };
        typed.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| {
            ["showSerName", "showCatName", "showVal", "showPercent"].into_iter().filter(|n| show(n)).filter_map(part).collect::<Vec<_>>().join(" ")
        })
    }
}

fn scale_for<'a>(groups: impl Iterator<Item = &'a Group<'a>>, ax: Option<&El>) -> Scale {
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    let mut from_zero = false;
    let log = log_base(ax).is_some();
    for g in groups {
        let mode = g.x.val("grouping");
        from_zero |= g.kind != "scatter" && g.kind != "line";
        if mode == Some("percentStacked") {
            lo = lo.min(0.0);
            hi = hi.max(1.0);
        } else if mode == Some("stacked") {
            for i in 0..g.series.iter().map(|s| s.vals.len()).max().unwrap_or(0) {
                let v = || g.series.iter().filter_map(|s| s.vals.get(i).copied().flatten());
                hi = hi.max(v().filter(|v| *v > 0.0).sum());
                lo = lo.min(v().filter(|v| *v < 0.0).sum());
            }
        } else {
            for v in g.series.iter().flat_map(|s| s.vals.iter().flatten()).filter(|v| !log || **v > 0.0) {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
        }
    }
    if from_zero && !log {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    nice(lo, hi, ax)
}

fn log_base(ax: Option<&El>) -> Option<f64> {
    ax?.val("scaling/logBase").and_then(num).filter(|b| (2.0..=1000.0).contains(b))
}

/// 데이터 범위를 읽기 좋은 눈금으로 넓힌다. 축에 고정된 최소·최대가 있으면 그대로 쓴다.
fn nice(mut lo: f64, mut hi: f64, ax: Option<&El>) -> Scale {
    if lo > hi {
        (lo, hi) = (0.0, 1.0);
    }
    let fix = |n: &str| ax.and_then(|a| a.val(&format!("scaling/{n}"))).and_then(num);
    let (fl, fh) = (fix("min"), fix("max"));
    let flip = ax.and_then(|a| a.val("scaling/orientation")) == Some("maxMin");
    if let Some(base) = log_base(ax) {
        // 눈금은 밑의 거듭제곱이다. 1보다 작은 값이 없으면 1부터 시작하고, 로그로 나타낼 수 없는 0과 음수는 바닥에 놓는다.
        let exp = |v: f64| v.clamp(1e-300, 1e300).ln() / base.ln();
        let low = if lo > 0.0 { lo } else { hi / base / base };
        let lo = fl.filter(|v| *v > 0.0).unwrap_or(base.powf((exp(low.min(1.0)) + 1e-9).floor()));
        let hi = fh.unwrap_or(base.powf((exp(hi) - 1e-9).ceil()));
        return Scale { lo, hi: if hi > lo { hi } else { lo * base }, step: base, log: true, flip };
    }
    // 엑셀 규칙: 값들이 서로 많이 다르면 0부터 시작한다.
    if lo > 0.0 && (hi - lo) / hi > 1.0 / 6.0 {
        lo = 0.0;
    }
    if hi == lo {
        hi = lo + lo.abs().max(1.0);
    }
    (lo, hi) = (fl.unwrap_or(lo), fh.unwrap_or(hi));
    if hi <= lo {
        hi = lo + 1.0;
    }
    let raw = (hi - lo) / 5.0;
    let mag = 10f64.powf(raw.log10().floor());
    let auto = [1.0, 2.0, 5.0, 10.0].map(|m| m * mag).into_iter().find(|s| *s >= raw * 0.999).unwrap_or(mag * 10.0);
    let step = ax.and_then(|a| a.val("majorUnit")).and_then(num).filter(|s| *s > 0.0 && (hi - lo) / s < 200.0).unwrap_or(auto);
    if fl.is_none() {
        lo = (lo / step + 1e-9).floor() * step;
    }
    if fh.is_none() {
        let top = (hi / step - 1e-9).ceil() * step;
        hi = if top - hi < step * 0.05 && hi != 1.0 { top + step } else { top };
    }
    Scale { lo, hi, step, log: false, flip }
}

fn cache(e: &El) -> Option<&El> {
    let r = e.kids.iter().find(|k| k.name.ends_with("Ref") || k.name.ends_with("Lit"))?;
    r.kids.iter().find(|k| k.name.ends_with("Cache")).or(Some(r))
}

/// 엑셀 한 시트의 최대 행 수. 손상된 개수 값으로 메모리를 잡아먹지 않게 한다.
const MAX_POINTS: f64 = 1_048_576.0;

fn points(c: &El) -> (usize, Vec<(usize, &str)>) {
    let n = c.val("ptCount").and_then(num).unwrap_or(0.0).clamp(0.0, MAX_POINTS) as usize;
    let list = c.c("lvl").unwrap_or(c).cs("pt");
    (n, list.filter_map(|p| Some((p.num("idx")? as usize, p.c("v")?.text.as_str()))).filter(|(i, _)| *i < n).collect())
}

fn numbers(e: Option<&El>) -> (Vec<Option<f64>>, String) {
    let Some(c) = e.and_then(cache) else { return (vec![], "General".into()) };
    let (n, pts) = points(c);
    let mut v = vec![None; n];
    for (i, s) in pts {
        v[i] = num(s);
    }
    (v, c.c("formatCode").map_or("General".into(), |f| f.text.clone()))
}

fn strings(e: Option<&El>) -> Vec<String> {
    let Some(e) = e else { return vec![] };
    if let Some(v) = e.c("v") {
        return vec![v.text.clone()];
    }
    let Some(c) = cache(e) else { return vec![] };
    let (n, pts) = points(c);
    let fmt = c.c("formatCode").map(|f| f.text.as_str());
    let mut v = vec![String::new(); n];
    for (i, s) in pts {
        v[i] = match (fmt, num(s)) {
            (Some(f), Some(x)) => numfmt::format(x, f, false).0,
            _ => s.into(),
        };
    }
    v
}

fn rich_text(e: &El) -> String {
    let Some(tx) = e.c("tx") else { return String::new() };
    if let Some(r) = tx.c("rich") {
        return r.cs("p").flat_map(|p| p.cs("r")).filter_map(|r| r.c("t")).map(|t| t.text.as_str()).collect();
    }
    strings(Some(tx)).join(" ")
}

/// 글자 폭 어림값 (em). 한글·한자는 1, 나머지는 절반 남짓.
fn text_w(s: &str) -> f64 {
    s.chars().map(|c| if c as u32 > 0x1100 { 0.95 } else { 0.56 }).sum()
}

fn clip(s: &str, room: f64) -> String {
    if text_w(s) <= room {
        return s.into();
    }
    let mut o = String::new();
    for c in s.chars() {
        if text_w(&o) + 1.5 > room {
            break;
        }
        o.push(c);
    }
    o + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_scale_is_readable() {
        let s = nice(0.0, 93.0, None);
        assert_eq!((s.lo, s.hi, s.step), (0.0, 100.0, 20.0));
        let s = nice(-12.0, 30.0, None);
        assert!(s.lo <= -12.0 && s.hi >= 30.0 && s.lo % s.step == 0.0);
        let s = nice(5.0, 5.0, None);
        assert!(s.hi > s.lo);
    }

    #[test]
    fn axes_can_be_flipped_and_logarithmic() {
        let ax = |s: &str| parse_xml(&format!("<valAx><scaling>{s}</scaling></valAx>")).unwrap();
        let (up, down) = (nice(1.0, 5.0, None), nice(1.0, 5.0, Some(&ax("<orientation val=\"maxMin\"/>"))));
        assert!([0.0, 2.0, 6.0].iter().all(|v| (up.at(*v) + down.at(*v) - 1.0).abs() < 1e-9) && down.at(1.0) > down.at(5.0));
        let log = |lo, hi, more: &str| nice(lo, hi, Some(&ax(&format!("<logBase val=\"10\"/>{more}"))));
        let s = log(2.0, 9000.0, "");
        assert_eq!(s.ticks().collect::<Vec<_>>(), [1.0, 10.0, 100.0, 1000.0, 10000.0]);
        assert!((s.at(100.0) - 0.5).abs() < 1e-9 && s.at(-3.0) == 0.0);
        assert_eq!(log(0.02, 40.0, "<max val=\"50\"/>").ticks().count(), 4);
        // 로그로 나타낼 수 없는 범위도 그린다.
        for s in [log(-5.0, -1.0, ""), log(0.0, 0.0, ""), log(f64::MIN_POSITIVE, f64::MAX, ""), log(1.0, 2.0, "<min val=\"-1\"/><max val=\"-2\"/>")] {
            assert!(s.at(1.0).is_finite() && s.hi > s.lo && s.ticks().count() <= 201);
        }
    }

    #[test]
    fn category_names_stay_where_the_axis_puts_them() {
        // 이름이 그림의 위쪽에 있는가
        let above = |flip: bool, more: &str| {
            let turn = if flip { "maxMin" } else { "minMax" };
            let ser = "<ser><cat><strLit><ptCount val=\"1\"/><pt idx=\"0\"><v>봄</v></pt></strLit></cat><val><numLit><ptCount val=\"1\"/><pt idx=\"0\"><v>3</v></pt></numLit></val></ser>";
            let axes = format!("<catAx><axId val=\"1\"/>{more}</catAx><valAx><axId val=\"2\"/><scaling><orientation val=\"{turn}\"/></scaling></valAx>");
            let x = format!("<chartSpace><chart><autoTitleDeleted val=\"1\"/><plotArea><lineChart>{ser}<axId val=\"1\"/><axId val=\"2\"/></lineChart>{axes}</plotArea></chart></chartSpace>");
            let svg = draw(&parse_xml(&x).unwrap(), &Theme::default(), 480.0, 360.0).unwrap();
            let at = svg.split("<text ").find(|t| t.contains(">봄<")).and_then(|t| num(t.split("y=\"").nth(1)?.split('"').next()?)).unwrap();
            at < 180.0
        };
        let (high, max) = ("<tickLblPos val=\"high\"/>", "<crosses val=\"max\"/>");
        assert_eq!([above(false, ""), above(true, ""), above(true, high), above(true, max), above(false, high)], [false, true, false, false, true]);
    }

    #[test]
    fn labels_follow_their_format_and_single_points() {
        let texts = |labels: &str| -> Vec<String> {
            let pts: String = (0..3).map(|i| format!("<pt idx=\"{i}\"><v>{}</v></pt>", (i + 1) as f64 / 8.0)).collect();
            let ser = format!("<ser><tx><v>몫</v></tx><dLbls>{labels}</dLbls><val><numLit><ptCount val=\"3\"/>{pts}</numLit></val></ser>");
            let x = format!("<chartSpace><chart><autoTitleDeleted val=\"1\"/><plotArea><lineChart>{ser}</lineChart></plotArea></chart></chartSpace>");
            let svg = draw(&parse_xml(&x).unwrap(), &Theme::default(), 480.0, 360.0).unwrap();
            svg.split("</text>").filter_map(|t| t.rsplit_once('>').map(|t| t.1.to_string())).filter(|t| !t.is_empty()).collect()
        };
        let (pct, on, off) = ("<numFmt formatCode=\"0.0%\" sourceLinked=\"0\"/>", "<showVal val=\"1\"/>", "<showVal val=\"0\"/>");
        assert_eq!(texts(&format!("{pct}{on}")), ["12.5%", "25.0%", "37.5%"]);
        assert_eq!(texts(&format!("<numFmt formatCode=\"0.0%\" sourceLinked=\"1\"/>{on}")), ["0.125", "0.25", "0.375"]);
        let one = |i: u8, x: &str| format!("<dLbl><idx val=\"{i}\"/>{x}</dLbl>");
        let rich = "<tx><rich><p><r><t>목표</t></r><br/><fld type=\"VALUE\"><t>[값]</t></fld></p></rich></tx>";
        assert_eq!(texts(&format!("{}{off}", one(2, &format!("{rich}{pct}{on}")))), ["목표 37.5%"]);
        assert_eq!(texts(&format!("{}{}{on}", one(0, "<delete val=\"1\"/>"), one(1, "<showSerName val=\"1\"/>"))), ["몫 0.25", "0.375"]);
    }

    #[test]
    fn text_size_and_bubbles_come_from_the_file() {
        let nums = |tag: &str, v: [&str; 2]| format!("<{tag}><numLit><ptCount val=\"2\"/><pt idx=\"0\"><v>{}</v></pt><pt idx=\"1\"><v>{}</v></pt></numLit></{tag}>", v[0], v[1]);
        let text = |sz: &str| format!("<txPr><p><pPr><defRPr sz=\"{sz}\"/></pPr></p></txPr>");
        let svg = |sz: &str| {
            let ser = [nums("xVal", ["1", "2"]), nums("yVal", ["3", "4"]), nums("bubbleSize", ["1", "4"])].concat();
            let x = format!("<chartSpace><chart><plotArea><bubbleChart><ser>{ser}</ser></bubbleChart></plotArea></chart>{}</chartSpace>", text(sz));
            draw(&parse_xml(&x).unwrap(), &Theme::default(), 480.0, 360.0).unwrap()
        };
        assert!(svg("1800").contains("font-size=\"24.0\""));
        // 터무니없는 크기는 차트 안에 들어가는 만큼만 따른다.
        assert!(svg("99999999").contains("font-size=\"40.0\""));
        let r: Vec<f64> = svg("900").split(" r=\"").skip(1).filter_map(|t| t.split('"').next()?.parse().ok()).collect();
        assert!(r.len() == 2 && (r[1] / r[0] - 2.0).abs() < 0.01, "{r:?}");
    }
}
