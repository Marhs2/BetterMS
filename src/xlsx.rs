//! Excel: 셀 값·서식·조건부 서식·표·그리기를 읽어 화면이 바로 그릴 수 있는 JSON으로 만든다.
//! 시트는 사용자가 탭을 누를 때 하나씩 해석한다.

use crate::drawing::{self, Dc, Inherit};
use crate::numfmt;
use crate::ooxml::*;
use serde_json::{json, Value};
use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Mutex;

const MAX_ROW: u32 = 1_048_576;
const MAX_COL: u32 = 16_384;

pub struct Book {
    pub pkg: Package,
    theme: Theme,
    sheets: Vec<(String, String)>,
    strings: Vec<Text>,
    styles: Styles,
    date1904: bool,
    ids: Mutex<u32>,
}

/// 공유 문자열. 서식이 섞인 글자는 HTML도 함께 가진다.
#[derive(Default)]
struct Text {
    plain: String,
    html: Option<String>,
}

#[derive(Default)]
struct Styles {
    css: Vec<String>,
    codes: Vec<String>,
    filled: Vec<bool>,
    colored: Vec<bool>,
    dxfs: Vec<String>,
    /// 숫자 한 글자의 폭(px). 열 너비 단위의 기준이다.
    digit: f64,
}

struct Cell {
    r: u32,
    c: u32,
    s: usize,
    text: String,
    /// 0 글자, 1 숫자, 2 논리값·오류
    kind: u8,
    num: Option<f64>,
    raw: Option<String>,
    html: Option<String>,
    css: String,
}

impl Book {
    pub fn open(pkg: Package) -> Res<(Book, Value)> {
        let main = pkg.main_part().ok_or("통합 문서 본문을 찾을 수 없습니다.")?;
        let wb = pkg.xml(&main).ok_or("통합 문서 본문을 읽을 수 없습니다. 이진 형식(.xlsb)은 지원하지 않습니다.")?;
        let rels = pkg.rels(&main);
        let theme = Theme::load(&pkg, rel_of(&rels, "theme"));
        let styles = Styles::load(rel_of(&rels, "styles").and_then(|p| pkg.xml(p)).unwrap_or_default(), &theme);
        let mut strings = vec![];
        if let Some(t) = rel_of(&rels, "sharedStrings").and_then(|p| pkg.text(p)) {
            // 문자열이 하나도 없는 파일은 빈 루트만 있어 오류가 아니다.
            let _ = parse_each(&t, "si", |si| strings.push(rich(&si, &theme)));
        }
        let sheets: Vec<(String, String)> = wb
            .c("sheets")
            .iter()
            .flat_map(|s| s.cs("sheet"))
            .filter(|s| !matches!(s.a("state"), Some("hidden" | "veryHidden")))
            .filter_map(|s| Some((s.a("name")?.to_string(), rels.get(s.a("r:id")?)?.target.clone())))
            .collect();
        if sheets.is_empty() {
            return Err("표시할 시트가 없습니다.".into());
        }
        let hidden_before = |i: usize| wb.c("sheets").map_or(0, |s| s.cs("sheet").take(i).filter(|s| s.a("state").is_some_and(|v| v != "visible")).count());
        let tab = wb.at("bookViews/workbookView").and_then(|v| v.num("activeTab")).unwrap_or(0.0) as usize;
        let active = tab.saturating_sub(hidden_before(tab)).min(sheets.len() - 1);
        let meta = json!({
            "type": "book",
            "css": styles.css,
            "sheets": sheets.iter().map(|s| &s.0).collect::<Vec<_>>(),
            "active": active,
        });
        let date1904 = wb.c("workbookPr").is_some_and(|p| is_true(p.a("date1904")));
        Ok((Book { pkg, theme, sheets, strings, styles, date1904, ids: Mutex::new(0) }, meta))
    }

