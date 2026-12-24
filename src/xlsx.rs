//! Excel: 셀 값·서식·조건부 서식·표·그리기를 읽어 화면이 바로 그릴 수 있는 JSON으로 만든다.
//! 시트는 사용자가 탭을 누를 때 하나씩 해석한다.

use crate::drawing::{self, Dc, Inherit};
use crate::numfmt;
use crate::ooxml::*;
use encoding_rs::Encoding;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Mutex;

const MAX_ROW: u32 = 1_048_576;
const MAX_COL: u32 = 16_384;

pub struct Book {
    pub pkg: Package,
    theme: Theme,
    sheets: Vec<Tab>,
    strings: Vec<Text>,
    styles: Styles,
    date1904: bool,
    ids: Mutex<u32>,
}

/// 시트 탭 하나. 인쇄 영역과 반복할 행은 통합 문서의 이름 목록에 적혀 있다.
struct Tab {
    name: String,
    path: String,
    area: Vec<[u32; 4]>,
    titles: Option<[u32; 2]>,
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
    codes: Vec<numfmt::Code>,
    filled: Vec<bool>,
    colored: Vec<bool>,
    /// 표시 형식이 같은 스타일끼리 같은 번호. 0은 일반, 음수는 날짜.
    alike: Vec<i32>,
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

/// `<sheetData>`에서 읽은 것
#[derive(Default)]
struct Part {
    cells: Vec<Cell>,
    /// 높이가 정해진 행. 숨은 행은 0이다.
    heights: Vec<(u32, f64)>,
    /// 숨은 행과 원래 높이
    hidden: Vec<(u32, Option<f64>)>,
}

impl Part {
    /// row는 1부터
    fn row(&mut self, row: u32, ht: Option<f64>, hidden: bool) {
        if row == 0 || row > MAX_ROW {
            return;
        }
        let h = ht.map(|h| (h * 4.0 / 3.0).round());
        if hidden || h == Some(0.0) {
            self.hidden.push((row - 1, h.filter(|h| *h > 0.0)));
            self.heights.push((row - 1, 0.0));
        } else if let Some(h) = h {
            self.heights.push((row - 1, h));
        }
    }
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
        let listed: Vec<&El> = wb.c("sheets").iter().flat_map(|s| s.cs("sheet")).collect();
        let named = |i: usize, name: &str| {
            let d = wb.c("definedNames")?.cs("definedName").find(|d| d.a("name") == Some(name) && d.num("localSheetId") == Some(i as f64))?;
            Some(d.text.split(',').map(|t| t.rsplit('!').next().unwrap_or(t).trim()).collect::<Vec<_>>())
        };
        let mut sheets = vec![];
        let (mut hide, mut tint, mut active) = (vec![], vec![], None);
        let front = wb.at("bookViews/workbookView").and_then(|v| v.num("activeTab")).unwrap_or(0.0) as usize;
        for (i, s) in listed.iter().enumerate() {
            let Some((name, rel)) = s.a("name").zip(s.a("r:id").and_then(|r| rels.get(r))) else { continue };
            let hidden = match s.a("state") {
                Some("hidden") => 1,
                Some("veryHidden") => 2,
                _ => 0,
            };
            if hidden == 0 && (active.is_none() || i <= front) {
                active = Some(sheets.len());
            }
            hide.push(hidden);
            tint.push(tab_color(&pkg, &rel.target, &theme));
            sheets.push(Tab {
                name: name.into(),
                path: rel.target.clone(),
                area: named(i, "_xlnm.Print_Area").iter().flatten().filter_map(|t| parse_range(t)).collect(),
                titles: named(i, "_xlnm.Print_Titles").iter().flatten().find_map(|t| parse_rows(t)),
            });
        }
        if sheets.is_empty() {
            return Err("표시할 시트가 없습니다.".into());
        }
        let meta = json!({
            "type": "book",
            "css": styles.css,
            "fmts": styles.alike,
            "sheets": sheets.iter().map(|s| &s.name).collect::<Vec<_>>(),
            "hide": hide,
            "tint": tint,
            "active": active.unwrap_or(0),
            "notes": notes(&pkg, &rels, &sheets),
            "d1904": wb.c("workbookPr").is_some_and(|p| is_true(p.a("date1904"))),
        });
        let date1904 = wb.c("workbookPr").is_some_and(|p| is_true(p.a("date1904")));
        Ok((Book { pkg, theme, sheets, strings, styles, date1904, ids: Mutex::new(0) }, meta))
    }

