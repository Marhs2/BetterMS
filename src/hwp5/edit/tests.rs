use super::super::{units, Cur, Rec};
use super::*;
use crate::hwpx::shake::{agree, dice, spell, wild};
use crate::ole::Ole;
use serde_json::json;

/// 견본 폴더(`HWP_DIR`)의 문서들. 없으면 코드로 만든 것만 본다.
fn samples() -> Vec<(String, Vec<u8>)> {
    let dir = std::env::var("HWP_DIR").ok().and_then(|d| std::fs::read_dir(d).ok());
    let mut l: Vec<_> = dir.into_iter().flatten().flatten().filter_map(|f| Some((f.file_name().to_string_lossy().into_owned(), std::fs::read(f.path()).ok()?))).collect();
    l.sort();
    l
}
fn load(b: &[u8]) -> Option<(Hwp, Value)> { super::super::open(1, Ole::open(b.to_vec())?, true).ok() }

// ───────────── 견본 ─────────────

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
fn le(l: &[u16]) -> Vec<u8> { l.iter().flat_map(|u| u.to_le_bytes()).collect() }
fn le4(l: &[u32]) -> Vec<u8> { l.iter().flat_map(|u| u.to_le_bytes()).collect() }
fn named(s: &str) -> Vec<u8> { [le(&[wide(s).len() as u16]), le(&wide(s))].concat() }
/// 컨트롤이 글에서 차지하는 여덟 칸
fn slot(code: u16, id: &str) -> Vec<u16> {
    let b: Vec<u8> = id.bytes().rev().collect();
    vec![code, u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]), 0, 0, 0, 0, code]
}
#[derive(Default)]
struct Line { shape: u16, style: u8, brk: u8, text: Vec<u16>, runs: Vec<u32>, marks: Vec<u32>, ctrls: Vec<u8> }

fn line(o: &mut Vec<u8>, level: u16, last: bool, l: Line) {
    let (mut mask, mut i) = (0u32, 0);
    while let Some(u) = l.text.get(i) {
        if *u < 32 { mask |= 1 << u }
        i += if matches!(u, 1..=9 | 11 | 12 | 14..=23) { 8 } else { 1 };
    }
    let runs = if l.runs.is_empty() { vec![0, 0] } else { l.runs };
    let n = l.text.len() as u32 + 1;
    body::push(o, 66, level, &[le4(&[n | (last as u32) << 31, mask]), le(&[l.shape]), vec![l.style, l.brk], le(&[runs.len() as u16 / 2, l.marks.len() as u16 / 3, 1]), le4(&[0x8000_0000]), vec![0; 2]].concat());
    if n > 1 { body::push(o, 67, level + 1, &le(&[l.text, vec![13]].concat())) }
    body::push(o, 68, level + 1, &le4(&runs));
    body::push(o, 69, level + 1, &le4(&[0, 0, 1000, 1000, 850, 600, 0, 42520, 0x60000]));
    if !l.marks.is_empty() { body::push(o, 70, level + 1, &le4(&l.marks)) }
    o.extend(l.ctrls);
}
fn say(o: &mut Vec<u8>, level: u16, last: bool, s: &str) { line(o, level, last, Line { text: wide(s), ..Line::default() }) }
fn common(id: &str, attr: u32, w: u32, h: u32) -> Vec<u8> { [id.bytes().rev().collect(), le4(&[attr, 0, 0, w, h, 0]), le(&[283; 4]), le4(&[7, 0]), vec![0; 2]].concat() }

