//! 칸에 덧붙는 것: 메모, 드롭다운 목록, 조건부 서식, 그리고 차트

use super::lines::{each, notes, recount};
use super::look::{kids, minus, piece, range, set_piece};
use super::*;
use crate::parts::REL;

/// 드롭다운 목록이 걸린 자리와 그 목록의 수식
pub(in crate::xlsx) fn lists(x: &El) -> Vec<(Vec<[u32; 4]>, String)> {
    let new = x.c("extLst").into_iter().flat_map(|e| e.cs("ext")).filter_map(|e| e.c("dataValidations"));
    x.c("dataValidations").into_iter().chain(new).flat_map(|l| l.cs("dataValidation")).filter(|d| d.a("type") == Some("list") && !is_true(d.a("showDropDown"))).filter_map(|d| {
        let at = d.a("sqref").or(d.c("sqref").map(|s| s.text.as_str()))?.split_whitespace().filter_map(parse_range).collect();
        let f = d.c("formula1")?;
        Some((at, unescape(&f.c("f").map_or(f.text.as_str(), |f| &f.text)).trim().to_string()))
    }).collect()
}

/// 규칙이 걸린 자리에서 `cut`을 뺀다. 남는 자리가 없으면 None. 첫 칸이 바뀌면 그 칸을 기준으로 적힌 수식도 옮긴다.
fn off(el: &str, cut: &[[u32; 4]]) -> Option<String> {
    let t = tag(el, 0)?;
    let own = attr(t.attrs, "sqref").map(str::to_string);
    let inner = || { let a = el.find("<xm:sqref")?; let t = tag(el, a)?; Some(el[t.end..].split('<').next()?.to_string()) };
    let Some(was) = own.clone().or_else(inner) else { return Some(el.into()) };
    let old: Vec<[u32; 4]> = was.split_whitespace().filter_map(parse_range).collect();
    let new = cut.iter().fold(old.clone(), |l, c| l.into_iter().flat_map(|g| minus(g, *c)).collect());
    if new == old { return Some(el.into()) }
    let (a, b) = (old.first()?, new.first()?);
    let sq = new.iter().map(|g| range(*g)).collect::<Vec<_>>().join(" ");
    let mut o = if own.is_some() { [&with_attr(&el[..t.end], "sqref", &sq), &el[t.end..]].concat() } else { each(el, "xm:sqref", &mut |_| Some(format!("<xm:sqref>{sq}</xm:sqref>"))) };
    let (dr, dc) = (b[0] as i64 - a[0] as i64, b[1] as i64 - a[1] as i64);
    if (dr, dc) != (0, 0) {
        for n in ["formula", "formula1", "formula2", "xm:f"] {
            o = each(&o, n, &mut |f| {
                let (a, b) = (tag(f, 0)?.end, f.rfind("</").unwrap_or(f.len()));
                Some(if b <= a || f[a..b].contains('<') { f.into() } else { [&f[..a], &esc(&shift(&plain(&f[a..b]), dr, dc)), &f[b..]].concat() })
            });
        }
    }
    Some(o)
}
/// 시트에서 `names`의 규칙들을 `cut`에서 뺀다.
fn cleared(text: &str, names: [&str; 2], cut: &[[u32; 4]]) -> String {
    let mut t = names.iter().fold(text.to_string(), |t, n| each(&t, n, &mut |el| off(el, cut)));
    for n in ["dataValidations", "x14:dataValidations", "x14:conditionalFormattings", "ext", "extLst"] { if t.contains(&format!("<{n}")) { t = recount(&t, n) } }
    t
}
fn areas(ask: &Value) -> Res<Vec<[u32; 4]>> {
    let l = ask["areas"].as_array().ok_or(ODD)?.iter().map(area).collect::<Res<Vec<_>>>()?;
    if l.is_empty() { Err(ODD.into()) } else { Ok(l) }
}
fn sqref(l: &[[u32; 4]]) -> String { l.iter().map(|g| range(*g)).collect::<Vec<_>>().join(" ") }

/// 차트의 종류
const PLAIN: [&str; 8] = ["col", "stack", "bar", "line", "area", "pie", "doughnut", "scatter"];

