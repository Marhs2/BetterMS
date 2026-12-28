use super::*;
use std::io::Write;

const HEAD: &str = r##"<hh:head version="1.5"><hh:refList><hh:fontfaces itemCnt="1"><hh:fontface lang="HANGUL" fontCnt="1"><hh:font id="0" face="바탕"/></hh:fontface></hh:fontfaces><hh:borderFills itemCnt="1"><hh:borderFill id="1"/></hh:borderFills><hh:charProperties itemCnt="2"><hh:charPr id="0" height="1000" textColor="#000000" shadeColor="none"><hh:fontRef hangul="0"/></hh:charPr><hh:charPr id="1" height="1000" textColor="#000000" shadeColor="none"><hh:fontRef hangul="0"/><hh:bold/></hh:charPr></hh:charProperties><hh:paraProperties itemCnt="2"><hh:paraPr id="0"><hh:align horizontal="JUSTIFY" vertical="BASELINE"/><hp:switch><hp:case hp:required-namespace="http://www.hancom.co.kr/hwpml/2016/HwpUnitChar"><hh:margin><hc:left value="750"/></hh:margin></hp:case><hp:default><hh:margin><hc:left value="1500"/></hh:margin></hp:default></hp:switch></hh:paraPr><hh:paraPr id="1"/></hh:paraProperties><hh:styles itemCnt="2"><hh:style id="0" type="PARA" name="바탕글" paraPrIDRef="0" charPrIDRef="0" nextStyleIDRef="0"/><hh:style id="1" type="PARA" name="개요 1" paraPrIDRef="1" charPrIDRef="1" nextStyleIDRef="0"/></hh:styles></hh:refList></hh:head>"##;

