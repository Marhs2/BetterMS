//! 정렬한 차례로 행을 옮기기와, 시트를 넣고 빼고 옮기고 이름 바꾸기

use super::lines::{each, named, notes, reattr, recount, refs, Move, Other};
use super::look::{kids, merges, piece};
use super::*;

/// 요소를 감싼 것의 끝에 하나 더한다. 이름 앞에 붙는 것은 감싼 것을 따른다.
fn append(text: &str, name: &str, attrs: &str) -> Res<String> {
    let at = text.rfind("</").ok_or(ODD)?;
    let pre = text[at + 2..].split_once('>').and_then(|t| t.0.split_once(':')).map_or(String::new(), |p| format!("{}:", p.0));
    Ok(format!("{}<{pre}{name} {attrs}/>{}", &text[..at], &text[at..]))
}
fn without(text: String, name: &str, gone: &dyn Fn(&str) -> bool) -> String {
    named(&text, name).iter().fold(text, |t, n| each(&t, n, &mut |el| tag(el, 0).is_none_or(|t| !gone(t.attrs)).then(|| el.into())))
}

/// 통합 문서에서 요소가 놓인 자리
fn spot(text: &str, name: &str) -> Option<(usize, usize)> {
    let at = named(text, name).contains(name).then(|| text.match_indices(&format!("<{name}")).map(|m| m.0).find(|a| !text[a + name.len() + 1..].starts_with(char::is_alphanumeric)))??;
    let t = tag(text, at)?;
    Some((at, if t.empty { t.end } else { t.end + text[t.end..].find(&format!("</{name}>"))? + name.len() + 3 }))
}

/// `r:id`의 앞에 붙은 것과 값
fn rid(attrs: &str) -> Option<(&str, &str)> {
    let i = attrs.find(":id=")?;
    let key = &attrs[attrs[..i].rfind(char::is_whitespace).map_or(0, |n| n + 1)..i + 3];
    Some((key, attr(attrs, key)?))
}

