//! 엑셀과 워드에 서식까지 붙여 넣을 수 있는 HTML 표

use super::{Look, Sheet, Side};
use crate::md::esc;
use std::collections::HashMap;
use std::fmt::Write;

/// 엑셀은 투명도가 있는 색을 모른다. 흰 종이에 놓인 색으로 바꾼다.
fn hex(c: u32) -> String {
    let a = c & 255;
    let mix = |s: u32| ((c >> s & 255) * a + 255 * (255 - a) + 127) / 255;
    format!("#{:02x}{:02x}{:02x}", mix(24), mix(16), mix(8))
}
/// 글자의 모양
fn font(l: &Look) -> String {
    let mut o = format!("font-size:{}pt;", (l.size * 7.5).round() / 10.0);
    if let Some(f) = &l.font { let _ = write!(o, "font-family:'{}';", f.replace(['\'', ';'], "")); }
    if let Some(c) = l.fg { let _ = write!(o, "color:{};", hex(c)); }
    if l.bold { o += "font-weight:700;" }
    if l.italic { o += "font-style:italic;" }
    match (l.under, l.strike) { (true, true) => o += "text-decoration:underline line-through;", (true, _) => o += "text-decoration:underline;", (_, true) => o += "text-decoration:line-through;", _ => {} }
    o
}

impl Sheet {
    /// 보이는 칸만 넣는다. `at`과 `head`는 `copy`와 같다.
    /// shortcut: 2만 칸이 넘으면 없다. 그보다 큰 서식 있는 표가 필요해지면 엑셀의 이진 형식으로 넣어야 한다.
    pub fn html(&self, at: [u32; 4], head: Option<u32>) -> Option<String> {
        let end = at[2].min(self.ends[0].max(at[0]));
        let cols: Vec<u32> = (at[1]..=at[3].min(self.ends[1].max(at[1]))).filter(|c| self.cols.size(*c) > 0.0).collect();
        if cols.len() as u64 * (end - at[0] + 1) as u64 > 20_000 { return None }
        // 합친 칸은 보이는 첫 자리에 한 번만 넣는다.
        let mut over = HashMap::new();
        for m in self.merges.iter().filter(|m| m[0] <= end && m[2] >= at[0] && m[1] <= at[3] && m[3] >= at[1]) {
            let wide: Vec<u32> = cols.iter().copied().filter(|c| (m[1]..=m[3]).contains(c)).collect();
            let (top, low) = (m[0].max(at[0]), m[2].min(end));
            for r in top..=low { for c in &wide { over.insert((r, *c), (r == top && *c == wide[0]).then_some((low - top + 1, wide.len(), m))); } }
        }
        let mut o = String::from("<table style=\"border-collapse:collapse\">");
        for i in head.map(|_| None).into_iter().chain((at[0]..=end).map(Some)) {
            o += "<tr>";
            for c in &cols {
                let span = i.and_then(|i| over.get(&(i, *c)));
                if matches!(span, Some(None)) { continue }
                let (r, k) = match i { Some(i) => self.base(i, *c), None => (head?, *c) };
                let v = if i.is_none() { self.val(r, k) } else { self.at(r, k) };
                let s = v.as_ref().map_or_else(|| self.col_look.iter().find(|l| (l.0..=l.1).contains(c)).map_or(0, |l| l.2), |v| v.s);
                let l = self.look(s);
                o += "<td";
                let mut line = l.line;
                if let Some(Some((down, wide, m))) = span {
                    let _ = write!(o, " rowspan=\"{down}\" colspan=\"{wide}\"");
                    // 합친 칸의 오른쪽과 아래 테두리는 마지막 칸에 적혀 있다.
                    if let Some(e) = self.cell(m[2], m[3]) { let e = self.look(e.s).line; (line[1], line[3]) = (line[1].or(e[1]), line[3].or(e[3])) }
                }
                let (num, mid) = v.as_ref().map_or((false, false), |v| (v.num.is_some(), v.mid));
                let mut css = font(l);
                if let Some(b) = l.bg { let _ = write!(css, "background:{};", hex(b)); }
                css += match l.h { Side::End => "text-align:right;", Side::Mid => "text-align:center;", Side::Auto if num => "text-align:right;", Side::Auto if mid => "text-align:center;", _ => "" };
                css += match l.v { Side::Mid => "vertical-align:middle;", Side::Start => "vertical-align:top;", _ => "vertical-align:bottom;" };
                if !l.wrap { css += "white-space:nowrap;" }
                for (side, b) in ["left", "right", "top", "bottom"].iter().zip(line) { if let Some((w, cut, c)) = b { let _ = write!(css, "border-{side}:{w}px {} {};", if cut { "dashed" } else { "solid" }, hex(c)); } }
                let text = v.as_ref().map_or("".into(), |v| self.said(v));
                // 0으로 시작하는 번호가 엑셀에 붙일 때 숫자로 바뀌지 않게 한다.
                if !num && !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b".,-".contains(&b)) { css += "mso-number-format:'\\@';" }
                let _ = write!(o, " style=\"{}\">", esc(&css));
                let put = |o: &mut String, t: &str| *o += &esc(t).replace("\r\n", "\n").replace('\n', "<br style=\"mso-data-placement:same-cell\">");
                match v.as_ref().and_then(|v| v.rich).filter(|_| !num) {
                    Some(l) => { let mut from = 0; for (n, l) in l { let _ = write!(o, "<span style=\"{}\">", esc(&font(l))); put(&mut o, text.get(from..from + n).unwrap_or("")); o += "</span>"; from += n } }
                    None => put(&mut o, &text),
                }
                o += "</td>";
            }
            o += "</tr>";
        }
        Some(o + "</table>")
    }
}

