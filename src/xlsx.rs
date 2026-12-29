//! Excel: 셀 값·서식·조건부 서식·표·그리기를 읽어 화면이 바로 그릴 수 있는 JSON으로 만든다.
//! 시트는 사용자가 탭을 누를 때 하나씩 해석한다.

mod edit;
pub use edit::Table;

use crate::drawing::{self, Dc, Inherit};
use crate::numfmt;
use crate::ooxml::*;
use compact_str::{format_compact, CompactString};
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
    /// (그 이름이 통하는 시트. 어디서나 통하면 None, 소문자로 쓴 이름) → 가리키는 자리
    names: HashMap<(Option<usize>, String), String>,
    ids: Mutex<u32>,
    pub edit: edit::State,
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
    /// 보호된 시트에서도 고칠 수 있는 칸
    open: Vec<bool>,
    /// 표시 형식이 같은 스타일끼리 같은 번호. 0은 일반, 음수는 날짜.
    alike: Vec<i32>,
    dxfs: Vec<String>,
    /// 숫자 한 글자의 폭(px). 열 너비 단위의 기준이다.
    digit: f64,
}

/// 수백만 개가 한꺼번에 놓이므로 작게 둔다. 24바이트까지의 글은 따로 할당하지 않는다.
#[derive(Default)]
struct Cell {
    r: u32,
    c: u32,
    s: u32,
    /// 0 글자, 1 숫자, 2 논리값·오류
    kind: u8,
    num: Option<f64>,
    text: CompactString,
    raw: Option<CompactString>,
    /// 드물게 있는 것: (CSS, 서식이 섞인 글의 HTML)
    more: Option<Box<(String, Option<String>)>>,
}

impl Cell {
    fn css(&mut self) -> &mut String {
        &mut self.more.get_or_insert_default().0
    }
}

/// 차트가 가리키는 시트의 값: 시트 번호 → (행, 열) → (값, 스타일)
type Values = HashMap<usize, HashMap<(u32, u32), (String, usize)>>;

/// `<sheetData>`에서 읽은 것
#[derive(Default)]
struct Part {
    cells: Vec<Cell>,
    /// 높이가 정해진 행. 숨은 행은 0이다.
    heights: Vec<(u32, f64)>,
    /// 사람이 높이를 정한 행. 나머지는 글에 맞춰 커진다.
    own: Vec<u32>,
    /// 숨은 행과 원래 높이
    hidden: Vec<(u32, Option<f64>)>,
    /// 아래로 채운 수식은 첫 칸에만 글이 있다: 묶음 번호 → (행, 열, 수식)
    masters: HashMap<u32, (u32, u32, String)>,
    /// 묶음 번호만 적힌 칸: (`cells`에서의 자리, 묶음 번호)
    shared: Vec<(usize, u32)>,
    /// 아직 `Size`에 더하지 않은 글의 크기
    grown: usize,
}

/// 묶음의 수식을 아직 모르는 칸의 수식 자리. 끝내 찾지 못하면 수식이 있다는 것만 보인다.
const HOLE: &str = "…";

impl Part {
    /// row는 1부터
    fn row(&mut self, row: u32, ht: Option<f64>, hidden: bool, own: bool) {
        if row == 0 || row > MAX_ROW {
            return;
        }
        let h = ht.map(|h| (h * 4.0 / 3.0).round());
        if hidden || h == Some(0.0) {
            self.hidden.push((row - 1, h.filter(|h| *h > 0.0)));
            self.heights.push((row - 1, 0.0));
        } else if let Some(h) = h {
            self.heights.push((row - 1, h));
            if own { self.own.push(row - 1) }
        }
    }

    /// 칸을 넣는다. 글이 너무 커지면 거짓. 여러 스레드가 함께 세므로 모아서 더한다.
    fn push(&mut self, c: Option<Cell>, size: &Size) -> bool {
        let Some(c) = c else { return true };
        self.grown += c.text.len() + c.raw.as_ref().map_or(0, |t| t.len()) + c.more.as_ref().map_or(0, |m| m.0.len() + m.1.as_ref().map_or(0, String::len));
        self.cells.push(c);
        if self.grown < 1 << 20 {
            return true;
        }
        size.add(std::mem::take(&mut self.grown));
        !size.full(0)
    }

    /// 방금 넣은 셀이 묶음 `si`의 수식을 쓴다.
    fn share(&mut self, si: u32, f: &str) {
        let Some(c) = self.cells.last() else { return };
        if f == HOLE {
            self.shared.push((self.cells.len() - 1, si));
        } else {
            self.masters.insert(si, (c.r, c.c, f.into()));
        }
    }

    /// 뒤쪽 행의 조각을 잇는다.
    fn append(&mut self, p: Part) {
        let n = self.cells.len();
        self.cells.extend(p.cells);
        self.heights.extend(p.heights);
        self.own.extend(p.own);
        self.hidden.extend(p.hidden);
        self.masters.extend(p.masters);
        self.shared.extend(p.shared.into_iter().map(|(i, si)| (n + i, si)));
    }

    /// 묶음의 첫 칸이 다른 조각에 있을 수 있어 다 모은 뒤에 수식을 채운다.
    fn unshare(&mut self) {
        // 긴 수식 하나를 수백만 칸이 나눠 쓰게 꾸민 파일이 메모리를 다 쓰지 못하게 한다.
        let mut room = 256usize << 20;
        for (i, si) in std::mem::take(&mut self.shared) {
            let (c, Some((r, col, f))) = (&mut self.cells[i], self.masters.get(&si)) else { continue };
            let Some(left) = room.checked_sub(f.len()) else { break };
            room = left;
            let f = format_compact!("={}", shift(f, c.r as i64 - *r as i64, c.c as i64 - *col as i64));
            if c.raw.as_ref() == Some(&c.text) {
                c.text = f.clone();
            }
            c.raw = Some(f);
        }
    }
}

impl Book {
    pub fn open(pkg: Package) -> Res<(Book, Value)> {
        let main = pkg.main_part().ok_or("통합 문서 본문을 찾을 수 없습니다.")?;
        let rels = pkg.rels(&main);
        let theme = Theme::load(&pkg, rel_of(&rels, "theme"));
        let styles = Styles::load(rel_of(&rels, "styles").and_then(|p| pkg.xml(p)).unwrap_or_default(), &theme, &pkg.size);
        let mut strings = vec![];
        if let Some(t) = rel_of(&rels, "sharedStrings").and_then(|p| pkg.text(p)) {
            // 문자열이 하나도 없는 파일은 빈 루트만 있어 오류가 아니다.
            // 빈 문자열만 수억 개 적은 파일이 메모리를 다 쓰지 못하게 한다. 실제 문서는 수백만 개를 넘지 않는다.
            let _ = parse_each(&t, "si", |si| if strings.len() < 1 << 24 { strings.push(rich(&si, &theme)) });
        }
        pkg.size.check()?;
        let l = listing(&pkg, &theme, &main)?;
        let mut meta = l.meta;
        (meta["css"], meta["fmts"]) = (json!(styles.css), json!(styles.alike));
        let date1904 = meta["d1904"] == true;
        Ok((Book { pkg, theme, sheets: l.sheets, strings, styles, date1904, names: l.names, ids: Mutex::new(0), edit: edit::State::new() }, meta))
    }

    /// 트리로 읽는 느리지만 너그러운 길. `fast`가 못 다루는 파일만 온다.
    fn slow(&self, text: &str) -> Res<(El, Part)> {
        let mut p = Part::default();
        let mut row = 0;
        let x = parse_each(text, "row", |r| {
            row = r.num("r").map_or(row + 1, |n| n as u32);
            if row == 0 || row > MAX_ROW || self.pkg.size.full(0) {
                return;
            }
            p.row(row, r.num("ht"), is_true(r.a("hidden")), is_true(r.a("customHeight")));
            let mut col = 0;
            for c in r.cs("c") {
                col = c.a("r").and_then(parse_ref).map_or(col + 1, |p| p.1 + 1);
                if col <= MAX_COL {
                    if !p.push(self.cell(c, row - 1, col - 1), &self.pkg.size) {
                        return;
                    }
                    if let Some((f, si)) = c.c("f").and_then(|f| Some((f, f.num("si")?))) {
                        p.share(si as u32, formula(f));
                    }
                }
            }
        })?;
        Ok((x, p))
    }