impl Book {
    /// `ask`: { at: 자료의 자리, rows: 새 차례로 적은 행들 }. 적지 않은 행은 제자리에 둔다.
    pub(super) fn sort(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let a = area(&ask["at"])?;
        let from: Vec<u32> = serde_json::from_value(ask["rows"].clone()).unwrap_or_default();
        let mut to = from.clone();
        to.sort_unstable();
        if to.windows(2).any(|w| w[0] == w[1]) || to.first().is_none_or(|r| *r < a[0]) || to.last().is_none_or(|r| *r > a[2]) {
            return Err("정렬할 행이 잘못되었습니다.".into());
        }
        let back: BTreeMap<u32, u32> = from.into_iter().zip(to).filter(|(f, t)| f != t).collect();
        let text = self.text(i)?;
        self.guarded(&text, "sort")?;
        if merges(&text).iter().any(|g| g[0] <= a[2] && g[2] >= a[0] && g[1] <= a[3] && g[3] >= a[1]) {
            return Err("합친 칸이 있어 정렬할 수 없습니다.".into());
        }
        let keys: BTreeSet<Pos> = self.within(&text, &a)?.into_iter().filter(|k| back.contains_key(&k.0)).collect();
        let m = self.edit.model.as_ref().expect("wake 뒤에 부른다");
        let (mut puts, mut hard) = (BTreeMap::new(), false);
        patch(&text, &keys, &mut |k, old, _| {
            let (xml, n, at) = (old?, (back[&k.0], k.1), (i, k.0, k.1));
            // 여러 칸에 걸친 수식은 한 행씩 옮길 수 없다.
            hard |= formula_of(xml).is_some_and(|f| f.kind == "dataTable" || f.kind == "array" && f.range.is_some_and(|g| g[0] != g[2] || g[1] != g[3]));
            // 엑셀처럼 같은 행을 가리키던 수식은 옮긴 뒤에도 제 행을 가리킨다.
            let f = m.formula(at).map(|f| (shift(f, n.0 as i64 - k.0 as i64, 0), m.is_array(at)));
            let new = match (&f, formula_at(xml)) {
                (Some(f), Some((a, b))) => [&xml[..a], &formula_xml(&f.0, f.1, n), &xml[b..]].concat(),
                _ => xml.to_string(),
            };
            let end = tag(&new, 0)?.end;
            let new = [&with_attr(&new[..end], "r", &name(n.0, n.1)), &new[end..]].concat();
            puts.insert(n, Put { xml: Some(new), ..Put::new(m.get(at).clone(), f, Some(style_of(xml))) });
            old.map(str::to_string)
        })?;
        if hard {
            return Err("여러 칸에 걸친 배열 수식이 있어 정렬할 수 없습니다.".into());
        }
        for k in keys { puts.entry(k).or_insert_with(|| Put::new(V::None, None, Some(0))); }
        let kinds = ["comments", "threadedComment", "vmlDrawing"];
        let rels = self.pkg.rels(&self.sheets[i].path);
        if !text.contains("<hyperlink ") && !rels.values().any(|r| kinds.contains(&r.kind.as_str())) {
            return self.change(i, &text, puts);
        }
        // 메모와 링크도 제 칸을 따라간다.
        let slip = |k: Pos| if (a[1]..=a[3]).contains(&k.1) { (back.get(&k.0).copied().unwrap_or(k.0), k.1) } else { k };
        let to = |r: &str| Some(parse_range(r).filter(|g| g[0] == g[2] && g[1] == g[3]).map_or(r.into(), |g| { let k = slip((g[0], g[1])); name(k.0, k.1) }));
        self.whole(i, a, |b| {
            b.change(i, &text, puts)?;
            let t = each(&b.text(i)?, "hyperlink", &mut |el| reattr(el, "ref", &to));
            b.pkg.parts.insert(b.sheets[i].path.clone(), t);
            for r in rels.values().filter(|r| kinds.contains(&r.kind.as_str())) {
                let Some(t) = b.pkg.text(&r.target) else { continue };
                let t = if r.kind == "vmlDrawing" {
                    notes(&t, 0, &|k| Some(slip(k)), &|k, _| k.map_or(0, |k| slip(k).0 as i64 - k.0 as i64))
                } else {
                    each(&t, if r.kind == "comments" { "comment" } else { "threadedComment" }, &mut |el| reattr(el, "ref", &to))
                };
                b.pkg.parts.insert(r.target.clone(), t);
            }
            Ok(())
        })
    }