#[cfg(test)]
#[test]
fn tables_keep_their_looks() {
    let head = r#"{"cols":[[2,2,0,0]],"defW":60,"defH":20,"merges":[[1,0,2,1]],"grid":true,"maxR":3,"maxC":3}"#;
    let body = format!("{head}\n[[0,[[0,1,\"이름\",0],[1,0,\"0012\",0],[2,0,\"숨은 열\",0],[3,0,\"1,200\",1,1200.0]]],[1,[[0,1,\"둘\\n줄\",0]]],[2,[[1,2,\"\",0]]],[3,[[0,0,\"가<나\",0,null,null,null,\"<span style=\\\"\\\">가&lt;</span><span style=\\\"font-weight:700;\\\">나</span>\"]]]]");
    let looks = [Look::default(), Look::over(&Look::default(), "background:#ddeeff;font-weight:700;font-family:'맑은 고딕';border-left:1px solid #000000;align-items:center"), Look::over(&Look::default(), "border-right:2px dashed rgba(255,0,0,0.5)")];
    let s = Sheet::parse(body.as_bytes(), &looks).unwrap();
    let h = s.html([0, 0, 3, 3], None).unwrap();
    let cells: Vec<&str> = h.split("<td").skip(1).collect();
    assert_eq!((h.matches("<tr>").count(), cells.len()), (4, 9), "{h}");
    for w in ["background:#ddeeff;", "font-weight:700;", "font-family:'맑은 고딕';", "border-left:1px solid #000000;", "vertical-align:middle;", ">이름<", "font-size:11pt;"] { assert!(cells[0].contains(w), "{w} {}", cells[0]) }
    assert!(cells[1].contains("mso-number-format:'\\@';") && cells[2].contains("text-align:right;") && !cells[2].contains("mso-") && !h.contains("숨은 열"));
    assert!(cells[3].contains("rowspan=\"2\" colspan=\"2\"") && cells[3].contains("둘<br style=\"mso-data-placement:same-cell\">줄") && cells[3].contains("border-right:2px dashed #ff8080;"), "{}", cells[3]);
    assert!(cells[6].contains("가&lt;</span><span") && cells[6].contains("font-weight:700;\">나</span>"), "{}", cells[6]);
    // 머리글 행을 앞에 더하고, 너무 크면 글자만 넣는다.
    assert!(s.html([3, 0, 3, 0], Some(0)).unwrap().contains(">이름</td></tr><tr>"));
    let big = Sheet::parse(r#"{"cols":[],"defW":60,"defH":20,"merges":[],"grid":true,"maxR":9999,"maxC":9}
[[0,[[0,0,"가",0]]]]"#.as_bytes(), &looks).unwrap();
    assert!(big.html([0, 0, 9999, 9], None).is_none());
}
