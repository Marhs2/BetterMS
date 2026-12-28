//! 시트 위의 그림과 도형, 차트를 옮기고 크기를 바꾸고 지운다. 놓인 자리만 고치고 나머지 원문은 그대로 둔다.

use super::*;
use crate::parts::{ids, REL};
use crate::raw::{tree, Node};

/// 그림을 담은 파트의 맨 위에 있는 것들
pub(in crate::xlsx) fn anchors(text: &str) -> Vec<&str> {
    let root = text.match_indices('<').map(|m| m.0).find(|i| !text[i + 1..].starts_with(['?', '!']));
    root.map_or(vec![], |i| look::kids(&text[i..]).into_iter().map(|k| k.1).collect())
}
/// 놓인 것의 번호. 옮길 수 없는 것이면 없다.
pub(in crate::xlsx) fn anchor_id(raw: &str) -> Option<String> {
    let name = raw[1..].split(|c: char| c.is_ascii_whitespace() || c == '>').next()?;
    let at = raw.find("cNvPr ").filter(|_| name.ends_with("CellAnchor") || name.ends_with("absoluteAnchor"))?;
    Some(attr(tag(raw, raw[..at].rfind('<')?)?.attrs, "id")?.to_string())
}

fn emu(px: f64) -> i64 { (px * 9525.0).round() as i64 }