impl Book {
    /// 칸의 메모를 적거나(`text`) 지운다(null). 답글이 이어지는 메모는 지울 수만 있다.
    pub(super) fn remark(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let k = (ask["at"][0].as_u64().ok_or(ODD)? as u32, ask["at"][1].as_u64().ok_or(ODD)? as u32);
        if k.0 >= MAX_ROW || k.1 >= MAX_COL { return Err(ODD.into()) }
        let sheet = self.text(i)?;
        self.guarded(&sheet, "objects")?;
        let said = ask["text"].as_str().map(|t| t.replace('\r', "")).filter(|t| !t.trim().is_empty());
        if said.as_ref().is_some_and(|t| t.chars().count() > 30_000) { return Err("메모가 너무 깁니다.".into()) }
        if said.is_some() && sheet.contains("purl.oclc.org/ooxml/spreadsheetml") { return Err("엄격한 형식(Strict)의 파일에는 메모를 넣을 수 없습니다. Excel에서 보통 통합 문서로 저장해 주세요.".into()) }
        let (own, me) = (self.sheets[i].path.clone(), name(k.0, k.1));
        let rels = self.pkg.rels(&own);
        let here = |el: &str| tag(el, 0).and_then(|t| parse_ref(attr(t.attrs, "ref")?)).is_some_and(|(r, c)| (r - 1, c) == k);
        let threads: Vec<String> = rels.values().filter(|r| r.kind == "threadedComment").map(|r| r.target.clone()).collect();
        let talk = |b: &Book| threads.iter().any(|p| { let mut hit = false; each(&b.pkg.text(p).unwrap_or_default(), "threadedComment", &mut |el| { hit |= here(el); None }); hit });
        if said.is_some() && talk(self) { return Err("답글을 달 수 있는 메모입니다. 고치는 것은 Excel에서 해 주세요. 지우기는 여기서도 됩니다.".into()) }
        self.whole(i, [k.0, k.1, k.0, k.1], |b| {
            for p in &threads {
                let t = b.pkg.text(p).ok_or(ODD)?;
                b.pkg.parts.insert(p.clone(), each(&t, "threadedComment", &mut |el| (!here(el)).then(|| el.into())));
            }
            let mut sheet = sheet;
            let path = match (rel_of(&rels, "comments"), &said) {
                (Some(p), _) => p.to_string(),
                (None, None) => return Ok(()),
                (None, Some(_)) => {
                    let p = b.pkg.fresh("xl/comments", "xml");
                    b.pkg.born(&p, "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<comments xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><authors><author></author></authors><commentList></commentList></comments>".into(), "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml")?;
                    b.pkg.link(&own, &p, &format!("{REL}/comments"), false)?;
                    p
                }
            };
            let text = b.pkg.text(&path).ok_or(ODD)?;
            let (mut had, pre) = (false, if text.contains("<x:commentList") { "x:" } else { "" });
            let words = said.as_ref().map(|t| format!("<{pre}text><{pre}r><{pre}rPr><{pre}sz val=\"9\"/><{pre}rFont val=\"맑은 고딕\"/></{pre}rPr><{pre}t xml:space=\"preserve\">{}</{pre}t></{pre}r></{pre}text>", quote(t)));
            let mut text = each(&text, &format!("{pre}comment"), &mut |el| {
                if !here(el) { return Some(el.into()) }
                had = true;
                let w = words.as_ref()?;
                Some(each(el, &format!("{pre}text"), &mut |_| Some(w.clone())))
            });
            if let (Some(w), false) = (&words, had) {
                let list = format!("{pre}commentList");
                let new = format!("<{pre}comment ref=\"{me}\" authorId=\"0\">{w}</{pre}comment>");
                text = each(&text, &list, &mut |el| { let t = tag(el, 0)?; Some(if t.empty { format!("<{list}>{new}</{list}>") } else { [&el[..el.len() - list.len() - 3], &new, &el[el.len() - list.len() - 3..]].concat() }) });
            }
            b.pkg.parts.insert(path, text);
            // 메모 상자는 옛 형식의 그림으로 따로 적는다. 없으면 Excel이 메모를 보이지 않는다.
            let id = piece(&sheet, "legacyDrawing").and_then(|(a, _)| attr(tag(&sheet, a)?.attrs, "r:id").map(str::to_string));
            let art = match (id.and_then(|id| rels.get(&id).map(|r| r.target.clone())), &said) {
                (Some(p), _) => p,
                (None, None) => return Ok(()),
                (None, Some(_)) => {
                    let p = b.pkg.fresh("xl/drawings/vmlDrawing", "vml");
                    b.pkg.typed("vml", "application/vnd.openxmlformats-officedocument.vmlDrawing")?;
                    b.pkg.parts.insert(p.clone(), format!("<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{}\"/></o:shapelayout><v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype></xml>", i + 1));
                    let id = b.pkg.link(&own, &p, &format!("{REL}/vmlDrawing"), false)?;
                    set_piece(&mut sheet, "legacyDrawing", &format!("<legacyDrawing xmlns:r=\"{REL}\" r:id=\"{id}\"/>"))?;
                    b.pkg.parts.insert(own.clone(), sheet);
                    p
                }
            };
            let t = b.pkg.text(&art).ok_or(ODD)?;
            if said.is_none() {
                b.pkg.parts.insert(art, notes(&t, 0, &|p| (p != k).then_some(p), &|_, _| 0));
            } else if !had {
                let ids = t.match_indices("_x0000_s").filter_map(|(n, m)| t[n + m.len()..].split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok());
                let next = ids.max().unwrap_or((i + 1) * 1024) + 1;
                let lines = said.as_ref().map_or(1, |t| t.lines().map(|l| 1 + l.chars().count() / 18).sum::<usize>()).clamp(4, 20) as u32;
                let (c, r) = (k.1.min(MAX_COL - 4), k.0.saturating_sub(1));
                let new = format!("<v:shape id=\"_x0000_s{next}\" type=\"#_x0000_t202\" style=\"position:absolute;margin-left:60pt;margin-top:1.5pt;width:144pt;height:79pt;z-index:{next};visibility:hidden\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\"><v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/><v:textbox style=\"mso-direction-alt:auto\"><div style=\"text-align:left\"></div></v:textbox><x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}, 15, {r}, 2, {}, 15, {}, 4</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{}</x:Row><x:Column>{}</x:Column></x:ClientData></v:shape>", c + 1, c + 3, r + lines + 1, k.0, k.1);
                let end = t.rfind("</xml>").ok_or(ODD)?;
                b.pkg.parts.insert(art, [&t[..end], &new, &t[end..]].concat());
            }
            Ok(())
        })
    }

