//! 보는 모습을 파일에 적기: 틀 고정, 필터, 숨긴 행과 열

use super::lines::each;
use super::look::{kids, piece, set_cols, set_piece};
use super::*;
use crate::raw::without_attr;

/// 필터 하나의 XML. 모르는 조건(색, 상위 10개)이 걸린 열은 있던 그대로 둔다.
fn filter_xml(old: &str, f: &Value, at: [u32; 4]) -> Res<String> {
    let id = |c: &Value| c.as_u64().and_then(|c| (c as u32).checked_sub(at[1])).filter(|c| at[1] + c <= at[3]).ok_or(ODD);
    let mut cols: BTreeMap<u32, String> = BTreeMap::new();
    for c in f["keep"].as_array().into_iter().flatten() {
        let c = id(c)?;
        let was = kids(old).into_iter().find(|k| k.0 == "filterColumn" && tag(k.1, 0).and_then(|t| attr(t.attrs, "colId")?.parse().ok()) == Some(c));
        if let Some(k) = was { cols.insert(c, k.1.into()); }
    }
    for (c, r) in f["cols"].as_array().into_iter().flatten().map(|p| (&p[0], &p[1])) {
        let list = |k: &str| r[k].as_array().into_iter().flatten();
        let body = if r["ops"].is_array() {
            let l: String = list("ops").map(|o| format!("<customFilter operator=\"{}\" val=\"{}\"/>", esc(o[0].as_str().unwrap_or("equal")), esc(o[1].as_str().unwrap_or("")))).collect();
            format!("<customFilters{}>{l}</customFilters>", if r["and"] == true { " and=\"1\"" } else { "" })
        } else {
            let vals: String = list("vals").filter_map(Value::as_str).map(|v| format!("<filter val=\"{}\"/>", esc(v).replace('\n', "&#10;"))).collect();
            let days: String = list("dates").filter_map(|d| {
                let n: Vec<u64> = d.as_array()?.iter().filter_map(Value::as_u64).collect();
                let names = ["year", "month", "day", "hour", "minute", "second"];
                let all: String = names.iter().zip(&n).map(|(k, n)| format!(" {k}=\"{n}\"")).collect();
                Some(format!("<dateGroupItem{all} dateTimeGrouping=\"{}\"/>", names[n.len().checked_sub(1)?.min(5)]))
            }).collect();
            format!("<filters{}>{vals}{days}</filters>", if r["blank"] == true { " blank=\"1\"" } else { "" })
        };
        let c = id(c)?;
        cols.insert(c, format!("<filterColumn colId=\"{c}\">{body}</filterColumn>"));
    }
    let more: String = kids(old).into_iter().filter(|k| k.0 != "filterColumn").map(|k| k.1).collect();
    let all: String = cols.into_values().collect();
    let open = tag(old, 0).map_or("<autoFilter>".to_string(), |t| { let o = &old[..t.end]; if t.empty { format!("{}>", o[..o.len() - 2].trim_end()) } else { o.into() } });
    Ok(format!("{}{all}{more}</autoFilter>", with_attr(&open, "ref", &spell(at))))
}
fn spell(g: [u32; 4]) -> String { format!("{}:{}", name(g[0], g[1]), name(g[2], g[3])) }
fn ref_of(xml: &str) -> Option<[u32; 4]> { parse_range(attr(tag(xml, 0)?.attrs, "ref")?) }