    /// 시트 하나의 JSON. 셀이 수백만 개일 수 있어 `Value`를 거치지 않고 바로 쓴다.
    pub fn sheet(&self, i: usize) -> Res<String> {
        let path = &self.sheets.get(i).ok_or("없는 시트입니다.")?.1;
        let text = self.pkg.text(path).ok_or("시트를 읽을 수 없습니다.")?;
        let mut cells: Vec<Cell> = vec![];
        let mut heights: Vec<(u32, f64)> = vec![];
        let mut row = 0;
        let x = parse_each(&text, "row", |r| {
            row = r.num("r").map_or(row + 1, |n| n as u32);
            if row == 0 || row > MAX_ROW {
                return;
            }
            if is_true(r.a("hidden")) {
                heights.push((row - 1, 0.0));
            } else if let Some(h) = r.num("ht") {
                heights.push((row - 1, (h * 4.0 / 3.0).round()));
            }
            let mut col = 0;
            for c in r.cs("c") {
                col = c.a("r").and_then(parse_ref).map_or(col + 1, |p| p.1 + 1);
                if col <= MAX_COL {
                    cells.extend(self.cell(c, row - 1, col - 1));
                }
            }
        })?;

        let fmt = x.c("sheetFormatPr");
        let digit = self.styles.digit;
        let px = |w: f64| (w * digit + 0.5).floor();
        let def_w = fmt.and_then(|f| f.num("defaultColWidth")).map_or(px(8.43) + 5.0, px);
        let def_h = fmt.and_then(|f| f.num("defaultRowHeight")).map_or(20.0, |h| (h * 4.0 / 3.0).round());
        // [처음, 끝, 폭, 스타일]
        let cols: Vec<(u32, u32, f64, usize)> = x
            .c("cols")
            .iter()
            .flat_map(|c| c.cs("col"))
            .filter_map(|c| {
                let w = if is_true(c.a("hidden")) { 0.0 } else { c.num("width").map_or(def_w, px) };
                Some((c.num("min")? as u32 - 1, c.num("max")?.min(MAX_COL as f64) as u32 - 1, w, c.num("style").unwrap_or(0.0) as usize))
            })
            .collect();
        let merges: Vec<[u32; 4]> = x.c("mergeCells").iter().flat_map(|m| m.cs("mergeCell")).filter_map(|m| parse_range(m.a("ref")?)).collect();
        let view = x.at("sheetViews/sheetView");
        let pane = view.and_then(|v| v.c("pane")).filter(|p| matches!(p.a("state"), Some("frozen" | "frozenSplit")));
        let split = |n: &str| pane.and_then(|p| p.num(n)).unwrap_or(0.0) as u32;

        let rels = self.pkg.rels(path);
        for t in x.c("tableParts").iter().flat_map(|t| t.cs("tablePart")) {
            if let Some(tb) = t.a("r:id").and_then(|r| rels.get(r)).and_then(|r| self.pkg.xml(&r.target)) {
                self.table_style(&tb, &mut cells);
            }
        }
        for cf in x.cs("conditionalFormatting") {
            let ranges: Vec<[u32; 4]> = cf.a("sqref").unwrap_or("").split(' ').filter_map(parse_range).collect();
            for rule in cf.cs("cfRule") {
                self.conditional(rule, &ranges, &mut cells);
            }
        }
        let links: HashMap<String, String> = x
            .c("hyperlinks")
            .iter()
            .flat_map(|h| h.cs("hyperlink"))
            .filter_map(|h| {
                let (r, c) = parse_ref(h.a("ref")?.split(':').next()?)?;
                let l = rels.get(h.a("r:id")?).filter(|l| l.external)?;
                Some((format!("{},{c}", r - 1), l.target.clone()))
            })
            .collect();

        let col_x = |c: u32, off: f64| {
            let custom: f64 = cols.iter().filter(|k| k.0 < c).map(|k| (k.1.min(c - 1) - k.0 + 1) as f64 * (k.2 - def_w)).sum();
            c as f64 * def_w + custom + off / 9525.0
        };
        let row_y = |r: u32, off: f64| r as f64 * def_h + heights.iter().filter(|h| h.0 < r).map(|h| h.1 - def_h).sum::<f64>() + off / 9525.0;
        let drawings = x
            .c("drawing")
            .and_then(|d| rels.get(d.a("r:id")?))
            .map(|r| self.drawings(&r.target, &col_x, &row_y))
            .unwrap_or_default();

        cells.sort_by_key(|c| (c.r, c.c));
        let (max_r, max_c) = cells.iter().fold((0, 0), |m, c| (m.0.max(c.r), m.1.max(c.c)));
        let rows: Vec<_> = cells
            .chunk_by(|a, b| a.r == b.r)
            .map(|g| (g[0].r, g.iter().map(|c| (c.c, c.s, &c.text, c.kind, &c.raw, &c.css, &c.html, c.num)).collect::<Vec<_>>()))
            .collect();
        let rows = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
        let mut out = json!({
            "cols": cols, "heights": heights, "defW": def_w, "defH": def_h, "merges": merges,
            "freeze": [split("ySplit"), split("xSplit")], "links": links, "drawings": drawings,
            "grid": view.is_none_or(|v| !matches!(v.a("showGridLines"), Some("0" | "false"))) && x.name != "chartsheet",
            "maxR": max_r, "maxC": max_c,
        })
        .to_string();
        out.pop();
        Ok(out + ",\"rows\":" + &rows + "}")
    }

