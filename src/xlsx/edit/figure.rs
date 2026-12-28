//! 시트 위의 그림과 도형, 차트를 옮기고 크기를 바꾸고 지운다. 놓인 자리만 고치고 나머지 원문은 그대로 둔다.

use super::*;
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

impl Book {
    /// `ask`: { n, id, del } 또는 `moved`가 받는 것. `join`이면 바로 앞에서 옮긴 것과 한 번에 되돌린다.
    pub(super) fn figure(&mut self, i: usize, ask: &Value) -> Res<Value> {
        let sheet = self.text(i)?;
        let shut = look::piece(&sheet, "sheetProtection").and_then(|(a, _)| tag(&sheet, a)).is_some_and(|t| is_true(attr(t.attrs, "sheet")) && is_true(attr(t.attrs, "objects")));
        if shut { return Err("보호된 시트입니다. Excel에서 보호를 풀어야 고칠 수 있습니다.".into()) }
        let gone = "그림이 그사이에 바뀌었습니다. 다시 골라 주세요.";
        let (a, b) = look::piece(&sheet, "drawing").ok_or(gone)?;
        let id = tree(&sheet[a..b])?.first().and_then(|d| d.a("id")).ok_or(ODD)?;
        let path = self.pkg.rels(&self.sheets[i].path).get(&id).ok_or(ODD)?.target.clone();
        let text = self.pkg.text(&path).ok_or(ODD)?;
        let raw = *anchors(&text).get(ask["n"].as_u64().unwrap_or(u64::MAX) as usize).filter(|r| anchor_id(r).as_deref() == ask["id"].as_str()).ok_or(gone)?;
        let from = raw.as_ptr() as usize - text.as_ptr() as usize;
        let new = if ask["del"] == true { String::new() } else { moved(raw, ask)? };
        let t = [&text[..from], &new, &text[from + raw.len()..]].concat();
        let [r, c] = [0, 2].map(|k| ask["at"][k].as_u64().unwrap_or(0) as u32);
        let at = [r, c, r, c];
        let was = self.pkg.parts.insert(path.clone(), t).map(|t| Packed::new(&t));
        // 저장한 모습에 더하면 저장할 것이 없다고 여기게 된다.
        let joins = ask["join"] == true && self.edit.saved != Some(self.edit.undo.len()) && self.edit.undo.last().is_some_and(|s| s.cells.is_empty() && s.parts.len() == 1 && s.parts[0].0 == path);
        if joins { self.edit.redo.clear() } else { self.push(Step { sheet: i, at, cells: vec![], parts: vec![(path, was)], moved: Value::Null }) }
        Ok(self.state(i, at))
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{book, read};
    use super::*;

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
    fn locked_objects_stay() {
        let mut b = book(r#"<sheetData/><sheetProtection sheet="1" objects="1"/><drawing r:id="d1"/>"#, &[]);
        assert!(b.edit(&json!({ "sheet": 0, "fig": { "n": 0, "id": "2", "del": true } })).unwrap_err().contains("보호된"));
    }
}