    /// 트리로 읽는 느리지만 너그러운 길. `fast`가 못 다루는 파일만 온다.
    fn slow(&self, text: &str) -> Res<(El, Part)> {
        let mut p = Part::default();
        let mut row = 0;
        let x = parse_each(text, "row", |r| {
            row = r.num("r").map_or(row + 1, |n| n as u32);
            if row == 0 || row > MAX_ROW {
                return;
            }
            p.row(row, r.num("ht"), is_true(r.a("hidden")));
            let mut col = 0;
            for c in r.cs("c") {
                col = c.a("r").and_then(parse_ref).map_or(col + 1, |p| p.1 + 1);
                if col <= MAX_COL {
                    p.cells.extend(self.cell(c, row - 1, col - 1));
                }
            }
        })?;
        Ok((x, p))
    }

    /// 시트 하나의 JSON. 셀이 수백만 개일 수 있어 `Value`를 거치지 않고 바로 쓴다.
    pub fn sheet(&self, i: usize) -> Res<String> {
        let tab = self.sheets.get(i).ok_or("없는 시트입니다.")?;
        let path = &tab.path;
        let text = self.pkg.text(path).ok_or("시트를 읽을 수 없습니다.")?;
        let (x, Part { mut cells, heights, hidden }) = match self.fast(&text) {
            Some(r) => r,
            None => self.slow(&text)?,
        };
        drop(text);

        let fmt = x.c("sheetFormatPr");
        let digit = self.styles.digit;
        let px = |w: f64| (w * digit + 0.5).floor();
        let def_w = fmt.and_then(|f| f.num("defaultColWidth")).map_or(px(8.43) + 5.0, px);
        let def_h = fmt.and_then(|f| f.num("defaultRowHeight")).map_or(20.0, |h| (h * 4.0 / 3.0).round());
        // [처음, 끝, 폭, 스타일, 숨었다면 원래 폭]
        let cols: Vec<(u32, u32, f64, usize, Option<f64>)> = x
            .c("cols")
            .iter()
            .flat_map(|c| c.cs("col"))
            .filter_map(|c| {
                let w = c.num("width").map_or(def_w, px);
                let real = (is_true(c.a("hidden")) || w == 0.0).then_some(if w > 0.0 { w } else { def_w });
                let (a, b) = (c.num("min")? as u32, c.num("max")?.min(MAX_COL as f64) as u32);
                Some((a.checked_sub(1)?, b.checked_sub(1)?, if real.is_some() { 0.0 } else { w }, c.num("style").unwrap_or(0.0) as usize, real))
            })
            .collect();
        let merges: Vec<[u32; 4]> = x.c("mergeCells").iter().flat_map(|m| m.cs("mergeCell")).filter_map(|m| parse_range(m.a("ref")?)).collect();
        let view = x.at("sheetViews/sheetView");
        let pane = view.and_then(|v| v.c("pane")).filter(|p| matches!(p.a("state"), Some("frozen" | "frozenSplit")));
        let split = |n: &str| pane.and_then(|p| p.num(n)).unwrap_or(0.0) as u32;

        // 필터가 걸린 열은 자동 필터 안의 순번으로 적혀 있다.
        let filter = |f: &El| {
            let at = parse_range(f.a("ref")?)?;
            let on: Vec<u32> = f.cs("filterColumn").filter(|c| !c.kids.is_empty()).filter_map(|c| Some(at[1] + c.num("colId")? as u32)).collect();
            Some(json!({ "at": at, "on": on }))
        };
        let mut tables: Vec<Value> = x.c("autoFilter").and_then(filter).into_iter().collect();
        let rels = self.pkg.rels(path);
        for t in x.c("tableParts").iter().flat_map(|t| t.cs("tablePart")) {
            if let Some(tb) = t.a("r:id").and_then(|r| rels.get(r)).and_then(|r| self.pkg.xml(&r.target)) {
                self.table_style(&tb, &mut cells);
                // 표의 자동 필터 범위에는 요약 행이 빠져 있다.
                tables.extend(tb.c("autoFilter").and_then(filter));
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
                let out = h.a("r:id").and_then(|i| rels.get(i)).filter(|l| l.external).map(|l| l.target.clone());
                Some((format!("{},{c}", r - 1), out.or_else(|| Some(format!("#{}", h.a("location")?)))?))
            })
            .collect();

        let col_x = |c: u32, off: f64| {
            let custom: f64 = cols.iter().filter(|k| k.0 < c).map(|k| (k.1.min(c - 1) - k.0 + 1) as f64 * (k.2 - def_w)).sum();
            c as f64 * def_w + custom + off
        };
        let row_y = |r: u32, off: f64| r as f64 * def_h + heights.iter().filter(|h| h.0 < r).map(|h| h.1 - def_h).sum::<f64>() + off;
        let drawings = x
            .c("drawing")
            .and_then(|d| rels.get(d.a("r:id")?))
            .map(|r| self.drawings(&r.target, &col_x, &row_y))
            .unwrap_or_default();

        if !cells.is_sorted_by_key(|c| (c.r, c.c)) {
            cells.sort_by_key(|c| (c.r, c.c));
        }
        let (max_r, max_c) = cells.iter().fold((0, 0), |m, c| (m.0.max(c.r), m.1.max(c.c)));
        let rows = lines(&cells);
        let setup = x.c("pageSetup");
        let margin = |n: &str, d: f64| x.c("pageMargins").and_then(|m| m.num(n)).filter(|v| (0.0..5.0).contains(v)).unwrap_or(d);
        let mut out = json!({
            "cols": cols, "heights": heights, "defW": def_w, "defH": def_h, "merges": merges,
            "freeze": [split("ySplit"), split("xSplit")], "links": links, "drawings": drawings,
            "grid": view.is_none_or(|v| !matches!(v.a("showGridLines"), Some("0" | "false"))) && x.name != "chartsheet",
            "maxR": max_r, "maxC": max_c,
            "hidden": hidden.iter().map(|h| (h.0, h.1.unwrap_or(def_h))).collect::<Vec<_>>(), "tables": tables,
            "page": {
                "wide": setup.and_then(|p| p.a("orientation")) == Some("landscape"),
                "paper": setup.and_then(|p| p.num("paperSize")).unwrap_or(9.0),
                "margin": [margin("top", 0.75), margin("right", 0.7), margin("bottom", 0.75), margin("left", 0.7)],
                "grid": x.c("printOptions").is_some_and(|p| is_true(p.a("gridLines"))),
                "area": tab.area, "titles": tab.titles,
            },
        })
        .to_string();
        out.reserve(rows.iter().map(|r| r.len() + 1).sum());
        for r in rows {
            out.push('\n');
            out += &r;
        }
        Ok(out)
    }