    /// 시트 하나의 JSON. 셀이 수백만 개일 수 있어 `Value`를 거치지 않고 바로 쓴다.
    pub fn sheet(&self, i: usize) -> Res<String> {
        let tab = self.sheets.get(i).ok_or("없는 시트입니다.")?;
        let path = &tab.path;
        self.pkg.size.reset();
        let text = self.pkg.text(path).ok_or("시트를 읽을 수 없습니다.")?;
        // 서식만 있는 빈 칸을 수천만 개 적은 파일이 메모리를 다 쓰지 못하게 한다. 이보다 작은 파트에는 그만큼 들어가지 않는다.
        if text.len() > 256 << 20 && text.matches("<c").count() > 1 << 25 {
            return Err("시트에 칸이 너무 많아 열 수 없습니다.".into());
        }
        let (x, mut part) = match self.fast(&text) {
            Some(r) => r,
            None => {
                self.pkg.size.reset();
                self.slow(&text)?
            }
        };
        drop(text);
        self.pkg.size.check()?;
        part.unshare();
        let Part { mut cells, heights, own, hidden, .. } = part;

        let fmt = x.c("sheetFormatPr");
        let digit = self.styles.digit;
        let px = |w: f64| (w * digit + 0.5).floor();
        let def_w = fmt.and_then(|f| f.num("defaultColWidth")).map_or(px(8.43) + 5.0, px);
        let def_h = fmt.and_then(|f| f.num("defaultRowHeight")).filter(|h| *h > 0.0).map_or(20.0, |h| (h * 4.0 / 3.0).round());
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
            let rules: Vec<Value> = f.cs("filterColumn").filter_map(|c| {
                let yes = |x: &El, k: &str| is_true(x.a(k));
                let text = |x: &El| unescape(x.a("val").unwrap_or("")).into_owned();
                let r = if let Some(l) = c.c("filters") {
                    let mut r = json!({ "vals": l.cs("filter").map(text).collect::<Vec<_>>(), "blank": yes(l, "blank") });
                    let days: Vec<Vec<u32>> = l.cs("dateGroupItem").map(|d| ["year", "month", "day", "hour", "minute", "second"].iter().map_while(|k| Some(d.num(k)? as u32)).collect()).collect();
                    if !days.is_empty() { r["dates"] = json!(days) }
                    r
                } else {
                    let l = c.c("customFilters")?;
                    json!({ "ops": l.cs("customFilter").map(|o| (o.a("operator").unwrap_or("equal").to_string(), text(o))).collect::<Vec<_>>(), "and": yes(l, "and") })
                };
                Some(json!([at[1] + c.num("colId")? as u32, r]))
            }).collect();
            Some(json!({ "at": at, "on": on, "rules": rules }))
        };
        // 시트의 필터는 아래에 자료가 늘면 따라 늘고, 표의 것은 표의 자리를 지킨다.
        let mut tables: Vec<Value> = x.c("autoFilter").and_then(filter).map(|mut f| { f["loose"] = json!(true); f }).into_iter().collect();
        let rels = self.pkg.rels(path);
        for t in x.c("tableParts").iter().flat_map(|t| t.cs("tablePart")) {
            if let Some(tb) = t.a("r:id").and_then(|r| rels.get(r)).and_then(|r| self.pkg.xml(&r.target)) {
                self.table_style(&tb, &mut cells);
                // 표의 자동 필터 범위에는 요약 행이 빠져 있다.
                tables.extend(tb.c("autoFilter").and_then(filter));
            }
        }
        let pivots: Vec<El> = rels.values().filter(|r| r.kind == "pivotTable").filter_map(|r| self.pkg.xml(&r.target)).collect();
        pivots.iter().for_each(|p| self.pivot_style(p, &mut cells));
        if !cells.is_sorted_by_key(|c| (c.r, c.c)) {
            cells.sort_by_key(|c| (c.r, c.c));
        }
        self.conditionals(&x, &mut cells);
        let mut links: HashMap<String, String> = HashMap::new();
        // 넓은 범위에 건 링크는 이만큼(바이트)까지만 칸마다 옮겨 적는다.
        let mut room = 1usize << 20;
        for h in x.c("hyperlinks").iter().flat_map(|h| h.cs("hyperlink")) {
            let Some(g) = h.a("ref").and_then(parse_range) else { continue };
            let out = h.a("r:id").and_then(|i| rels.get(i)).filter(|l| l.external);
            let to = match (out, h.a("location").filter(|l| !l.is_empty())) {
                // 주소의 # 뒤쪽은 따로 적혀 있다.
                (Some(l), Some(part)) => format!("{}#{part}", l.target),
                (Some(l), None) => l.target.clone(),
                (None, Some(part)) => format!("#{}", self.named(i, part)),
                _ => continue,
            };
            self.pkg.size.add(to.len());
            self.pkg.size.check()?;
            let w = g[3] - g[1] + 1;
            let n = ((g[2] - g[0] + 1) as usize * w as usize).min(1 + room / (to.len() + 32)) as u32;
            room -= (n - 1) as usize * (to.len() + 32);
            links.extend((0..n).map(|k| (format!("{},{}", g[0] + k / w, g[1] + k % w), to.clone())));
        }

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
        self.pkg.size.check()?;