    fn cell(&self, c: &El, r: u32, col: u32) -> Option<Cell> {
        let s = (c.num("s").unwrap_or(0.0) as usize).min(self.styles.css.len().saturating_sub(1));
        let v = c.c("v").map(|v| v.text.as_str()).filter(|v| !v.is_empty());
        let code = self.styles.codes.get(s).map_or("General", |s| s.as_str());
        let mut o = Cell { r, c: col, s, text: String::new(), kind: 0, num: None, raw: None, html: None, css: String::new() };
        let text = |o: &mut Cell, t: &str| {
            o.text = numfmt::format_text(t, code);
            if o.text != t {
                o.raw = Some(t.into());
            }
        };
        match (c.a("t").unwrap_or("n"), v) {
            ("s", Some(v)) => {
                if let Some(t) = v.trim().parse::<usize>().ok().and_then(|i| self.strings.get(i)) {
                    text(&mut o, &t.plain);
                    o.html = t.html.clone();
                }
            }
            ("inlineStr", _) => {
                let t = c.c("is").map(|i| rich(i, &self.theme)).unwrap_or_default();
                text(&mut o, &t.plain);
                o.html = t.html;
            }
            ("b", Some(v)) => (o.text, o.kind) = (if v == "1" { "TRUE" } else { "FALSE" }.into(), 2),
            ("e", Some(v)) => (o.text, o.kind) = (v.into(), 2),
            ("n", Some(v)) => match num(v) {
                Some(n) => {
                    let (t, color) = numfmt::format(n, code, self.date1904);
                    let g = numfmt::general(n);
                    o.raw = (t != g && !numfmt::is_date(code)).then_some(g);
                    (o.text, o.kind, o.num) = (t, 1, Some(n));
                    if let Some(c) = color {
                        let _ = write!(o.css, "color:{c};");
                    }
                }
                None => o.text = v.into(),
            },
            (_, Some(v)) => text(&mut o, v),
            _ => {}
        }
        if let Some(f) = c.c("f").filter(|f| !f.text.is_empty()) {
            let f = format!("={}", f.text);
            // 계산된 값이 저장되지 않은 파일은 수식을 그대로 보여준다.
            if v.is_none() {
                o.text = f.clone();
            }
            o.raw = Some(f);
        }
        (s != 0 || !o.text.is_empty()).then_some(o)
    }

    /// 표 스타일. shortcut: 기본 제공 60종을 색상 7계열 × 밝음/보통으로 줄여 그린다. 사용자 지정 표 스타일은 dxf 해석이 필요하다.
    fn table_style(&self, t: &El, cells: &mut Vec<Cell>) {
        let Some([r1, c1, r2, c2]) = t.a("ref").and_then(parse_range) else { return };
        let info = t.c("tableStyleInfo");
        let Some(name) = info.and_then(|i| i.a("name")).and_then(|n| n.strip_prefix("TableStyle")) else { return };
        if (r2 - r1) as u64 * (c2 - c1 + 1) as u64 > 500_000 {
            return;
        }
        let n: usize = name.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(2);
        let light = name.starts_with("Light");
        let key = match (n.max(1) - 1) % 7 {
            0 => "dk1".to_string(),
            k => format!("accent{k}"),
        };
        let Some(base) = self.theme.scheme(&key) else { return };
        let head = t.num("headerRowCount").unwrap_or(1.0) as u32;
        let foot = t.num("totalsRowCount").unwrap_or(0.0) as u32;
        let stripes = info.is_some_and(|i| is_true(i.a("showRowStripes")));
        let (pale, line) = (base.tint(0.8).css(), base.tint(0.4).css());
        let mut at: HashMap<(u32, u32), usize> = cells.iter().enumerate().map(|(i, c)| ((c.r, c.c), i)).collect();
        for r in r1..=r2 {
            for c in c1..=c2 {
                let i = *at.entry((r, c)).or_insert_with(|| {
                    cells.push(Cell { r, c, s: 0, text: String::new(), kind: 0, num: None, raw: None, html: None, css: String::new() });
                    cells.len() - 1
                });
                let cell = &mut cells[i];
                let filled = self.styles.filled.get(cell.s).copied().unwrap_or(false);
                let colored = self.styles.colored.get(cell.s).copied().unwrap_or(false);
                let mut css = String::new();
                if r < r1 + head {
                    css += "font-weight:700;";
                    if light {
                        let _ = write!(css, "border-bottom:1px solid {};border-top:1px solid {0};", base.css());
                    } else {
                        if !filled {
                            let _ = write!(css, "background:{};", base.css());
                        }
                        if !colored {
                            css += "color:#fff;";
                        }
                    }
                } else if r + foot > r2 {
                    let _ = write!(css, "font-weight:700;border-top:3px double {};", base.css());
                } else {
                    if stripes && (r - r1 - head) % 2 == 0 && !filled {
                        let _ = write!(css, "background:{pale};");
                    }
                    if !light {
                        let _ = write!(css, "border-bottom:1px solid {line};");
                    } else if r == r2 {
                        let _ = write!(css, "border-bottom:1px solid {};", base.css());
                    }
                }
                cell.css.insert_str(0, &css);
            }
        }
    }