/// 구역 설정, 머리말, 링크, 표, 그림, 각주가 든 두 쪽짜리 문서
pub(crate) fn sample() -> Vec<u8> {
    let mut info = vec![];
    let mut add = |t: u16, l: u16, d: Vec<u8>| body::push(&mut info, t, l, &d);
    add(16, 0, [le(&[1, 1, 1, 1, 1, 1, 1]), le4(&[0, 0, 24])].concat());
    add(17, 0, le4(&[1, 1, 1, 1, 1, 1, 1, 1, 2, 3, 1, 1, 0, 3, 3, 0, 0, 0]));
    add(18, 1, [le(&[1, 1]), named("png")].concat());
    for _ in 0..7 { add(19, 1, [vec![1], named("바탕")].concat()) }
    for kind in [0u8, 1] { add(20, 1, [vec![0; 2], [kind, 1, 0, 0, 0, 0].repeat(4), vec![1, 0, 0, 0, 0, 0], vec![0; 8]].concat()) }
    for (size, attr, ink) in [(1000, 0, 0), (1600, 2, 0), (1000, 4, 0x00c1_6305)] {
        add(21, 1, [vec![0; 14], vec![100; 7], vec![0; 7], vec![100; 7], vec![0; 7], le4(&[size, attr]), vec![10, 10], le4(&[ink, ink, u32::MAX, 0xb2b2b2]), le(&[1]), le4(&[0])].concat());
    }
    add(22, 1, vec![0; 8]);
    add(23, 1, [(0..7).flat_map(|i| [le4(&[12]), le(&[0, 50]), le4(&[u32::MAX]), named(&format!("^{}.", i + 1))].concat()).collect::<Vec<_>>(), le(&[0]), le4(&[1; 7]), [le4(&[8]), le(&[0, 50]), le4(&[u32::MAX]), le(&[0])].concat().repeat(3), le4(&[1; 3])].concat());
    // 양쪽, 가운데, 왼쪽 맞춤
    for align in [0u32, 3, 1] { add(25, 1, [le4(&[0x80 | align << 2, 0, 0, 0, 0, 0, 160]), le(&[0, 0, 1, 0, 0, 0, 0]), le4(&[0, 0, 160, 0])].concat()) }
    for (i, (name, para, chr)) in [("바탕글", 0, 0), ("개요 1", 1, 1), ("본문", 2, 0)].into_iter().enumerate() { add(26, 1, [named(name), named(""), vec![0, if i == 1 { 0 } else { i as u8 }], le(&[1042, para, chr, 0])].concat()) }
    add(30, 0, le4(&[0]));

    let mut b = vec![];
    let mut kids = vec![];
    body::push(&mut kids, 71, 1, &[b"dces".to_vec(), le4(&[0]), le(&[1134, 0, 0]), le4(&[8000]), le(&[1, 0, 0, 0, 0]), vec![0; 17]].concat());
    body::push(&mut kids, 73, 2, &le4(&[59528, 84188, 8504, 8504, 5668, 4252, 4252, 4252, 0, 0]));
    for _ in 0..2 { body::push(&mut kids, 74, 2, &[vec![0; 8], le(&[0x29, 1, 0, 0, 850, 567, 283]), vec![0, 1], vec![0; 4]].concat()) }
    for _ in 0..3 { body::push(&mut kids, 75, 2, &[le4(&[1]), le(&[1417; 4]), le(&[1])].concat()) }
    body::push(&mut kids, 71, 1, &[b"dloc".to_vec(), le(&[0x1004, 0]), vec![0; 8]].concat());
    body::push(&mut kids, 71, 1, &[b"daeh".to_vec(), le4(&[0])].concat());
    body::push(&mut kids, 72, 2, &[le(&[1]), vec![0; 6], le4(&[42520, 4252]), vec![0; 18]].concat());
    say(&mut kids, 2, true, "머리말 글");
    line(&mut b, 0, false, Line { shape: 1, style: 1, brk: 3, text: [slot(2, "secd"), slot(2, "cold"), slot(16, "head"), wide("업무 보고서")].concat(), runs: vec![0, 1], ctrls: kids, ..Line::default() });
    line(&mut b, 0, false, Line { text: wide("이 문서는 시험 문서입니다. 😀 <가나> & 다라"), runs: vec![0, 0, 6, 1, 8, 0], marks: vec![9, 15, 2 << 24 | 0x00ffff], ..Line::default() });
    let mut kids = vec![];
    body::push(&mut kids, 71, 1, &[b"klh%".to_vec(), le4(&[0x8800]), vec![0], named("http\\://example.com;1;0;0;"), le4(&[77, 0])].concat());
    line(&mut b, 0, false, Line { text: [wide("자세한 것은 "), slot(3, "%hlk"), wide("누리집"), slot(4, "\0hlk"), wide("에 있습니다.")].concat(), runs: vec![0, 0, 7, 2, 18, 0], ctrls: kids, ..Line::default() });

    let mut kids = vec![];
    body::push(&mut kids, 71, 1, &common("tbl ", 0x082a_2311, 42000, 3846));
    body::push(&mut kids, 77, 2, &[le4(&[6]), le(&[3, 3, 0, 510, 510, 141, 141, 2, 3, 3, 2, 0])].concat());
    for (r, c, cs, t) in [(0, 0, 2, "구분"), (0, 2, 1, "비고"), (1, 0, 1, "가"), (1, 1, 1, "나"), (1, 2, 1, "다"), (2, 0, 1, "라"), (2, 1, 1, ""), (2, 2, 1, "마")] {
        body::push(&mut kids, 72, 2, &[le(&[1]), le4(&[1 << 21]), le(&[0, c, r, cs, 1]), le4(&[14000 * cs as u32, 1282]), le(&[510, 510, 141, 141, 2]), le4(&[14000 * cs as u32]), vec![0; 9]].concat());
        say(&mut kids, 2, true, t);
    }
    line(&mut b, 0, false, Line { text: slot(11, "tbl "), ctrls: kids, ..Line::default() });

    let mut kids = vec![];
    body::push(&mut kids, 71, 1, &common("gso ", 0x042a_2311, 6000, 3000));
    let one = [1f64, 0.0, 0.0, 0.0, 1.0, 0.0].map(f64::to_le_bytes).concat();
    body::push(&mut kids, 76, 2, &[b"cip$cip$".to_vec(), vec![0; 8], le(&[0, 1]), le4(&[6000, 3000, 6000, 3000, 0x2408_0000]), vec![0; 2], le4(&[3000, 1500]), le(&[1]), one.repeat(3)].concat());
    body::push(&mut kids, 85, 3, &[vec![0; 12], le4(&[0, 0, 6000, 0, 6000, 3000, 0, 3000, 0, 0, 75, 75]), vec![0; 11], le(&[1]), vec![0], le4(&[9, 0, 6000, 3000]), vec![0]].concat());
    line(&mut b, 0, false, Line { text: slot(11, "gso "), ctrls: kids, ..Line::default() });

    let mut kids = vec![];
    body::push(&mut kids, 71, 1, &[b"  nf".to_vec(), le4(&[1]), le(&[0, 41]), le4(&[0, 0])].concat());
    body::push(&mut kids, 72, 2, &[le(&[1]), vec![0; 14]].concat());
    say(&mut kids, 2, true, "각주 글");
    line(&mut b, 0, false, Line { shape: 2, style: 2, text: [wide("각주가"), slot(17, "fn  "), wide(" 있고\n탭"), vec![9, 4000, 0, 256, 0, 0, 0, 9], wide("뒤")].concat(), ctrls: kids, ..Line::default() });
    line(&mut b, 0, false, Line { brk: 4, text: wide("둘째 쪽"), ..Line::default() });
    line(&mut b, 0, true, Line::default());

    let mut head = b"HWP Document File".to_vec();
    head.resize(256, 0);
    head[32..40].copy_from_slice(&le4(&[0x0501_0001, 1]));
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\0\0\0\x0cIDATx\x9cc\x88\x9a\xf6\x1f\0\x03\xed\x02,\xc3\x9c\xdb\xdc\0\0\0\0IEND\xaeB`\x82";
    let pack = |b: &[u8]| deflate(b).unwrap();
    let raw = crate::ole::tests::build(&[("FileHeader", head), ("DocInfo", pack(&info)), ("BodyText/Section0", pack(&b)), ("BinData/BIN0001.png", pack(png)), ("PrvText", le(&wide("업무 보고서\r\n")))]);
    // 시험용으로 이은 것을 제대로 된 그릇에 다시 담는다.
    Ole::open(raw).unwrap().write(&[])
}

#[test]
fn every_section_comes_back_the_same() {
    for (name, b) in samples() {
        let Some((mut h, v)) = load(&b) else { println!("{name}: 안 열림 {}", Ole::open(b).map_or(String::new(), |o| super::super::open(1, o, true).err().unwrap_or_default())); continue };
        if let Some(no) = h.no { println!("{name}: {no}"); continue }
        let t = std::time::Instant::now();
        let n = v["sections"].as_array().unwrap().len();
        let bad: Vec<_> = (0..n).filter_map(|s| h.unfold(s).err()).collect();
        if !bad.is_empty() { println!("{name}: {bad:?}"); continue }
        let fold = t.elapsed();
        agree(&v, &spell(&mut h.inner));
        let all: String = h.inner.pkg.parts.values().map(String::as_str).collect();
        let odd = all.matches("d=\"206c6274").count() - all.matches("<tbl d=").count();
        if odd > 0 { println!("{name}: 풀지 않은 표 {odd}") }
        if fold.as_millis() > 300 { println!("{name}: {fold:?}, {:?}", t.elapsed()) }
    }
}

/// 고친 것을 보고, 저장한 것을 다시 열어도 같은지, 다 되돌리면 처음과 같은지 본다.
fn done(asks: &[Value]) -> (String, Value) {
    let b = sample();
    let (mut h, first) = load(&b).unwrap();
    let mut o = Value::Null;
    for a in asks { o = h.edit(a).unwrap_or_else(|e| panic!("{a}: {e}")); }
    let v = whole(&mut h);
    for _ in asks { h.turn(false).unwrap(); }
    assert!(h.media.new.is_empty() && h.view()().unwrap() == first);
    for _ in asks { h.turn(true).unwrap(); }
    assert_eq!(h.view()().unwrap(), v);
    (v["sections"][0]["html"].as_str().unwrap().into(), o["at"].clone())
}
/// 화면과 자리가 맞고, 저장한 것이 화면과 같은 문서인지 보고 화면을 돌려준다.
fn whole(h: &mut Hwp) -> Value {
    let v = h.view()().unwrap();
    agree(&v, &spell(&mut h.inner));
    tidy(h);
    let b = h.bytes().unwrap();
    let (mut again, w) = load(&b).unwrap();
    assert!(again.no.is_none());
    assert_eq!(v["sections"], w["sections"]);
    for s in 0..w["sections"].as_array().unwrap().len() { again.unfold(s).unwrap() }
    // 고치지 않은 흐름은 그대로다.
    for p in h.media.ole.list().filter(|p| !h.media.new.keys().any(|n| n.to_lowercase() == **p) && *p != "prvtext") { assert_eq!(h.media.ole.read(p), again.media.ole.read(p), "{p}") }
    v
}

/// 레코드에 적힌 수들이 실제와 맞는지 본다. 한글이 적은 문서는 모두 이렇다.
fn tidy(h: &Hwp) {
    let info = h.plain("DocInfo");
    let info = records(&info).0;
    let maps = info.iter().find(|r| r.tag == 17).unwrap().data;
    let n = |t: u16| info.iter().filter(|r| r.tag == t).count() as u32;
    let count = |i: usize| Cur(&maps[i * 4..]).u32();
    assert_eq!([18, 20, 21, 23, 24, 25, 26].map(n), [0, 8, 9, 11, 12, 13, 14].map(count));
    assert_eq!(n(19), (1..8).map(count).sum::<u32>());
    let tags: Vec<u16> = info.iter().map(|r| r.tag).filter(|t| (16..27).contains(t)).collect();
    assert!(tags.is_sorted());
    for (path, b) in h.media.new.iter().filter(|p| p.0.starts_with("BodyText/")) {
        let l = records(b).0;
        for (i, r) in l.iter().enumerate() {
            let kids: Vec<&Rec> = l[i + 1..].iter().take_while(|k| k.level > r.level).filter(|k| k.level == r.level + 1).collect();
            if r.tag == 72 {
                let n = l[i + 1..].iter().take_while(|k| k.level == r.level && k.tag == 66 || k.level > r.level).filter(|k| k.level == r.level).count();
                assert_eq!(Cur(r.data).u16() as usize, n, "{path} {i}");
            }
            if r.tag == 77 {
                let cells: Vec<&Rec> = l[i + 1..].iter().take_while(|k| k.level >= r.level).filter(|k| k.level == r.level && k.tag == 72).collect();
                let at = |o: usize| Cur(&r.data[o..]).u16() as usize;
                let sum: usize = (0..at(4)).map(|n| at(18 + n * 2)).sum();
                assert_eq!(sum, cells.len());
                let area: usize = cells.iter().map(|c| Cur(&c.data[12..]).u16() as usize * Cur(&c.data[14..]).u16() as usize).sum();
                assert!(area <= at(4) * at(6), "{path} {i}");
            }
            if r.tag != 66 { continue }
            let mut c = Cur(r.data);
            let (size, mask, shape, style, _, runs, marks) = (c.u32(), c.u32(), c.u16(), c.u8(), c.u8(), c.u16(), c.u16());
            let find = |t: u16| kids.iter().find(|k| k.tag == t).map_or(&[][..], |k| k.data);
            let text: Vec<u16> = units(find(67)).collect();
            assert_eq!(size & 0x7fff_ffff, text.len().max(1) as u32);
            let more = l[i + 1..].iter().find(|k| k.level <= r.level).is_some_and(|k| k.tag == 66 && k.level == r.level);
            assert_eq!(size >> 31 == 0, more, "{path} {i}");
            let (mut m, mut j, mut ctrls) = (0u32, 0, 0);
            while j + 1 < text.len() {
                let u = text[j];
                if u < 32 { m |= 1 << u }
                ctrls += matches!(u, 1..=3 | 11 | 12 | 14..=18 | 21..=23) as usize;
                j += if matches!(u, 1..=9 | 11 | 12 | 14..=23) { assert_eq!(text[j + 7], u); 8 } else { 1 };
            }
            assert!(mask == m && ctrls <= kids.iter().filter(|k| k.tag == 71).count(), "{path} {i} {mask:x} {m:x}");
            let runs8: Vec<(u32, u32)> = find(68).chunks_exact(8).map(|b| (Cur(b).u32(), Cur(&b[4..]).u32())).collect();
            assert!(runs as usize == runs8.len() && runs8[0].0 == 0 && runs8.windows(2).all(|w| w[0].0 < w[1].0 || w[0] == w[1]) && runs8.iter().all(|r| r.1 < count(9)), "{path} {i} {runs8:?}");
            assert!(marks as usize == find(70).len() / 12 && (shape as u32) < count(13) && (style as u32) < count(14));
            assert!(kids.iter().map(|k| k.tag).filter(|t| (67..72).contains(t)).collect::<Vec<_>>().is_sorted());
        }
    }
}

#[test]
fn typing_and_paragraphs() {
    let (t, at) = done(&[json!({ "at": [[2, 2], [2, 4]], "text": "글월<&\t끝" })]);
    assert!(t.contains("이 글월&lt;&amp;</span>") && t.contains(">끝는 </span>") && at == json!([[2, 8], [2, 8]]), "{t}");
    // 나누고, 합치고, 쪽을 넘긴다.
    let (t, at) = done(&[json!({ "at": [[2, 3], [2, 3]], "text": "\n" })]);
    assert!(t.contains("data-o=\"2,0\"") && t.contains("data-o=\"3,0\"") && at == json!([[3, 0], [3, 0]]));
    let (t, _) = done(&[json!({ "at": [[2, 27], [3, 0]], "text": "" })]);
    assert!(t.contains("누리집") && t.contains("다라"));
    let (t, _) = done(&[json!({ "at": [[2, 2], [2, 2]], "text": "\u{c}" })]);
    assert_eq!(t.matches("break").count(), sample_html().matches("break").count() + 1);
    // 표 안과 바꾸기
    let (t, _) = done(&[json!({ "at": [[6, 0], [6, 2]], "text": "새 칸\n둘째" }), json!({ "at": [[2, 0], [2, 0]], "swap": [[2, 6, 8], [2, 9, 11]], "text": "글" })]);
    assert!(t.contains(">새 칸</span>") && t.contains(">둘째</span>") && t.contains(">글입니다.</span>"));
}
/// 앱의 시험이 쓰는 견본도 이 문서다. 고치면 파일을 지우고 다시 돌린다.
#[test]
fn sample_file() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/옛공문.hwp");
    if !std::fs::exists(path).unwrap() { std::fs::write(path, sample()).unwrap() }
    assert_eq!(load(&std::fs::read(path).unwrap()).unwrap().1["sections"][0]["html"], sample_html());
}
fn sample_html() -> String { load(&sample()).unwrap().1["sections"][0]["html"].as_str().unwrap().into() }

#[test]
fn looks_and_lists() {
    let at = json!([[2, 2], [2, 4]]);
    let (t, _) = done(&[json!({ "at": at, "look": { "b": true, "i": true, "u": true, "strike": true, "size": 20, "color": "ff0000", "mark": "yellow", "font": "맑은 고딕", "up": "super" } })]);
    let bit = t.split("data-o=\"2,2\"").nth(1).unwrap().split("</").next().unwrap();
    for w in ["맑은 고딕", "font-weight:700", "italic", "underline", "line-through", "color:#ff0000", ">문서"] { assert!(bit.contains(w), "{w}: {bit}") }
    assert!(t.contains("background:#ffff00") || t.contains("background-color:#ffff00"));
    let (t, _) = done(&[json!({ "at": at, "para": { "align": "right", "line": 2.0 } }), json!({ "at": at, "para": { "list": "bullet" } }), json!({ "at": [[13, 0], [13, 0]], "para": { "list": "number" } }), json!({ "at": [[14, 0], [14, 0]], "para": { "style": "개요 1" } })]);
    assert!(t.contains("text-align:right") && t.contains("line-height:2.000") && t.contains("●") && t.contains("1."), "{t}");
}

#[test]
fn tables_links_and_pictures() {
    let cell = |p: u32| json!([[p, 0], [p, 0]]);
    let rows = |t: &str| t.matches("<tr").count();
    for (what, n) in [("row-above", 4), ("row-below", 4), ("row-del", 2), ("col-left", 3), ("col-right", 3), ("col-del", 3), ("del", 0)] {
        let (t, _) = done(&[json!({ "at": cell(7), "table": { "do": what } })]);
        assert_eq!(rows(&t), n, "{what}");
    }
    let (t, _) = done(&[json!({ "at": [[7, 0], [8, 0]], "table": { "do": "merge" } }), json!({ "at": cell(7), "table": { "do": "fill", "color": "FFEE00" } }), json!({ "at": cell(7), "table": { "do": "edge", "kind": "box" } })]);
    assert!(t.contains("#ffee00"), "{t}");
    let (t, _) = done(&[json!({ "at": [[2, 3], [2, 3]], "table": { "do": "new", "rows": 2, "cols": 3 } })]);
    assert_eq!(rows(&t), 5);
    let (t, _) = done(&[json!({ "at": [[2, 2], [2, 4]], "link": "https://a.kr/?a;b" })]);
    assert!(t.contains("href=\"https://a.kr/?a;b\"") && t.contains("http://example.com"), "{t}");
}

#[test]
fn what_cannot_be_edited_stays() {
    let try_it = |flags: u8, want: &str| {
        let o = Ole::open(sample()).unwrap();
        let mut head = o.read("FileHeader").unwrap();
        head[36] |= flags;
        let b = o.write(&[("FileHeader".into(), head)]);
        let (mut h, _) = load(&b).unwrap();
        let e = h.edit(&json!({ "at": [[2, 0], [2, 0]], "text": "가" })).unwrap_err();
        assert!(e.contains(want), "{e}");
        assert_eq!(Ole::open(h.bytes().unwrap()).unwrap().read("BodyText/Section0"), o.read("BodyText/Section0"));
    };
    try_it(1 << 7, "전자 서명");
    // 메모가 달린 자리는 지우지 못하고, 다른 곳은 고친다.
    let o = Ole::open(sample()).unwrap();
    let mut t = inflate(&o.read("BodyText/Section0").unwrap(), MAX).0;
    while let Some(i) = t.windows(4).position(|w| w == b"klh%") { t[i..i + 4].copy_from_slice(b"em%%") }
    let (mut h, _) = load(&o.write(&[("BodyText/Section0".into(), deflate(&t).unwrap())])).unwrap();
    assert!(h.edit(&json!({ "at": [[3, 5], [3, 14]], "text": "" })).unwrap_err().contains("메모") && h.media.new.is_empty());
    h.edit(&json!({ "at": [[3, 0], [3, 0]], "text": "가" })).unwrap();
    let see: Vec<u16> = units(&Ole::open(h.bytes().unwrap()).unwrap().read("PrvText").unwrap()).collect();
    assert!(String::from_utf16(&see).unwrap().starts_with("업무 보고서\r\n이 문서는 시험 문서입니다. 😀 <가나> & 다라\r\n가자세한 것은 누리집에 있습니다.\r\n<구분><비고>\r\n<가><나><다>\r\n<라><><마>\r\n\r\n각주가 있고탭\t뒤\r\n"));
    // 고친 것이 없으면 바이트까지 그대로다.
    let b = sample();
    let (h, _) = load(&b).unwrap();
    assert!(h.bytes().unwrap() == b);
}

/// 아무렇게나 고쳐도 자리가 맞고, 저장한 것이 다시 열리고, 다 되돌리면 처음과 같다.
#[test]
fn random_edits_come_back() {
    let runs = std::env::var("FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
    let mut all = vec![("견본".to_string(), sample())];
    all.extend(samples().into_iter().filter(|s| s.1.len() < 400_000));
    for (name, b) in all {
        let Some((h, first)) = load(&b) else { continue };
        if h.no.is_some() { continue }
        for seed in 1..=runs {
            let (mut h, _) = load(&b).unwrap();
            let mut roll = dice(seed);
            if (0..first["sections"].as_array().unwrap().len()).any(|s| h.unfold(s).is_err()) { continue }
            let mut at = agree(&first, &spell(&mut h.inner));
            let (mut n, mut mark) = (0, Value::Null);
            for _ in 0..40 {
                let ask = wild(&at, &mut roll, [&Value::Null, &mark]);
                if ask["take"].is_object() { mark = h.copy(&ask).unwrap()["mark"].clone(); continue }
                match h.edit(&ask) {
                    Ok(o) => { n += 1; assert!(o["at"][1][1].is_u64()); at = agree(&whole(&mut h), &spell(&mut h.inner)); }
                    Err(e) => assert!(["표", "링크", "메모", "옛 형식", "여백"].iter().any(|w| e.contains(w)), "{name} {ask}: {e}"),
                }
            }
            for _ in 0..n { h.turn(false).unwrap(); }
            assert!(h.media.new.is_empty() && h.view()().unwrap() == first, "{name}");
        }
    }
}

/// 복사하면 다른 종류의 문서에도 서식이 옮겨 가고, 우리끼리만 아는 값은 새지 않는다. 용지는 바뀌고, 옮길 수 없는 것은 조용히 빠지지 않는다.
#[test]
fn copies_and_page_setup() {
    let (mut h, _) = load(&sample()).unwrap();
    h.edit(&json!({ "at": [[2, 0], [2, 3]], "look": { "b": true, "color": "FF0000" } })).unwrap();
    let c = h.copy(&json!({ "at": [[0, 0], [2, 3]], "take": {} })).unwrap();
    let html = c["html"].as_str().unwrap();
    assert!(html.contains("업무 보고서") && html.contains("font-weight:bold") && html.to_uppercase().contains("FF0000"), "{html}");
    let path = format!("{}/tests/samples/공문.hwpx", env!("CARGO_MANIFEST_DIR"));
    let mut w = Hwpx::new(Package::open(9, std::fs::read(path).unwrap()).unwrap());
    w.edit(&json!({ "at": [[0, 0], [0, 0]], "paste": { "clip": c["mark"] } })).unwrap();
    let t = w.pkg.text("Contents/section0.xml").unwrap();
    assert!(t.contains("업무 보고서") && !t.contains(" d=\"") && !w.pkg.text(HEADER).unwrap().contains(" d=\""));
    // 같은 문서에서는 있는 그대로 붙고, 다른 옛 문서에도 붙는다.
    let (mut other, _) = load(&sample()).unwrap();
    other.inner.pkg.id = 2;
    for h in [&mut h, &mut other] {
        h.edit(&json!({ "at": [[0, 0], [0, 0]], "paste": { "clip": c["mark"] } })).unwrap();
        tidy(h);
        let v = whole(h);
        let t = v["sections"][0]["html"].as_str().unwrap();
        assert_eq!(t.matches("업무 보고서").count(), 2, "{}", &t[..3000.min(t.len())]);
    }
    h.edit(&json!({ "at": [[0, 0], [0, 0]], "paper": { "size": [500.0, 700.0], "wide": true, "ml": 40.0 } })).unwrap();
    let (_, v) = load(&h.bytes().unwrap()).unwrap();
    let s = &v["sections"][0];
    assert_eq!(["w", "h", "ml"].map(|k| s[k].as_f64().unwrap().round()), [700.0, 500.0, 40.0]);
    let was = h.bytes().unwrap();
    for ask in [json!({ "memo": { "do": "add", "text": "말" } }), json!({ "first": true }), json!({ "field": "PAGE" }), json!({ "number": "bottom-center" })] {
        let mut ask = ask;
        ask["at"] = json!([[1, 0], [1, 1]]);
        assert!(h.edit(&ask).unwrap_err().contains("옛 형식"), "{ask}");
    }
    assert!(h.bytes().unwrap() == was);
}