        let (max_r, max_c) = cells.iter().fold((0, 0), |m, c| (m.0.max(c.r), m.1.max(c.c)));
        let rows = lines(&cells);
        drop(cells);
        let setup = x.c("pageSetup");
        let margin = |n: &str, d: f64| x.c("pageMargins").and_then(|m| m.num(n)).filter(|v| (0.0..5.0).contains(v)).unwrap_or(d);
        let mut out = json!({
            "cols": cols, "heights": heights, "own": own, "defW": def_w, "defH": def_h, "merges": merges,
            "freeze": [split("ySplit"), split("xSplit")], "links": links, "drawings": drawings,
            "grid": view.is_none_or(|v| !matches!(v.a("showGridLines"), Some("0" | "false"))) && x.name != "chartsheet",
            "maxR": max_r, "maxC": max_c,
            "hidden": hidden.iter().map(|h| (h.0, h.1.unwrap_or(def_h))).collect::<Vec<_>>(), "tables": tables,
            "pivots": pivots.iter().filter_map(edit::pivot::zone).collect::<Vec<_>>(),
            "picks": edit::lists(&x).into_iter().flat_map(|l| l.0).collect::<Vec<_>>(),
            "page": {
                "wide": setup.and_then(|p| p.a("orientation")) == Some("landscape"),
                "paper": setup.and_then(|p| p.num("paperSize")).unwrap_or(9.0),
                "margin": [margin("top", 0.75), margin("right", 0.7), margin("bottom", 0.75), margin("left", 0.7)],
                "grid": x.c("printOptions").is_some_and(|p| is_true(p.a("gridLines"))),
                "area": tab.area, "titles": tab.titles,
            },
        })
        .to_string();
        out.reserve_exact(rows.iter().map(|r| r.len() + 1).sum());
        for r in rows {
            out.push('\n');
            out += &r;
        }
        Ok(out)
    }

    /// 정의된 이름이 칸을 가리키면 그 자리를, 아니면 받은 글을 그대로 돌려준다.
    fn named<'a>(&'a self, sheet: usize, name: &'a str) -> &'a str {
        let find = |s| self.names.get(&(s, name.to_lowercase()));
        let to = find(Some(sheet)).or_else(|| find(None)).filter(|t| t.rsplit_once('!').is_some_and(|(_, r)| parse_range(r).is_some()));
        to.map_or(name, String::as_str)
    }

    /// 숫자들을 어떤 셀의 표시 형식으로 적는다. 화면 아래의 합계와 평균이 쓴다.
    pub fn format(&self, style: usize, nums: &[f64]) -> Vec<String> {
        let code = self.styles.codes.get(style).unwrap_or(&self.styles.codes[0]);
        // 9:30 스무 개의 합계는 22:00이 아니라 190:00이다. 모두 한 바퀴를 넘으면 시각만 보이는 날짜이므로 형식대로 둔다.
        let over = |n: f64, lap: f64| (n * 86_400.0).round() >= lap;
        let long = code.turn.filter(|t| nums.iter().any(|n| !over(*n, t.0))).map(|t| (t.0, numfmt::Code::new(t.1)));
        let pick = |n: f64| long.as_ref().filter(|l| over(n, l.0)).map_or(code, |l| &l.1);
        nums.iter().map(|n| pick(*n).format(*n, self.date1904).0.trim().to_string()).collect()
    }

    fn cell(&self, c: &El, r: u32, col: u32) -> Option<Cell> {
        let is = c.c("is").map(|i| rich(i, &self.theme));
        let v = c.c("v").map(|v| v.text.as_str()).filter(|v| !v.is_empty());
        self.make(r, col, c.num("s").unwrap_or(0.0) as usize, c.a("t").unwrap_or("n"), v, c.c("f").map_or("", formula), is)
    }

    #[allow(clippy::too_many_arguments)]
    fn make(&self, r: u32, col: u32, s: usize, t: &str, v: Option<&str>, f: &str, is: Option<Text>) -> Option<Cell> {
        let s = s.min(self.styles.css.len().saturating_sub(1));
        let code = &self.styles.codes[s];
        let mut o = Cell { r, c: col, s: s as u32, ..Cell::default() };
        let text = |o: &mut Cell, t: &str| {
            // 칸에는 32,767자까지만 들어간다. 그보다 긴 글을 되풀이하는 형식(`@@@…`)은 꾸민 파일이다.
            o.text = if t.len() > 1 << 17 { t.into() } else { code.text(t).into() };
            if o.text != t {
                o.raw = Some(t.into());
            }
        };
        let html = |o: &mut Cell, h: Option<String>| o.more = h.map(|h| Box::new((String::new(), Some(h))));
        match (t, v) {
            ("s", Some(v)) => {
                if let Some(t) = v.trim().parse::<usize>().ok().and_then(|i| self.strings.get(i)) {
                    text(&mut o, &t.plain);
                    html(&mut o, t.html.clone());
                }
            }
            ("inlineStr", _) => {
                let t = is.unwrap_or_default();
                text(&mut o, &t.plain);
                html(&mut o, t.html);
            }
            ("b", Some(v)) => (o.text, o.kind) = (if v == "1" { "TRUE" } else { "FALSE" }.into(), 2),
            ("e", Some(v)) => (o.text, o.kind) = (v.into(), 2),
            ("n", Some(v)) => match num(v) {
                Some(n) => {
                    let (t, color) = code.format(n, self.date1904);
                    let full = code.full(n, self.date1904);
                    o.raw = (t != full).then(|| full.into());
                    (o.text, o.kind, o.num) = (t.into(), 1, Some(n));
                    if let Some(c) = color {
                        let _ = write!(o.css(), "color:{c};");
                    }
                }
                None => o.text = v.into(),
            },
            (_, Some(v)) => text(&mut o, &unescape(v)),
            _ => {}
        }
        if !f.is_empty() {
            let f = format_compact!("={f}");
            // 계산된 값이 저장되지 않은 파일은 수식을 그대로 보여준다. 빈 글자(`str`)는 계산된 값이다.
            if v.is_none() && t != "str" {
                o.text = f.clone();
            }
            o.raw = Some(f);
        }
        (s != 0 || !o.text.is_empty() || o.raw.is_some()).then_some(o)
    }

    /// `<sheetData>` 조각을 트리 없이 읽는다. 조각의 첫 행에 번호가 없으면 None (앞 조각이 필요하다).
    fn rows(&self, xml: &str, first: bool) -> Option<Part> {
        use quick_xml::events::Event;
        let mut rd = quick_xml::Reader::from_str(xml);
        let mut p = Part::default();
        // 두 배씩 늘리며 옮겨 담지 않게 미리 센다. 빈 칸만 잔뜩 적은 파일 때문에 한도를 둔다.
        p.cells.reserve_exact(xml.matches("<c ").count().min(1 << 21));
        let (mut row, mut col, mut known) = (0u32, 0u32, first);
        // 지금 읽는 셀: 열, 스타일, 종류, 값, 수식, 글자
        let (mut s, mut t, mut v, mut f, mut is) = (0usize, String::new(), String::new(), String::new(), None);
        // 나눠 쓰는 수식의 묶음 번호
        let mut si = None;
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
                        let (mut r, mut ht, mut hidden, mut own) = (None, None, false, false);
                        for a in e.attributes().with_checks(false).flatten() {
                            match a.key.as_ref() {
                                "r" => r = num(&a.value).map(|n| n as u32),
                                "ht" => ht = num(&a.value),
                                "hidden" => hidden = is_true(Some(&a.value)),
                                "customHeight" => own = is_true(Some(&a.value)),
                                _ => {}
                            }
                        }
                        known |= r.is_some();
                        if !known {
                            return None;
                        }
                        row = r.unwrap_or(row + 1);
                        col = 0;
                        p.row(row, ht, hidden, own);
                    }
                    "c" => {
                        (s, is, si) = (0, None, None);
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
                            p.push(self.make(row - 1, col - 1, s, if t.is_empty() { "n" } else { &t }, None, "", None), &self.pkg.size);
                        }
                    }
                    "v" if !empty => clean(&rd.read_text(e.name()).ok()?, &mut v),
                    "f" => {
                        let shared = e.attributes().with_checks(false).flatten().find(|a| a.key.as_ref() == "si");
                        si = shared.and_then(|a| a.value.parse().ok());
                        if !empty {
                            clean(&rd.read_text(e.name()).ok()?, &mut f);
                        }
                        if f.is_empty() && si.is_some() {
                            f.push_str(HOLE);
                        }
                    }
                    "is" if !empty => {
                        let raw = rd.read_text(e.name()).ok()?;
                        let one = raw.trim().strip_suffix("</t>").and_then(|b| b.strip_prefix("<t")?.split_once('>')).filter(|(_, b)| !b.contains('<'));
                        is = Some(match one {
                            Some((_, b)) => {
                                let mut plain = String::new();
                                clean(b, &mut plain);
                                Text { plain: unescape(&plain).into_owned(), html: None }
                            }
                            None => rich(&parse_xml(&format!("<is>{}</is>", &*raw)).ok()?, &self.theme),
                        });
                    }
                    _ => {}
                },
                Event::End(e) if e.name().as_ref() == "c" && row > 0 && row <= MAX_ROW && col <= MAX_COL => {
                    let v = Some(v.as_str()).filter(|v| !v.is_empty());
                    if !p.push(self.make(row - 1, col - 1, s, if t.is_empty() { "n" } else { &t }, v, &f, is.take()), &self.pkg.size) {
                        return Some(p);
                    }
                    if let Some(si) = si {
                        p.share(si, &f);
                    }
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
        all.cells.reserve_exact(it.as_slice().iter().flatten().map(|p| p.cells.len()).sum());
        for p in it {
            all.append(p?);
        }
        Some((x, all))
    }

    /// 표 스타일. shortcut: 기본 제공 60종을 색상 7계열 × 밝음/보통으로 줄여 그린다. 사용자 지정 표 스타일은 dxf 해석이 필요하다.
    fn table_style(&self, t: &El, cells: &mut Vec<Cell>) {
        let Some([r1, c1, r2, c2]) = t.a("ref").and_then(parse_range) else { return };
        let info = t.c("tableStyleInfo");
        let Some(name) = info.and_then(|i| i.a("name")).and_then(|n| n.strip_prefix("TableStyle")) else { return };
        if (r2 - r1) as u64 * (c2 - c1 + 1) as u64 > 500_000 || self.pkg.size.full(0) {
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
                    cells.push(Cell { r, c, ..Cell::default() });
                    cells.len() - 1
                });
                let cell = &mut cells[i];
                let filled = self.styles.filled.get(cell.s as usize).copied().unwrap_or(false);
                let colored = self.styles.colored.get(cell.s as usize).copied().unwrap_or(false);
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
                self.pkg.size.add(css.len());
                if !css.is_empty() {
                    cell.css().insert_str(0, &css);
                }
            }
        }
    }

    /// 피벗 테이블의 옅은 모양. 칸에는 적혀 있지 않다.
    // shortcut: 옅은 모양(Light)만 비슷하게 그린다. 다른 모양은 presetTableStyles의 색을 옮겨야 한다.
    fn pivot_style(&self, p: &El, cells: &mut Vec<Cell>) {
        let Some(n) = p.c("pivotTableStyleInfo").and_then(|i| i.a("name")?.strip_prefix("PivotStyleLight")?.parse::<usize>().ok()) else { return };
        let Some((g, rows)) = edit::pivot::looks(p) else { return };
        if rows.len() as u64 * (g[3] - g[1] + 1) as u64 > 500_000 || self.pkg.size.full(0) { return }
        let key = match (n.max(1) - 1) % 7 { 0 => "dk1".to_string(), k => format!("accent{k}") };
        let Some(base) = self.theme.scheme(&key) else { return };
        let (pale, line) = (base.tint(0.8).css(), base.tint(0.4).css());
        let mut at: HashMap<(u32, u32), usize> = cells.iter().enumerate().map(|(i, c)| ((c.r, c.c), i)).collect();
        for (r, [bold, fill, under, over]) in (g[0]..).zip(rows).filter(|r| r.1.contains(&true)) {
            for c in g[1]..=g[3] {
                let cell = *at.entry((r, c)).or_insert_with(|| { cells.push(Cell { r, c, ..Cell::default() }); cells.len() - 1 });
                let cell = &mut cells[cell];
                let mut css = String::new();
                if bold { css += "font-weight:700;" }
                if fill && !self.styles.filled.get(cell.s as usize).copied().unwrap_or(false) { let _ = write!(css, "background:{pale};"); }
                if under { let _ = write!(css, "border-bottom:1px solid {line};"); }
                if over { let _ = write!(css, "border-top:1px solid {line};"); }
                self.pkg.size.add(css.len());
                cell.css().insert_str(0, &css);
            }
        }
    }

    /// 조건부 서식. 순위는 시트 전체에서 하나로 이어지며 1이 가장 높다.
    fn conditionals(&self, x: &El, cells: &mut [Cell]) {
        let lists: Vec<(&El, Vec<[u32; 4]>)> = x.cs("conditionalFormatting").map(|cf| (cf, cf.a("sqref").unwrap_or("").split(' ').filter_map(parse_range).collect())).collect();
        let mut rules: Vec<(f64, &El, &[[u32; 4]])> = vec![];
        for (cf, ranges) in &lists {
            // 규칙마다 범위를 모두 훑으므로 그 수도 한도에 넣는다.
            let fits = |_: &&El| {
                self.pkg.size.add(ranges.len() * 16);
                !self.pkg.size.full(0)
            };
            rules.extend(cf.cs("cfRule").take_while(fits).map(|r| (r.num("priority").unwrap_or(f64::MAX), r, &ranges[..])));
        }
        rules.sort_by(|a, b| a.0.total_cmp(&b.0));
        // 셀마다 "맞으면 멈춤" 규칙이 처음 맞은 순위. 그보다 낮은 규칙은 건너뛴다.
        let mut stops: Vec<f64> = vec![];
        for (p, rule, ranges) in rules.iter().filter(|r| is_true(r.1.a("stopIfTrue"))) {
            stops.resize(cells.len(), f64::MAX);
            self.conditional(rule, ranges, cells, |i, _, _| stops[i] = stops[i].min(*p));
        }
        // CSS는 뒤에 적은 것이 이기므로 낮은 순위부터 적는다. 채우기가 막대를 지우지 않도록 막대는 맨 뒤에 적는다.
        let (bars, rest): (Vec<&_>, Vec<&_>) = rules.iter().rev().partition(|r| r.1.a("type") == Some("dataBar"));
        for (p, rule, ranges) in rest.into_iter().chain(bars).take_while(|_| !self.pkg.size.full(0)) {
            self.conditional(rule, ranges, cells, |i, c, css| {
                if stops.get(i).is_none_or(|s| p <= s) && !self.pkg.size.full(0) {
                    self.pkg.size.add(css.len());
                    c.css().push_str(css);
                }
            });
        }
    }

    /// 조건부 서식 중 수식 계산이 필요 없는 규칙. 맞는 셀마다 (자리, 셀, 입힐 모양)을 넘긴다. 셀은 행 차례로 놓여 있어야 한다.
    fn conditional(&self, rule: &El, ranges: &[[u32; 4]], cells: &mut [Cell], mut paint: impl FnMut(usize, &mut Cell, &str)) {
        // 규칙이 잘게 나뉜 파일이 많아 덮는 행만 본다.
        let mut at: Vec<usize> = vec![];
        for g in ranges {
            let rows = cells.partition_point(|c| c.r < g[0])..cells.partition_point(|c| c.r <= g[2]);
            at.extend(rows.filter(|i| (g[1]..=g[3]).contains(&cells[*i].c)));
            // 같은 범위를 수천 번 적은 파일이 메모리를 다 쓰지 못하게 한다.
            if at.len() > 2 * cells.len() {
                at.sort_unstable();
                at.dedup();
            }
        }
        at.sort_unstable();
        at.dedup();
        let dxf = rule.num("dxfId").and_then(|i| self.styles.dxfs.get(i as usize)).map_or("", String::as_str);
        let args: Vec<&str> = rule.cs("formula").map(|f| f.text.trim()).collect();
        match rule.a("type").unwrap_or("") {
            "cellIs" => {
                let arg = |i: usize| args.get(i).and_then(|s| num(s));
                let op = rule.a("operator").unwrap_or("equal");
                let word = args.first().and_then(|s| s.strip_prefix('"')?.strip_suffix('"'));
                for i in at {
                    let c = &mut cells[i];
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
                        paint(i, c, dxf);
                    }
                }
            }
            k @ ("containsText" | "notContainsText" | "beginsWith" | "endsWith") => {
                let want = rule.a("text").unwrap_or("").to_lowercase();
                for i in at {
                    let c = &mut cells[i];
                    let t = c.text.to_lowercase();
                    let ok = match k {
                        "containsText" => t.contains(&want),
                        "notContainsText" => !t.contains(&want),
                        "beginsWith" => t.starts_with(&want),
                        _ => t.ends_with(&want),
                    };
                    if ok {
                        paint(i, c, dxf);
                    }
                }
            }
            k @ ("colorScale" | "dataBar") => {
                let Some(def) = rule.c(k) else { return };
                let mut v: Vec<f64> = at.iter().filter_map(|i| cells[*i].num).collect();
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
                for i in at {
                    let c = &mut cells[i];
                    let Some(n) = c.num else { continue };
                    if k == "dataBar" {
                        let (a, b) = (stops[0].min(0.0f64.min(lo)), stops[1]);
                        let p = if b > a { ((n - a) / (b - a)).clamp(0.0, 1.0) * 100.0 } else { 0.0 };
                        paint(i, c, &format!("background-image:linear-gradient({0} 0 0);background-size:{p:.1}% 100%;background-repeat:no-repeat;", colors[0].tint(0.25).css()));
                    } else {
                        let k = (1..stops.len() - 1).find(|k| n <= stops[*k]).unwrap_or(stops.len() - 1);
                        let d = stops[k] - stops[k - 1];
                        let t = if d > 0.0 { ((n - stops[k - 1]) / d).clamp(0.0, 1.0) } else { 0.0 };
                        paint(i, c, &format!("background:{};", colors[k - 1].mix(colors[k], t).css()));
                    }
                }
            }
            k @ ("top10" | "aboveAverage") => {
                let mut v: Vec<f64> = at.iter().filter_map(|i| cells[*i].num).collect();
                if v.is_empty() {
                    return;
                }
                let len = v.len() as f64;
                let (edge, low, same) = if k == "top10" {
                    v.sort_by(f64::total_cmp);
                    let (rank, low) = (rule.num("rank").unwrap_or(10.0), is_true(rule.a("bottom")));
                    let n = if is_true(rule.a("percent")) { len * rank / 100.0 } else { rank }.clamp(1.0, len) as usize;
                    (v[if low { n - 1 } else { v.len() - n }], low, true)
                } else {
                    let (mean, low) = (v.iter().sum::<f64>() / len, matches!(rule.a("aboveAverage"), Some("0" | "false")));
                    let far = (v.iter().map(|n| (n - mean).powi(2)).sum::<f64>() / len).sqrt() * rule.num("stdDev").unwrap_or(0.0);
                    (if low { mean - far } else { mean + far }, low, is_true(rule.a("equalAverage")))
                };
                // 평균을 내며 생긴 끝자리 오차는 같은 값으로 본다.
                let hit = |n: f64| if (n - edge).abs() <= edge.abs() * 1e-14 { same } else { (n < edge) == low };
                for i in at {
                    let c = &mut cells[i];
                    if c.num.is_some_and(hit) {
                        paint(i, c, dxf);
                    }
                }
            }
            k @ ("duplicateValues" | "uniqueValues") => {
                let key = |c: &Cell| c.num.map_or_else(|| c.text.to_lowercase(), |n| format_compact!("{n}"));
                let mut seen: HashMap<CompactString, u32> = HashMap::new();
                at.retain(|i| !cells[*i].text.is_empty());
                for i in &at {
                    *seen.entry(key(&cells[*i])).or_default() += 1;
                }
                for i in at {
                    let c = &mut cells[i];
                    if (seen[&key(c)] > 1) == (k == "duplicateValues") {
                        paint(i, c, dxf);
                    }
                }
            }
            _ => {}
        }
    }

    /// 캐시가 없는 차트 참조(`numRef`·`strRef`)에 시트의 현재 값을 넣는다.
    fn fill_refs(&self, x: &mut El, sheets: &mut Values) {
        if !matches!(x.name.as_str(), "numRef" | "strRef") {
            return x.kids.iter_mut().for_each(|k| self.fill_refs(k, sheets));
        }
        // 고친 문서에서는 적혀 있던 값이 낡았을 수 있다.
        let old = x.kids.iter().any(|k| k.name.ends_with("Cache"));
        if old && !self.edited() || self.pkg.size.full(0) {
            return;
        }
        let Some((name, range)) = x.c("f").and_then(|f| f.text.rsplit_once('!')) else { return };
        let name = name.trim_matches('\'').replace("''", "'");
        let (Some(i), Some([r1, c1, r2, c2])) = (self.sheets.iter().position(|s| s.name == name), parse_range(range)) else { return };
        x.kids.retain(|k| !k.name.ends_with("Cache"));
        let cells = sheets.entry(i).or_insert_with(|| {
            let mut m = HashMap::new();
            let text = self.pkg.text(&self.sheets[i].path).unwrap_or_default();
            let _ = parse_each(&text, "c", |c| {
                if let Some((r, col)) = c.a("r").and_then(parse_ref) {
                    if let Some(v) = self.cell(&c, r - 1, col) {
                        // 차트는 날짜를 1900년부터 센다.
                        let days = if self.date1904 && self.styles.codes[v.s as usize].day { 1462.0 } else { 0.0 };
                        m.insert((v.r, v.c), (v.num.map_or(v.text.into(), |n| (n + days).to_string()), v.s as usize));
                    }
                }
            });
            m
        });
        let n = ((r2 - r1 + 1) as usize * (c2 - c1 + 1) as usize).min(MAX_ROW as usize);
        let at = |i: usize| (r1 + i as u32 / (c2 - c1 + 1), c1 + i as u32 % (c2 - c1 + 1));
        let word = |name: &str, text: &str| El { name: name.into(), text: text.into(), ..El::default() };
        let mut kids = vec![El::new("ptCount", &[("val", &n.to_string())], vec![])];
        kids.extend((0..n).filter_map(|i| Some(El::new("pt", &[("idx", &i.to_string())], vec![word("v", &cells.get(&at(i))?.0)]))));
        self.pkg.size.add(kids.len() * 128);
        let kind = if x.name == "numRef" { "numCache" } else { "strCache" };
        // 날짜 축이 46023처럼 보이지 않게 첫 값의 표시 형식도 넣는다.
        if let Some(c) = (0..n).find_map(|i| cells.get(&at(i)).filter(|c| num(&c.0).is_some())).filter(|_| kind == "numCache") {
            kids.push(word("formatCode", &self.styles.codes[c.1].src));
        }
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
        // 고칠 때 원문에서 찾을 수 있게 차례와 번호를 함께 보낸다.
        let raw = self.pkg.text(path).unwrap_or_default();
        let raw = edit::anchors(&raw);
        for (i, a) in x.kids.iter().enumerate() {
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
            let was = self.pkg.size.get();
            let body: String = a.kids.iter().map(|k| drawing::single(&dc, k, w.max(1.0), h.max(1.0))).collect();
            // 차트에 채운 값은 그리고 나면 버리므로 다음 차트까지 쌓아 세지 않는다.
            if !self.pkg.size.full(0) {
                self.pkg.size.set(was + body.len());
            }
            if !body.is_empty() {
                let id = raw.get(i).filter(|_| raw.len() == x.kids.len()).and_then(|r| edit::anchor_id(r));
                out.push(json!({ "at": at, "to": mark("to"), "w": w, "h": h, "n": id.is_some().then_some(i), "id": id, "pic": a.c("pic").is_some(), "solid": a.kids.iter().any(solid), "html": body }));
            }
        }
        *last = ids.get();
        out
    }
}