    /// 숫자들을 어떤 셀의 표시 형식으로 적는다. 화면 아래의 합계와 평균이 쓴다.
    pub fn format(&self, style: usize, nums: &[f64]) -> Vec<String> {
        let code = self.styles.codes.get(style).unwrap_or(&self.styles.codes[0]);
        nums.iter().map(|n| code.format(*n, self.date1904).0.trim().to_string()).collect()
    }

    fn cell(&self, c: &El, r: u32, col: u32) -> Option<Cell> {
        let is = c.c("is").map(|i| rich(i, &self.theme));
        let v = c.c("v").map(|v| v.text.as_str()).filter(|v| !v.is_empty());
        self.make(r, col, c.num("s").unwrap_or(0.0) as usize, c.a("t").unwrap_or("n"), v, c.c("f").map_or("", |f| f.text.as_str()), is)
    }

    #[allow(clippy::too_many_arguments)]
    fn make(&self, r: u32, col: u32, s: usize, t: &str, v: Option<&str>, f: &str, is: Option<Text>) -> Option<Cell> {
        let s = s.min(self.styles.css.len().saturating_sub(1));
        let code = &self.styles.codes[s];
        let mut o = Cell { r, c: col, s, text: String::new(), kind: 0, num: None, raw: None, html: None, css: String::new() };
        let text = |o: &mut Cell, t: &str| {
            o.text = code.text(t);
            if o.text != t {
                o.raw = Some(t.into());
            }
        };
        match (t, v) {
            ("s", Some(v)) => {
                if let Some(t) = v.trim().parse::<usize>().ok().and_then(|i| self.strings.get(i)) {
                    text(&mut o, &t.plain);
                    o.html = t.html.clone();
                }
            }
            ("inlineStr", _) => {
                let t = is.unwrap_or_default();
                text(&mut o, &t.plain);
                o.html = t.html;
            }
            ("b", Some(v)) => (o.text, o.kind) = (if v == "1" { "TRUE" } else { "FALSE" }.into(), 2),
            ("e", Some(v)) => (o.text, o.kind) = (v.into(), 2),
            ("n", Some(v)) => match num(v) {
                Some(n) => {
                    let (t, color) = code.format(n, self.date1904);
                    if !code.is_general() && !code.date {
                        let g = numfmt::general(n);
                        o.raw = (t != g).then_some(g);
                    }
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
        if !f.is_empty() {
            let f = format!("={f}");
            // 계산된 값이 저장되지 않은 파일은 수식을 그대로 보여준다.
            if v.is_none() {
                o.text = f.clone();
            }
            o.raw = Some(f);
        }
        (s != 0 || !o.text.is_empty()).then_some(o)
    }

    /// `<sheetData>` 조각을 트리 없이 읽는다. 조각의 첫 행에 번호가 없으면 None (앞 조각이 필요하다).
    fn rows(&self, xml: &str, first: bool) -> Option<Part> {
        use quick_xml::events::Event;
        let mut rd = quick_xml::Reader::from_str(xml);
        let mut p = Part::default();
        let (mut row, mut col, mut known) = (0u32, 0u32, first);
        // 지금 읽는 셀: 열, 스타일, 종류, 값, 수식, 글자
        let (mut s, mut t, mut v, mut f, mut is) = (0usize, String::new(), String::new(), String::new(), None);
        let clean = |raw: &str, out: &mut String| {
            out.clear();
            match quick_xml::escape::unescape(raw) {
                Ok(x) => out.push_str(&x),
                Err(_) => out.push_str(raw),
            }
        };
        loop {
            let ev = rd.read_event().ok()?;
            let empty = matches!(ev, Event::Empty(_));
            match ev {
                Event::Start(e) | Event::Empty(e) => match e.name().as_ref() {
                    "row" => {
                        let (mut r, mut ht, mut hidden) = (None, None, false);
                        for a in e.attributes().with_checks(false).flatten() {
                            match a.key.as_ref() {
                                "r" => r = num(&a.value).map(|n| n as u32),
                                "ht" => ht = num(&a.value),
                                "hidden" => hidden = is_true(Some(&a.value)),
                                _ => {}
                            }
                        }
                        known |= r.is_some();
                        if !known {
                            return None;
                        }
                        row = r.unwrap_or(row + 1);
                        col = 0;
                        p.row(row, ht, hidden);
                    }
                    "c" => {
                        (s, is) = (0, None);
                        t.clear();
                        v.clear();
                        f.clear();
                        let mut at = None;
                        for a in e.attributes().with_checks(false).flatten() {
                            match a.key.as_ref() {
                                "r" => at = parse_ref(&a.value),
                                "s" => s = a.value.parse().unwrap_or(0),
                                "t" => t.push_str(&a.value),
                                _ => {}
                            }
                        }
                        col = at.map_or(col + 1, |p| p.1 + 1);
                        if empty && row > 0 && row <= MAX_ROW && col <= MAX_COL {
                            p.cells.extend(self.make(row - 1, col - 1, s, if t.is_empty() { "n" } else { &t }, None, "", None));
                        }
                    }
                    "v" if !empty => clean(&rd.read_text(e.name()).ok()?, &mut v),
                    "f" if !empty => clean(&rd.read_text(e.name()).ok()?, &mut f),
                    "is" if !empty => {
                        let raw = rd.read_text(e.name()).ok()?;
                        let one = raw.trim().strip_suffix("</t>").and_then(|b| b.strip_prefix("<t")?.split_once('>')).filter(|(_, b)| !b.contains('<'));
                        is = Some(match one {
                            Some((_, b)) => {
                                let mut plain = String::new();
                                clean(b, &mut plain);
                                Text { plain, html: None }
                            }
                            None => rich(&parse_xml(&format!("<is>{}</is>", &*raw)).ok()?, &self.theme),
                        });
                    }
                    _ => {}
                },
                Event::End(e) if e.name().as_ref() == "c" && row > 0 && row <= MAX_ROW && col <= MAX_COL => {
                    let v = Some(v.as_str()).filter(|v| !v.is_empty());
                    p.cells.extend(self.make(row - 1, col - 1, s, if t.is_empty() { "n" } else { &t }, v, &f, is.take()));
                }
                Event::Eof => return Some(p),
                _ => {}
            }
        }
    }

    /// 행을 코어 수만큼 나누어 동시에 읽는다. 특이한 파일은 None으로 두고 트리 방식이 맡는다.
    fn fast(&self, text: &str) -> Option<(El, Part)> {
        let (a, b) = (text.find("<sheetData>")? + 11, text.rfind("</sheetData>")?);
        let body = text.get(a..b)?;
        if body.contains("<!") {
            return None;
        }
        let x = parse_xml(&[&text[..a], &text[b..]].concat()).ok()?;
        let n = threads().min(body.len() / 200_000 + 1);
        let mut cuts = vec![0];
        for i in 1..n {
            let from = body.ceil_char_boundary(body.len() / n * i).max(*cuts.last().unwrap());
            cuts.extend(body[from..].find("<row ").map(|k| from + k).filter(|k| k > cuts.last().unwrap()));
        }
        cuts.push(body.len());
        let parts: Vec<Option<Part>> = std::thread::scope(|sc| {
            let part = |w: &[usize]| {
                let (a, b) = (w[0], w[1]);
                sc.spawn(move || self.rows(&body[a..b], a == 0))
            };
            let hs: Vec<_> = cuts.windows(2).map(part).collect();
            hs.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        let mut it = parts.into_iter();
        let mut all = it.next()??;
        for p in it {
            let p = p?;
            all.cells.extend(p.cells);
            all.heights.extend(p.heights);
            all.hidden.extend(p.hidden);
        }
        Some((x, all))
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
                    if stripes && (r - r1 - head).is_multiple_of(2) && !filled {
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
                        let _ = write!(c.css, "background-image:linear-gradient({0} 0 0);background-size:{p:.1}% 100%;background-repeat:no-repeat;", colors[0].tint(0.25).css());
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
        let (Some(i), Some([r1, c1, r2, c2])) = (self.sheets.iter().position(|s| s.name == name), parse_range(range)) else { return };
        let cells = sheets.entry(i).or_insert_with(|| {
            let mut m = HashMap::new();
            let text = self.pkg.text(&self.sheets[i].path).unwrap_or_default();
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
            // (행, 행 안에서의 자리, 열, 열 안에서의 자리)
            let mark = |n: &str| {
                let m = a.c(n)?;
                let g = |k: &str| m.c(k).and_then(|e| num(&e.text)).unwrap_or(0.0);
                Some((g("row") as u32, g("rowOff") / 9525.0, g("col") as u32, g("colOff") / 9525.0))
            };
            let ext = a.c("ext").map(|e| (e.num("cx").unwrap_or(0.0) / 9525.0, e.num("cy").unwrap_or(0.0) / 9525.0));
            let at = mark("from").or_else(|| a.c("pos").map(|p| (0, p.num("y").unwrap_or(0.0) / 9525.0, 0, p.num("x").unwrap_or(0.0) / 9525.0)));
            let Some(at) = at else { continue };
            let size = |t: (u32, f64, u32, f64)| (col_x(t.2, t.3) - col_x(at.2, at.3), row_y(t.0, t.1) - row_y(at.0, at.1));
            let Some((w, h)) = mark("to").map(size).or(ext) else { continue };
            let body: String = a.kids.iter().map(|k| drawing::single(&dc, k, w.max(1.0), h.max(1.0))).collect();
            if !body.is_empty() {
                out.push(json!({ "at": at, "w": w, "h": h, "html": body }));
            }
        }
        *last = ids.get();
        out
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get()).min(8)
}

/// 화면이 끊어서 읽도록 몇천 행씩 한 줄의 JSON으로 쓴다. 셀 뒤쪽의 빈 값은 적지 않는다.
fn lines(cells: &[Cell]) -> Vec<String> {
    let mut parts: Vec<&[Cell]> = vec![];
    let mut rest = cells;
    while !rest.is_empty() {
        let mut n = rest.len().min(40_000);
        while n < rest.len() && rest[n].r == rest[n - 1].r {
            n += 1;
        }
        let (a, b) = rest.split_at(n);
        parts.push(a);
        rest = b;
    }
    let per = parts.len().div_ceil(threads()).max(1);
    std::thread::scope(|sc| {
        let hs: Vec<_> = parts.chunks(per).map(|g| sc.spawn(move || g.iter().map(|p| line(p)).collect::<Vec<_>>())).collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

fn put(o: &mut Vec<u8>, v: impl serde::Serialize) {
    serde_json::to_writer(o, &v).expect("메모리에 쓰므로 실패하지 않는다");
}

fn line(cells: &[Cell]) -> String {
    let mut o = Vec::with_capacity(cells.len() * 32);
    let mut row = None;
    o.push(b'[');
    for c in cells {
        if row != Some(c.r) {
            if row.is_some() {
                o.extend(b"]],");
            }
            row = Some(c.r);
            o.push(b'[');
            put(&mut o, c.r);
            o.extend(b",[");
        } else {
            o.push(b',');
        }
        o.push(b'[');
        put(&mut o, c.c);
        o.push(b',');
        put(&mut o, c.s);
        o.push(b',');
        put(&mut o, &c.text);
        o.push(b',');
        o.push(b'0' + c.kind);
        let last = if c.html.is_some() { 4 } else if !c.css.is_empty() { 3 } else if c.raw.is_some() { 2 } else { c.num.is_some() as u8 };
        if last > 0 {
            o.push(b',');
            put(&mut o, c.num);
        }
        if last > 1 {
            o.push(b',');
            put(&mut o, &c.raw);
        }
        if last > 2 {
            o.push(b',');
            put(&mut o, &c.css);
        }
        if last > 3 {
            o.push(b',');
            put(&mut o, &c.html);
        }
        o.push(b']');
    }
    o.extend(if row.is_some() { &b"]]]"[..] } else { b"]" });
    String::from_utf8(o).expect("JSON은 UTF-8이다")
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
        let mut seen: HashMap<String, i32> = HashMap::from([("General".into(), 0)]);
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
            let code = custom.get(id).copied().unwrap_or(builtin_code(id));
            s.codes.push(numfmt::Code::new(code));
            let n = seen.len() as i32;
            let n = *seen.entry(code.into()).or_insert(n);
            // 시각만 적는 형식은 더해도 뜻이 있으므로 날짜로 치지 않는다.
            let day = s.codes.last().is_some_and(|c| c.date) && code.to_lowercase().replace("red]", "").contains(['y', 'd']);
            s.alike.push(if day { -n } else { n });
        }
        if s.css.is_empty() {
            s.css.push(String::new());
            s.codes.push(numfmt::Code::new("General"));
            s.alike.push(0);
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

/// `"$1:$2"` → [0, 1]
fn parse_rows(s: &str) -> Option<[u32; 2]> {
    let (a, b) = s.split_once(':')?;
    let n = |s: &str| s.trim_start_matches('$').parse::<u32>().ok().filter(|n| (1..=MAX_ROW).contains(n));
    let (a, b) = (n(a)?, n(b)?);
    Some([a.min(b) - 1, a.max(b) - 1])
}

/// 시트 탭의 색. 시트 맨 앞에 적혀 있어 앞부분만 풀어 본다.
fn tab_color(pkg: &Package, path: &str, theme: &Theme) -> Option<String> {
    let head = pkg.head(path, 3000)?;
    let tag = head[head.find("tabColor")?..].split(['>', '/']).next()?;
    Some(color(&parse_xml(&format!("<{tag}/>")).ok()?, theme)?.css())
}

/// 모든 시트의 메모: [시트, 행, 열, [[쓴 사람, 때, 글], …]]. 답글이 이어지는 메모는 옛 형식의 사본도 들어 있어 새것만 쓴다.
fn notes(pkg: &Package, wb: &Rels, sheets: &[Tab]) -> Vec<Value> {
    let people = rel_of(wb, "person").and_then(|p| pkg.xml(p)).unwrap_or_default();
    let names: HashMap<&str, &str> = people.cs("person").filter_map(|p| Some((p.a("id")?, p.a("displayName")?))).collect();
    let mut out = vec![];
    for (i, s) in sheets.iter().enumerate() {
        let rels = pkg.rels(&s.path);
        let mut at: std::collections::BTreeMap<(u32, u32), Vec<Value>> = Default::default();
        for r in rels.values().filter(|r| r.kind == "threadedComment") {
            let x = pkg.xml(&r.target).unwrap_or_default();
            for c in x.cs("threadedComment") {
                let Some((row, col)) = c.a("ref").and_then(parse_ref) else { continue };
                let who = c.a("personId").and_then(|p| names.get(p)).copied().unwrap_or("");
                let when = c.a("dT").unwrap_or("").get(..16).unwrap_or("").replace('T', " ");
                at.entry((row - 1, col)).or_default().push(json!([who, when, c.c("text").map_or("", |t| &t.text)]));
            }
        }
        if let Some(x) = rel_of(&rels, "comments").and_then(|p| pkg.xml(p)) {
            let authors: Vec<&str> = x.c("authors").iter().flat_map(|a| a.cs("author")).map(|a| a.text.trim()).collect();
            for c in x.c("commentList").iter().flat_map(|l| l.cs("comment")) {
                let Some((row, col)) = c.a("ref").and_then(parse_ref) else { continue };
                if at.contains_key(&(row - 1, col)) {
                    continue;
                }
                let who = c.num("authorId").and_then(|i| authors.get(i as usize)).copied().unwrap_or("");
                let text: String = c.c("text").map(|t| t.c("t").into_iter().chain(t.cs("r").filter_map(|r| r.c("t"))).map(|t| t.text.as_str()).collect()).unwrap_or_default();
                // Excel은 글 첫 줄에 쓴 사람을 한 번 더 적는다.
                let body = text.trim().strip_prefix(who).and_then(|t| t.strip_prefix(':')).filter(|_| !who.is_empty()).unwrap_or(&text).trim();
                at.insert((row - 1, col), vec![json!([who, "", body])]);
            }
        }
        out.extend(at.into_iter().map(|((r, c), list)| json!([i, r, c, list])));
    }
    out
}

pub fn csv_meta(name: &str) -> Value {
    json!({ "type": "book", "css": ["", "font-weight:700;"], "sheets": [name], "active": 0, "csv": true })
}

/// 사용자가 고른 인코딩이 없으면 BOM 없는 UTF-16까지 알아본 뒤 다른 글 파일과 같은 방법으로 푼다.
fn csv_text<'a>(b: &'a [u8], enc: Option<&str>) -> (Cow<'a, str>, &'static str) {
    if let Some(e) = enc.and_then(|e| Encoding::for_label(e.as_bytes())) {
        return (e.decode_with_bom_removal(b).0, e.name());
    }
    if Encoding::for_bom(b).is_none() {
        // 쉼표·숫자·줄바꿈의 윗바이트가 0이라 한쪽 자리에만 0이 몰린다.
        let head = &b[..b.len().min(4096) & !1];
        let zeros = |k: usize| head.iter().skip(k).step_by(2).filter(|b| **b == 0).count() * 8 > head.len();
        let wide = match (zeros(0), zeros(1)) {
            (false, true) => Some(encoding_rs::UTF_16LE),
            (true, false) => Some(encoding_rs::UTF_16BE),
            _ => None,
        };
        if let Some(e) = wide {
            return (e.decode_without_bom_handling(b).0, e.name());
        }
        // 몇 글자만 깨진 UTF-8을 통째로 CP949로 읽지 않는다.
        if std::str::from_utf8(b).is_err() {
            let bad = |s: &str| s.matches('\u{fffd}').count();
            let (u, k) = (String::from_utf8_lossy(b), encoding_rs::EUC_KR.decode_without_bom_handling(b).0);
            return if bad(&u) < bad(&k) { (u, "UTF-8") } else { (k, "EUC-KR") };
        }
    }
    crate::decode(b)
}

/// 앞쪽 줄들에서 따옴표 밖의 개수가 가장 고르고 많은 글자가 구분자다.
fn separator(text: &str) -> u8 {
    let seps = *b",\t;|";
    let mut lines = vec![[0usize; 4]];
    let mut quoted = false;
    for b in text.bytes().take(300_000) {
        match b {
            b'"' => quoted = !quoted,
            b'\n' if !quoted => {
                if lines.len() == 100 {
                    break;
                }
                lines.push([0; 4]);
            }
            b if !quoted => {
                if let Some(i) = seps.iter().position(|s| *s == b) {
                    lines.last_mut().unwrap()[i] += 1;
                }
            }
            _ => {}
        }
    }
    let score = |i: usize| {
        let mut n: Vec<usize> = lines.iter().map(|l| l[i]).filter(|n| *n > 0).collect();
        n.sort_unstable();
        let Some(&mid) = n.get(n.len() / 2) else { return (0, 0) };
        (n.iter().filter(|x| **x == mid).count(), mid)
    };
    // 점수가 같으면 앞의 것(쉼표)을 고른다.
    seps[(0..4).rev().max_by_key(|i| score(*i)).unwrap()]
}

/// 계산에 쓸 숫자. 0으로 시작하거나 15자리를 넘는 번호(전화, 카드, 상품 번호)는 글자로 둔다.
fn csv_num(v: &str) -> Option<f64> {
    let t = v.trim();
    let u = t.strip_prefix(['-', '+']).unwrap_or(t);
    if !u.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let (int, frac) = u.split_once('.').unwrap_or((u, ""));
    if !int.contains(',') {
        let id = int.len() > 15 || int.len() > 1 && int.starts_with('0');
        let odd = |c: char| !(c.is_ascii_digit() || "eE+-".contains(c));
        return if id || int.contains(odd) || frac.contains(odd) { None } else { num(t) };
    }
    let mut g = int.split(',');
    let first = g.next()?;
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let ok = (1..4).contains(&first.len()) && !first.starts_with('0') && digits(first) && digits(frac) && int.len() < 20 && g.all(|p| p.len() == 3 && digits(p));
    ok.then(|| num(&t.replace(',', ""))).flatten()
}

/// CSV·TSV를 같은 표 화면으로 보여준다. 수백 MB도 열리도록 값을 모으지 않고 바로 JSON으로 쓴다.
pub fn csv(bytes: &[u8], enc: Option<&str>, sep: Option<u8>) -> String {
    let (text, enc) = csv_text(bytes, enc);
    // `sep=;` 첫 줄은 자료가 아니라 구분자를 알리는 설정이다.
    let told = text.strip_prefix("sep=").and_then(|t| Some((*t.as_bytes().first().filter(|b| b.is_ascii())?, t.get(1..)?.trim_start_matches('\r').strip_prefix('\n')?)));
    let (told, text) = told.map_or((None, &*text), |(d, t)| (Some(d), t));
    let delim = sep.or(told).unwrap_or_else(|| separator(text));
    let mut widths: Vec<f64> = vec![];
    let mut o: Vec<u8> = Vec::with_capacity(text.len() * 2);
    let b = text.as_bytes();
    let (mut i, mut r, mut c, mut max_r, mut wide) = (0, 0u32, 0usize, 0, 0usize);
    let (mut open, mut in_line) = (false, 0);
    let mut buf = String::new();
    while i < b.len() {
        // 따옴표로 시작한 칸만 문자를 모은다.
        let v: &str = if b[i] == b'"' {
            buf.clear();
            i += 1;
            loop {
                let from = i;
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
                buf += &text[from..i];
                if b.get(i + 1) == Some(&b'"') {
                    buf.push('"');
                    i += 2;
                    continue;
                }
                i += 1;
                let from = i.min(b.len());
                while i < b.len() && b[i] != delim && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
                buf += &text[from..i.min(b.len())];
                break;
            }
            &buf
        } else {
            let from = i;
            while i < b.len() && b[i] != delim && b[i] != b'\n' && b[i] != b'\r' {
                i += 1;
            }
            &text[from..i]
        };
        // 표에 담을 수 있는 행을 넘으면 몇 행인지만 센다.
        if c < MAX_COL as usize && r < MAX_ROW {
            if widths.len() <= c {
                widths.push(64.0);
            }
            if !v.is_empty() {
                if widths[c] < 360.0 {
                    let w: f64 = v.lines().map(|l| l.chars().map(|c| if c as u32 > 0x1100 { 14.0 } else { 7.6 }).sum()).fold(0.0, f64::max);
                    widths[c] = widths[c].max(w + 14.0).min(360.0);
                }
                let n = csv_num(v);
                if open {
                    o.push(b',');
                } else {
                    // 몇천 행마다 줄을 바꿔 화면이 끊어서 읽게 한다.
                    o.extend(if in_line == 0 { &b"\n["[..] } else { b"," });
                    let _ = std::io::Write::write_fmt(&mut o, format_args!("[{r},["));
                    open = true;
                }
                let _ = std::io::Write::write_fmt(&mut o, format_args!("[{c},0,"));
                put(&mut o, v);
                o.extend(if n.is_some() { &b",1,"[..] } else { b",0" });
                if n.is_some() {
                    put(&mut o, n);
                }
                o.push(b']');
            }
        }
        c += 1;
        wide = wide.max(c);
        let end = b.get(i).copied();
        i += 1;
        if end != Some(delim) || i >= b.len() {
            if end == Some(b'\r') && b.get(i) == Some(&b'\n') {
                i += 1;
            }
            if open {
                o.extend(b"]]");
                max_r = r;
                in_line += 1;
                if in_line == 4000 {
                    o.push(b']');
                    in_line = 0;
                }
            }
            (open, c) = (false, 0);
            r = r.saturating_add(1);
        }
    }
    if in_line > 0 {
        o.push(b']');
    }
    let cols: Vec<Value> = widths.iter().enumerate().map(|(i, w)| json!([i, i, w.round(), 0])).collect();
    let head = json!({
        "cols": cols, "heights": [], "defW": 72, "defH": 22, "merges": [], "freeze": [0, 0], "links": {}, "hidden": [], "tables": [],
        "drawings": [], "grid": true, "maxR": max_r, "maxC": widths.len().saturating_sub(1), "page": { "paper": 9, "grid": true },
        "csv": { "enc": enc, "sep": (delim as char).to_string(), "rows": r, "cols": wide },
    })
    .to_string();
    head + std::str::from_utf8(&o).expect("JSON은 UTF-8이다")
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
        let got = csv(b"a,\"b,\"\"c\"\"\"\r\n1,\"x\ny\"", None, None);
        assert_eq!(got.split_once('\n').unwrap().1, r#"[[0,[[0,0,"a",0],[1,0,"b,\"c\"",0]]],[1,[[0,0,"1",1,1.0],[1,0,"x\ny",0]]]]"#);
    }

    #[test]
    fn csv_guesses() {
        let head = |b: &[u8]| serde_json::from_str::<Value>(csv(b, None, None).lines().next().unwrap()).unwrap()["csv"].clone();
        for (text, sep) in [("a;b\n1,5;2\n2,5;3", ";"), ("이름|설명\n김|하나, 둘, 셋\n박|넷", "|"), ("a\tb,c\n1\t2", "\t"), ("\"x;y;z\",b\n1,2", ","), ("sep=;\na,b;c", ";"), ("한 줄", ",")] {
            assert_eq!(head(text.as_bytes())["sep"], sep, "{text}");
        }
        let utf16: Vec<u8> = "이름,나이\n김,30\n박,41\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!((head(&utf16)["enc"].as_str(), head(&utf16)["rows"].as_u64()), (Some("UTF-16LE"), Some(3)));
        assert_eq!(head(&encoding_rs::EUC_KR.encode("지점,매출\n서울,1").0)["enc"], "EUC-KR");
        let mut cut = "지점,매출\n서울,부산,대구,인천,광주".as_bytes().to_vec();
        cut.pop();
        assert_eq!(head(&cut)["enc"], "UTF-8");
        for (v, n) in [("1,234.5", Some(1234.5)), ("-12", Some(-12.0)), ("0.5", Some(0.5)), ("1,5", None), ("0123", None), ("1234567890123456", None), ("010-1234-5678", None), ("1.5E+3", Some(1500.0)), ("12pt", None), ("5%", None), ("", None)] {
            assert_eq!(csv_num(v), n, "{v}");
        }
    }

    #[test]
    fn csv_rows_beyond_the_sheet_are_counted() {
        let text = "1\n".repeat(MAX_ROW as usize + 5);
        let got = csv(text.as_bytes(), None, None);
        let head: Value = serde_json::from_str(got.lines().next().unwrap()).unwrap();
        assert_eq!((head["maxR"].as_u64(), head["csv"]["rows"].as_u64()), (Some(1_048_575), Some(1_048_581)));
    }
}