    /// 드롭다운 목록을 건다. `pick`: "가, 나, 다" 또는 "=A1:A9" 또는 null
    pub(super) fn listed_in(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let l = areas(ask)?;
        let mut text = self.text(i)?;
        self.guarded(&text, "formatCells")?;
        let src = match ask["pick"].as_str().map(str::trim) {
            None => None,
            Some(t) if t.starts_with('=') => {
                let f = self.edit.model.as_ref().ok_or(ODD)?.accept(&t[1..], (i, l[0][0], l[0][1]))?.0;
                Some(f)
            }
            Some(t) => {
                let all: Vec<&str> = t.split([',', '\n']).map(str::trim).filter(|w| !w.is_empty()).collect();
                if all.is_empty() { return Err("목록에 넣을 값을 쉼표로 나눠 적어 주세요.".into()) }
                let t = all.join(",");
                if t.encode_utf16().count() > 255 { return Err("직접 적는 목록은 255자까지입니다. 값을 칸에 적어 두고 =A1:A20처럼 자리를 적어 주세요.".into()) }
                Some(format!("\"{}\"", t.replace('"', "\"\"")))
            }
        };
        self.whole(i, l[0], |b| {
            text = cleared(&text, ["dataValidation", "x14:dataValidation"], &l);
            if let Some(f) = src {
                let new = format!("<dataValidation type=\"list\" allowBlank=\"1\" showInputMessage=\"1\" showErrorMessage=\"1\" sqref=\"{}\"><formula1>{}</formula1></dataValidation>", sqref(&l), esc(&f));
                let old = piece(&text, "dataValidations").map_or(String::new(), |(x, y)| kids(&text[x..y]).into_iter().map(|k| k.1).collect());
                set_piece(&mut text, "dataValidations", &recount(&format!("<dataValidations count=\"0\">{old}{new}</dataValidations>"), "dataValidations"))?;
            }
            b.pkg.parts.insert(b.sheets[i].path.clone(), text);
            Ok(())
        })
    }
    /// 칸에 걸린 목록의 값들. `ask`: { take: { pick: [행, 열], now } }
    pub fn choices(&mut self, ask: &Value) -> Res<Value> {
        let i = self.find(ask)?;
        let [r, c] = [0, 1].map(|k| ask["take"]["pick"][k].as_u64().unwrap_or(0) as u32);
        self.pkg.size.reset();
        self.wake(ask["take"]["now"].as_f64().unwrap_or(0.0))?;
        let text = self.text(i)?;
        let (a, b) = body(&text)?.ok_or(ODD)?;
        let x = parse_xml(&[&text[..a], &text[b..]].concat())?;
        let hit = |g: &[u32; 4]| (g[0]..=g[2]).contains(&r) && (g[1]..=g[3]).contains(&c);
        let Some((at, f)) = lists(&x).into_iter().find(|l| l.0.iter().any(hit)) else { return Ok(json!([])) };
        if let Some(t) = f.strip_prefix('"').and_then(|f| f.strip_suffix('"')) {
            return Ok(json!(t.replace("\"\"", "\"").split(',').map(str::trim).collect::<Vec<_>>()));
        }
        let m = self.edit.model.as_ref().ok_or(ODD)?;
        let l = m.list(&shift(&f, r as i64 - at[0][0] as i64, c as i64 - at[0][1] as i64), (i, r, c))?;
        Ok(json!(l.iter().filter(|v| **v != V::None).take(2000).map(|v| match v { V::N(n) => number(*n), v => v.text().map(|t| t.to_string()).unwrap_or_default() }).collect::<Vec<_>>()))
    }