    /// 조건부 서식 중 수식 계산이 필요 없는 규칙.
    fn conditional(&self, rule: &El, ranges: &[[u32; 4]], cells: &mut [Cell]) {
        let hit = |c: &Cell| ranges.iter().any(|g| (g[0]..=g[2]).contains(&c.r) && (g[1]..=g[3]).contains(&c.c));
        let dxf = rule.num("dxfId").and_then(|i| self.styles.dxfs.get(i as usize)).cloned().unwrap_or_default();
        let args: Vec<&str> = rule.cs("formula").map(|f| f.text.trim()).collect();
        match rule.a("type").unwrap_or("") {
            "cellIs" => {
                let arg = |i: usize| args.get(i).and_then(|s| num(s));
                let op = rule.a("operator").unwrap_or("equal");
                let word = args.first().and_then(|s| s.strip_prefix('"')?.strip_suffix('"'));
                for c in cells.iter_mut().filter(|c| hit(c)) {
                    let ok = match (c.num, arg(0), word) {
                        (Some(v), Some(a), _) => match op {
                            "greaterThan" => v > a,
                            "lessThan" => v < a,
                            "greaterThanOrEqual" => v >= a,
                            "lessThanOrEqual" => v <= a,
                            "equal" => v == a,
                            "notEqual" => v != a,
                            "between" => arg(1).is_some_and(|b| v >= a.min(b) && v <= a.max(b)),
                            "notBetween" => arg(1).is_some_and(|b| v < a.min(b) || v > a.max(b)),
                            _ => false,
                        },
                        (None, _, Some(w)) => (op == "equal" && c.text == w) || (op == "notEqual" && c.text != w),
                        _ => false,
                    };
                    if ok {
                        c.css += &dxf;
                    }
                }
            }
            k @ ("containsText" | "notContainsText" | "beginsWith" | "endsWith") => {
                let want = rule.a("text").unwrap_or("").to_lowercase();
                for c in cells.iter_mut().filter(|c| hit(c)) {
                    let t = c.text.to_lowercase();
                    let ok = match k {
                        "containsText" => t.contains(&want),
                        "notContainsText" => !t.contains(&want),
                        "beginsWith" => t.starts_with(&want),
                        _ => t.ends_with(&want),
                    };
                    if ok {
                        c.css += &dxf;
                    }
                }
            }
            k @ ("colorScale" | "dataBar") => {
                let Some(def) = rule.c(k) else { return };
                let mut v: Vec<f64> = cells.iter().filter(|c| hit(c)).filter_map(|c| c.num).collect();
                v.sort_by(f64::total_cmp);
                let (Some(&lo), Some(&hi)) = (v.first(), v.last()) else { return };
                let stop = |o: &El| {
                    let n = o.num("val").unwrap_or(0.0);
                    match o.a("type").unwrap_or("") {
                        "min" => lo,
                        "max" => hi,
                        "percent" => lo + (hi - lo) * n / 100.0,
                        "percentile" => v[((v.len() - 1) as f64 * n / 100.0).round().clamp(0.0, (v.len() - 1) as f64) as usize],
                        _ => n,
                    }
                };
                let stops: Vec<f64> = def.cs("cfvo").map(stop).collect();
                let colors: Vec<Rgba> = def.cs("color").filter_map(|c| self.styles_color(c)).collect();
                if stops.len() < 2 || colors.is_empty() || (k == "colorScale" && colors.len() != stops.len()) {
                    return;
                }
                for c in cells.iter_mut().filter(|c| hit(c)) {
                    let Some(n) = c.num else { continue };
                    if k == "dataBar" {
                        let (a, b) = (stops[0].min(0.0f64.min(lo)), stops[1]);
                        let p = if b > a { ((n - a) / (b - a)).clamp(0.0, 1.0) * 100.0 } else { 0.0 };
                        let _ = write!(c.css, "background-image:linear-gradient(90deg,{0} {p:.1}%,transparent {p:.1}%);", colors[0].tint(0.25).css());
                    } else {
                        let i = (1..stops.len() - 1).find(|i| n <= stops[*i]).unwrap_or(stops.len() - 1);
                        let d = stops[i] - stops[i - 1];
                        let t = if d > 0.0 { ((n - stops[i - 1]) / d).clamp(0.0, 1.0) } else { 0.0 };
                        let _ = write!(c.css, "background:{};", colors[i - 1].mix(colors[i], t).css());
                    }
                }
            }
            _ => {}
        }
    }