/// 빈 곳을 눌러도 잡히는 것인지. 칠하지 않은 도형과 선은 뒤의 칸에 누르기를 내준다.
fn solid(x: &El) -> bool {
    let said = |t: &El| t.find("t").is_some_and(|t| !t.text.trim().is_empty());
    match x.name.as_str() {
        "pic" | "graphicFrame" | "grpSp" | "AlternateContent" => true,
        "sp" => {
            let p = x.c("spPr");
            let has = |n: &str| p.is_some_and(|p| p.c(n).is_some());
            ["solidFill", "gradFill", "blipFill", "pattFill"].into_iter().any(has) || !has("noFill") && x.at("style/fillRef").and_then(|f| f.a("idx")).is_some_and(|i| i != "0") || x.c("txBody").is_some_and(said)
        }
        _ => false,
    }
}

/// 글을 다 보이려면 필요한 행 높이(px). `size`는 글자 크기, `wide`는 줄을 바꾸는 칸의 너비
pub fn tall(size: f64, wide: Option<f64>, text: &str) -> f64 {
    // 위아래 여백까지. 기본 글자(11pt)는 엑셀처럼 20px에 들어간다.
    let (line, pad) = (size * 1.25, size * 0.1);
    let Some(wide) = wide else { return (line + pad).ceil() };
    // shortcut: 글자 폭을 어림한다. 글꼴마다 한 줄쯤 틀릴 수 있어, 정확해야 하면 화면에서 재야 한다.
    let room = (wide - 6.0).max(8.0);
    let rows: f64 = text.split('\n').map(|t| (t.chars().map(|c| if c as u32 > 0x1100 { 0.95 } else { 0.55 }).sum::<f64>() * size / room).ceil().max(1.0)).sum();
    (rows * line + pad).ceil().min(546.0)
}
/// 높이가 정해지지 않은 행에서 한 줄의 글이 잘리는지
pub fn cramped(size: f64, high: f64) -> bool { size * 1.15 > high }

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
        put(&mut o, c.text.as_str());
        o.push(b',');
        o.push(b'0' + c.kind);
        let (css, html) = c.more.as_ref().map_or(("", None), |m| (m.0.as_str(), m.1.as_deref()));
        let last = if html.is_some() { 4 } else if !css.is_empty() { 3 } else if c.raw.is_some() { 2 } else { c.num.is_some() as u8 };
        if last > 0 {
            o.push(b',');
            put(&mut o, c.num);
        }
        if last > 1 {
            o.push(b',');
            put(&mut o, c.raw.as_deref());
        }
        if last > 2 {
            o.push(b',');
            put(&mut o, css);
        }
        if last > 3 {
            o.push(b',');
            put(&mut o, html);
        }
        o.push(b']');
    }
    o.extend(if row.is_some() { &b"]]]"[..] } else { b"]" });
    String::from_utf8(o).expect("JSON은 UTF-8이다")
}