impl Book {
    /// `view`: { freeze: [행, 열], rows: [숨긴 행], cols: [숨긴 열], filters: [{ at, cols, keep }] }. 적힌 것만 바꾼다.
    pub(super) fn sight(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let mut t = self.text(i)?;
        // 보호된 시트는 화면에서만 바뀐 채로 둔다.
        if self.guarded(&t, "autoFilter").and_then(|_| self.guarded(&t, "formatColumns")).is_err() { return Ok(self.state(i, [0; 4])) }
        let nums = |k: &str, most: u32| ask[k].as_array().map(|l| l.iter().filter_map(|n| Some(n.as_u64()? as u32).filter(|n| *n < most)).collect::<BTreeSet<u32>>());
        if let Some(f) = ask["freeze"].as_array() {
            let [r, c] = [0, 1].map(|k| f.get(k).and_then(Value::as_u64).unwrap_or(0) as u32);
            freeze(&mut t, r.min(MAX_ROW - 1), c.min(MAX_COL - 1))?;
        }
        if let Some(rows) = nums("rows", MAX_ROW) { t = hide_rows(&t, &rows)? }
        if let Some(cols) = nums("cols", MAX_COL) {
            let mut all = cols.clone();
            for (_, k) in piece(&t, "cols").map_or(vec![], |(a, b)| kids(&t[a..b])) {
                let Some(k) = tag(k, 0).filter(|k| is_true(attr(k.attrs, "hidden"))) else { continue };
                let n = |a| attr(k.attrs, a).and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=MAX_COL).contains(n)).ok_or(ODD);
                all.extend(n("min")? - 1..n("max")?);
            }
            if !all.is_empty() { set_cols(&mut t, &all, &mut |c, x| if cols.contains(&c) { with_attr(x, "hidden", "1") } else { without_attr(x, "hidden") })? }
        }
        let mut parts: Vec<(String, String)> = vec![];
        if let Some(l) = ask["filters"].as_array() {
            let mut want: Vec<([u32; 4], &Value)> = l.iter().map(|f| Ok((area(&f["at"])?, f))).collect::<Res<_>>()?;
            // 이미 더 아래까지 적힌 필터는 줄이지 않는다.
            let same = |a: [u32; 4], b: [u32; 4]| (a[0], a[1], a[3]) == (b[0], b[1], b[3]);
            let far = |a: [u32; 4], b: [u32; 4]| [a[0], a[1], a[2].max(b[2]), a[3]];
            let mut on = false;
            let rels = self.pkg.rels(&self.sheets[i].path);
            for r in rels.values().filter(|r| r.kind == "table") {
                let Some(x) = self.pkg.text(&r.target) else { continue };
                let new = each(&x, "autoFilter", &mut |el| {
                    let g = ref_of(el)?;
                    // 상자에서 끈 필터는 뺀다. 표는 그대로다.
                    let k = want.iter().position(|w| same(w.0, g))?;
                    let (at, f) = want.remove(k);
                    on |= f["cols"].as_array().is_some_and(|c| !c.is_empty()) || f["keep"].as_array().is_some_and(|c| !c.is_empty());
                    filter_xml(el, f, far(at, g)).ok()
                });
                if new != x { parts.push((r.target.clone(), new)) }
            }
            // 시트에는 필터를 하나만 적을 수 있다. 걸러진 것을 먼저 적는다.
            let old = piece(&t, "autoFilter").map_or(String::new(), |(a, b)| t[a..b].to_string());
            let was = ref_of(&old);
            want.sort_by_key(|w| (was.is_none_or(|g| !same(w.0, g)), w.1["cols"].as_array().is_none_or(Vec::is_empty)));
            let new = match want.first() {
                Some((at, f)) => match was.filter(|g| same(*at, *g)) { Some(g) => filter_xml(&old, f, far(*at, g))?, None => filter_xml("", f, *at)? },
                None => String::new(),
            };
            on |= new.contains("<filterColumn");
            set_piece(&mut t, "autoFilter", &new)?;
            // 엑셀은 필터의 자리를 숨은 이름으로도 적어 둔다.
            if let (Some(g), Some(main)) = (ref_of(&new), self.pkg.main_part()) {
                let wb = self.pkg.text(&main).ok_or(ODD)?;
                let to = format!("'{}'!${}${}:${}${}", self.sheets[i].name.replace('\'', "''"), col_name(g[1]), g[0] + 1, col_name(g[3]), g[2] + 1);
                let x = each(&wb, "definedName", &mut |el| {
                    let k = tag(el, 0)?;
                    let own = attr(k.attrs, "name") == Some("_xlnm._FilterDatabase") && attr(k.attrs, "localSheetId").and_then(|n| n.parse().ok()) == Some(i);
                    Some(if own { format!("{}{}</definedName>", &el[..k.end], esc(&to)) } else { el.into() })
                });
                if x != wb { parts.push((main, x)) }
            }
            let pr = piece(&t, "sheetPr").map(|(a, b)| t[a..b].to_string());
            if on || pr.as_deref().is_some_and(|p| p.contains("filterMode")) {
                let pr = pr.unwrap_or("<sheetPr/>".into());
                let end = tag(&pr, 0).ok_or(ODD)?.end;
                set_piece(&mut t, "sheetPr", &format!("{}{}", with_attr(&pr[..end], "filterMode", if on { "1" } else { "0" }), &pr[end..]))?;
            }
        }
        let own = self.sheets[i].path.clone();
        self.whole(i, [0; 4], |b| { b.pkg.parts.insert(own, t); b.pkg.parts.extend(parts); Ok(()) })
    }
}

/// 첫 화면의 틀을 고정하거나 푼다.
fn freeze(t: &mut String, r: u32, c: u32) -> Res<()> {
    let old = piece(t, "sheetViews").map_or("<sheetViews><sheetView workbookViewId=\"0\"/></sheetViews>".to_string(), |(a, b)| t[a..b].into());
    let mut first = true;
    let new = each(&old, "sheetView", &mut |el| {
        if !std::mem::take(&mut first) { return Some(el.into()) }
        let k = tag(el, 0)?;
        let open = if k.empty { format!("{}>", el[..k.end - 2].trim_end()) } else { el[..k.end].to_string() };
        // 칸막이마다 적힌 고른 자리는 칸막이가 바뀌면 맞지 않는다. 적지 않아도 된다.
        let rest: String = kids(el).into_iter().filter(|k| k.0 != "pane" && k.0 != "selection").map(|k| k.1).collect();
        let pane = if r + c == 0 { String::new() } else {
            let (x, y) = (if c > 0 { format!(" xSplit=\"{c}\"") } else { String::new() }, if r > 0 { format!(" ySplit=\"{r}\"") } else { String::new() });
            let part = match (r > 0, c > 0) { (true, true) => "bottomRight", (true, false) => "bottomLeft", _ => "topRight" };
            format!("<pane{x}{y} topLeftCell=\"{}\" activePane=\"{part}\" state=\"frozen\"/><selection pane=\"{part}\"/>", name(r, c))
        };
        Some(format!("{}{pane}{rest}</sheetView>", without_attr(&open, "topLeftCell")))
    });
    set_piece(t, "sheetViews", &new)
}