    /// 조건부 서식을 더하거나(`rule`: { kind, a, b, look }) 모두 뺀다(null).
    pub(super) fn ruled(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let l = areas(ask)?;
        let mut text = self.text(i)?;
        self.guarded(&text, "formatCells")?;
        let r = &ask["rule"];
        let kind = r["kind"].as_str().unwrap_or("");
        // 비교할 값: 수나 날짜는 수로, 나머지는 글로 적는다.
        let arg = |k: &str| -> Res<String> {
            let t = r[k].as_str().unwrap_or("").trim();
            if t.is_empty() { return Err("비교할 값을 적어 주세요.".into()) }
            let n = calc::typed(t, ask["now"].as_f64().unwrap_or(0.0)).map(|(n, s)| if self.date1904 && s.is_some_and(|s| s.contains('d')) { n - 1462.0 } else { n });
            Ok(n.map_or_else(|| format!("\"{}\"", t.replace('"', "\"\"")), number))
        };
        let f = |t: &str| format!("<formula>{}</formula>", esc(t));
        let first = name(l[0][0], l[0][1]);
        let (kind, more, inner, dressed) = match kind {
            "" => ("", String::new(), String::new(), false),
            "gt" | "lt" | "eq" => ("cellIs", format!(" operator=\"{}\"", match kind { "gt" => "greaterThan", "lt" => "lessThan", _ => "equal" }), f(&arg("a")?), true),
            "in" => ("cellIs", " operator=\"between\"".into(), f(&arg("a")?) + &f(&arg("b")?), true),
            "has" => {
                let t = r["a"].as_str().unwrap_or("").trim();
                if t.is_empty() { return Err("찾을 글을 적어 주세요.".into()) }
                ("containsText", format!(" operator=\"containsText\" text=\"{}\"", esc(t)), f(&format!("NOT(ISERROR(SEARCH(\"{}\",{first})))", t.replace('"', "\"\""))), true)
            }
            "dup" => ("duplicateValues", String::new(), String::new(), true),
            "top" | "bottom" => ("top10", format!("{} rank=\"10\"", if kind == "top" { "" } else { " bottom=\"1\"" }), String::new(), true),
            "above" => ("aboveAverage", String::new(), String::new(), true),
            "below" => ("aboveAverage", " aboveAverage=\"0\"".into(), String::new(), true),
            "bar" => ("dataBar", String::new(), "<dataBar><cfvo type=\"min\"/><cfvo type=\"max\"/><color rgb=\"FF638EC6\"/></dataBar>".into(), false),
            "scale" => ("colorScale", String::new(), "<colorScale><cfvo type=\"min\"/><cfvo type=\"percentile\" val=\"50\"/><cfvo type=\"max\"/><color rgb=\"FFF8696B\"/><color rgb=\"FFFFEB84\"/><color rgb=\"FF63BE7B\"/></colorScale>".into(), false),
            _ => return Err("모르는 규칙입니다.".into()),
        };
        let (fill, ink) = match r["look"].as_str() { Some("green") => ("FFC6EFCE", "FF006100"), Some("yellow") => ("FFFFEB9C", "FF9C5700"), _ => ("FFFFC7CE", "FF9C0006") };
        self.whole(i, l[0], |b| {
            if kind.is_empty() {
                text = cleared(&text, ["conditionalFormatting", "x14:conditionalFormatting"], &l);
            } else {
                let id = if dressed { format!(" dxfId=\"{}\"", b.worn_if(&format!("<dxf><font><color rgb=\"{ink}\"/></font><fill><patternFill><bgColor rgb=\"{fill}\"/></patternFill></fill></dxf>"))?) } else { String::new() };
                // 새 규칙이 맨 위다. 나머지는 한 자리씩 밀린다.
                for n in ["cfRule", "x14:cfRule"] { text = each(&text, n, &mut |el| lines::reattr(el, "priority", &|p| Some(p.parse::<u64>().map_or(p.into(), |p| (p + 1).to_string())))) }
                let new = format!("<conditionalFormatting sqref=\"{}\"><cfRule type=\"{kind}\"{id} priority=\"1\"{more}{}</conditionalFormatting>", sqref(&l), if inner.is_empty() { "/>".into() } else { format!(">{inner}</cfRule>") });
                match piece(&text, "conditionalFormatting") { Some((x, _)) => text.insert_str(x, &new), None => set_piece(&mut text, "conditionalFormatting", &new)? }
            }
            b.pkg.parts.insert(b.sheets[i].path.clone(), text);
            Ok(())
        })
    }
    /// 조건에 맞을 때 입힐 서식의 번호. 없으면 만든다.
    fn worn_if(&mut self, dxf: &str) -> Res<usize> {
        let (path, mut text) = self.style_part().ok_or("서식을 적는 파일이 없어 조건부 서식을 넣을 수 없습니다.")?;
        let root = text.find("<styleSheet").ok_or(ODD)?;
        let top: Vec<(String, usize, usize)> = kids(&text[root..]).into_iter().map(|k| { let a = k.1.as_ptr() as usize - text.as_ptr() as usize; (k.0.to_string(), a, a + k.1.len()) }).collect();
        let n = if let Some((_, a, z)) = top.iter().find(|k| k.0 == "dxfs") {
            let all: Vec<String> = kids(&text[*a..*z]).into_iter().map(|k| k.1.to_string()).collect();
            if let Some(n) = all.iter().position(|x| x == dxf) { return Ok(n) }
            let open = tag(&text, *a).ok_or(ODD)?;
            let head = with_attr(&text[*a..open.end], "count", &(all.len() + 1).to_string());
            let head = if open.empty { format!("{}>", head[..head.len() - 2].trim_end()) } else { head };
            text.replace_range(*a..*z, &format!("{head}{}{dxf}</dxfs>", all.concat()));
            all.len()
        } else {
            let at = top.iter().find(|k| ["tableStyles", "colors", "extLst"].contains(&k.0.as_str())).map(|k| k.1).or_else(|| text.rfind("</styleSheet>")).ok_or(ODD)?;
            text.insert_str(at, &format!("<dxfs count=\"1\">{dxf}</dxfs>"));
            0
        };
        self.set_styles(path, text).ok_or(ODD)?;
        Ok(n)
    }