/// 파일에 `_x000D_`처럼 적힌 문자를 되돌리고 줄바꿈을 \n으로 맞춘다. `_x005F_`는 밑줄 자신이다.
fn unescape(s: &str) -> Cow<'_, str> {
    if !s.contains("_x") {
        return s.into();
    }
    let hex = |s: &str| s.get(..7).filter(|t| t.starts_with("_x") && t.ends_with('_') && t[2..6].bytes().all(|b| b.is_ascii_hexdigit())).and_then(|t| u16::from_str_radix(&t[2..6], 16).ok());
    // 짝을 이루어야 한 글자가 되는 코드도 따로 적혀 있어 UTF-16으로 모은다.
    let (mut o, mut rest): (Vec<u16>, _) = (vec![], s);
    while let Some(c) = rest.chars().next() {
        let code = hex(rest);
        rest = &rest[if code.is_some() { 7 } else { c.len_utf8() }..];
        match code {
            Some(13) if rest.starts_with('\n') || hex(rest) == Some(10) => {}
            Some(13) => o.push(10),
            Some(0..=8 | 11..=31) => {}
            Some(u) => o.push(u),
            None => o.extend(c.encode_utf16(&mut [0; 2]).iter()),
        }
    }
    String::from_utf16_lossy(&o).into()
}