    /// 캐시가 없는 차트 참조(`numRef`·`strRef`)에 시트의 현재 값을 넣는다.
    fn fill_refs(&self, x: &mut El, sheets: &mut HashMap<usize, HashMap<(u32, u32), String>>) {
        if !matches!(x.name.as_str(), "numRef" | "strRef") {
            return x.kids.iter_mut().for_each(|k| self.fill_refs(k, sheets));
        }
        if x.kids.iter().any(|k| k.name.ends_with("Cache")) {
            return;
        }
        let Some((name, range)) = x.c("f").and_then(|f| f.text.rsplit_once('!')) else { return };
        let name = name.trim_matches('\'').replace("''", "'");
        let (Some(i), Some([r1, c1, r2, c2])) = (self.sheets.iter().position(|s| s.0 == name), parse_range(range)) else { return };
        let cells = sheets.entry(i).or_insert_with(|| {
            let mut m = HashMap::new();
            let text = self.pkg.text(&self.sheets[i].1).unwrap_or_default();
            let _ = parse_each(&text, "c", |c| {
                if let Some((r, col)) = c.a("r").and_then(parse_ref) {
                    if let Some(v) = self.cell(&c, r - 1, col) {
                        m.insert((v.r, v.c), v.num.map_or(v.text, |n| n.to_string()));
                    }
                }
            });
            m
        });
        let n = ((r2 - r1 + 1) as usize * (c2 - c1 + 1) as usize).min(MAX_ROW as usize);
        let at = |i: usize| (r1 + i as u32 / (c2 - c1 + 1), c1 + i as u32 % (c2 - c1 + 1));
        let mut kids = vec![El::new("ptCount", &[("val", &n.to_string())], vec![])];
        kids.extend((0..n).filter_map(|i| {
            let v = El { name: "v".into(), text: cells.get(&at(i))?.clone(), ..El::default() };
            Some(El::new("pt", &[("idx", &i.to_string())], vec![v]))
        }));
        let kind = if x.name == "numRef" { "numCache" } else { "strCache" };
        x.kids.push(El::new(kind, &[], kids));
    }

    fn styles_color(&self, c: &El) -> Option<Rgba> {
        color(c, &self.theme)
    }

    fn drawings(&self, path: &str, col_x: &dyn Fn(u32, f64) -> f64, row_y: &dyn Fn(u32, f64) -> f64) -> Vec<Value> {
        let Some(x) = self.pkg.xml(path) else { return vec![] };
        let rels = self.pkg.rels(path);
        let mut last = self.ids.lock().unwrap_or_else(|e| e.into_inner());
        let ids = StdCell::new(*last);
        let none = |_: &El| Inherit::default();
        let sheets = RefCell::new(HashMap::new());
        let fill = |x: &mut El| self.fill_refs(x, &mut sheets.borrow_mut());
        let dc = Dc { pkg: &self.pkg, theme: &self.theme, rels: &rels, ids: &ids, slide_no: 0, table_styles: None, inherit: &none, text: None, chart_fill: Some(&fill) };
        let mut out = vec![];
        for a in &x.kids {
            let mark = |n: &str| {
                let m = a.c(n)?;
                let g = |k: &str| m.c(k).and_then(|e| num(&e.text)).unwrap_or(0.0);
                Some((col_x(g("col") as u32, g("colOff")), row_y(g("row") as u32, g("rowOff"))))
            };
            let ext = a.c("ext").map(|e| (e.num("cx").unwrap_or(0.0) / 9525.0, e.num("cy").unwrap_or(0.0) / 9525.0));
            let at = mark("from").or_else(|| a.c("pos").map(|p| (p.num("x").unwrap_or(0.0) / 9525.0, p.num("y").unwrap_or(0.0) / 9525.0)));
            let Some((px, py)) = at else { continue };
            let Some((w, h)) = mark("to").map(|t| (t.0 - px, t.1 - py)).or(ext) else { continue };
            let body: String = a.kids.iter().map(|k| drawing::single(&dc, k, w.max(1.0), h.max(1.0))).collect();
            if !body.is_empty() {
                out.push(json!({ "x": px, "y": py, "w": w, "h": h, "html": body }));
            }
        }
        *last = ids.get();
        out
    }
}

fn rich(si: &El, theme: &Theme) -> Text {
    let runs: Vec<&El> = si.cs("r").collect();
    if runs.is_empty() {
        return Text { plain: si.c("t").map(|t| t.text.clone()).unwrap_or_default(), html: None };
    }
    let mut o = Text::default();
    let mut html = String::new();
    for r in runs {
        let t = r.c("t").map_or("", |t| t.text.as_str());
        o.plain += t;
        let css = r.c("rPr").map(|p| font(p, theme)).unwrap_or_default();
        let _ = write!(html, "<span style=\"{css}\">{}</span>", esc(t));
    }
    o.html = Some(html);
    o
}

fn color(c: &El, theme: &Theme) -> Option<Rgba> {
    let base = if let Some(h) = c.a("rgb") {
        Rgba::hex(h)
    } else if let Some(t) = c.num("theme") {
        let names = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
        theme.scheme(names.get(t as usize)?)
    } else {
        indexed(c.num("indexed")? as usize)
    }?;
    Some(base.tint(c.num("tint").unwrap_or(0.0)))
}