/// `gone`에 든 행만 숨긴다.
fn hide_rows(t: &str, gone: &BTreeSet<u32>) -> Res<String> {
    let mut all = gone.clone();
    for row in rows(t, body(t)?.ok_or("칸이 없는 시트는 고칠 수 없습니다.")?) {
        let row = row?;
        if is_true(attr(row.tag.attrs, "hidden")) || attr(row.tag.attrs, "ht").and_then(|h| h.parse::<f64>().ok()) == Some(0.0) { all.insert(row.n); }
    }
    look::set_rows(t, &all, &mut |r, x| {
        if gone.contains(&r) { return with_attr(x, "hidden", "1") }
        let x = without_attr(x, "hidden");
        if tag(&x, 0).and_then(|t| attr(t.attrs, "ht")?.parse::<f64>().ok()) == Some(0.0) { without_attr(&without_attr(&x, "ht"), "customHeight") } else { x }
    })
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{book, read};
    use super::*;

    #[test]
    fn sights_are_written() {
        let rows: String = (1..=5).map(|r| format!("<row r=\"{r}\"{}><c r=\"A{r}\"><v>{r}</v></c></row>", if r == 5 { " hidden=\"1\"" } else { "" })).collect();
        let sheet = format!("<sheetViews><sheetView topLeftCell=\"C3\" workbookViewId=\"0\"><selection activeCell=\"B2\"/></sheetView></sheetViews><cols><col min=\"2\" max=\"4\" width=\"9\" hidden=\"1\"/></cols><sheetData>{rows}</sheetData><pageMargins/>");
        let mut b = book(&sheet, &[]);
        let was = b.pkg.text("s.xml").unwrap();
        let mut set = |v: Value| { b.edit(&json!({ "sheet": 0, "view": v })).unwrap(); (b.pkg.text("s.xml").unwrap(), read(&b).0) };
        let (t, v) = set(json!({ "freeze": [1, 2] }));
        assert!(t.contains(r#"<sheetView workbookViewId="0"><pane xSplit="2" ySplit="1" topLeftCell="C2" activePane="bottomRight" state="frozen"/><selection pane="bottomRight"/></sheetView>"#), "{t}");
        assert_eq!(v["freeze"], json!([1, 2]));
        let (t, v) = set(json!({ "freeze": [0, 0], "rows": [2, 3], "cols": [2], "filters": [{ "at": [0, 0, 4, 1], "keep": [], "cols": [
            [0, { "vals": ["1", "<2>"], "blank": true, "dates": [[2026, 1, 5]] }], [1, { "ops": [["greaterThan", "3"]] }]] }] }));
        assert!(!t.contains("<pane") && t.contains(r#"<sheetPr filterMode="1"/>"#) && t.contains(r#"<filterColumn colId="0"><filters blank="1"><filter val="1"/><filter val="&lt;2&gt;"/><dateGroupItem year="2026" month="1" day="5" dateTimeGrouping="day"/></filters></filterColumn><filterColumn colId="1"><customFilters><customFilter operator="greaterThan" val="3"/></customFilters></filterColumn></autoFilter><pageMargins/>"#), "{t}");
        assert_eq!((v["hidden"].as_array().unwrap().iter().map(|h| h[0].as_u64().unwrap()).collect::<Vec<_>>(), &v["tables"][0]["at"]), (vec![2, 3], &json!([0, 0, 4, 1])));
        assert_eq!(v["tables"][0]["rules"], json!([[0, { "vals": ["1", "<2>"], "blank": true, "dates": [[2026, 1, 5]] }], [1, { "ops": [["greaterThan", "3"]], "and": false }]]));
        assert_eq!(v["cols"].as_array().unwrap().iter().map(|c| c[4].is_number()).collect::<Vec<_>>(), [false, true, false]);
        // 모르는 조건은 그대로 두고, 끄면 사라진다.
        let (t, _) = set(json!({ "filters": [{ "at": [0, 0, 3, 1], "keep": [1], "cols": [] }] }));
        assert!(t.contains(r#"<autoFilter ref="A1:B5"><filterColumn colId="1"><customFilters>"#), "{t}");
        let (t, _) = set(json!({ "filters": [], "rows": [] }));
        assert!(!t.contains("autoFilter") && !t.contains("hidden=\"1\"><c") && t.contains("filterMode=\"0\""), "{t}");
        for _ in 0..4 { b.turn(false).unwrap(); }
        assert!(b.pkg.text("s.xml").unwrap() == was && !b.dirty());
    }
}