    /// 자리의 자료로 차트의 XML을 만든다. 값은 적지 않아도 여는 쪽이 칸에서 읽는다.
    pub(super) fn chart_of(&self, i: usize, ask: &Value) -> Res<String> {
        let m = self.edit.model.as_ref().ok_or(ODD)?;
        let kind = ask["kind"].as_str().filter(|k| PLAIN.contains(k)).ok_or("모르는 차트입니다.")?;
        let a = area(&ask["at"])?;
        let get = |r, c| m.get((i, r, c));
        // 자료가 있는 데까지만 본다.
        let text = self.text(i)?;
        let has: Vec<Pos> = self.within(&text, &a)?.into_iter().filter(|k| *get(k.0, k.1) != V::None).collect();
        let [mut r0, c0, r1, c1] = has.iter().map(|k| [k.0, k.1, k.0, k.1]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).ok_or("차트로 만들 자료가 든 칸을 먼저 골라 주세요.")?;
        // 표 위의 제목은 자료가 아니다.
        let filled = |r| has.iter().filter(|k| k.0 == r).count();
        while c1 > c0 && r1 > r0 + 1 && *get(r0, c0) != V::None && filled(r0) == 1 && matches!(get(r0, c0), V::T(_)) { r0 += 1 }
        let is_n = |r, c| matches!(get(r, c), V::N(_));
        let mut days = BTreeSet::new();
        for row in rows(&text, body(&text)?.ok_or(ODD)?) {
            let row = row?;
            if !(r0..=r1).contains(&row.n) { continue }
            for c in cells(&text, row.body) { let (c, x, y) = c?; if self.styles.codes.get(style_of(&text[x..y]) as usize).is_some_and(|k| k.day) { days.insert((row.n, c)); } }
        }
        let word = |r, c| !is_n(r, c) || days.contains(&(r, c));
        let blank = *get(r0, c0) == V::None;
        let scatter = kind == "scatter";
        // 첫 행과 첫 열이 이름인지
        let head = r1 > r0 && (blank && c1 > c0 || (c0..=c1).any(|c| matches!(get(r0, c), V::T(_))) && (c0 + 1..=c1).all(|c| word(r0, c)));
        let side = c1 > c0 && !scatter && (blank && r1 > r0 || (r0 + head as u32..=r1).any(|r| word(r, c0) && *get(r, c0) != V::None));
        let (top, left) = (r0 + head as u32, c0 + side as u32);
        // 계열은 많은 쪽을 따라 늘어선다.
        let down = scatter || r1 - top + 1 >= c1 - left + 1;
        let tab = format!("'{}'", self.sheets[i].name.replace('\'', "''"));
        let at = |g: [u32; 4]| { let one = |r: u32, c: u32| format!("${}${}", col_name(c), r + 1); esc(&if g[0] == g[2] && g[1] == g[3] { format!("{tab}!{}", one(g[0], g[1])) } else { format!("{tab}!{}:{}", one(g[0], g[1]), one(g[2], g[3])) }) };
        let num = |g| format!("<c:numRef><c:f>{}</c:f></c:numRef>", at(g));
        let any = |g: [u32; 4]| (g[0]..=g[2]).any(|r| (g[1]..=g[3]).any(|c| is_n(r, c)));
        let xs = [top, left, r1, left];
        let mut l: Vec<(Option<[u32; 4]>, [u32; 4])> = if down {
            (left + (scatter && c1 > left) as u32..=c1).map(|c| (head.then_some([r0, c, r0, c]), [top, c, r1, c])).collect()
        } else {
            (top..=r1).map(|r| (side.then_some([r, c0, r, c0]), [r, left, r, c1])).collect()
        };
        l.retain(|s| any(s.1));
        if l.is_empty() { return Err("고른 칸에 수가 없어 차트를 만들 수 없습니다.".into()) }
        l.truncate(if matches!(kind, "pie" | "doughnut") { 1 } else { 255 });
        let cat = if down { side.then_some([top, c0, r1, c0]) } else { head.then_some([r0, left, r0, c1]) };
        let cats = cat.map_or(String::new(), |g| if (g[0]..=g[2]).all(|r| (g[1]..=g[3]).all(|c| is_n(r, c))) { format!("<c:cat>{}</c:cat>", num(g)) } else { format!("<c:cat><c:strRef><c:f>{}</c:f></c:strRef></c:cat>", at(g)) });
        let round = matches!(kind, "pie" | "doughnut");
        let line = kind == "line";
        let sers: String = l.iter().enumerate().map(|(n, (name, v))| {
            let ink = format!("<a:solidFill><a:schemeClr val=\"accent{}\"/></a:solidFill>", n % 6 + 1);
            let tx = name.map_or(String::new(), |g| format!("<c:tx><c:strRef><c:f>{}</c:f></c:strRef></c:tx>", at(g)));
            let look = match kind {
                _ if round => String::new(),
                "line" => format!("<c:spPr><a:ln w=\"28575\" cap=\"rnd\">{ink}<a:round/></a:ln></c:spPr><c:marker><c:symbol val=\"none\"/></c:marker>"),
                "scatter" => format!("<c:spPr><a:ln w=\"19050\"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/><c:size val=\"6\"/><c:spPr>{ink}</c:spPr></c:marker>"),
                _ => format!("<c:spPr>{ink}</c:spPr>{}", if matches!(kind, "col" | "bar" | "stack") { "<c:invertIfNegative val=\"0\"/>" } else { "" }),
            };
            let labels = if round { "<c:dLbls><c:showLegendKey val=\"0\"/><c:showVal val=\"0\"/><c:showCatName val=\"0\"/><c:showSerName val=\"0\"/><c:showPercent val=\"1\"/><c:showBubbleSize val=\"0\"/><c:showLeaderLines val=\"1\"/></c:dLbls>" } else { "" };
            let data = if scatter { format!("{}<c:yVal>{}</c:yVal><c:smooth val=\"0\"/>", if c1 > left { format!("<c:xVal>{}</c:xVal>", num(xs)) } else { String::new() }, num(*v)) } else { format!("{cats}<c:val>{}</c:val>{}", num(*v), if line { "<c:smooth val=\"0\"/>" } else { "" }) };
            format!("<c:ser><c:idx val=\"{n}\"/><c:order val=\"{n}\"/>{tx}{look}{labels}{data}</c:ser>")
        }).collect();
        let ids = "<c:axId val=\"111111111\"/><c:axId val=\"222222222\"/>";
        let plot = match kind {
            "col" | "bar" | "stack" => format!("<c:barChart><c:barDir val=\"{}\"/><c:grouping val=\"{}\"/><c:varyColors val=\"0\"/>{sers}<c:gapWidth val=\"100\"/>{}{ids}</c:barChart>", if kind == "bar" { "bar" } else { "col" }, if kind == "stack" { "stacked" } else { "clustered" }, if kind == "stack" { "<c:overlap val=\"100\"/>" } else { "" }),
            "line" => format!("<c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{sers}<c:marker val=\"1\"/>{ids}</c:lineChart>"),
            "area" => format!("<c:areaChart><c:grouping val=\"stacked\"/><c:varyColors val=\"0\"/>{sers}{ids}</c:areaChart>"),
            "pie" => format!("<c:pieChart><c:varyColors val=\"1\"/>{sers}<c:firstSliceAng val=\"0\"/></c:pieChart>"),
            "doughnut" => format!("<c:doughnutChart><c:varyColors val=\"1\"/>{sers}<c:firstSliceAng val=\"0\"/><c:holeSize val=\"55\"/></c:doughnutChart>"),
            _ => format!("<c:scatterChart><c:scatterStyle val=\"lineMarker\"/><c:varyColors val=\"0\"/>{sers}{ids}</c:scatterChart>"),
        };
        let axis = |tag: &str, id: &str, other: &str, pos: &str, grid: bool, end: &str| format!("<c:{tag}><c:axId val=\"{id}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{pos}\"/>{}<c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:spPr><a:ln w=\"9525\">{}</a:ln></c:spPr><c:crossAx val=\"{other}\"/><c:crosses val=\"autoZero\"/>{end}</c:{tag}>",
            if grid { "<c:majorGridlines><c:spPr><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill></a:ln></c:spPr></c:majorGridlines>" } else { "" }, if grid && !scatter { "<a:noFill/>" } else { "<a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill>" });
        let (x, y) = if kind == "bar" { ("l", "b") } else { ("b", "l") };
        let axes = if round { String::new() } else {
            let mid = if scatter { "midCat" } else { "between" };
            let first = if scatter { axis("valAx", "111111111", "222222222", x, false, "<c:crossBetween val=\"midCat\"/>") } else { axis("catAx", "111111111", "222222222", x, false, "<c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/>") };
            first + &axis("valAx", "222222222", "111111111", y, true, &format!("<c:crossBetween val=\"{mid}\"/>"))
        };
        let one = l.len() == 1 && l[0].0.is_some();
        let legend = if l.len() > 1 || round { "<c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend>" } else { "" };
        Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{REL}\"><c:roundedCorners val=\"0\"/><c:chart>{}<c:autoTitleDeleted val=\"{}\"/><c:plotArea><c:layout/>{plot}{axes}</c:plotArea>{legend}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:spPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill></a:ln></c:spPr></c:chartSpace>",
            if one { "<c:title><c:overlay val=\"0\"/></c:title>" } else { "" }, !one as u8))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{book, read};
    use super::*;

    const TYPES: (&str, &str) = ("[Content_Types].xml", r#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#);
    const CELLS: &str = r#"<sheetData><row r="1"><c r="B1" t="str"><v>서울</v></c><c r="C1" t="str"><v>부산</v></c></row><row r="2"><c r="A2" t="str"><v>1월</v></c><c r="B2"><v>3</v></c><c r="C2"><v>5</v></c></row><row r="3"><c r="A3" t="str"><v>2월</v></c><c r="B3"><v>7</v></c><c r="C3"><v>1</v></c></row><row r="4"><c r="A4" t="str"><v>3월</v></c><c r="B4"><v>9</v></c><c r="C4"><v>2</v></c></row></sheetData>"#;
    fn go(b: &mut Book, k: &str, v: Value, at: Value) -> Res<Value> { b.edit(&json!({ "sheet": 0, "now": 1.0, "areas": at, k: v })) }
    fn xml(b: &Book) -> String { b.pkg.text("s.xml").unwrap() }

    #[test]
    fn notes_are_written_changed_and_erased() {
        let mut b = book(CELLS, &[TYPES]);
        let was = xml(&b);
        let said = |o: &Value| o["book"]["notes"].clone();
        let o = go(&mut b, "note", json!({ "at": [1, 1], "text": "첫 줄\n<둘째>" }), Value::Null).unwrap();
        assert_eq!(said(&o), json!([[0, 1, 1, [["", "", "첫 줄\n<둘째>"]]]]));
        go(&mut b, "note", json!({ "at": [2, 0], "text": "또" }), Value::Null).unwrap();
        let o = go(&mut b, "note", json!({ "at": [1, 1], "text": "고침" }), Value::Null).unwrap();
        assert_eq!(said(&o), json!([[0, 1, 1, [["", "", "고침"]]], [0, 2, 0, [["", "", "또"]]]]));
        let v = b.pkg.text("xl/drawings/vmlDrawing1.vml").unwrap();
        assert!(v.matches("<v:shape ").count() == 2 && v.contains("_x0000_s1025") && v.contains("_x0000_s1026") && v.contains("<x:Row>1</x:Row><x:Column>1</x:Column>"), "{v}");
        assert!(xml(&b).contains("<legacyDrawing ") && b.pkg.text("[Content_Types].xml").unwrap().contains("Extension=\"vml\""));
        let o = go(&mut b, "note", json!({ "at": [1, 1], "text": null }), Value::Null).unwrap();
        assert_eq!(said(&o), json!([[0, 2, 0, [["", "", "또"]]]]));
        assert_eq!(b.pkg.text("xl/drawings/vmlDrawing1.vml").unwrap().matches("<v:shape ").count(), 1);
        for _ in 0..4 { b.turn(false).unwrap(); }
        assert!(xml(&b) == was && !b.dirty());
    }

    #[test]
    fn threads_are_only_erased() {
        let mut b = book(CELLS, &[TYPES, ("_rels/s.xml.rels", r#"<R><Relationship Id="t" Type="x/threadedComment" Target="t.xml"/><Relationship Id="c" Type="x/comments" Target="c.xml"/></R>"#),
            ("t.xml", r#"<ThreadedComments><threadedComment ref="A2" id="1"><text>가</text></threadedComment></ThreadedComments>"#), ("c.xml", r#"<comments><authors><author>a</author></authors><commentList><comment ref="A2" authorId="0"><text><t>가</t></text></comment></commentList></comments>"#)]);
        assert!(go(&mut b, "note", json!({ "at": [1, 0], "text": "나" }), Value::Null).is_err());
        let o = go(&mut b, "note", json!({ "at": [1, 0], "text": null }), Value::Null).unwrap();
        assert_eq!(o["book"]["notes"], json!([]));
    }

    #[test]
    fn dropdowns_offer_their_values() {
        let mut b = book(&format!("{CELLS}<pageMargins/>"), &[TYPES]);
        let pick = |b: &mut Book, r: u32, c: u32| b.choices(&json!({ "sheet": 0, "take": { "pick": [r, c] } })).unwrap();
        go(&mut b, "pick", json!("예, 아니요 ,\"글\""), json!([[0, 4, 9, 4]])).unwrap();
        assert_eq!((pick(&mut b, 3, 4), pick(&mut b, 3, 3)), (json!(["예", "아니요", "\"글\""]), json!([])));
        // 가운데를 다른 목록으로 바꾸면 나머지는 그대로다.
        go(&mut b, "pick", json!("=$A$2:$A$4"), json!([[4, 4, 5, 4]])).unwrap();
        assert_eq!((pick(&mut b, 5, 4), pick(&mut b, 6, 4)), (json!(["1월", "2월", "3월"]), json!(["예", "아니요", "\"글\""])));
        assert!(xml(&b).contains(r#"<dataValidations count="2"><dataValidation type="list" allowBlank="1" showInputMessage="1" showErrorMessage="1" sqref="E1:E4 E7:E10">"#), "{}", xml(&b));
        assert_eq!(read(&b).0["picks"], json!([[0, 4, 3, 4], [6, 4, 9, 4], [4, 4, 5, 4]]));
        // 줄마다 다른 자리를 가리키는 목록은 위를 떼어 내도 뜻이 같다.
        go(&mut b, "pick", json!("=B2:C2"), json!([[1, 6, 3, 6]])).unwrap();
        go(&mut b, "pick", Value::Null, json!([[1, 6, 1, 6]])).unwrap();
        assert_eq!((pick(&mut b, 1, 6), pick(&mut b, 2, 6)), (json!([]), json!(["7", "1"])));
        go(&mut b, "pick", Value::Null, json!([[0, 0, 20, 20]])).unwrap();
        assert!(!xml(&b).contains("dataValidation"));
        assert!(go(&mut b, "pick", json!(" , "), json!([[0, 0, 0, 0]])).is_err());
    }

    #[test]
    fn conditions_dress_the_cells() {
        let mut b = book(CELLS, &[TYPES, ("st.xml", r#"<styleSheet><fonts count="1"><font/></fonts><cellXfs count="1"><xf/></cellXfs><cellStyles count="0"/><tableStyles count="0"/></styleSheet>"#)]);
        let css = |b: &Book, k: &str| read(b).1[k].to_string();
        let all = json!([[1, 1, 3, 2]]);
        go(&mut b, "rule", json!({ "kind": "gt", "a": "6" }), all.clone()).unwrap();
        assert!(css(&b, "B3").contains("#ffc7ce") && !css(&b, "B2").contains("#ffc7ce"), "{}", css(&b, "B3"));
        go(&mut b, "rule", json!({ "kind": "top", "look": "green" }), all.clone()).unwrap();
        go(&mut b, "rule", json!({ "kind": "has", "a": "2월" }), json!([[1, 0, 3, 0]])).unwrap();
        assert!(css(&b, "A3").contains("#ffc7ce") && css(&b, "B2").contains("#c6efce"));
        let t = xml(&b);
        assert!(t.contains(r#"priority="3" operator="greaterThan"><formula>6</formula>"#) && t.contains(r#"dxfId="1" priority="2" rank="10"/>"#) && t.contains("SEARCH(&quot;2월&quot;,A2)"), "{t}");
        assert_eq!(b.pkg.text("st.xml").unwrap().matches("<dxf>").count(), 2);
        // 위를 지우면 아래의 첫 칸을 기준으로 다시 적는다.
        go(&mut b, "rule", Value::Null, json!([[1, 0, 1, 9]])).unwrap();
        assert!(xml(&b).contains("SEARCH(&quot;2월&quot;,A3)") && xml(&b).contains("sqref=\"B3:C4\""), "{}", xml(&b));
        for k in ["bar", "scale", "dup", "above", "below", "bottom"] { go(&mut b, "rule", json!({ "kind": k }), all.clone()).unwrap(); }
        go(&mut b, "rule", json!({ "kind": "in", "a": "1", "b": "50%" }), all.clone()).unwrap();
        assert!(xml(&b).contains("<formula>1</formula><formula>0.5</formula>"));
        go(&mut b, "rule", Value::Null, json!([[0, 0, 9, 9]])).unwrap();
        assert!(!xml(&b).contains("conditionalFormatting"));
        assert!(go(&mut b, "rule", json!({ "kind": "gt", "a": "" }), all).is_err());
    }

    #[test]
    fn charts_follow_their_cells() {
        let mut b = book(CELLS, &[TYPES]);
        let was = xml(&b);
        let mut make = |kind: &str, at: Value| b.edit(&json!({ "sheet": 0, "now": 1.0, "fig": { "chart": { "kind": kind, "at": at }, "at": [5, 0, 1, 0], "size": [480, 288], "pos": [0, 0] } }));
        for k in PLAIN { make(k, json!([0, 0, 3, 2])).unwrap(); }
        assert!(make("col", json!([0, 1, 0, 2])).is_err() && make("col", json!([20, 1, 21, 2])).is_err());
        // 표 위에 제목이 있어도 자료만 고른다.
        let top = r#"<c r="B1" t="str"><v>서울</v></c><c r="C1" t="str"><v>부산</v></c>"#;
        let mut titled = book(&CELLS.replace(top, r#"<c r="A1" t="str"><v>제목</v></c>"#), &[TYPES]);
        titled.edit(&json!({ "sheet": 0, "now": 1.0, "fig": { "chart": { "kind": "col", "at": [0, 0, 3, 2] }, "at": [5, 0, 1, 0], "size": [480, 288], "pos": [0, 0] } })).unwrap();
        assert!(titled.pkg.text("xl/charts/chart1.xml").unwrap().contains("!$A$2:$A$4"));
        let x = b.pkg.text("xl/charts/chart1.xml").unwrap();
        assert!(x.contains("<c:tx><c:strRef><c:f>&#39;가&#39;!$B$1</c:f></c:strRef></c:tx>") && x.contains("<c:cat><c:strRef><c:f>&#39;가&#39;!$A$2:$A$4</c:f>") && x.contains("<c:val><c:numRef><c:f>&#39;가&#39;!$C$2:$C$4</c:f>") && x.contains("autoTitleDeleted val=\"1\""), "{x}");
        assert!(b.pkg.text("xl/charts/chart8.xml").unwrap().contains("<c:xVal>"));
        let figs = read(&b).0["drawings"].as_array().unwrap().clone();
        assert_eq!(figs.len(), 8);
        let svg = |b: &Book, i: usize| read(b).0["drawings"][i]["html"].as_str().unwrap().to_string();
        assert!(["서울", "부산", "1월", "3월"].iter().all(|w| svg(&b, 0).contains(w)), "{}", svg(&b, 0));
        // 칸을 고치면 차트도 바뀐다.
        let old = svg(&b, 0);
        b.edit(&json!({ "sheet": 0, "now": 1.0, "cells": [[1, 1, "90"]] })).unwrap();
        assert_ne!(svg(&b, 0), old);
        for _ in 0..9 { b.turn(false).unwrap(); }
        assert!(xml(&b) == was && !b.dirty());
        if let Ok(d) = std::env::var("CHARTS") { for (i, k) in PLAIN.iter().enumerate() { b.turn(true).unwrap(); std::fs::write(format!("{d}/{k}.xml"), b.pkg.text(&format!("xl/charts/chart{}.xml", i + 1)).unwrap()).unwrap(); } }
    }
}