/// `ask`: { at, to: [행, 행 안의 자리, 열, 열 안의 자리], pos: [x, y], size: [너비, 높이], by: 옮긴 만큼, scale: 커진 배율 }
fn moved(raw: &str, ask: &Value) -> Res<String> {
    let mut l = tree(raw)?;
    let el = l.first_mut().ok_or(ODD)?;
    let n = |k: &str, i: usize| ask[k][i].as_f64().filter(|n| n.is_finite()).ok_or("그림의 자리가 잘못되었습니다.");
    for (name, key) in [("from", "at"), ("to", "to")] {
        let Some(m) = el.c_mut(name) else { continue };
        for (k, v) in [("row", n(key, 0)? as i64), ("rowOff", emu(n(key, 1)?)), ("col", n(key, 2)? as i64), ("colOff", emu(n(key, 3)?))] {
            *m.c_mut(k).ok_or(ODD)?.hold() = vec![Node { open: v.max(0).to_string(), ..Node::default() }];
        }
    }
    let set = |x: &mut Node, k: &str, v: i64| x.open = with_attr(&x.open, k, &v.to_string());
    if let Some(p) = el.c_mut("pos") { set(p, "x", emu(n("pos", 0)?)); set(p, "y", emu(n("pos", 1)?)) }
    if let Some(e) = el.c_mut("ext") { set(e, "cx", emu(n("size", 0)?)); set(e, "cy", emu(n("size", 1)?)) }
    // 도형은 제 자리를 한 번 더 적어 둔다.
    let own = el.kids.iter_mut().find_map(|k| k.kids.iter_mut().find(|p| matches!(p.name(), "spPr" | "grpSpPr"))).and_then(|p| p.c_mut("xfrm"));
    if let Some(x) = own {
        let was = |x: &Node, k: &str| x.a(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        for (i, [p, s]) in [["x", "cx"], ["y", "cy"]].into_iter().enumerate() {
            if let Some(o) = x.c_mut("off") { let v = was(o, p) as i64 + emu(n("by", i)?); set(o, p, v) }
            if let Some(e) = x.c_mut("ext") { let v = (was(e, s) * n("scale", i)?).round() as i64; set(e, s, v) }
        }
    }
    let mut o = String::new();
    for k in &l { k.write(&mut o) }
    Ok(o)
}

const GONE: &str = "그림이 그사이에 바뀌었습니다. 다시 골라 주세요.";

impl Book {
    /// 시트의 그림들이 적힌 파트
    fn canvas(&self, i: usize, sheet: &str) -> Res<Option<String>> {
        let Some((a, b)) = look::piece(sheet, "drawing") else { return Ok(None) };
        let id = tree(&sheet[a..b])?.first().and_then(|d| d.a("id")).ok_or(ODD)?;
        Ok(Some(self.pkg.rels(&self.sheets[i].path).get(&id).ok_or(ODD)?.target.clone()))
    }

    /// `ask`: { n, id, del } 또는 { n, id, order: "front" | "back" } 또는 `moved`가 받는 것. `join`이면 바로 앞에서 옮긴 것과 한 번에 되돌린다.
    /// `add`(파일)나 `paste`(`take`가 준 것)가 있으면 새로 놓는다.
    pub(super) fn figure(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let sheet = self.text(i)?;
        let shut = look::piece(&sheet, "sheetProtection").and_then(|(a, _)| tag(&sheet, a)).is_some_and(|t| is_true(attr(t.attrs, "sheet")) && is_true(attr(t.attrs, "objects")));
        if shut { return Err("보호된 시트입니다. Excel에서 보호를 풀어야 고칠 수 있습니다.".into()) }
        let [r, c] = [0, 2].map(|k| ask["at"][k].as_u64().unwrap_or(0) as u32);
        let at = [r, c, r, c];
        if ask["add"].is_string() || ask["paste"].is_object() || ask["chart"].is_object() {
            self.pkg.size.reset();
            let mut new = Value::Null;
            let mut o = self.whole(i, at, |b| { new = b.placed(i, sheet, ask)?; Ok(()) })?;
            o["fig"] = new;
            return Ok(o);
        }
        let path = self.canvas(i, &sheet)?.ok_or(GONE)?;
        let text = self.pkg.text(&path).ok_or(ODD)?;
        let all = anchors(&text);
        let raw = *all.get(ask["n"].as_u64().unwrap_or(u64::MAX) as usize).filter(|r| anchor_id(r).as_deref() == ask["id"].as_str()).ok_or(GONE)?;
        let spot = |r: &str| r.as_ptr() as usize - text.as_ptr() as usize;
        let from = spot(raw);
        let (head, tail) = (&text[..from], &text[from + raw.len()..]);
        // 뒤에 적힌 것이 위에 그려진다.
        let (t, n) = match ask["order"].as_str() {
            Some("front") => { let end = spot(all[all.len() - 1]) + all[all.len() - 1].len() - from - raw.len(); ([head, &tail[..end], raw, &tail[end..]].concat(), Some(all.len() - 1)) }
            Some(_) => { let first = spot(all[0]); ([&head[..first], raw, &head[first..], tail].concat(), Some(0)) }
            None if ask["del"] == true => ([head, tail].concat(), None),
            None => ([head, &moved(raw, ask)?, tail].concat(), None),
        };
        if t != text {
            let was = self.pkg.parts.insert(path.clone(), t).map(|t| Packed::new(&t));
            // 저장한 모습에 더하면 저장할 것이 없다고 여기게 된다.
            let joins = ask["join"] == true && self.edit.saved != Some(self.edit.undo.len()) && self.edit.undo.last().is_some_and(|s| s.cells.is_empty() && s.parts.len() == 1 && s.parts[0].0 == path);
            if joins { self.edit.redo.clear() } else { self.push(Step { sheet: i, at, cells: vec![], parts: vec![(path, was)], moved: Value::Null, group: 0 }) }
        }
        let mut o = self.state(i, at);
        if let Some(n) = n { o["fig"] = json!([n, ask["id"]]) }
        Ok(o)
    }

    /// 그림을 다른 자리에 붙일 수 있게 떠 준다. 파일은 바뀌지 않는다.
    pub fn take(&self, ask: &Value) -> Res<Value> {
        self.pkg.size.reset();
        let i = self.find(ask)?;
        let path = self.canvas(i, &self.text(i)?)?.ok_or(GONE)?;
        let text = self.pkg.text(&path).ok_or(ODD)?;
        let raw = *anchors(&text).get(ask["take"]["n"].as_u64().unwrap_or(u64::MAX) as usize).filter(|r| anchor_id(r).as_deref() == ask["take"]["id"].as_str()).ok_or(GONE)?;
        if raw.contains("licer") { return Err("슬라이서는 복사할 수 없습니다.".into()) }
        let root = tree(&text)?.into_iter().find(|n| n.name() == "wsDr").ok_or(ODD)?.open;
        Ok(json!({ "clip": self.pkg.clip(&path, &root, raw.into()) }))
    }

    /// 새 그림을 맨 앞에 놓고 그 (차례, 번호)를 돌려준다.
    fn placed(&mut self, i: usize, mut sheet: String, ask: &Value) -> Res<Value> {
        const NS: &str = "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"";
        if sheet.contains("purl.oclc.org/ooxml/spreadsheetml") { return Err("엄격한 형식(Strict)의 파일에는 그림을 넣을 수 없습니다. Excel에서 보통 통합 문서로 저장해 주세요.".into()) }
        let path = match self.canvas(i, &sheet)? {
            Some(p) => p,
            None => {
                let (own, p) = (self.sheets[i].path.clone(), self.pkg.fresh("xl/drawings/drawing", "xml"));
                self.pkg.born(&p, format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr {NS}></xdr:wsDr>"), "application/vnd.openxmlformats-officedocument.drawing+xml")?;
                let id = self.pkg.link(&own, &p, &format!("{REL}/drawing"), false)?;
                look::set_piece(&mut sheet, "drawing", &format!("<drawing xmlns:r=\"{REL}\" r:id=\"{id}\"/>"))?;
                self.pkg.parts.insert(own, sheet);
                p
            }
        };
        let mut l = tree(&self.pkg.text(&path).ok_or(ODD)?)?;
        let root = l.iter_mut().find(|n| n.name() == "wsDr").ok_or(ODD)?;
        let mut had = vec![];
        ids(root, &mut had);
        let id = had.iter().max().unwrap_or(&1) + 1;
        let n = |k: &str, i: usize| ask[k][i].as_f64().filter(|n| n.is_finite() && *n >= 0.0).ok_or("그림의 자리가 잘못되었습니다.");
        let new = if ask["chart"].is_object() {
            let (xml, p) = (self.chart_of(i, &ask["chart"])?, self.pkg.fresh("xl/charts/chart", "xml"));
            self.pkg.born(&p, xml, "application/vnd.openxmlformats-officedocument.drawingml.chart+xml")?;
            let r = self.pkg.link(&path, &p, &format!("{REL}/chart"), false)?;
            vec![crate::raw::node(&format!(
                "<xdr:oneCellAnchor {NS}><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:from><xdr:ext cx=\"{}\" cy=\"{}\"/><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"차트 {id}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:r=\"{REL}\" r:id=\"{r}\"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:oneCellAnchor>",
                n("at", 2)? as u32, emu(n("at", 3)?), n("at", 0)? as u32, emu(n("at", 1)?), emu(n("size", 0)?.max(1.0)), emu(n("size", 1)?.max(1.0))))]
        } else if let Some(file) = ask["add"].as_str() {
            let r = self.pkg.picture(&path, "xl/media/image", file)?;
            let size = format!("cx=\"{}\" cy=\"{}\"", emu(n("size", 0)?.max(1.0)), emu(n("size", 1)?.max(1.0)));
            // 칸이 커져도 그림의 크기는 그대로다.
            vec![crate::raw::node(&format!(
                "<xdr:oneCellAnchor {NS}><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:from><xdr:ext {size}/><xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"{id}\" name=\"그림 {id}\"/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip xmlns:r=\"{REL}\" r:embed=\"{r}\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext {size}/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:oneCellAnchor>",
                n("at", 2)? as u32, emu(n("at", 3)?), n("at", 0)? as u32, emu(n("at", 1)?), emu(n("pos", 0)?), emu(n("pos", 1)?)))]
        } else {
            let mut clip = ask["paste"].clone();
            clip["xml"] = moved(clip["xml"].as_str().ok_or(ODD)?, ask)?.into();
            self.pkg.graft(&path, &clip, &root.open, id)?
        };
        root.hold().extend(new);
        let mut o = String::new();
        l.iter().for_each(|n| n.write(&mut o));
        let all = anchors(&o);
        let at = json!([all.len() - 1, all.last().and_then(|r| anchor_id(r))]);
        self.pkg.parts.insert(path, o);
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{book, read};
    use super::*;

    fn xml(b: &Book) -> String { b.pkg.text(&b.sheets[0].path).unwrap() }

    #[test]
    fn figures_move_resize_and_go() {
        let mark = |n: &str, c: u32, r: u32| format!("<xdr:{n}><xdr:col>{c}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>9525</xdr:rowOff></xdr:{n}>");
        let sp = |id: u32| format!(r#"<xdr:sp><xdr:nvSpPr><xdr:cNvPr id="{id}" name="가"/></xdr:nvSpPr><xdr:spPr><a:xfrm rot="60000"><a:off x="9525" y="19050"/><a:ext cx="952500" cy="190500"/></a:xfrm><a:prstGeom prst="rect"/><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></xdr:spPr></xdr:sp><xdr:clientData/>"#);
        let draw = format!(r#"<?xml version="1.0"?><xdr:wsDr><xdr:twoCellAnchor editAs="oneCell">{}{}{}</xdr:twoCellAnchor><xdr:oneCellAnchor>{}<xdr:ext cx="95250" cy="95250"/>{}</xdr:oneCellAnchor></xdr:wsDr>"#, mark("from", 1, 1), mark("to", 3, 4), sp(2), mark("from", 0, 0), sp(7));
        let mut b = book(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><drawing r:id="d1"/>"#, &[("_rels/s.xml.rels", r#"<R><Relationship Id="d1" Type="x/drawing" Target="d.xml"/></R>"#), ("d.xml", &draw)]);
        let figs = |b: &Book| read(b).0["drawings"].as_array().unwrap().clone();
        let f = figs(&b);
        assert_eq!((f.len(), &f[0]["n"], &f[0]["id"], &f[0]["to"], &f[1]["n"], &f[1]["to"]), (2, &json!(0), &json!("2"), &json!([4, 1.0, 3, 0.0]), &json!(1), &Value::Null));
        let go = |b: &mut Book, v: Value| b.edit(&json!({ "sheet": 0, "fig": v }));
        go(&mut b, json!({ "n": 0, "id": "2", "at": [5, 2.0, 2, 3.0], "to": [9, 0.0, 6, 0.0], "pos": [0, 0], "size": [200, 60], "by": [10, -1], "scale": [2, 1] })).unwrap();
        let t = b.pkg.text("d.xml").unwrap();
        assert!(t.contains("<xdr:from><xdr:col>2</xdr:col><xdr:colOff>28575</xdr:colOff><xdr:row>5</xdr:row><xdr:rowOff>19050</xdr:rowOff></xdr:from><xdr:to><xdr:col>6</xdr:col>"), "{t}");
        assert!(t.contains(r#"editAs="oneCell""#) && t.contains(r#"<a:off x="104775" y="9525"/><a:ext cx="1905000" cy="190500"/>"#), "{t}");
        go(&mut b, json!({ "n": 1, "id": "7", "at": [0, 0, 0, 0], "to": [1, 0, 1, 0], "pos": [0, 0], "size": [20, 30], "by": [0, 0], "scale": [2, 3] })).unwrap();
        assert!(b.pkg.text("d.xml").unwrap().contains(r#"<xdr:ext cx="190500" cy="285750"/>"#));
        // 지우고 나면 차례가 밀리므로 번호가 다르면 고치지 않는다.
        go(&mut b, json!({ "n": 0, "id": "2", "del": true, "at": [5, 0, 2, 0] })).unwrap();
        assert_eq!(figs(&b).len(), 1);
        assert!(go(&mut b, json!({ "n": 0, "id": "2", "del": true })).is_err());
        for _ in 0..3 { b.turn(false).unwrap(); }
        assert_eq!((b.pkg.text("d.xml").unwrap(), b.dirty()), (draw.clone(), false));
        b.turn(true).unwrap();
        assert_eq!(figs(&b)[0]["at"], json!([5, 2.0, 2, 3.0]));
        let nudge = |x: f64| json!({ "n": 0, "id": "2", "at": [5, 2.0, 2, x], "to": [9, 0.0, 6, x], "pos": [0, 0], "size": [200, 60], "by": [1, 0], "scale": [1, 1], "join": true });
        for x in [4.0, 5.0] { go(&mut b, nudge(x)).unwrap(); }
        b.turn(false).unwrap();
        assert_eq!((b.pkg.text("d.xml").unwrap(), b.dirty()), (draw, false));
    }

    #[test]
    fn pictures_are_added_copied_and_stacked() {
        let png = std::env::temp_dir().join(format!("betterms-pic-{}.png", std::process::id()));
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n1234").unwrap();
        let types = r#"<Types><Default Extension="xml" ContentType="application/xml"/><Override PartName="/c.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#;
        let mut b = book(r#"<sheetData/><pageMargins left="1"/><legacyDrawing r:id="v"/>"#, &[("[Content_Types].xml", types), ("c.xml", "<c:chartSpace/>")]);
        let at = json!({ "at": [2, 4.0, 1, 3.0], "to": [9, 0, 6, 0], "pos": [67, 44], "size": [200, 60], "by": [8, 8], "scale": [1, 1] });
        let go = |b: &mut Book, k: &str, v: Value| { let mut a = at.clone(); a[k] = v; b.edit(&json!({ "sheet": 0, "fig": a })) };
        let o = go(&mut b, "add", json!(png)).unwrap();
        assert_eq!((&o["fig"], o["dirty"].as_bool()), (&json!([0, "2"]), Some(true)));
        go(&mut b, "add", json!(png)).unwrap();
        std::fs::remove_file(&png).unwrap();
        assert!(xml(&b).contains("<pageMargins left=\"1\"/><drawing xmlns:r="), "{}", xml(&b));
        let again = |b: &Book| Book::open(Package::open(1, b.bytes().unwrap()).unwrap()).unwrap().0;
        let figs = |b: &Book| read(b).0["drawings"].as_array().unwrap().clone();
        let f = figs(&again(&b));
        assert_eq!((f.len(), &f[0]["at"], &f[0]["w"], &f[0]["pic"], &f[1]["id"]), (2, &json!([2, 4.0, 1, 3.0]), &json!(200.0), &json!(true), &json!("3")));
        assert!(f[1]["html"].as_str().unwrap().contains("xl/media/image2.png"));
        // 뒤로 보낸 것은 맨 앞에 적히고, 이미 그 자리면 바뀐 것이 없다.
        let order = |b: &mut Book, n: u32, id: &str, to: &str| b.edit(&json!({ "sheet": 0, "fig": { "n": n, "id": id, "order": to } })).unwrap();
        let undo = |o: &Value| o["undo"].as_u64().unwrap();
        assert_eq!(order(&mut b, 1, "3", "back")["fig"], json!([0, "3"]));
        assert_eq!(figs(&b).iter().map(|f| f["id"].clone()).collect::<Vec<_>>(), [json!("3"), json!("2")]);
        assert_eq!(order(&mut b, 0, "3", "front")["fig"], json!([1, "3"]));
        let (x, y) = (order(&mut b, 1, "3", "front"), order(&mut b, 0, "2", "back"));
        assert_eq!((undo(&x), undo(&y)), (4, 4));
        // 그림은 같은 파일을 쓰고, 차트는 제 파트를 따로 갖는다.
        let clip = b.take(&json!({ "sheet": 0, "take": { "n": 0, "id": "2" } })).unwrap()["clip"].clone();
        assert_eq!(go(&mut b, "paste", clip).unwrap()["fig"], json!([2, "4"]));
        let f = figs(&b);
        assert_eq!((f[2]["at"].clone(), f[2]["html"].as_str().unwrap().contains("xl/media/image1.png")), (json!([2, 4.0, 1, 3.0]), true));
        let chart = json!({ "root": "<xdr:wsDr xmlns:r=\"u/relationships\">", "xml": "<xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"9\" cy=\"9\"/><xdr:graphicFrame><xdr:cNvPr id=\"9\"/><c:chart r:id=\"q\"/></xdr:graphicFrame></xdr:absoluteAnchor>", "rels": [{ "id": "q", "target": "c.xml", "type": "x/chart", "out": false }] });
        go(&mut b, "paste", chart.clone()).unwrap();
        assert_eq!((b.pkg.text("c_1.xml").unwrap().as_str(), b.pkg.rels("xl/drawings/drawing1.xml").values().filter(|r| r.target == "c_1.xml").count()), ("<c:chartSpace/>", 1));
        let mut lost = chart;
        lost["rels"][0]["target"] = "없음.xml".into();
        assert!(go(&mut b, "paste", lost).unwrap_err().contains("다시 복사"));
        let full = b.pkg.parts.clone();
        // 되돌리면 넣은 그림과 차트가 파일에 남지 않는다.
        for _ in 0..6 { b.turn(false).unwrap(); }
        let p = again(&b).pkg;
        assert_eq!((b.dirty(), p.list().iter().any(|n| n.contains("media") || n.contains("drawing") || n == "c_1.xml"), p.text("[Content_Types].xml").unwrap().as_str()), (false, false, types));
        for _ in 0..6 { b.turn(true).unwrap(); }
        assert_eq!(b.pkg.parts, full);
        assert_eq!(figs(&again(&b)).len(), 3);
    }

    #[test]
    fn locked_objects_stay() {
        let mut b = book(r#"<sheetData/><sheetProtection sheet="1" objects="1"/><drawing r:id="d1"/>"#, &[]);
        assert!(b.edit(&json!({ "sheet": 0, "fig": { "n": 0, "id": "2", "del": true } })).unwrap_err().contains("보호된"));
    }
}