fn indexed(i: usize) -> Option<Rgba> {
    const P: [&str; 56] = [
        "000000", "FFFFFF", "FF0000", "00FF00", "0000FF", "FFFF00", "FF00FF", "00FFFF", "800000", "008000", "000080", "808000", "800080",
        "008080", "C0C0C0", "808080", "9999FF", "993366", "FFFFCC", "CCFFFF", "660066", "FF8080", "0066CC", "CCCCFF", "000080", "FF00FF",
        "FFFF00", "00FFFF", "800080", "800000", "008080", "0000FF", "00CCFF", "CCFFFF", "CCFFCC", "FFFF99", "99CCFF", "FF99CC", "CC99FF",
        "FFCC99", "3366FF", "33CCCC", "99CC00", "FFCC00", "FF9900", "FF6600", "666699", "969696", "003366", "339966", "003300", "333300",
        "993300", "993366", "333399", "333333",
    ];
    match i {
        0..8 => Rgba::hex(P[i]),
        8..64 => Rgba::hex(P[i - 8]),
        64 => Rgba::hex("000000"),
        65 => Rgba::hex("FFFFFF"),
        _ => None,
    }
}

fn font(f: &El, theme: &Theme) -> String {
    let mut s = String::new();
    if let Some(n) = f.val("name").or(f.val("rFont")) {
        let _ = write!(s, "font-family:{};", font_css(&[n]));
    }
    if let Some(z) = f.val("sz").and_then(num) {
        let _ = write!(s, "font-size:{:.2}px;", z * 4.0 / 3.0);
    }
    let on = |n: &str| f.c(n).is_some_and(El::on);
    if let Some(b) = f.c("b") {
        s += if b.on() { "font-weight:700;" } else { "font-weight:400;" };
    }
    if on("i") {
        s += "font-style:italic;";
    }
    let deco: Vec<&str> = [("u", "underline"), ("strike", "line-through")].into_iter().filter(|(k, _)| on(k)).map(|(_, v)| v).collect();
    if !deco.is_empty() {
        let _ = write!(s, "text-decoration:{};", deco.join(" "));
    }
    if let Some(c) = f.c("color").and_then(|c| color(c, theme)) {
        let _ = write!(s, "color:{};", c.css());
    }
    match f.val("vertAlign") {
        Some("superscript") => s += "vertical-align:super;font-size:70%;",
        Some("subscript") => s += "vertical-align:sub;font-size:70%;",
        _ => {}
    }
    s
}

fn fill(f: &El, theme: &Theme, dxf: bool) -> Option<String> {
    if let Some(g) = f.c("gradientFill") {
        let stops: Vec<String> = g.cs("stop").filter_map(|s| Some(format!("{} {}%", color(s.c("color")?, theme)?.css(), s.num("position")? * 100.0))).collect();
        return (stops.len() > 1).then(|| format!("background:linear-gradient({}deg,{});", g.num("degree").unwrap_or(0.0) + 90.0, stops.join(",")));
    }
    let p = f.c("patternFill")?;
    let get = |n: &str| p.c(n).and_then(|c| color(c, theme));
    let c = match p.a("patternType") {
        Some("none") => return None,
        None if !dxf => return None,
        Some("solid") if !dxf => get("fgColor"),
        Some("solid") | None => get("bgColor").or(get("fgColor")),
        Some(_) => Some(get("bgColor").unwrap_or(Rgba::hex("FFFFFF")?).mix(get("fgColor").unwrap_or(Rgba::hex("000000")?), 0.35)),
    }?;
    Some(format!("background:{};", c.css()))
}

fn border(b: &El, theme: &Theme) -> String {
    let mut s = String::new();
    for (tag, alt, css) in [("left", "start", "left"), ("right", "end", "right"), ("top", "top", "top"), ("bottom", "bottom", "bottom")] {
        let Some(e) = b.c(tag).or(b.c(alt)) else { continue };
        let kind = match e.a("style") {
            None | Some("none") => continue,
            Some("medium") => "2px solid",
            Some("thick") => "3px solid",
            Some("double") => "3px double",
            Some("dotted" | "hair") => "1px dotted",
            Some("mediumDashed" | "mediumDashDot" | "mediumDashDotDot" | "slantDashDot") => "2px dashed",
            Some("dashed" | "dashDot" | "dashDotDot") => "1px dashed",
            _ => "1px solid",
        };
        let c = e.c("color").and_then(|c| color(c, theme)).map_or("#000".into(), |c| c.css());
        let _ = write!(s, "border-{css}:{kind} {c};");
    }
    s
}