    /// `ask`: { do: "add" | "name" | "drop" | "move", to: 옮길 자리나 넣을 자리, name }
    pub(super) fn tab(&mut self, i: usize, ask: &Value, now: f64) -> Res<Value> {
        let main = self.pkg.main_part().ok_or(ODD)?;
        let mut wb = self.pkg.text(&main).ok_or(ODD)?;
        if spot(&wb, "workbookProtection").and_then(|(a, _)| tag(&wb, a)).is_some_and(|t| is_true(attr(t.attrs, "lockStructure"))) {
            return Err("시트 구성이 보호된 파일입니다. Excel에서 통합 문서 보호를 풀어야 합니다.".into());
        }
        let (a, b) = spot(&wb, "sheets").ok_or(ODD)?;
        let mut list: Vec<(Option<usize>, String)> = kids(&wb[a..b]).into_iter().enumerate().map(|(n, k)| (Some(n), k.1.into())).collect();
        if list.len() != self.sheets.len() || i >= list.len() {
            return Err(ODD.into());
        }
        let of = |el: &str, k: &str| tag(el, 0).and_then(|t| attr(t.attrs, k)).map(str::to_string);
        let to = ask["to"].as_u64().unwrap_or(0) as usize;
        let taken = |n: &str, but: Option<usize>| self.sheets.iter().enumerate().any(|(k, s)| Some(k) != but && s.name.to_lowercase() == n.to_lowercase());
        let what = ask["do"].as_str().unwrap_or("");
        let old = self.sheets[i].name.clone();
        let mut new: Vec<(String, String)> = vec![];
        let mut other = None;
        match what {
            "add" => {
                let said = (1..).map(|n| format!("Sheet{n}")).find(|n| !taken(n, None)).unwrap();
                let id = list.iter().filter_map(|l| of(&l.1, "sheetId")?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
                let all = self.pkg.list();
                let dir = self.sheets[0].path.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
                let path = (1..).map(|n| format!("{dir}sheet{n}.xml")).find(|p| !all.contains(p)).unwrap();
                let rels = self.pkg.text(&rels_path(&main)).ok_or(ODD)?;
                let kind = rels.find("/worksheet\"").and_then(|b| Some(&rels[rels[..b].rfind('"')? + 1..b + 10])).unwrap_or("http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet");
                let ids = self.pkg.rels(&main);
                let rel = (1..).map(|n| format!("rId{n}")).find(|n| !ids.contains_key(n)).unwrap();
                let base = main.rsplit_once('/').map_or(String::new(), |d| format!("{}/", d.0));
                let target = path.strip_prefix(&base).map_or_else(|| format!("/{path}"), str::to_string);
                new.push((rels_path(&main), append(&rels, "Relationship", &format!("Id=\"{rel}\" Type=\"{kind}\" Target=\"{}\"", esc(&target)))?));
                let types = self.pkg.text("[Content_Types].xml").ok_or(ODD)?;
                new.push(("[Content_Types].xml".into(), append(&types, "Override", &format!("PartName=\"/{}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"", esc(&path)))?));
                let ns = wb.find("<workbook").and_then(|a| attr(tag(&wb, a)?.attrs, "xmlns")).unwrap_or("http://schemas.openxmlformats.org/spreadsheetml/2006/main");
                // 새 시트의 행 높이는 보던 시트를 따른다.
                let near = self.text(i)?;
                let high = piece(&near, "sheetFormatPr").and_then(|(a, _)| tag(&near, a)).filter(|t| attr(t.attrs, "customHeight").is_none()).and_then(|t| attr(t.attrs, "defaultRowHeight")).unwrap_or("15");
                new.push((path, format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"{ns}\"><sheetFormatPr defaultRowHeight=\"{high}\"/><sheetData/></worksheet>")));
                let key = tag(&list[0].1, 0).and_then(|t| rid(t.attrs)).ok_or(ODD)?.0;
                let el = format!("<sheet name=\"{said}\" sheetId=\"{id}\" {key}=\"{rel}\"/>");
                list.insert(to.min(list.len()), (None, el));
            }
            "name" => {
                let said = ask["name"].as_str().unwrap_or("").trim();
                if said.is_empty() { return Err("시트 이름을 적어 주세요.".into()) }
                if said.encode_utf16().count() > 31 { return Err("시트 이름은 31자까지 쓸 수 있습니다.".into()) }
                if said.contains([':', '\\', '/', '?', '*', '[', ']']) || said.contains(char::is_control) || said.starts_with('\'') || said.ends_with('\'') { return Err("시트 이름에는 : \\ / ? * [ ] 를 쓸 수 없고, 작은따옴표로 시작하거나 끝날 수 없습니다.".into()) }
                if taken(said, Some(i)) { return Err("같은 이름의 시트가 있습니다.".into()) }
                list[i].1 = with_attr(&list[i].1, "name", &esc(said));
                other = Some(Other::Named(said.into()));
            }
            "drop" => {
                if !list.iter().any(|l| l.0 != Some(i) && matches!(of(&l.1, "state").as_deref(), None | Some("visible"))) { return Err("보이는 시트가 하나뿐이라 지울 수 없습니다.".into()) }
                self.free(i, &main, of(&list[i].1, "sheetId").as_deref().unwrap_or(""))?;
                let near = |n: Option<usize>| n.and_then(|n| self.sheets.get(n)).map(|s| s.name.clone());
                other = Some(Other::Gone(near(i.checked_sub(1)), near(Some(i + 1))));
                list.remove(i);
            }
            "move" => { let l = list.remove(i); list.insert(to.min(list.len()), l); }
            _ => return Err("할 수 없는 일입니다.".into()),
        }
        let place = |k: usize| list.iter().position(|l| l.0 == Some(k));
        let open = tag(&wb, a).ok_or(ODD)?.end;
        let body = [&wb[a..open], &list.iter().map(|l| l.1.as_str()).collect::<String>(), "</sheets>"].concat();
        wb.replace_range(a..b, &body);
        // 시트를 번호로 가리키는 것들
        wb = each(&wb, "definedName", &mut |el| reattr(el, "localSheetId", &|n| place(n.parse().ok()?).map(|n| n.to_string())));
        wb = each(&wb, "workbookView", &mut |el| {
            let at = of(el, "activeTab").and_then(|n| n.parse().ok()).unwrap_or(0);
            let seen = |k: &usize| matches!(of(&list[*k].1, "state").as_deref(), None | Some("visible"));
            let at = place(at).or_else(|| (at.min(list.len())..list.len()).find(seen).or_else(|| (0..at.min(list.len())).rev().find(seen))).unwrap_or(0);
            let el = with_attr(el, "activeTab", &at.to_string());
            reattr(&el, "firstSheet", &|n| Some(n.parse().ok().and_then(place).unwrap_or(0).to_string()))
        });
        let path = self.sheets[i].path.clone();
        self.whole(i, [0; 4], |b| {
            let (mut hot, mut all) = (vec![], false);
            if let Some(o) = other {
                let gone = matches!(o, Other::Gone(..));
                let mv = Move::sheet(o);
                b.survey()?;
                b.elsewhere(gone.then_some(i), &old, &mv, &mut new, &mut hot)?;
                wb = each(&wb, "definedName", &mut |el| {
                    let (t, to) = (tag(el, 0)?, el.rfind("</")?);
                    let f = refs(&plain(&el[t.end..to]), false, &old, &mv);
                    all |= gone && f.is_some();
                    Some(f.map_or(el.into(), |f| [&el[..t.end], &esc(&f), &el[to..]].concat()))
                });
                if gone {
                    let l = b.owned(&path);
                    let here = |p: &str| l.iter().any(|g| { let p = plain(p).replace("%20", " "); let p = p.trim_start_matches("/"); g.eq_ignore_ascii_case(p) || rels_path(g).eq_ignore_ascii_case(p) });
                    let types = b.pkg.text("[Content_Types].xml").ok_or(ODD)?;
                    new.push(("[Content_Types].xml".into(), without(types, "Override", &|t| attr(t, "PartName").is_some_and(here))));
                    let (rels, ids) = (b.pkg.text(&rels_path(&main)).ok_or(ODD)?, b.pkg.rels(&main));
                    new.push((rels_path(&main), without(rels, "Relationship", &|t| attr(t, "Id").and_then(|n| ids.get(n)).is_some_and(|r| r.target == path))));
                    for p in &l { new.extend([(p.clone(), String::new()), (rels_path(p), String::new())]) }
                    // 이 시트에서만 쓰던 이름은 함께 사라진다.
                    all |= b.names.keys().any(|k| k.0 == Some(i));
                }
            }
            wb = recount(&wb, "definedNames");
            new.push((main, wb));
            for (p, t) in new {
                if b.pkg.text(&p).unwrap_or_default() != t || t.is_empty() && b.pkg.read(&p).is_some() { b.pkg.parts.insert(p, t); }
            }
            b.edit.model = None;
            b.relist()?;
            if !all && hot.is_empty() { return Ok(()) }
            // 뒤의 시트는 번호가 하나씩 당겨졌다.
            for h in &mut hot { h.0 -= (h.0 > i) as usize }
            b.wake(now)?;
            let all = all.then(|| b.edit.model.as_ref().expect("방금 읽었다").all());
            b.settle(&all.unwrap_or(hot))
        })
    }

    /// 지우면 다른 곳이 망가지는 시트인지 본다.
    fn free(&self, i: usize, main: &str, id: &str) -> Res<()> {
        let (rels, own) = (self.pkg.rels(main), self.pkg.rels(&self.sheets[i].path));
        if rels.values().any(|r| r.kind == "vbaProject") { return Err("매크로가 든 파일의 시트는 지울 수 없습니다.".into()) }
        let cut = rels.values().filter(|r| r.kind.ends_with("licerCache") || r.kind.ends_with("imelineCache")).filter_map(|r| self.pkg.text(&r.target)).any(|t| t.contains(&format!("tabId=\"{id}\"")));
        if cut || own.values().any(|r| r.kind == "slicer" || r.kind == "timeline") { return Err("슬라이서와 이어진 시트는 지울 수 없습니다.".into()) }
        // 표가 사라지면 표 이름을 쓰는 수식이 든 파일을 Excel이 열지 못한다.
        for r in own.values().filter(|r| r.kind == "table") {
            let Some(name) = self.pkg.xml(&r.target).and_then(|t| t.a("displayName").or(t.a("name")).map(str::to_lowercase)) else { continue };
            let word = |c: char| c.is_alphanumeric() || "_.\\".contains(c);
            let uses = |f: &str| { let f = f.to_lowercase(); f.match_indices(&name).any(|(i, _)| !f[..i].ends_with(word) && !f[i + name.len()..].starts_with(word)) };
            let has = |t: &str| t.to_lowercase().contains(&name) && ["f", "formula", "formula1", "formula2", "definedName", "calculatedColumnFormula"].iter().flat_map(|n| named(t, n)).any(|n| {
                let mut hit = false;
                each(t, &n, &mut |el| { hit |= tag(el, 0).is_some_and(|g| !g.empty && uses(&plain(&el[g.end..el.rfind("</").unwrap_or(el.len())]))); None });
                hit
            });
            let parts = self.sheets.iter().enumerate().filter(|s| s.0 != i).map(|s| s.1.path.as_str()).chain([main]);
            if parts.filter_map(|p| self.pkg.text(p)).any(|t| has(&t)) { return Err(format!("다른 곳의 수식이 이 시트의 표({name})를 쓰고 있어 지울 수 없습니다.")) }
        }
        Ok(())
    }

    /// 이 파트와, 이 파트를 지우면 아무도 쓰지 않게 되는 파트들
    fn owned(&self, path: &str) -> Vec<String> {
        let all = self.pkg.list();
        let uses: Vec<(String, Vec<String>)> = all.iter().filter_map(|p| {
            let from = p.strip_suffix(".rels")?.replacen("_rels/", "", 1);
            let to = self.pkg.rels(&from).into_values().filter(|r| !r.external).map(|r| r.target).collect();
            Some((from, to))
        }).collect();
        let mut gone = vec![path.to_string()];
        let mut k = 0;
        while k < gone.len() {
            let to = uses.iter().find(|u| u.0 == gone[k]).map_or(&[][..], |u| &u.1);
            for t in to {
                if !gone.contains(t) && all.contains(t) && uses.iter().all(|u| gone.contains(&u.0) || !u.1.contains(t)) { gone.push(t.clone()) }
            }
            k += 1;
        }
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::read;
    use super::*;

    const RELS: &str = r#"<Relationships><Relationship Id="s1" Type="x/worksheet" Target="s.xml"/><Relationship Id="s2" Type="x/worksheet" Target="n.xml"/><Relationship Id="s3" Type="x/worksheet" Target="z.xml"/></Relationships>"#;
    const TYPES: &str = r#"<Types><Override PartName="/s.xml" ContentType="a"/><Override PartName="/n.xml" ContentType="a"/><Override PartName="/z.xml" ContentType="a"/><Override PartName="/c.xml" ContentType="b"/></Types>"#;

    /// 시트 셋: 가, 나 다, Q1
    fn three(first: &str) -> Book {
        let files = [
            ("_rels/.rels", r#"<R><Relationship Id="o" Type="x/officeDocument" Target="b.xml"/></R>"#.to_string()),
            ("[Content_Types].xml", TYPES.into()),
            ("_rels/b.xml.rels", RELS.into()),
            ("b.xml", r#"<workbook><bookViews><workbookView activeTab="1"/></bookViews><sheets><sheet name="가" sheetId="1" r:id="s1"/><sheet name="나 다" sheetId="4" r:id="s2"/><sheet name="Q1" sheetId="2" r:id="s3"/></sheets><definedNames><definedName name="Sum">'나 다'!$A$1:$A$2</definedName><definedName name="_xlnm.Print_Area" localSheetId="1">'나 다'!$A$1</definedName><definedName name="_xlnm.Print_Area" localSheetId="2">'Q1'!$A$1</definedName></definedNames></workbook>"#.into()),
            ("s.xml", format!("<worksheet><sheetData>{first}</sheetData></worksheet>")),
            ("n.xml", r#"<worksheet><sheetData><row r="1"><c r="A1"><v>3</v></c></row><row r="2"><c r="A2"><v>4</v></c></row></sheetData></worksheet>"#.into()),
            ("_rels/n.xml.rels", r#"<R><Relationship Id="c" Type="x/comments" Target="c.xml"/></R>"#.into()),
            ("c.xml", r#"<comments><authors><author>비밀</author></authors><commentList><comment ref="A1" authorId="0"><text><t>메모</t></text></comment></commentList></comments>"#.into()),
            ("z.xml", r#"<worksheet><sheetData><row r="1"><c r="A1"><v>7</v></c></row></sheetData></worksheet>"#.into()),
        ];
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (path, text) in files {
            z.start_file(path, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, text.as_bytes()).unwrap();
        }
        Book::open(Package::open(1, z.finish().unwrap().into_inner()).unwrap()).unwrap().0
    }
    fn names(b: &Book) -> Vec<String> { b.sheets.iter().map(|s| s.name.clone()).collect() }
    fn tab(b: &mut Book, i: usize, ask: Value) -> Res<Value> { b.edit(&json!({ "sheet": i, "now": 1.0, "tab": ask })) }
    fn f(b: &Book, k: &str) -> (String, String) { let c = read(b).1[k].clone(); (c[2].as_str().unwrap_or("").into(), c[5].as_str().unwrap_or("").into()) }
    fn again(b: &Book) -> Book { Book::open(Package::open(1, b.bytes().unwrap()).unwrap()).unwrap().0 }

    #[test]
    fn sheets_are_renamed_with_everything_that_points_at_them() {
        let mut b = three(r#"<row r="1"><c r="A1"><f>'나 다'!A1+Q1!A1+SUM('나 다'!A1:'나 다'!A2)</f><v>17</v></c></row>"#);
        for (said, why) in [("가", "같은 이름"), ("a/b", "쓸 수 없고"), ("", "적어"), (&"가".repeat(32), "31자")] {
            assert!(tab(&mut b, 1, json!({ "do": "name", "name": said })).unwrap_err().contains(why));
        }
        let o = tab(&mut b, 1, json!({ "do": "name", "name": "R&D's" })).unwrap();
        assert_eq!((names(&b), o["book"]["sheets"][1].as_str()), (vec!["가".into(), "R&D's".into(), "Q1".into()], Some("R&D's")));
        assert_eq!(f(&b, "A1"), ("17".into(), "='R&D''s'!A1+Q1!A1+SUM('R&D''s'!A1:'R&D''s'!A2)".into()));
        // 칸 이름처럼 보이는 이름은 따옴표로 감싼다.
        tab(&mut b, 1, json!({ "do": "name", "name": "합계" })).unwrap();
        tab(&mut b, 2, json!({ "do": "name", "name": "Q2" })).unwrap();
        assert_eq!(f(&b, "A1").1, "=합계!A1+'Q2'!A1+SUM(합계!A1:합계!A2)");
        let c = again(&b);
        assert_eq!((names(&c), c.names[&(None, "sum".into())].as_str(), f(&c, "A1").0), (vec!["가".into(), "합계".into(), "Q2".into()], "합계!$A$1:$A$2", "17".into()));
        for _ in 0..3 { b.turn(false).unwrap(); }
        assert_eq!((names(&b), b.dirty(), f(&b, "A1").1), (vec!["가".into(), "나 다".into(), "Q1".into()], false, "='나 다'!A1+Q1!A1+SUM('나 다'!A1:'나 다'!A2)".into()));
    }

    #[test]
    fn a_removed_sheet_leaves_nothing_behind() {
        let mut b = three(r#"<row r="1"><c r="A1"><f>'나 다'!A1:'나 다'!A2</f><v>3</v></c><c r="B1"><f>Q1!A1+1</f><v>8</v></c><c r="C1"><f>IFERROR(SUM('나 다'!A1:A2),5)</f><v>7</v></c><c r="D1"><f>C1*2</f><v>14</v></c></row>"#);
        tab(&mut b, 1, json!({ "do": "drop" })).unwrap();
        assert_eq!((names(&b), f(&b, "C1"), f(&b, "D1").0, f(&b, "B1").0), (vec!["가".into(), "Q1".into()], ("5".into(), "=IFERROR(SUM(#REF!),5)".into()), "10".into(), "8".into()));
        assert_eq!(f(&b, "A1").1, "=#REF!:#REF!");
        let c = again(&b);
        assert_eq!(names(&c), ["가", "Q1"]);
        let l = c.pkg.list();
        assert!(!["n.xml", "c.xml", "_rels/n.xml.rels"].iter().any(|p| l.contains(&p.to_string())), "{l:?}");
        let (t, w) = (c.pkg.text("[Content_Types].xml").unwrap(), c.pkg.text("b.xml").unwrap());
        assert!(!t.contains("n.xml") && !t.contains("c.xml") && t.contains("z.xml"));
        assert!(w.contains(r#"localSheetId="1">'Q1'!$A$1"#) && w.matches("Print_Area").count() == 1 && w.contains(r#"activeTab="1""#), "{w}");
        // 되돌리면 메모까지 돌아온다.
        b.turn(false).unwrap();
        assert_eq!((names(&b).len(), f(&b, "D1").0, again(&b).pkg.list().len()), (3, "14".into(), 9));
        b.turn(true).unwrap();
        tab(&mut b, 1, json!({ "do": "drop" })).unwrap();
        assert!(tab(&mut b, 0, json!({ "do": "drop" })).unwrap_err().contains("하나뿐"));
    }

    #[test]
    fn sheets_are_added_and_moved() {
        let mut b = three("");
        let o = tab(&mut b, 0, json!({ "do": "add", "to": 1 })).unwrap();
        assert_eq!((names(&b), o["book"]["keys"][1].as_str()), (vec!["가".into(), "Sheet1".into(), "나 다".into(), "Q1".into()], Some("sheet1.xml")));
        // 차례가 바뀐 뒤에도 `key`는 같은 시트를 가리킨다.
        b.edit(&json!({ "sheet": 3, "key": "sheet1.xml", "now": 1.0, "cells": [[1, 1, "=Q1!A1*2"]] })).unwrap();
        tab(&mut b, 1, json!({ "do": "move", "to": 3 })).unwrap();
        tab(&mut b, 0, json!({ "do": "add", "to": 9 })).unwrap();
        let c = again(&b);
        assert_eq!(names(&c), ["가", "나 다", "Q1", "Sheet1", "Sheet2"]);
        assert!(c.sheet(3).unwrap().contains("\"14\""));
        let w = c.pkg.text("b.xml").unwrap();
        assert!(w.contains(r#"activeTab="1""#) && w.contains(r#"localSheetId="2">'Q1'"#) && w.contains(r#"sheetId="6""#), "{w}");
        assert!(b.edit(&json!({ "sheet": 0, "key": "no.xml", "now": 1.0, "clear": [0, 0, 0, 0] })).unwrap_err().contains("지워졌"));
        for _ in 0..4 { b.turn(false).unwrap(); }
        assert_eq!((names(&b).len(), b.dirty()), (3, false));
    }

    #[test]
    fn rows_are_sorted_with_their_formulas_notes_and_styles() {
        let s = r#"<row r="1"><c r="A1" t="str"><v>값</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><f t="shared" ref="B2:B4" si="0">A2*2</f><v>6</v></c><c r="D2"><v>1</v></c></row><row r="3"><c r="A3" t="inlineStr"><is><r><rPr><b/></rPr><t>굵</t></r><r><t>게</t></r></is></c><c r="B3"><f>LEN(A3)</f><v>2</v></c></row><row r="4"><c r="B4"><f t="shared" si="0"/><v>0</v></c></row><row r="5"><c r="A5"><v>1</v></c></row><row r="7"><c r="A7"><f>B2</f><v>6</v></c></row>"#;
        let mut b = three(s);
        // 1(5행), 3(2행), 굵게(3행), 빈칸(4행)의 차례로
        b.edit(&json!({ "sheet": 0, "now": 1.0, "sort": { "at": [1, 0, 4, 1], "rows": [4, 1, 2, 3] } })).unwrap();
        assert_eq!([f(&b, "A2").0, f(&b, "A3").0, f(&b, "A4").0], ["1", "3", "굵게"]);
        assert_eq!([f(&b, "B3"), f(&b, "B4"), f(&b, "B5"), f(&b, "A7")], [("6", "=A3*2"), ("2", "=LEN(A4)"), ("0", "=A5*2"), ("", "=B2")].map(|p| (p.0.to_string(), p.1.to_string())).map(|p| if p.1 == "=B2" { ("0".into(), p.1) } else { p }));
        let t = b.pkg.text("s.xml").unwrap();
        // 글자마다 다른 서식은 그대로 옮겨 가고, 표 밖의 칸은 제자리에 있다.
        assert!(t.contains(r#"<c r="A4" t="inlineStr"><is><r><rPr><b/></rPr>"#) && t.contains(r#"<c r="D2"><v>1</v></c>"#) && !t.contains("shared"), "{t}");
        assert!(!read(&b).1.contains_key("B2"));
        b.turn(false).unwrap();
        assert_eq!((b.pkg.text("s.xml").unwrap().contains("shared"), f(&b, "A7").0), (true, "6".into()));
        assert!(b.edit(&json!({ "sheet": 0, "now": 1.0, "sort": { "at": [1, 0, 4, 1], "rows": [4, 4] } })).is_err());
        // 메모는 제 칸을 따라간다.
        b.edit(&json!({ "sheet": 1, "now": 1.0, "sort": { "at": [0, 0, 1, 0], "rows": [1, 0] } })).unwrap();
        assert!(b.pkg.text("c.xml").unwrap().contains(r#"ref="A2""#));
        b.edit(&json!({ "sheet": 0, "now": 1.0, "at": [2, 0, 3, 0], "merge": true })).unwrap();
        assert!(b.edit(&json!({ "sheet": 0, "now": 1.0, "sort": { "at": [1, 0, 4, 1], "rows": [4, 1, 2, 3] } })).unwrap_err().contains("합친"));
    }
}