fn hwpx(body: &str) -> Hwpx {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (n, t) in [("mimetype", "application/hwp+zip"), (HEADER, HEAD), ("Contents/section0.xml", &format!("<hs:sec>{body}</hs:sec>"))] {
        z.start_file(n, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
        z.write_all(t.as_bytes()).unwrap();
    }
    Hwpx::new(Package::open(1, z.finish().unwrap().into_inner()).unwrap())
}
fn body(w: &Hwpx) -> String {
    w.text(0).strip_prefix("<hs:sec>").unwrap().strip_suffix("</hs:sec>").unwrap().into()
}
/// 고친 결과를 보고, 되돌리면 처음과 같은지, 다시 하면 또 같은지, 저장한 것이 다시 열리는지 본다.
fn done(before: &str, asks: &[Value]) -> (Hwpx, Value) {
    let mut w = hwpx(before);
    let mut o = Value::Null;
    for a in asks { o = w.edit(a).unwrap_or_else(|e| panic!("{a}: {e}")); }
    let after = w.pkg.parts.clone();
    let p = Package::open(2, w.bytes().unwrap()).unwrap();
    super::super::open(&p, true).unwrap();
    for _ in asks { w.turn(false).unwrap(); }
    assert_eq!((w.pkg.parts["Contents/section0.xml"].as_str(), w.past.dirty()), (format!("<hs:sec>{before}</hs:sec>").as_str(), false));
    if let Some(h) = w.pkg.parts.get(HEADER) { assert_eq!(h, HEAD) }
    for _ in asks { w.turn(true).unwrap(); }
    assert_eq!(w.pkg.parts, after);
    w.count(0).unwrap();
    (w, o["at"].clone())
}
fn text(before: &str, at: Value, t: &str) -> (String, Value) {
    let (w, at) = done(before, &[json!({ "at": at, "text": t })]);
    (body(&w), at)
}
fn html(w: &Hwpx) -> String {
    super::super::open(&w.pkg.snap(), true).unwrap()["sections"][0]["html"].as_str().unwrap().into()
}

const P: &str = r#"<hp:p id="7" paraPrIDRef="0" styleIDRef="0" pageBreak="1"><hp:run charPrIDRef="1"><hp:t>가&amp;나</hp:t></hp:run><hp:run charPrIDRef="0"><hp:t>다</hp:t></hp:run></hp:p>"#;
/// 나뉘어 새로 생긴 문단의 여는 태그
const N: &str = r#"<hp:p id="0" paraPrIDRef="0" styleIDRef="0" pageBreak="0">"#;

#[test]
fn typing_goes_into_the_run_it_touches() {
    assert_eq!(text(P, json!([[0, 2], [0, 2]]), "<").0, P.replace("&amp;", "&amp;&lt;"));
    assert_eq!(text(P, json!([[0, 3], [0, 3]]), "x"), (P.replace("나", "나x"), json!([[0, 4], [0, 4]])));
    assert_eq!(text(P, json!([[0, 0], [0, 0]]), "x").0, P.replace("가", "x가"));
    // 고른 글을 바꾸면 고른 글의 서식을 따른다.
    assert_eq!(text(P, json!([[0, 3], [0, 4]]), "x").0, P.replace("다", "x"));
    assert_eq!(text(P, json!([[0, 0], [0, 4]]), "").0, r#"<hp:p id="7" paraPrIDRef="0" styleIDRef="0" pageBreak="1"><hp:run charPrIDRef="1"></hp:run></hp:p>"#);
    assert_eq!(text(P, json!([[0, 1], [0, 1]]), "\t\u{b}").0, P.replace("가", "가<hp:tab width=\"4000\" leader=\"0\" type=\"1\"/><hp:lineBreak/>"));
    let empty = r#"<hp:p><hp:run charPrIDRef="1"/></hp:p>"#;
    assert_eq!(text(empty, json!([[0, 0], [0, 0]]), "x").0, r#"<hp:p><hp:run charPrIDRef="1"><hp:t>x</hp:t></hp:run></hp:p>"#);
    let (w, _) = done(P, &[json!({ "at": [[0, 1], [0, 1]], "text": "x", "as": { "b": false, "mark": "yellow" } })]);
    assert!(body(&w).contains(r##"<hp:run charPrIDRef="1"><hp:t>가</hp:t></hp:run><hp:run charPrIDRef="0"><hp:t><hp:markpenBegin color="#FFFF00"/>x<hp:markpenEnd/></hp:t></hp:run><hp:run charPrIDRef="1"><hp:t>&amp;나"##), "{}", body(&w));
}

#[test]
fn paper_headers_and_page_numbers() {
    let first = r#"<hp:p><hp:run charPrIDRef="1"><hp:secPr><hp:visibility hideFirstHeader="0"/><hp:pagePr landscape="WIDELY" width="59528" height="84186"><hp:margin header="4252" footer="4252" gutter="0" left="8504" right="8504" top="5668" bottom="4252"/></hp:pagePr></hp:secPr><hp:ctrl><hp:colPr/></hp:ctrl><hp:t>가</hp:t></hp:run></hp:p>"#;
    let all = format!("{first}{P}");
    let at = json!([[1, 0], [1, 0]]);
    let (w, _) = done(&all, &[json!({ "at": at, "paper": { "wide": true, "mt": 100, "ml": 40 } })]);
    assert_eq!(body(&w), all.replace("WIDELY", "NARROWLY").replace("left=\"8504\"", "left=\"3000\"").replace("top=\"5668\"", "top=\"7500\""));
    let (w, _) = done(&all, &[json!({ "at": at, "paper": { "wide": true } }), json!({ "at": at, "paper": { "size": [528, 1009.6] } }), json!({ "at": at, "first": true })]);
    assert!(body(&w).contains(r#"landscape="NARROWLY" width="39600" height="75720""#) && body(&w).contains("hideFirstHeader=\"1\" hideFirstFooter=\"1\""));
    assert!(hwpx(&all).edit(&json!({ "at": at, "paper": { "ml": 700, "mr": 700 } })).is_err());

    // 머리말을 만들어 그 안에 쓰고 꾸민다. 뒤의 문단은 번호가 밀린다.
    let mut w = hwpx(&all);
    let top = w.edit(&json!({ "at": at, "band": { "kind": "default" } })).unwrap()["at"].clone();
    assert_eq!(top, json!([[1, 0], [1, 0]]));
    let o = w.edit(&json!({ "at": top, "text": "회사\n이름" })).unwrap();
    w.edit(&json!({ "at": [top[0], o["at"][0]], "look": { "b": true } })).unwrap();
    w.edit(&json!({ "at": o["at"], "field": "PAGE" })).unwrap();
    let t = body(&w);
    let head = &t[t.find("<hp:header").unwrap()..t.find("</hp:header>").unwrap()];
    assert!(head.contains("회사") && head.contains("이름</hp:t><hp:ctrl>") && head.contains("numType=\"PAGE\"") && t.ends_with(P), "{t}");
    assert!(!head.contains("<hp:run charPrIDRef=\"0\"><hp:t>회사"), "{head}");
    let shown = |w: &Hwpx| super::super::open(&w.pkg.snap(), true).unwrap()["sections"][0]["hf"].clone();
    let top_html = shown(&w)["header-default"].as_str().unwrap().to_string();
    assert!(top_html.contains("data-o=\"1,0\"") && top_html.contains("data-o=\"2,"), "{top_html}");
    assert_eq!(w.edit(&json!({ "at": at, "band": { "kind": "default" } })).unwrap()["at"], top);
    w.edit(&json!({ "at": at, "number": "bottom-center" })).unwrap();
    w.edit(&json!({ "at": at, "number": "top-right" })).unwrap();
    assert!(body(&w).matches("<hp:pageNum").count() == 1 && shown(&w)["header-default"].as_str().unwrap().matches("class=\"pn\"").count() == 2);
    w.edit(&json!({ "at": at, "number": "" })).unwrap();
    assert!(!body(&w).contains("<hp:pageNum") && body(&w).contains("<hp:colPr/></hp:ctrl><hp:ctrl><hp:header"));
    while w.past.state(Value::Null)["undo"].as_u64().unwrap() > 0 { w.turn(false).unwrap(); }
    assert_eq!(body(&w), all);
}

#[test]
fn many_places_change_in_one_step() {
    let cell = format!("<hp:p><hp:run><hp:t>가</hp:t><hp:tbl><hp:tr><hp:tc><hp:subList>{P}</hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>");
    let all = format!("{P}{cell}{P}");
    let (w, at) = done(&all, &[json!({ "at": [[0, 0], [3, 1]], "text": "나비", "swap": [[0, 0, 1], [0, 3, 4], [1, 0, 1], [2, 0, 1], [3, 0, 1]] })]);
    assert_eq!((body(&w), at), (all.replace("가", "나비").replacen("다", "나비", 1), json!([[0, 0], [0, 0]])));
}

#[test]
fn paragraphs_split_and_join() {
    let head = r#"<hp:p paraPrIDRef="1" styleIDRef="1"><hp:run charPrIDRef="1"><hp:secPr/><hp:ctrl><hp:colPr/></hp:ctrl><hp:t>제목</hp:t></hp:run><hp:linesegarray><hp:lineseg vertpos="0"/></hp:linesegarray></hp:p>"#;
    let kept = head.replace("<hp:linesegarray><hp:lineseg vertpos=\"0\"/></hp:linesegarray>", "");
    // 제목 끝에서는 본문으로 넘어가고, 구역 설정은 첫 문단에 남는다.
    assert_eq!(text(head, json!([[0, 2], [0, 2]]), "\n"), (kept.clone() + r#"<hp:p paraPrIDRef="0" styleIDRef="0"><hp:run charPrIDRef="0"></hp:run></hp:p>"#, json!([[1, 0], [1, 0]])));
    assert_eq!(text(head, json!([[0, 0], [0, 0]]), "\n").0, kept.replace("<hp:t>제목</hp:t>", "") + r#"<hp:p paraPrIDRef="1" styleIDRef="1"><hp:run charPrIDRef="1"><hp:t>제목</hp:t></hp:run></hp:p>"#);
    assert_eq!(text(P, json!([[0, 1], [0, 2]]), "x\u{c}y").0, format!("{}가x</hp:t></hp:run></hp:p>{}<hp:run charPrIDRef=\"1\"><hp:t>y나</hp:t></hp:run><hp:run charPrIDRef=\"0\"><hp:t>다</hp:t></hp:run></hp:p>", P.split("가").next().unwrap(), N.replace("pageBreak=\"0\"", "pageBreak=\"1\"")));
    // 사이에 있던 표는 함께 지우고, 머리말은 남긴다.
    let mid = format!("<hp:p><hp:run><hp:ctrl><hp:header><hp:subList>{P}</hp:subList></hp:header></hp:ctrl><hp:tbl><hp:tr><hp:tc><hp:subList>{P}</hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>");
    let all = format!("{P}{mid}{P}");
    let (new, at) = text(&all, json!([[0, 3], [4, 3]]), "");
    assert_eq!((new.matches("<hp:tbl>").count(), new.matches("<hp:header>").count(), new.matches("다").count(), at), (0, 1, 2, json!([[0, 3], [0, 3]])));
    // 서로 다른 칸에 걸치면 글만 지운다.
    let cells = format!("<hp:p><hp:run><hp:tbl><hp:tr><hp:tc><hp:subList>{P}</hp:subList></hp:tc><hp:tc><hp:subList>{P}</hp:subList></hp:tc></hp:tr></hp:tbl></hp:run></hp:p>");
    let new = text(&cells, json!([[1, 1], [2, 3]]), "").0;
    assert_eq!((new.matches("<hp:tc>").count(), new.matches("가").count(), new.matches("나").count(), new.matches("다").count()), (2, 1, 0, 1));
    assert!(hwpx(&all).edit(&json!({ "at": [[0, 0], [3, 1]], "text": "" })).is_err());
}

#[test]
fn fields_and_pens_stay_whole() {
    let ctrl = |k: &str| format!("<hp:ctrl><hp:field{k}/></hp:ctrl>");
    let link = |t: &str| format!("<hp:p><hp:run charPrIDRef=\"0\"><hp:t>가</hp:t>{}<hp:t>{t}</hp:t>{}</hp:run></hp:p>", ctrl("Begin id=\"5\" type=\"HYPERLINK\""), ctrl("End beginIDRef=\"5\""));
    assert_eq!(text(&link("나다"), json!([[0, 2], [0, 3]]), "").0, link("다"));
    assert_eq!(text(&link("나다"), json!([[0, 1], [0, 3]]), "").0, link("다"));
    assert_eq!(text(&link("나다"), json!([[0, 2], [0, 4]]), "").0, "<hp:p><hp:run charPrIDRef=\"0\"><hp:t>가</hp:t></hp:run></hp:p>");
    // 가운데서 나누면 양쪽이 저마다 온전하고, 끝에서 나누면 빈 필드가 생기지 않는다.
    let new = text(&link("나다"), json!([[0, 3], [0, 3]]), "\n").0;
    assert_eq!((new.matches("fieldBegin").count(), new.matches("fieldEnd").count(), new.matches("\"5\"").count()), (2, 2, 2));
    for at in [2, 4] { assert_eq!(text(&link("나다"), json!([[0, at], [0, at]]), "\n").0.matches("fieldBegin").count(), 1) }
    let pen = "<hp:p><hp:run charPrIDRef=\"0\"><hp:t><hp:markpenBegin color=\"#FF0000\"/>가나<hp:markpenEnd/>다</hp:t></hp:run></hp:p>";
    let new = text(pen, json!([[0, 1], [0, 1]]), "\n").0;
    assert!(new.contains("가<hp:markpenEnd/></hp:t></hp:run></hp:p>") && new.contains("<hp:t><hp:markpenBegin color=\"#FF0000\"/>나<hp:markpenEnd/>다"), "{new}");
    let (w, _) = done(pen, &[json!({ "at": [[0, 1], [0, 3]], "look": { "mark": "" } })]);
    assert!(body(&w).contains("가<hp:markpenEnd/>나다"), "{}", body(&w));
}

#[test]
fn looks_styles_and_lists() {
    let (w, _) = done(P, &[json!({ "at": [[0, 1], [0, 4]], "look": { "b": true, "size": 14, "color": "ff0000", "font": "돋움", "u": true } }), json!({ "at": [[0, 1], [0, 4]], "look": { "clear": true } })]);
    // 지우면 처음의 바탕 모양으로 돌아가 다시 한 덩어리가 된다.
    assert!(body(&w).ends_with("<hp:run charPrIDRef=\"1\"><hp:t>가</hp:t></hp:run><hp:run charPrIDRef=\"0\"><hp:t>&amp;나</hp:t><hp:t>다</hp:t></hp:run></hp:p>") || body(&w).matches("<hp:run charPrIDRef=\"0\">").count() == 2, "{}", body(&w));
    let h = &w.pkg.parts[HEADER];
    assert!(h.contains("<hh:charProperties itemCnt=\"3\">") && h.contains("<hh:charPr id=\"2\" height=\"1400\" textColor=\"#FF0000\" shadeColor=\"none\"><hh:fontRef hangul=\"1\"/><hh:bold/><hh:underline type=\"BOTTOM\" shape=\"SOLID\" color=\"#FF0000\"/></hh:charPr>") && h.contains("fontCnt=\"2\""), "{h}");
    let para = |i: u32, v: Value| json!({ "at": [[i, 0], [i, 0]], "para": v });
    let (w, _) = done(&P.repeat(4), &[para(0, json!({ "list": "number", "align": "center", "style": "개요 1" })), para(1, json!({ "list": "number" })), para(2, json!({ "indent": 1, "line": 2, "after": 3 })), json!({ "at": [[3, 0], [3, 0]], "para": { "list": "number" } })]);
    let v = html(&w);
    assert!(v.contains("data-s=\"개요 1\" data-l=\"number\"") && v.contains(">1.<") && v.contains(">2.<") && !v.contains(">3.<"), "{v}");
    let h = &w.pkg.parts[HEADER];
    // 새 단위와 옛 단위의 값을 함께 고친다.
    assert!(h.contains("<hc:left value=\"1750\"/><hc:next value=\"300\" unit=\"HWPUNIT\"/>") && h.contains("<hc:left value=\"3500\"/><hc:next value=\"600\" unit=\"HWPUNIT\"/>") && h.contains("type=\"PERCENT\" value=\"200\""), "{h}");
    assert!(hwpx(P).edit(&json!({ "at": [[0, 0], [0, 0]], "para": { "style": "없음" } })).is_err());
}

#[test]
fn rows_and_columns() {
    let c = |t: &str, at: [u32; 2], span: [u32; 2]| format!("<hp:tc header=\"1\"><hp:subList><hp:p><hp:run charPrIDRef=\"1\"><hp:t>{t}</hp:t></hp:run></hp:p></hp:subList><hp:cellAddr colAddr=\"{}\" rowAddr=\"{}\"/><hp:cellSpan colSpan=\"{}\" rowSpan=\"{}\"/><hp:cellSz width=\"{}\" height=\"{}\"/></hp:tc>", at[1], at[0], span[1], span[0], span[1] * 100, span[0] * 10);
    // a는 두 줄, d는 두 열을 합친 칸이다.
    let t = format!("<hp:p><hp:run charPrIDRef=\"0\"><hp:tbl rowCnt=\"3\" colCnt=\"2\"><hp:sz width=\"200\" height=\"30\"/><hp:tr>{}{}</hp:tr><hp:tr>{}</hp:tr><hp:tr>{}</hp:tr></hp:tbl></hp:run></hp:p>", c("a", [0, 0], [2, 1]), c("b", [0, 1], [1, 1]), c("c", [1, 1], [1, 1]), c("d", [2, 0], [1, 2]));
    let grid = |what: &str, from: u32, to: u32| {
        let (w, at) = done(&t, &[json!({ "at": [[from, 0], [to, 0]], "table": { "do": what } })]);
        let n = tree(&body(&w)).unwrap().remove(0);
        let t = n.kids[0].c("tbl").unwrap();
        let rows: Vec<String> = t.kids.iter().filter(|k| k.name() == "tr").map(|r| r.kids.iter().map(|c| {
            let g = |n: &str, k: &str| c.c(n).unwrap().a(k).unwrap();
            let s: String = c.c("subList").unwrap().c("p").unwrap().kids[0].c("t").map_or("-".into(), |t| t.kids[0].open.clone());
            format!("{s}{}{}:{}x{}:{}x{}", g("cellAddr", "rowAddr"), g("cellAddr", "colAddr"), g("cellSpan", "rowSpan"), g("cellSpan", "colSpan"), g("cellSz", "height"), g("cellSz", "width"))
        }).collect::<Vec<_>>().join(" ")).collect();
        (rows.join(" / "), at[0][0].as_u64().unwrap(), format!("{}x{}", t.a("rowCnt").unwrap(), t.a("colCnt").unwrap()))
    };
    assert_eq!(grid("row-below", 2, 2), ("a00:3x1:30x100 b01:1x1:10x100 / -11:1x1:10x100 / c21:1x1:10x100 / d30:1x2:10x200".into(), 3, "4x2".into()));
    assert_eq!(grid("row-below", 4, 4), ("a00:2x1:20x100 b01:1x1:10x100 / c11:1x1:10x100 / d20:1x2:10x200 / -30:1x2:10x200".into(), 5, "4x2".into()));
    assert_eq!(grid("row-del", 2, 2), ("a00:1x1:10x100 c01:1x1:10x100 / d10:1x2:10x200".into(), 2, "2x2".into()));
    assert_eq!(grid("col-right", 1, 1), ("a00:2x1:20x67 -01:2x1:20x66 b02:1x1:10x67 / c12:1x1:10x67 / d20:1x3:10x200".into(), 2, "3x3".into()));
    assert_eq!(grid("col-del", 2, 2).0, "a00:2x1:20x100 /  / d20:1x1:10x100");
    // 합친 칸을 자르지 않게 넓혀 합치고, 다시 나눈다.
    assert_eq!(grid("merge", 1, 2), ("a00:2x2:20x200 /  / d20:1x2:10x200".into(), 1, "3x2".into()));
    assert_eq!(grid("split", 1, 1).0, "a00:1x1:10x100 b01:1x1:10x100 / -10:1x1:10x100 c11:1x1:10x100 / d20:1x2:10x200");
    assert!(hwpx(&t).edit(&json!({ "at": [[2, 0], [2, 0]], "table": { "do": "merge" } })).is_err() && hwpx(&t).edit(&json!({ "at": [[2, 0], [2, 0]], "table": { "do": "split" } })).is_err());
    let (w, _) = done(&t, &[json!({ "at": [[1, 0], [2, 0]], "table": { "do": "merge" } })]);
    assert_eq!(body(&w).matches("<hp:p>").count(), 5);
    let (w, _) = done(&t, &[json!({ "at": [[2, 0], [2, 0]], "table": { "do": "fill", "color": "ffee00" } }), json!({ "at": [[2, 0], [2, 0]], "table": { "do": "edge", "kind": "box" } })]);
    let v = html(&w);
    assert!(v.contains("#ffee00") && w.pkg.parts[HEADER].contains("faceColor=\"#FFEE00\"") && w.pkg.parts[HEADER].matches("<hh:borderFill ").count() >= 4, "{v}\n{}", w.pkg.parts[HEADER]);
    let (w, at) = done(&t, &[json!({ "at": [[1, 0], [4, 0]], "table": { "do": "row-del" } })]);
    assert_eq!((body(&w), at), ("<hp:p><hp:run charPrIDRef=\"0\"></hp:run></hp:p>".into(), json!([[0, 0], [0, 0]])));
    let (w, at) = done(P, &[json!({ "at": [[0, 1], [0, 1]], "table": { "do": "new", "rows": 2, "cols": 3 } })]);
    assert_eq!((body(&w).matches("<hp:tc ").count(), at, w.list(0).iter().filter(|p| p.inside.is_none()).count()), (6, json!([[2, 0], [2, 0]]), 3));
    assert!(html(&w).contains("data-o=\"2,0\""), "{}", html(&w));
    let (w, at) = done(P, &[json!({ "at": [[0, 0], [0, 0]], "table": { "do": "new", "rows": 1, "cols": 1 } })]);
    assert_eq!((at, w.list(0).iter().filter(|p| p.inside.is_none()).count()), (json!([[1, 0], [1, 0]]), 2));
}

/// 구역마다 문단의 글. 글자가 아닌 자리는 0이다.
pub(crate) fn spell(w: &mut Hwpx) -> Vec<Vec<String>> {
    (0..w.parts.len()).map(|s| {
        if w.count(s).is_err() { return vec![] }
        (0..w.list(s as u32).len() as u32).map(|i| w.para((s as u32) << SEC | i).unwrap().bits.iter().filter(|b| b.size > 0).map(|b| if b.node.name().is_empty() { plain(&b.node.open).chars().next().unwrap() } else { '\0' }).collect()).collect()
    }).collect()
}

#[test]
fn memos_wrap_the_text() {
    let add = |at: Value, t: &str| json!({ "at": at, "memo": { "do": "add", "text": t } });
    let said = |w: &Hwpx| super::super::open(&w.pkg.snap(), true).unwrap()["review"]["memos"].as_array().into_iter().flatten().map(|m| m["text"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let ids = |w: &Hwpx| super::super::open(&w.pkg.snap(), true).unwrap()["review"]["memos"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    // 한 줄에 하나씩 둘째 메모의 문단만큼 뒤 문단의 번호가 밀린다.
    let (w, at) = done(&P.repeat(2), &[add(json!([[0, 1], [0, 3]]), "첫 줄\n<둘째>"), add(json!([[0, 0], [3, 2]]), "걸친 것")]);
    let b = body(&w);
    assert_eq!((said(&w), at), (vec!["걸친 것".into(), "첫 줄\n<둘째>".into()], json!([[0, 1], [4, 2]])));
    assert!(b.contains("type=\"MEMO\" name=\"\" editable=\"1\" dirty=\"0\" zorder=\"2\" fieldid=\"623209829\"><hp:parameters cnt=\"7\"") && b.contains("MEMO/65535/2/") && b.contains("//\\;;</hp:stringParam>") && b.contains("<hp:t>&lt;둘째&gt;</hp:t>"), "{b}");
    let v = html(&w);
    assert!(v.contains("<i class=\"ca\" data-c=\"0\"></i>") && v.contains("<i class=\"cz\" data-c=\"1\"></i><i class=\"cr\" data-c=\"1\"></i>") && !v.contains("걸친 것"), "{v}");
    // 고치면 문단 수가 달라지고, 지우면 처음으로 돌아간다.
    let mut w = w;
    let id = ids(&w);
    let go = |w: &mut Hwpx, at: Value, m: Value| w.edit(&json!({ "at": at, "memo": m })).unwrap()["at"].clone();
    assert_eq!(go(&mut w, json!([[4, 1], [4, 1]]), json!({ "do": "edit", "id": id[1], "text": "가\n나\n다" })), json!([[5, 1], [5, 1]]));
    assert_eq!(said(&w)[1], "가\n나\n다");
    assert_eq!(go(&mut w, json!([[0, 4], [5, 3]]), json!({ "do": "del", "id": id[1] })), json!([[0, 3], [2, 3]]));
    assert_eq!(go(&mut w, json!([[0, 2], [2, 4]]), json!({ "do": "del", "id": id[0] })), json!([[0, 1], [1, 3]]));
    assert_eq!(plain(&body(&w).split("<hp:t>").skip(1).map(|t| t.split('<').next().unwrap()).collect::<String>()), "가&나다가&나다");
    assert!(!body(&w).contains("field"));
    for bad in [json!({ "do": "del", "id": id[0] }), json!({ "do": "reply", "id": "1", "text": "x" }), json!({ "do": "add", "text": "" })] { assert!(w.edit(&json!({ "at": [[0, 0], [0, 1]], "memo": bad })).is_err()) }
    // 문단을 나눠도 메모는 하나이고, 다시 붙이면 처음과 같다.
    let (w, _) = done(P, &[add(json!([[0, 1], [0, 4]]), "말"), json!({ "at": [[0, 3], [0, 3]], "text": "\n" })]);
    assert_eq!((said(&w).len(), body(&w).matches("fieldBegin ").count(), body(&w).matches("fieldEnd ").count()), (1, 1, 1));
    let (w, _) = done(P, &[add(json!([[0, 1], [0, 4]]), "말"), json!({ "at": [[0, 3], [0, 3]], "text": "\n" }), json!({ "at": [[0, 3], [2, 0]], "text": "" }), json!({ "at": [[0, 2], [0, 5]], "text": "" })]);
    assert!(said(&w).is_empty() && !body(&w).contains("field"), "{}", body(&w));
    // 링크에 걸치면 링크를 통째로 감싼다.
    let link = P.replace("<hp:t>다</hp:t>", "<hp:ctrl><hp:fieldBegin id=\"5\" type=\"HYPERLINK\"/></hp:ctrl><hp:t>다라</hp:t><hp:ctrl><hp:fieldEnd beginIDRef=\"5\"/></hp:ctrl>");
    let (w, _) = done(&link, &[add(json!([[0, 1], [0, 5]]), "말")]);
    assert!(body(&w).contains("<hp:fieldEnd beginIDRef=\"5\"/></hp:ctrl><hp:ctrl><hp:fieldEnd "), "{}", body(&w));
}

/// 화면이 말하는 자리의 글이 파일의 그 자리의 글과 같은지 보고, 자리들을 돌려준다.
pub(crate) fn agree(v: &Value, all: &[Vec<String>]) -> Vec<Pos> {
    let mut o = vec![];
    for s in v["sections"].as_array().unwrap() {
        let heads = s["hf"].as_object().unwrap().values().filter_map(|h| h.as_str());
        for bit in heads.chain(s["html"].as_str()).flat_map(|h| h.split(" data-o=\"").skip(1)) {
            let (seat, rest) = bit.split_once('"').unwrap();
            let n: Vec<u32> = seat.split(',').map(|n| n.parse().unwrap()).collect();
            let p = &all[(n[0] >> SEC) as usize][(n[0] & ((1 << SEC) - 1)) as usize];
            o.push((n[0], n[1]));
            if n.len() == 3 { o.push((n[0], n[1] + n[2])); assert!((n[1] + n[2]) as usize <= p.chars().count()); continue }
            let shown = plain(rest.split_once('>').unwrap().1.split('<').next().unwrap());
            let want: String = p.chars().skip(n[1] as usize).take(shown.chars().count()).collect();
            let same = want.chars().zip(shown.chars()).all(|(a, b)| a == b || a == '\0' || !a.is_alphanumeric());
            assert!(same && want.chars().count() == shown.chars().count(), "{n:?} {want:?} {shown:?}");
            o.push((n[0], n[1] + shown.chars().count() as u32));
        }
    }
    o
}
fn seats(w: &mut Hwpx) -> Vec<Pos> { agree(&super::super::open(&w.pkg.snap(), true).unwrap(), &spell(w)) }

pub(crate) fn dice(seed: u64) -> impl FnMut(usize) -> usize {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    move |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % n.max(1) as u64) as usize }
}
/// 아무 자리에 아무 고치기. `memo`는 있는 메모의 번호, `mark`는 떠 둔 것이다.
pub(crate) fn wild(seats: &[Pos], roll: &mut dyn FnMut(usize) -> usize, [memo, mark]: [&Value; 2]) -> Value {
    let i = roll(seats.len());
    let j = match roll(12) { 0 => roll(seats.len()), 1..=3 => (i + roll(12)).min(seats.len() - 1), _ => i };
    let at = json!([seats[i], seats[j]]);
    match roll(26) {
        16 | 17 => json!({ "at": at, "memo": { "do": "add", "text": (["말", "두\n줄\t글"][roll(2)]) } }),
        18 => json!({ "at": at, "memo": { "do": "edit", "id": memo, "text": (["새 말", "가\n나\n다"][roll(2)]) } }),
        19 => json!({ "at": at, "memo": { "do": "del", "id": memo } }),
        20 => json!({ "at": at, "band": { "foot": roll(2) == 0, "kind": (["default", "even"][roll(2)]) } }),
        21 => ([json!({ "at": at, "field": "PAGE" }), json!({ "at": at, "number": (["", "top-left", "bottom-center"][roll(3)]) }), json!({ "at": at, "paper": { "wide": roll(2) == 0 } })][roll(3)]).clone(),
        14 => json!({ "at": at, "table": { "do": (["merge", "split"][roll(2)]) } }),
        15 => json!({ "at": at, "table": ([json!({ "do": "fill", "color": "FFEE00" }), json!({ "do": "fill" }), json!({ "do": "edge", "kind": (["all", "box", "none"][roll(3)]) })][roll(3)]) }),
        12 | 13 => json!({ "at": at, "link": ([json!("a.kr"), json!("http://b.kr/;x"), Value::Null][roll(3)]) }),
        0..=4 => json!({ "at": at, "text": (["", "글", "a\tb", "가\n나", "\n", "x\u{b}y", "끝\u{c}새 쪽"][roll(7)]) }),
        5 => json!({ "at": at, "text": "입힌 글", "as": { "b": true, "mark": (["", "yellow"][roll(2)]) } }),
        6 | 7 => json!({ "at": at, "look": ([json!({ "b": true }), json!({ "size": 14, "mark": "green" }), json!({ "font": "돋움", "up": "super" }), json!({ "clear": true })][roll(4)]) }),
        8 | 9 => json!({ "at": at, "para": ([json!({ "list": "bullet" }), json!({ "list": "number", "indent": 1 }), json!({ "align": "right", "line": 1.5 }), json!({ "style": "" }), json!({ "list": false })][roll(5)]) }),
        10 => json!({ "at": at, "table": { "do": "new", "rows": 2, "cols": 2 } }),
        22 | 23 => json!({ "at": at, "take": {} }),
        24 => json!({ "at": at, "paste": { "clip": mark } }),
        25 => json!({ "at": at, "paste": { "html": "<p>글 <b>굵게</b> <a href='https://a.kr'>곳</a></p><ol><li>하나</ol><table><tr><td>칸<td>둘</table>" } }),
        _ => json!({ "at": at, "table": { "do": (["row-above", "row-below", "row-del", "col-left", "col-right", "col-del", "del"][roll(7)]) } }),
    }
}

/// 아무렇게나 고쳐도 자리가 맞고, 다 되돌리면 처음과 같다.
#[test]
fn random_edits_keep_seats_and_undo() {
    let path = format!("{}/tests/samples/공문.hwpx", env!("CARGO_MANIFEST_DIR"));
    let runs = std::env::var("FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(2);
    for seed in 1..=runs {
        let mut w = Hwpx::new(Package::open(1, std::fs::read(&path).unwrap()).unwrap());
        let mut roll = dice(seed as u64);
        let mut at = seats(&mut w);
        assert!(at.len() > 50);
        let first = w.pkg.parts.clone();
        let (mut n, mut mark) = (0, Value::Null);
        for _ in 0..40 {
            let list = super::super::open(&w.pkg.snap(), true).unwrap()["review"]["memos"].as_array().cloned().unwrap_or_default();
            let memo = list.get(roll(list.len())).map_or(Value::Null, |m| m["id"].clone());
            let ask = wild(&at, &mut roll, [&memo, &mark]);
            if ask["take"].is_object() {
                let was = w.pkg.parts.clone();
                mark = w.copy(&ask).unwrap()["mark"].clone();
                assert!(was.iter().all(|p| w.pkg.parts[p.0] == *p.1));
                continue;
            }
            match w.edit(&ask) {
                Ok(o) => {
                    n += 1;
                    let a = (o["at"][1][0].as_u64().unwrap() as u32, o["at"][1][1].as_u64().unwrap() as u32);
                    let new = seats(&mut w);
                    assert!(a.1 <= w.para(a.0).unwrap().size().max(o["at"][0][1].as_u64().unwrap() as u32), "{ask} → {o}");
                    let t: String = w.pkg.parts.iter().filter(|p| p.0.contains("section")).map(|p| p.1.as_str()).collect();
                    assert_eq!(t.matches("<hp:fieldBegin").count(), t.matches("<hp:fieldEnd").count(), "{ask}");
                    let ids = |k: &str, a: &str| { let mut l: Vec<String> = t.split(k).skip(1).filter_map(|s| Some(s.split('>').next()?.split_once(a)?.1.split('"').next()?.to_string())).collect(); l.sort(); l };
                    assert_eq!(ids("<hp:fieldBegin", " id=\""), ids("<hp:fieldEnd", "beginIDRef=\""), "{ask}");
                    at = new;
                }
                Err(e) => assert!(e.contains("표") || e.contains("링크") || e.contains("메모"), "{ask}: {e}"),
            }
        }
        let undo = w.past.state(Value::Null)["undo"].as_u64().unwrap();
        assert!(n > 15);
        for _ in 0..undo { w.turn(false).unwrap(); }
        for (k, v) in &first { assert_eq!(&w.pkg.parts[k], v) }
    }
}

/// 떠서 붙인다. 되돌리면 처음과 같고 다시 하면 또 같은지도 본다.
fn paste(from: &mut Hwpx, take: Value, to: &mut Hwpx, at: Value) -> (String, Value) {
    let mark = from.copy(&take).unwrap()["mark"].clone();
    put(to, at, json!({ "clip": mark }))
}
fn put(to: &mut Hwpx, mut at: Value, what: Value) -> (String, Value) {
    let was = to.pkg.parts.clone();
    at["paste"] = what;
    let o = to.edit(&at).unwrap_or_else(|e| panic!("{at}: {e}"));
    let after = to.pkg.parts.clone();
    to.turn(false).unwrap();
    assert!(was.iter().all(|p| to.pkg.parts[p.0] == *p.1));
    to.turn(true).unwrap();
    assert_eq!(to.pkg.parts, after);
    seats(to);
    super::super::open(&Package::open(9, to.bytes().unwrap()).unwrap(), true).unwrap();
    (body(to), o["at"].clone())
}

#[test]
fn pasted_paragraphs_keep_their_looks() {
    let two = format!("{P}{}", P.replace("paraPrIDRef=\"0\"", "paraPrIDRef=\"1\"").replace("styleIDRef=\"0\"", "styleIDRef=\"1\"").replace("가", "라"));
    let (mut w, all) = (hwpx(&two), json!({ "at": [[0, 1], [1, 2]] }));
    // 같은 문서: 가운데에 끼우면 앞뒤 글이 이어지고 커서는 붙인 것의 끝에 놓인다.
    let (new, at) = paste(&mut w, all.clone(), &mut hwpx(P), json!({ "at": [[0, 1], [0, 2]] }));
    assert_eq!((new.matches("<hp:p ").count(), at), (2, json!([[1, 2], [1, 2]])));
    let shown: Vec<String> = tree(&new).unwrap().into_iter().map(|n| Para::new(n).bits.iter().map(|b| plain(&b.node.open)).collect()).collect();
    assert_eq!(shown, ["가&나다", "라&나다"]);
    // 다른 문서: 번호가 달라도 같은 모양을 찾거나 새로 더한다.
    let mut b = hwpx(P);
    b.pkg.id = 2;
    let other = HEAD.replace("id=\"1\" height=\"1000\"", "id=\"1\" height=\"3000\"").replace("face=\"바탕\"", "face=\"궁서\"").replace("name=\"개요 1\"", "name=\"남의 것\"");
    b.pkg.parts.insert(HEADER.into(), other);
    let (new, _) = paste(&mut w, json!({ "at": [[0, 0], [1, 4]] }), &mut b, json!({ "at": [[0, 4], [0, 4]] }));
    let h = &b.pkg.parts[HEADER];
    assert!(h.contains("face=\"궁서\"") && h.contains("face=\"바탕\"") && h.contains("name=\"개요 1\"") && h.contains("name=\"남의 것\"") && h.contains("charProperties itemCnt=\"4\""), "{h}");
    assert!(new.contains("charPrIDRef=\"3\"") || new.contains("charPrIDRef=\"2\""), "{new}");
    // 문단의 끝까지 고르면 뒤의 글은 제 문단에 남는다.
    let (new, at) = paste(&mut w, json!({ "at": [[0, 0], [1, 0]] }), &mut hwpx(P), json!({ "at": [[0, 0], [0, 0]] }));
    assert_eq!((new.matches("다</hp:t>").count(), new.matches("<hp:p ").count(), at), (2, 2, json!([[1, 0], [1, 0]])));
}

#[test]
fn pasted_cells_fill_a_table() {
    let mut w = hwpx(P);
    w.edit(&json!({ "at": [[0, 0], [0, 0]], "table": { "do": "new", "rows": 3, "cols": 3 } })).unwrap();
    for i in 1..=9 { w.edit(&json!({ "at": [[i, 0], [i, 0]], "text": i.to_string(), "as": { "b": i == 5 } })).unwrap(); }
    // 5, 6, 8, 9번 칸을 1번부터 채운다.
    let mark = w.copy(&json!({ "at": [[5, 0], [9, 1]], "only": [5, 6, 8, 9] })).unwrap()["mark"].clone();
    let (new, at) = put(&mut w, json!({ "at": [[1, 0], [1, 0]] }), json!({ "clip": mark }));
    let v: String = tree(&new).unwrap().iter().flat_map(|n| { let mut o = String::new(); n.write(&mut o); o.split("<hp:t>").skip(1).map(|t| t.split('<').next().unwrap().to_string()).collect::<Vec<_>>() }).collect();
    assert_eq!((v.as_str(), at), ("563896789가&amp;나다", json!([[5, 1], [5, 1]])));
    // 자리가 모자라면 표를 통째로 넣고, 표 밖에서는 새 표가 된다.
    for (p, tables) in [(9, 2), (10, 2)] { let mut b = hwpx(&new); b.pkg.parts.insert(HEADER.into(), w.pkg.parts[HEADER].clone()); assert_eq!(put(&mut b, json!({ "at": [[p, 1], [p, 1]] }), json!({ "clip": mark })).0.matches("<hp:tbl ").count(), tables) }
}

#[test]
fn html_becomes_paragraphs_lists_and_tables() {
    let h = "<h1>제목</h1><p style='text-align:center'><b>굵게</b> <span style='color:#123456;background:#ABCDEF'>색</span> <a href='https://a.kr'>곳</a></p><ol><li>하나<li>둘</ol><table><tr><td bgcolor=yellow>칸<td>둘</table>끝";
    let mut w = hwpx(P);
    let (new, at) = put(&mut w, json!({ "at": [[0, 1], [0, 1]] }), json!({ "html": h }));
    let v = html(&w);
    assert!(new.contains("fieldBegin") && new.contains("markpenBegin color=\"#ABCDEF\"") && v.contains(">1.<") && v.contains(">2.<") && v.contains("text-align:center") && v.contains("#ffff00") && new.contains("끝"), "{new}\n{v}");
    assert_eq!(at, json!([[7, 1], [7, 1]]));
    // 읽을 것이 없으면 글만 붙인다.
    assert_eq!(put(&mut hwpx(P), json!({ "at": [[0, 1], [0, 1]] }), json!({ "html": "<style>p{}</style>", "text": "글" })).0, P.replace("가", "가글"));
}