impl Styles {
    fn load(x: El, theme: &Theme) -> Styles {
        let list = |n: &str| x.c(n).map(|l| l.kids.iter().collect::<Vec<_>>()).unwrap_or_default();
        let custom: HashMap<&str, &str> = list("numFmts").iter().filter_map(|n| Some((n.a("numFmtId")?, n.a("formatCode")?))).collect();
        let (fonts, fills, borders) = (list("fonts"), list("fills"), list("borders"));
        let base = fonts.first().and_then(|f| f.val("name")).unwrap_or("Calibri");
        let malgun = base.contains("맑은") || base.to_lowercase().contains("malgun");
        let size = fonts.first().and_then(|f| f.val("sz")).and_then(num).unwrap_or(11.0);
        let mut s = Styles { digit: ((if malgun { 0.55 } else { 0.507 }) * size * 4.0 / 3.0).round().max(5.0), ..Styles::default() };
        for xf in list("cellXfs") {
            let get = |l: &[&El], n: &str| xf.num(n).and_then(|i| l.get(i as usize).copied()).cloned().unwrap_or_default();
            let f = get(&fonts, "fontId");
            let mut css = font(&f, theme);
            let bg = fill(&get(&fills, "fillId"), theme, false);
            s.filled.push(bg.is_some());
            // 테마 1번(기본 검정)은 색을 지정하지 않은 것과 같다.
            s.colored.push(f.c("color").is_some_and(|c| c.a("theme") != Some("1") && c.a("auto").is_none()));
            css += &bg.unwrap_or_default();
            css += &border(&get(&borders, "borderId"), theme);
            if let Some(a) = xf.c("alignment") {
                css += match a.a("horizontal") {
                    Some("center" | "centerContinuous") => "justify-content:center;text-align:center;",
                    Some("right") => "justify-content:flex-end;text-align:right;",
                    Some("left" | "fill") => "justify-content:flex-start;text-align:left;",
                    Some("justify" | "distributed") => "justify-content:flex-start;text-align:justify;",
                    _ => "",
                };
                css += match a.a("vertical") {
                    Some("top") => "align-items:flex-start;",
                    Some("center" | "justify" | "distributed") => "align-items:center;",
                    _ => "",
                };
                if is_true(a.a("wrapText")) {
                    css += "white-space:pre-wrap;overflow-wrap:anywhere;--wrap:1;";
                }
                if let Some(i) = a.num("indent").filter(|i| *i > 0.0) {
                    let side = if a.a("horizontal") == Some("right") { "right" } else { "left" };
                    let _ = write!(css, "padding-{side}:{}px;", 3.0 + i * 9.0);
                }
                match a.num("textRotation") {
                    Some(255.0) => css += "writing-mode:vertical-rl;text-orientation:upright;",
                    Some(90.0) => css += "writing-mode:sideways-lr;",
                    Some(180.0) => css += "writing-mode:sideways-rl;",
                    // shortcut: 비스듬한 글자는 상자 안에서 돌린다. 테두리까지 기울이려면 SVG가 필요하다.
                    Some(r) if r > 0.0 => {
                        let _ = write!(css, "--rot:{}deg;", if r > 90.0 { r - 90.0 } else { -r });
                    }
                    _ => {}
                }
            }
            s.css.push(css);
            let id = xf.a("numFmtId").unwrap_or("0");
            s.codes.push(custom.get(id).copied().unwrap_or(builtin_code(id)).into());
        }
        if s.css.is_empty() {
            s.css.push(String::new());
            s.codes.push("General".into());
        }
        s.dxfs = list("dxfs")
            .iter()
            .map(|d| {
                let part = |n: &str| d.c(n);
                part("font").map(|f| font(f, theme)).unwrap_or_default()
                    + &part("fill").and_then(|f| fill(f, theme, true)).unwrap_or_default()
                    + &part("border").map(|b| border(b, theme)).unwrap_or_default()
            })
            .collect();
        s
    }
}

/// 파일에 적히지 않는 기본 표시 형식 (한국어 Excel 기준).
fn builtin_code(id: &str) -> &'static str {
    match id {
        "1" => "0",
        "2" => "0.00",
        "3" => "#,##0",
        "4" => "#,##0.00",
        "5" | "6" => "₩#,##0;-₩#,##0",
        "7" | "8" => "₩#,##0.00;-₩#,##0.00",
        "9" => "0%",
        "10" => "0.00%",
        "11" => "0.00E+00",
        "12" => "# ?/?",
        "13" => "# ??/??",
        "14" => "yyyy-mm-dd",
        "15" => "d-mmm-yy",
        "16" => "d-mmm",
        "17" => "mmm-yy",
        "18" => "h:mm AM/PM",
        "19" => "h:mm:ss AM/PM",
        "20" => "h:mm",
        "21" => "h:mm:ss",
        "22" => "yyyy-mm-dd h:mm",
        "30" => "mm-dd-yy",
        "31" => "yyyy\"년\" mm\"월\" dd\"일\"",
        "32" => "h\"시\" mm\"분\"",
        "33" => "h\"시\" mm\"분\" ss\"초\"",
        "37" | "38" => "#,##0;-#,##0",
        "39" | "40" => "#,##0.00;-#,##0.00",
        "41" => "_-* #,##0_-;-* #,##0_-;_-* \"-\"_-;_-@_-",
        "42" => "_-\"₩\"* #,##0_-;-\"₩\"* #,##0_-;_-\"₩\"* \"-\"_-;_-@_-",
        "43" => "_-* #,##0.00_-;-* #,##0.00_-;_-* \"-\"??_-;_-@_-",
        "44" => "_-\"₩\"* #,##0.00_-;-\"₩\"* #,##0.00_-;_-\"₩\"* \"-\"??_-;_-@_-",
        "45" => "mm:ss",
        "46" => "[h]:mm:ss",
        "47" => "mm:ss.0",
        "48" => "##0.0E+0",
        "49" => "@",
        _ => "General",
    }
}