fn rich(si: &El, theme: &Theme) -> Text {
    let runs: Vec<&El> = si.cs("r").collect();
    if runs.is_empty() {
        return Text { plain: si.c("t").map(|t| unescape(&t.text).into_owned()).unwrap_or_default(), html: None };
    }
    let mut o = Text::default();
    let mut html = String::new();
    for r in runs {
        let t = unescape(r.c("t").map_or("", |t| t.text.as_str()));
        o.plain += &t;
        let css = r.c("rPr").map(|p| font(p, theme)).unwrap_or_default();
        let _ = write!(html, "<span style=\"{css}\">{}</span>", esc(&t));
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

pub fn indexed(i: usize) -> Option<Rgba> {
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
    fn load(x: El, theme: &Theme, out: &Size) -> Styles {
        let list = |n: &str| x.c(n).map(|l| l.kids.iter().collect::<Vec<_>>()).unwrap_or_default();
        let custom: HashMap<&str, &str> = list("numFmts").iter().filter_map(|n| Some((n.a("numFmtId")?, n.a("formatCode").filter(|c| c.len() < 1 << 10)?))).collect();
        let (fonts, fills, borders) = (list("fonts"), list("fills"), list("borders"));
        let base = fonts.first().and_then(|f| f.val("name")).unwrap_or("Calibri");
        let malgun = base.contains("맑은") || base.to_lowercase().contains("malgun");
        let size = fonts.first().and_then(|f| f.val("sz")).and_then(num).unwrap_or(11.0);
        let mut s = Styles { digit: ((if malgun { 0.55 } else { 0.507 }) * size * 4.0 / 3.0).round().max(5.0), ..Styles::default() };
        let mut seen: HashMap<String, i32> = HashMap::from([("General".into(), 0)]);
        for xf in list("cellXfs").into_iter().take_while(|_| !out.full(0)) {
            let get = |l: &[&El], n: &str| xf.num(n).and_then(|i| l.get(i as usize).copied()).cloned().unwrap_or_default();
            let f = get(&fonts, "fontId");
            let mut css = font(&f, theme);
            let bg = fill(&get(&fills, "fillId"), theme, false);
            s.filled.push(bg.is_some());
            // 테마 1번(기본 검정)은 색을 지정하지 않은 것과 같다.
            s.colored.push(f.c("color").is_some_and(|c| c.a("theme") != Some("1") && c.a("auto").is_none()));
            s.open.push(xf.c("protection").is_some_and(|p| matches!(p.a("locked"), Some("0" | "false"))));
            css += &bg.unwrap_or_default();
            css += &border(&get(&borders, "borderId"), theme);
            if let Some(a) = xf.c("alignment") {
                css += match a.a("horizontal") {
                    Some("center") => "justify-content:center;text-align:center;",
                    // 화면은 오른쪽의 빈 칸까지 합친 것처럼 가운데에 놓는다.
                    Some("centerContinuous") => "justify-content:center;text-align:center;--across:1;",
                    Some("right") => "justify-content:flex-end;text-align:right;",
                    Some("left") => "justify-content:flex-start;text-align:left;",
                    Some("fill") => "justify-content:flex-start;text-align:left;--fill:1;",
                    Some("justify" | "distributed") => "justify-content:flex-start;text-align:justify;",
                    _ => "",
                };
                css += match a.a("vertical") {
                    Some("top") => "align-items:flex-start;",
                    Some("center" | "justify" | "distributed") => "align-items:center;",
                    _ => "",
                };
                // 양쪽 맞춤은 줄 바꿈을 켜지 않아도 줄을 바꾼다.
                if is_true(a.a("wrapText")) || matches!(a.a("horizontal"), Some("justify" | "distributed")) {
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
                        // 칸의 안쪽 모서리를 축으로 돌려야 글자의 처음이나 끝이 칸 밖으로 나가 잘리지 않는다.
                        let y = match a.a("vertical") {
                            Some("top") => 100,
                            Some("center" | "justify" | "distributed") => 50,
                            _ => 0,
                        };
                        let (turn, x) = if r > 90.0 { (r - 90.0, 100 - y) } else { (-r, y) };
                        let _ = write!(css, "--rot:{turn}deg;--pin:{x}% {y}%;");
                    }
                    _ => {}
                }
            }
            out.add(css.len());
            s.css.push(css);
            let id = xf.a("numFmtId").unwrap_or("0");
            let code = custom.get(id).copied().unwrap_or(builtin_code(id));
            s.codes.push(numfmt::Code::new(code));
            let n = seen.len() as i32;
            let shape = &s.codes[s.codes.len() - 1];
            let n = *seen.entry(if shape.is_general() { "General" } else { code }.into()).or_insert(n);
            // 시각만 적는 형식은 더해도 뜻이 있으므로 날짜로 치지 않는다.
            s.alike.push(if shape.day { -n } else { n });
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
        "27" | "36" | "50" | "57" => "yyyy\"年\" mm\"月\" dd\"日\"",
        "28" | "29" | "51" | "54" | "58" => "mm-dd",
        "30" => "mm-dd-yy",
        "31" => "yyyy\"년\" mm\"월\" dd\"일\"",
        "32" => "h\"시\" mm\"분\"",
        "33" => "h\"시\" mm\"분\" ss\"초\"",
        "34" | "35" | "52" | "53" | "55" | "56" => "yyyy-mm-dd",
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

/// 셀의 수식 글. 묶음 번호만 있으면 HOLE이다.
fn formula(f: &El) -> &str {
    if f.text.is_empty() && f.a("si").is_some() { HOLE } else { &f.text }
}

/// 수식을 다른 칸으로 옮겼을 때처럼 `$`가 없는 자리를 (행, 열)만큼 민다. 따옴표와 대괄호 안, 함수와 시트 이름은 그대로 둔다.
fn shift(f: &str, dr: i64, dc: i64) -> String {
    // "$B$12" → ("$B", "$12"). 열이나 행 전체를 가리키면 한쪽이 비어 있다.
    let split = |s: &str| {
        let i = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
        i - (i < s.len() && s[..i].ends_with('$')) as usize
    };
    let moved = |s: &str| {
        let (c, r) = s.split_at(split(s));
        let (row, col) = parse_ref(&[if c.is_empty() { "A" } else { c }, if r.is_empty() { "1" } else { r }].concat())?;
        let row = row as i64 + if r.is_empty() || r.starts_with('$') { 0 } else { dr };
        let col = col as i64 + if c.is_empty() || c.starts_with('$') { 0 } else { dc };
        if !(1..=MAX_ROW as i64).contains(&row) || !(0..MAX_COL as i64).contains(&col) {
            return Some("#REF!".into());
        }
        let c = if c.is_empty() || c.starts_with('$') { c.into() } else { col_name(col as u32) };
        Some(if r.is_empty() || r.starts_with('$') { c + r } else { format!("{c}{row}") })
    };
    let word = |c: char| c.is_alphanumeric() || "$_.\\?:".contains(c);
    let mut o = String::with_capacity(f.len() + 8);
    let mut rest = f;
    while let Some(c) = rest.chars().next() {
        let n = match c {
            '"' | '\'' => rest[1..].find(c).map_or(rest.len(), |n| n + 2),
            '[' => {
                let mut deep = 0;
                let end = rest.find(|c| {
                    deep += (c == '[') as i32 - (c == ']') as i32;
                    deep == 0
                });
                end.map_or(rest.len(), |n| n + 1)
            }
            c if word(c) => rest.find(|c| !word(c)).unwrap_or(rest.len()),
            c => c.len_utf8(),
        };
        let (run, next) = rest.split_at(n);
        rest = next;
        if !word(c) || next.starts_with('!') {
            o += run;
            continue;
        }
        let list: Vec<&str> = run.split(':').collect();
        // 0 칸, 1 열 전체, 2 행 전체. `A:C`처럼 짝이 맞지 않는 글자만의 이름은 자리가 아니다.
        let kind = |s: &str| if split(s) == s.len() { 1 } else { 2 * (split(s) == 0) as u8 };
        let whole = list.len() == 2 && kind(list[0]) == kind(list[1]);
        let call = next.starts_with(['(', '[']);
        for (i, s) in list.iter().enumerate() {
            let name = call && i + 1 == list.len() || kind(s) > 0 && !whole;
            o += if i > 0 { ":" } else { "" };
            o += &moved(s).filter(|_| !name).unwrap_or_else(|| s.to_string());
        }
    }
    o
}

/// 0 → "A", 27 → "AB"
pub fn col_name(mut n: u32) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return s;
        }
        n = n / 26 - 1;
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
    (col > 0 && row > 0 && col <= MAX_COL && row <= MAX_ROW).then(|| (row, col - 1))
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

/// 통합 문서에 적힌 시트와 이름의 목록
struct Listing {
    sheets: Vec<Tab>,
    names: HashMap<(Option<usize>, String), String>,
    meta: Value,
}

fn listing(pkg: &Package, theme: &Theme, main: &str) -> Res<Listing> {
    let wb = pkg.xml(main).ok_or("통합 문서 본문을 읽을 수 없습니다. 이진 형식(.xlsb)은 지원하지 않습니다.")?;
    let rels = pkg.rels(main);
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
        pkg.size.add(rel.target.len());
        pkg.size.check()?;
        hide.push(hidden);
        tint.push(tab_color(pkg, &rel.target, theme));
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
        "sheets": sheets.iter().map(|s| &s.name).collect::<Vec<_>>(),
        "keys": sheets.iter().map(|s| &s.path).collect::<Vec<_>>(),
        "hide": hide,
        "tint": tint,
        "active": active.unwrap_or(0),
        "notes": notes(pkg, &rels, &sheets),
        "d1904": wb.c("workbookPr").is_some_and(|p| is_true(p.a("date1904"))),
    });
    let names = wb.c("definedNames").into_iter().flat_map(|n| n.cs("definedName"));
    pkg.size.check()?;
    let names = names.filter_map(|d| Some(((d.num("localSheetId").map(|i| i as usize), d.a("name")?.to_lowercase()), d.text.trim().into()))).collect();
    Ok(Listing { sheets, names, meta })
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
            for c in x.cs("threadedComment").take_while(|_| !pkg.size.full(0)) {
                let Some((row, col)) = c.a("ref").and_then(parse_ref) else { continue };
                let who = c.a("personId").and_then(|p| names.get(p)).copied().unwrap_or("");
                pkg.size.add(who.len());
                let when = c.a("dT").unwrap_or("").get(..16).unwrap_or("").replace('T', " ");
                at.entry((row - 1, col)).or_default().push(json!([who, when, unescape(c.c("text").map_or("", |t| &t.text))]));
            }
        }
        if let Some(x) = rel_of(&rels, "comments").and_then(|p| pkg.xml(p)) {
            let authors: Vec<&str> = x.c("authors").iter().flat_map(|a| a.cs("author")).map(|a| a.text.trim()).collect();
            for c in x.c("commentList").iter().flat_map(|l| l.cs("comment")).take_while(|_| !pkg.size.full(0)) {
                let Some((row, col)) = c.a("ref").and_then(parse_ref) else { continue };
                if at.contains_key(&(row - 1, col)) {
                    continue;
                }
                let who = c.num("authorId").and_then(|i| authors.get(i as usize)).copied().unwrap_or("");
                pkg.size.add(who.len());
                let text: String = c.c("text").map(|t| t.c("t").into_iter().chain(t.cs("r").filter_map(|r| r.c("t"))).map(|t| unescape(&t.text)).collect()).unwrap_or_default();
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

/// `sep=;` 첫 줄은 자료가 아니라 구분자를 알리는 설정이다. 그 구분자와 나머지 글
fn csv_head(text: &str) -> (Option<u8>, &str) {
    let told = text.strip_prefix("sep=").and_then(|t| Some((*t.as_bytes().first().filter(|b| b.is_ascii())?, t.get(1..)?.trim_start_matches('\r').strip_prefix('\n')?)));
    told.map_or((None, text), |(d, t)| (Some(d), t))
}

/// `i`에서 시작하는 칸의 글. `i`는 그 칸이 끝나는 자리로 옮긴다. 따옴표가 닫히지 않았으면 끝을 넘는다.
fn field<'a>(text: &'a str, i: &mut usize, delim: u8, buf: &'a mut String) -> &'a str {
    let b = text.as_bytes();
    let stop = |i: &mut usize| while *i < b.len() && b[*i] != delim && b[*i] != b'\n' && b[*i] != b'\r' { *i += 1 };
    // 따옴표로 시작한 칸만 문자를 모은다.
    if b.get(*i) != Some(&b'"') {
        let from = *i;
        stop(i);
        return &text[from..*i];
    }
    buf.clear();
    *i += 1;
    loop {
        let from = *i;
        while *i < b.len() && b[*i] != b'"' {
            *i += 1;
        }
        *buf += &text[from..*i];
        if b.get(*i + 1) == Some(&b'"') {
            buf.push('"');
            *i += 2;
            continue;
        }
        *i += 1;
        let from = (*i).min(b.len());
        stop(i);
        *buf += &text[from..(*i).min(b.len())];
        return buf;
    }
}

/// CSV·TSV를 같은 표 화면으로 보여준다.
pub fn csv(bytes: &[u8], enc: Option<&str>, sep: Option<u8>) -> String {
    let (text, enc) = csv_text(bytes, enc);
    let (told, text) = csv_head(&text);
    csv_json(text, enc, sep.or(told).unwrap_or_else(|| separator(text)))
}

/// 수백 MB도 열리도록 값을 모으지 않고 바로 JSON으로 쓴다.
fn csv_json(text: &str, enc: &str, delim: u8) -> String {
    let mut widths: Vec<f64> = vec![];
    let mut o: Vec<u8> = Vec::with_capacity((text.len() * 2).min(1 << 20));
    let b = text.as_bytes();
    let (mut i, mut r, mut c, mut max_r, mut wide) = (0, 0u32, 0usize, 0, 0usize);
    let (mut open, mut in_line) = (false, 0);
    let mut buf = String::new();
    while i < b.len() {
        let v = field(text, &mut i, delim, &mut buf);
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
                    // 두 배씩 늘리면 큰 파일에서 쓰지도 않을 수백 MB를 잡으므로, 지금까지 늘어난 비율로 남은 만큼만 잡는다.
                    let left = (o.len() as f64 / i as f64 * 1.03 * b.len().saturating_sub(i) as f64) as usize;
                    if o.capacity() - o.len() < left / 32 + (1 << 18) {
                        o.reserve_exact(left + (1 << 20));
                    }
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
    o.splice(..0, head.into_bytes());
    String::from_utf8(o).expect("JSON은 UTF-8이다")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 셀이 커지면 큰 시트에서 수백 MB가 더 든다.
    #[test]
    fn cell_is_small() {
        assert!(size_of::<Cell>() <= 88, "{}", size_of::<Cell>());
    }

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

    /// 시트 하나짜리 통합 문서. `more`는 [경로, 내용]이다.
    pub fn book(sheet: &str, more: &[(&str, &str)]) -> Book {
        load(sheet, more).unwrap()
    }

    fn load(sheet: &str, more: &[(&str, &str)]) -> Res<Book> {
        let rel = |list: &[(&str, &str)]| list.iter().map(|(id, to)| format!(r#"<Relationship Id="{id}" Type="x/{id}" Target="{to}"/>"#)).collect::<String>();
        let mut files = vec![
            ("_rels/.rels", format!("<R>{}</R>", rel(&[("officeDocument", "b.xml")]))),
            ("_rels/b.xml.rels", format!("<R>{}</R>", rel(&[("s1", "s.xml"), ("styles", "st.xml"), ("sharedStrings", "t.xml")]))),
            ("b.xml", r#"<w><sheets><sheet name="가" r:id="s1"/></sheets><definedNames><definedName name="Goal">'가'!$B$3</definedName></definedNames></w>"#.into()),
            ("s.xml", format!("<worksheet>{sheet}</worksheet>")),
        ];
        files.extend(more.iter().map(|(p, t)| (*p, t.to_string())));
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (path, text) in files {
            z.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, text.as_bytes()).unwrap();
        }
        Ok(Book::open(Package::open(1, z.finish().unwrap().into_inner())?)?.0)
    }

    /// (틀, 셀 이름 → 셀)
    pub fn read(b: &Book) -> (Value, HashMap<String, Value>) {
        let text = b.sheet(0).unwrap();
        let mut lines = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
        let head = lines.next().unwrap();
        let rows: Vec<Value> = lines.flat_map(|l| l.as_array().unwrap().clone()).collect();
        let name = |r: &Value, c: &Value| format!("{}{}", col_name(c[0].as_u64().unwrap() as u32), r[0].as_u64().unwrap() + 1);
        (head, rows.iter().flat_map(|r| r[1].as_array().unwrap().iter().map(move |c| (name(r, c), c.clone()))).collect())
    }

    #[test]
    fn small_files_that_repeat_a_long_text_end_with_an_error() {
        let strings = format!("<sst><si><t>{}</t></si></sst>", "가".repeat(400_000));
        let font = "<styleSheet><dxfs><dxf><font><color rgb='FFFF0000'/></font></dxf></dxfs></styleSheet>";
        let rows = |n: usize, c: &str| format!("<sheetData>{}</sheetData>", (1..=n).map(|r| format!("<row r='{r}'><c r='A{r}'{c}</row>").replace('\'', "\"")).collect::<String>());
        let rule = "<conditionalFormatting sqref='A1:A2000'><cfRule type='cellIs' operator='greaterThan' dxfId='0'><formula>0</formula></cfRule></conditionalFormatting>";
        // 한 글을 여러 칸이 쓰거나, 여러 규칙이 같은 칸들에 모양을 겹쳐 입힌다.
        for (few, many) in [
            (rows(2, " t='s'><v>0</v></c>"), rows(20, " t='s'><v>0</v></c>")),
            (rows(2000, "><v>1</v></c>") + rule, rows(2000, "><v>1</v></c>") + &rule.repeat(200)),
        ] {
            let more = [("t.xml", strings.as_str()), ("st.xml", font)];
            assert!(book(&few, &more).sheet(0).is_ok());
            let b = book(&many, &more);
            // 다시 눌러도 앞에서 센 것이 남아 있지 않다.
            for _ in 0..2 {
                assert!(b.sheet(0).unwrap_err().contains("너무 커서"));
            }
        }
        // 한 이름을 여러 메모가, 한 무늬를 여러 서식이 쓴다.
        let notes = |n: usize| ("c.xml", format!("<comments><authors><author>{}</author></authors><commentList>{}</commentList></comments>", "가".repeat(40_000), (1..=n).map(|r| format!("<comment ref='A{r}' authorId='0'/>")).collect::<String>()));
        let styles = |n: usize| ("st.xml", format!("<styleSheet><fills><fill><gradientFill>{}</gradientFill></fill></fills><cellXfs>{}</cellXfs></styleSheet>", "<stop position='0'><color rgb='FFFF0000'/></stop>".repeat(4000), "<xf fillId='0'/>".repeat(n)));
        for (few, many) in [(notes(3), notes(100)), (styles(3), styles(100))] {
            let open = |(path, text): &(&'static str, String)| load("", &[("_rels/s.xml.rels", "<R><Relationship Id='c' Type='x/comments' Target='c.xml'/></R>"), (*path, text.as_str())]).map(|_| ());
            assert_eq!(open(&few), Ok(()));
            assert!(open(&many).unwrap_err().contains("너무 커서"));
        }
    }

    #[test]
    fn values_filled_into_one_chart_do_not_count_for_the_next() {
        let rows: String = (1..=12_000).map(|r| format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c></row>"#)).collect();
        let anchor = r#"<absoluteAnchor><pos x="0" y="0"/><ext cx="3000000" cy="2000000"/><graphicFrame><graphic><graphicData><chart r:id="c1"/></graphicData></graphic></graphicFrame></absoluteAnchor>"#;
        let chart = "<chartSpace><chart><plotArea><lineChart><ser><val><numRef><f>'가'!$A$1:$A$12000</f></numRef></val></ser></lineChart></plotArea></chart></chartSpace>";
        // 한 장은 한도의 3분의 1쯤이다.
        let b = book(&format!(r#"<sheetData>{rows}</sheetData><drawing r:id="d1"/>"#), &[
            ("_rels/s.xml.rels", r#"<R><Relationship Id="d1" Type="x/drawing" Target="d.xml"/></R>"#),
            ("_rels/d.xml.rels", r#"<R><Relationship Id="c1" Type="x/chart" Target="c.xml"/></R>"#),
            ("d.xml", &format!("<wsDr>{}</wsDr>", anchor.repeat(6))),
            ("c.xml", chart),
        ]);
        assert_eq!(read(&b).0["drawings"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn formulas_shift() {
        for (f, want) in [
            ("A1*2", "C4*2"),
            ("$A1+A$1+$A$1", "$A4+C$1+$A$1"),
            ("SUM(A1:B2,$C:$C,D:E,2:3,$4:$4)", "SUM(C4:D5,$C:$C,F:G,5:6,$4:$4)"),
            ("LOG10(A1)&\"A1 \"\"B2\"&B2", "LOG10(C4)&\"A1 \"\"B2\"&D5"),
            ("Q1!A1+'It''s A1'!A1+[1]Jan:Mar!B2", "Q1!C4+'It''s A1'!C4+[1]Jan:Mar!D5"),
            ("표1[[#This Row],[A1]]+표A1+A1.B+_A1", "표1[[#This Row],[A1]]+표A1+A1.B+_A1"),
            ("IF(TRUE,1E5,#N/A)+XFD1", "IF(TRUE,1E5,#N/A)+#REF!"),
            ("A1:INDEX(B:B,2)", "C4:INDEX(D:D,2)"),
            ("\"닫히지 않은 A1", "\"닫히지 않은 A1"),
        ] {
            assert_eq!(shift(f, 3, 2), want);
        }
        assert_eq!(shift("A3+$B5", -3, 0), "#REF!+$B2");
    }

    #[test]
    fn filled_down_formulas() {
        // 여러 조각으로 나누어 읽을 만큼 길고, 묶음의 첫 칸은 맨 앞에만 있다.
        let rows: String = (2..=20_000).map(|r| format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c><c r="B{r}"><f t="shared" si="0"/><v>7</v></c></row>"#)).collect();
        let first = r#"<row r="1"><c r="B1"><f t="shared" ref="B1:B20000" si="0">A1*$A$1</f><v>1</v></c><c r="C1" t="str"><f t="shared" ref="C1:C2" si="1">IF(A1="","",A1)</f><v></v></c><c r="D1"><f t="shared" si="1"/></c><c r="E1"><f t="shared" si="9"/><v>3</v></c></row>"#;
        let b = book(&format!("<sheetData>{first}{rows}</sheetData>"), &[]);
        let text = b.pkg.text("s.xml").unwrap();
        for mut part in [b.fast(&text).unwrap().1, b.slow(&text).unwrap().1] {
            part.unshare();
            let raw = |r, c| part.cells.iter().find(|x| (x.r, x.c) == (r, c)).map(|x| (x.text.as_str(), x.raw.as_deref().unwrap()));
            assert_eq!(raw(1, 1), Some(("7", "=A2*$A$1")));
            assert_eq!(raw(19_999, 1), Some(("7", "=A20000*$A$1")));
            // 빈 글자로 계산된 칸은 비어 보이고, 값이 없는 칸은 수식을 보인다.
            assert_eq!(raw(0, 2), Some(("", r#"=IF(A1="","",A1)"#)));
            assert_eq!(raw(0, 3), Some((r#"=IF(B1="","",B1)"#, r#"=IF(B1="","",B1)"#)));
            assert_eq!(raw(0, 4), Some(("3", "=…")));
        }
    }

    #[test]
    fn values_and_escaped_text() {
        let sheet = r#"<sheetData><row r="1"><c r="A1"><v>8801234567890</v></c><c r="B1" s="1"><v>46380.75</v></c><c r="C1" s="1"><v>46380</v></c><c r="D1"><v>12.5</v></c><c r="E1" t="s"><v>0</v></c><c r="F1" t="s"><v>1</v></c><c r="G1" t="inlineStr"><is><t>a_x000D_
b</t></is></c><c r="H1" t="str"><f>"_x0041_"</f><v>_x0041__xD83D__xDE00_ _x00g1_ _x</v></c></row></sheetData>"#;
        let strings = "<sst><si><t>줄_x000D_\n_x005F_x0041_</t></si><si><r><t>가_x000D__x000A_</t></r><r><t>_x0007_나</t></r></si></sst>";
        let b = book(sheet, &[("t.xml", strings), ("st.xml", r#"<s><cellXfs><xf/><xf numFmtId="34"/></cellXfs></s>"#)]);
        let c = read(&b).1;
        assert_eq!((&c["A1"][2], &c["A1"][5]), (&json!("8.80123E+12"), &json!("8801234567890")));
        assert_eq!((&c["B1"][2], &c["B1"][5]), (&json!("2026-12-24"), &json!("2026-12-24 18:00:00")));
        assert_eq!((&c["C1"][5], &c["D1"][5]), (&Value::Null, &Value::Null));
        assert_eq!((&c["E1"][2], &c["F1"][2], &c["G1"][2]), (&json!("줄\n_x0041_"), &json!("가\n나"), &json!("a\nb")));
        assert!(c["F1"][7].as_str().unwrap().contains(">가\n</span>"));
        assert_eq!((&c["H1"][2], &c["H1"][5]), (&json!("A😀 _x00g1_ _x"), &json!("=\"_x0041_\"")));
    }

    #[test]
    fn conditional_formats_by_priority() {
        let rule = |p: u8, min: u8, dxf: u8, more: &str| format!(r#"<cfRule type="cellIs" operator="greaterThan" priority="{p}" dxfId="{dxf}"{more}><formula>{min}</formula></cfRule>"#);
        let data = r#"<sheetData><row r="1"><c r="A1"><v>95</v></c></row><row r="2"><c r="A2"><v>75</v></c></row></sheetData>"#;
        let bar = r#"<cfRule type="dataBar" priority="9"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF0000FF"/></dataBar></cfRule>"#;
        let fills = ["00FF00", "FFFF00"].map(|c| format!(r#"<dxf><fill><patternFill><bgColor rgb="FF{c}"/></patternFill></fill></dxf>"#)).concat();
        let styles = format!("<s><dxfs>{fills}</dxfs></s>");
        let css = |stop: &str| {
            // 순위는 파일에 적힌 순서나 묶음과 상관없다.
            let sheet = format!(r#"{data}<conditionalFormatting sqref="A1:A2">{bar}{}</conditionalFormatting><conditionalFormatting sqref="A1">{}</conditionalFormatting>"#, rule(1, 90, 0, stop), rule(2, 50, 1, ""));
            let c = read(&book(&sheet, &[("st.xml", &styles)])).1;
            ["A1", "A2"].map(|k| c[k][6].as_str().unwrap_or("").to_string())
        };
        let [a, b] = css("");
        assert!(a.starts_with("background:#ffff00;background:#00ff00;background-image:"), "{a}");
        assert!(b.starts_with("background-image:"), "{b}");
        assert_eq!(css(r#" stopIfTrue="1""#)[0], "background:#00ff00;");
    }

    #[test]
    fn conditional_formats_over_the_range() {
        // 두 조각으로 나뉘고 겹치는 범위도 값은 한 번씩만 센다. B열은 규칙 밖이다.
        let data: String = [1, 2, 3, 4, 5, 5].iter().enumerate().map(|(i, n)| format!(r#"<row r="{0}"><c r="A{0}"><v>{n}</v></c><c r="B{0}"><v>99</v></c><c r="C{0}" t="str"><v>{1}</v></c></row>"#, i + 1, ["가", "a", "A", "나", "다", ""][i])).collect();
        let hit = |rule: &str| {
            let sheet = format!(r#"<sheetData>{data}</sheetData><conditionalFormatting sqref="A5:A6 A1:A4 A2:A3"><cfRule priority="1" dxfId="0" {rule}/></conditionalFormatting><conditionalFormatting sqref="C1:C6"><cfRule priority="2" dxfId="0" {rule}/></conditionalFormatting>"#);
            let c = read(&book(&sheet, &[("st.xml", r#"<s><dxfs><dxf><font><b/></font></dxf></dxfs></s>"#)])).1;
            let mut l: Vec<String> = c.into_iter().filter(|c| c.1[6] == "font-weight:700;").map(|c| c.0).collect();
            l.sort();
            l.join(" ")
        };
        for (rule, want) in [
            (r#"type="top10" rank="1""#, "A5 A6"),
            (r#"type="top10" rank="40" percent="1" bottom="1""#, "A1 A2"),
            (r#"type="top10" rank="0""#, "A5 A6"),
            (r#"type="aboveAverage""#, "A4 A5 A6"),
            (r#"type="aboveAverage" aboveAverage="0""#, "A1 A2 A3"),
            (r#"type="aboveAverage" aboveAverage="0" stdDev="1""#, "A1"),
            (r#"type="duplicateValues""#, "A5 A6 C2 C3"),
            (r#"type="uniqueValues""#, "A1 A2 A3 A4 C1 C4 C5"),
        ] {
            assert_eq!(hit(rule), want, "{rule}");
        }
    }

    #[test]
    fn times_add_up_past_a_day() {
        let styles = r#"<s><numFmts><numFmt numFmtId="170" formatCode="[h]:mm"/></numFmts><cellXfs><xf numFmtId="20"/><xf numFmtId="21"/><xf numFmtId="45"/><xf numFmtId="170"/><xf numFmtId="14"/></cellXfs></s>"#;
        let b = book("<sheetData/>", &[("st.xml", styles)]);
        let (half, day) = (9.5 / 24.0, 46023.375);
        assert_eq!(b.format(0, &[half, half * 20.0]), ["9:30", "190:00"]);
        assert_eq!(b.format(1, &[half, half * 20.0]), ["9:30:00", "190:00:00"]);
        assert_eq!(b.format(2, &[0.5 / 24.0, 1.5 / 24.0]), ["30:00", "1:30:00"]);
        assert_eq!(b.format(3, &[half, half * 20.0]), ["9:30", "190:00"]);
        // 날짜와 시각이 함께 든 값은 시각만 보이는 형식 그대로 둔다.
        assert_eq!(b.format(0, &[day, day]), ["9:00", "9:00"]);
    }

    #[test]
    fn slanted_text_turns_on_the_inner_corner() {
        let styles = r#"<s><cellXfs><xf><alignment textRotation="45"/></xf><xf><alignment textRotation="135" vertical="top"/></xf><xf><alignment textRotation="30" vertical="center"/></xf></cellXfs></s>"#;
        let css = book("<sheetData/>", &[("st.xml", styles)]).styles.css;
        for (css, want) in css.iter().zip(["--rot:-45deg;--pin:0% 0%;", "--rot:45deg;--pin:0% 100%;", "--rot:-30deg;--pin:50% 50%;"]) {
            assert!(css.ends_with(want), "{css}");
        }
    }

    #[test]
    fn chart_values_bring_their_format() {
        let sheet = r#"<sheetData><row r="1"><c r="A1" t="str"><v>달</v></c></row><row r="2"><c r="A2" s="1"><v>46023</v></c></row></sheetData>"#;
        let mut b = book(sheet, &[("st.xml", r#"<s><numFmts><numFmt numFmtId="170" formatCode="yyyy-mm"/></numFmts><cellXfs><xf/><xf numFmtId="170"/></cellXfs></s>"#)]);
        for (old, want) in [(false, "46023"), (true, "47485")] {
            b.date1904 = old;
            let mut x = parse_xml("<cat><numRef><f>'가'!$A$1:$A$2</f></numRef></cat>").unwrap();
            b.fill_refs(&mut x, &mut Values::new());
            let c = x.at("numRef/numCache").unwrap();
            assert_eq!((c.c("formatCode").unwrap().text.as_str(), c.cs("pt").last().unwrap().c("v").unwrap().text.as_str()), ("yyyy-mm", want));
        }
    }

    #[test]
    fn hyperlinks() {
        let rels = r#"<R><Relationship Id="a" Type="x/hyperlink" Target="https://example.com/app/" TargetMode="External"/></R>"#;
        let links = r#"<sheetData/><hyperlinks><hyperlink ref="A1:B2" r:id="a" location="/issue/12"/><hyperlink ref="C1" r:id="a"/><hyperlink ref="C2" location="goal"/><hyperlink ref="C3" location="'가'!A1"/><hyperlink ref="D1:XFD1048576" location="none"/></hyperlinks>"#;
        let l = read(&book(links, &[("_rels/s.xml.rels", rels)])).0["links"].clone();
        for at in ["0,0", "0,1", "1,0", "1,1"] {
            assert_eq!(l[at], "https://example.com/app/#/issue/12", "{at}");
        }
        assert_eq!((&l["0,2"], &l["1,2"], &l["2,2"], &l["0,3"]), (&json!("https://example.com/app/"), &json!("#'가'!$B$3"), &json!("#'가'!A1"), &json!("#none")));
        assert!(l.as_object().unwrap().len() < 40_000);
    }
}