/// `"B12"` → (12, 1). 행은 1부터, 열은 0부터.
fn parse_ref(s: &str) -> Option<(u32, u32)> {
    let s = s.replace('$', "");
    let split = s.find(|c: char| c.is_ascii_digit())?;
    let col = s[..split].bytes().try_fold(0u32, |a, b| {
        b.is_ascii_alphabetic().then(|| a.checked_mul(26)?.checked_add((b.to_ascii_uppercase() - 64) as u32))?
    })?;
    let row: u32 = s[split..].parse().ok()?;
    (col > 0 && row > 0 && col <= MAX_COL && row <= MAX_ROW).then_some((row, col - 1))
}

/// `"A1:C3"` → [r1, c1, r2, c2] (0부터).
fn parse_range(s: &str) -> Option<[u32; 4]> {
    let (a, b) = s.split_once(':').unwrap_or((s, s));
    let (a, b) = (parse_ref(a)?, parse_ref(b)?);
    Some([a.0.min(b.0) - 1, a.1.min(b.1), a.0.max(b.0) - 1, a.1.max(b.1)])
}

/// CSV·TSV를 같은 표 화면으로 보여준다.
pub fn csv(text: &str, name: &str) -> (Value, Value) {
    let first = text.lines().next().unwrap_or("");
    let delim = ['\t', ';', ','].into_iter().max_by_key(|d| first.matches(*d).count()).unwrap();
    let mut rows: Vec<Value> = vec![];
    let mut widths: Vec<f64> = vec![];
    for (r, rec) in records(text, delim).into_iter().take(MAX_ROW as usize).enumerate() {
        let mut list = vec![];
        for (c, v) in rec.into_iter().take(MAX_COL as usize).enumerate() {
            if widths.len() <= c {
                widths.push(64.0);
            }
            if v.is_empty() {
                continue;
            }
            let w: f64 = v.lines().map(|l| l.chars().map(|c| if c as u32 > 0x1100 { 14.0 } else { 7.6 }).sum()).fold(0.0, f64::max);
            widths[c] = widths[c].max(w + 14.0).min(360.0);
            let n = num(&v.replace(',', "")).filter(|_| !v.ends_with('%') && !v.ends_with("pt"));
            list.push(json!([c, 0, v, n.is_some() as u8, null, "", null, n]));
        }
        if !list.is_empty() {
            rows.push(json!([r, list]));
        }
    }
    let cols: Vec<Value> = widths.iter().enumerate().map(|(i, w)| json!([i, i, w.round(), 0])).collect();
    let max_r = rows.last().and_then(|r| r[0].as_u64()).unwrap_or(0);
    let meta = json!({ "type": "book", "css": [""], "sheets": [name], "active": 0 });
    let sheet = json!({
        "cols": cols, "heights": [], "defW": 72, "defH": 22, "rows": rows, "merges": [], "freeze": [0, 0], "links": {},
        "drawings": [], "grid": true, "maxR": max_r, "maxC": widths.len().saturating_sub(1),
    });
    (meta, sheet)
}

fn records(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut out = vec![];
    let (mut rec, mut cur, mut quoted) = (vec![], String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                cur.push('"');
                it.next();
            }
            '"' if quoted => quoted = false,
            '"' if cur.is_empty() => quoted = true,
            c if c == delim && !quoted => rec.push(std::mem::take(&mut cur)),
            '\r' if !quoted && it.peek() == Some(&'\n') => {}
            '\n' | '\r' if !quoted => {
                rec.push(std::mem::take(&mut cur));
                out.push(std::mem::take(&mut rec));
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() || !rec.is_empty() {
        rec.push(cur);
        out.push(rec);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_and_csv() {
        assert_eq!(parse_ref("$B$12"), Some((12, 1)));
        assert_eq!(parse_ref("XFD1048576"), Some((1_048_576, 16_383)));
        assert_eq!((parse_ref("XFE1"), parse_ref("A0"), parse_ref("ZZZZZZZZZ1")), (None, None, None));
        assert_eq!(parse_range("C3:A1"), Some([0, 0, 2, 2]));
        assert_eq!(records("a,\"b,\"\"c\"\"\"\r\n1,\"x\ny\"", ','), vec![vec!["a", "b,\"c\""], vec!["1", "x\ny"]]);
    }
}
