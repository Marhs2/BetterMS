use super::*;

fn sample() -> Deck {
    let b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/발표연습.pptx")).unwrap();
    Deck::new(Package::open(1, b).unwrap(), false)
}
/// 슬라이드마다 문단의 글
fn said_in(d: &Deck) -> Vec<Vec<String>> {
    d.paths().unwrap().iter().map(|p| {
        let t = d.pkg.text(p).unwrap();
        places(&t, "p").unwrap().iter().map(|l| tree(&t[l.a..l.b]).unwrap()[0].kids.iter().map(said).collect()).collect()
    }).collect()
}
fn html(d: &Deck) -> Vec<String> {
    let v = super::super::open(&d.pkg.snap(), true).unwrap();
    v["slides"].as_array().unwrap().iter().map(|s| s["html"].as_str().unwrap().to_string()).collect()
}

#[test]
fn every_seat_names_the_letter_it_shows() {
    let d = sample();
    let (all, mut seen) = (said_in(&d), 0);
    for (n, h) in html(&d).iter().enumerate() {
        for bit in h.split("data-o=\"").skip(1) {
            let (seat, rest) = bit.split_once('"').unwrap();
            let s: Vec<usize> = seat.split(',').map(|n| n.parse().unwrap()).collect();
            let shown = crate::raw::plain(rest.split_once('>').unwrap().1.split('<').next().unwrap());
            if s.len() == 2 {
                assert_eq!(all[n][s[0] - (n << 16)].chars().skip(s[1]).take(shown.chars().count()).collect::<String>(), shown);
                seen += 1;
            }
        }
    }
    assert!(seen > 10, "{seen}");
}

#[test]
fn text_look_and_lines_change_only_their_own_place() {
    let mut p = node("<a:p><a:pPr lvl=\"1\"/><a:r><a:rPr b=\"1\"/><a:t>가&amp;나</a:t></a:r><a:br/><a:r><a:rPr><a:hlinkClick r:id=\"r1\"/></a:rPr><a:t>링크</a:t></a:r><a:endParaRPr/></a:p>");
    let out = |p: &Node| { let mut o = String::new(); p.write(&mut o); o };
    assert_eq!(count(&p), 6);
    put(&mut p, 2, "<\u{b}", false, &Value::Null);
    assert_eq!((count(&p), p.kids[1].c("t").map(|_| said(&p.kids[1]))), (8, Some("가&amp;".into())));
    assert!(out(&p).contains("<a:rPr b=\"1\"/><a:t>&lt;</a:t></a:r><a:br><a:rPr b=\"1\"/></a:br><a:r><a:rPr b=\"1\"/><a:t>나</a:t>"));
    // 링크의 끝에 쓴 글은 링크가 아니다.
    put(&mut p, 8, "끝", false, &Value::Null);
    assert!(out(&p).ends_with("<a:t>링크</a:t></a:r><a:r><a:rPr></a:rPr><a:t>끝</a:t></a:r><a:endParaRPr/></a:p>"));
    let b = divide(&mut p, 9);
    assert_eq!((count(&p), out(&b)), (9, "<a:p><a:pPr lvl=\"1\"/><a:endParaRPr></a:endParaRPr></a:p>".into()));
    cut(&mut p, 0, 9);
    assert_eq!(count(&p), 0);
}

#[test]
fn many_slides_change_in_one_step() {
    let mut d = sample();
    let was = said_in(&d);
    let l: Vec<[usize; 3]> = was.iter().enumerate().flat_map(|(n, s)| s.iter().enumerate().filter(|p| p.1.chars().count() > 1).map(move |(i, _)| [n << 16 | i, 0, 1])).collect();
    assert!(l.len() > 5 && l[l.len() - 1][0] >> 16 > 0);
    d.edit(&json!({ "at": [[0, 0], [0, 0]], "text": "바꿈", "swap": l })).unwrap();
    let want: Vec<Vec<String>> = was.iter().map(|s| s.iter().map(|t| if t.chars().count() > 1 { t.replacen(t.chars().next().unwrap(), "바꿈", 1) } else { t.clone() }).collect()).collect();
    assert_eq!(said_in(&d), want);
    d.bytes().unwrap();
    d.turn(false).unwrap();
    assert_eq!((said_in(&d), d.past.dirty()), (was, false));
}

#[test]
fn slides_and_shapes_can_go_and_come_back() {
    let mut d = sample();
    let (was, n) = (said_in(&d), d.paths().unwrap().len());
    let first = d.pkg.read(&d.paths().unwrap()[0]).unwrap();
    d.edit(&json!({ "slides": { "do": "copy", "at": 0 } })).unwrap();
    assert_eq!(said_in(&d)[1], was[0]);
    d.edit(&json!({ "slides": { "do": "add", "at": 1 } })).unwrap();
    d.edit(&json!({ "slides": { "do": "del", "at": 0 } })).unwrap();
    assert_eq!(d.paths().unwrap().len(), n + 1);
    let gone = Package::open(2, d.bytes().unwrap()).unwrap();
    assert!(!gone.list().contains(&"ppt/slides/slide1.xml".into()) && !gone.text("[Content_Types].xml").unwrap().contains("/ppt/slides/slide1.xml"));
    let clip = d.take(&json!({ "slide": 0, "pick": [0] })).unwrap()["clip"].clone();
    let at = d.edit(&json!({ "shapes": { "slide": 1, "do": "paste", "clip": clip, "by": [1, 1] } })).unwrap()["at"]["shapes"][0].as_u64().unwrap();
    d.edit(&json!({ "shapes": { "slide": 1, "do": "del", "pick": [at] } })).unwrap();
    for _ in 0..5 { d.turn(false).unwrap(); }
    assert_eq!((said_in(&d), d.pkg.read(&d.paths().unwrap()[0]).unwrap(), d.past.dirty()), (was, first, false));
    // 움직이는 도형을 지우면 그 움직임도 없어진다.
    let mut x = tree("<p:sld><p:timing><p:tnLst><p:par><p:cTn><p:childTnLst><p:seq><p:cTn><p:childTnLst><p:par><p:cTn><p:childTnLst><p:set><p:spTgt spid=\"4\"/></p:set></p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing></p:sld>").unwrap();
    shape::still(&mut x[0], &["5".into()]);
    assert_eq!(x[0].kids.len(), 1);
    shape::still(&mut x[0], &["4".into()]);
    assert_eq!(x[0].kids.len(), 0);
}

#[test]
fn notes_change_and_are_made_when_missing() {
    let told = |d: &Deck| -> Vec<String> { super::super::open(&d.pkg.snap(), true).unwrap()["slides"].as_array().unwrap().iter().map(|s| s["notes"].as_str().unwrap_or("").to_string()).collect() };
    let say = |d: &mut Deck, n: usize, t: &str| d.edit(&json!({ "notes": { "slide": n, "text": t } })).unwrap();
    let mut d = sample();
    let was = told(&d);
    let had = d.pkg.text("ppt/notesSlides/notesSlide1.xml").unwrap();
    say(&mut d, 0, "첫인사를 <짧게> 하고\n\n질문은 끝에 받는다.\n");
    assert_eq!(told(&d)[0], "첫인사를 <짧게> 하고\n\n질문은 끝에 받는다.");
    let none = was.iter().position(String::is_empty).unwrap();
    say(&mut d, none, "새 노트");
    assert_eq!(told(&d)[none], "새 노트");
    d.turn(false).unwrap();
    d.turn(false).unwrap();
    assert_eq!((told(&d), d.pkg.text("ppt/notesSlides/notesSlide1.xml").unwrap(), d.past.dirty()), (was, had, false));
    // 서식과 필드는 고치지 않은 곳에 그대로 있다.
    let raw = "<p:notes xmlns:a=\"x/drawingml/2006/main\" xmlns:p=\"x/presentationml/2006/main\" xmlns:r=\"x/officeDocument/2006/relationships\"><p:cSld><p:spTree><p:sp><p:nvSpPr><p:nvPr><p:ph type=\"body\"/></p:nvPr></p:nvSpPr><p:txBody><a:p><a:r><a:rPr b=\"1\"/><a:t>굵은 &amp; 글</a:t></a:r><a:br/><a:fld><a:t>12</a:t></a:fld></a:p><a:p><a:r><a:t>끝</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:notes>";
    d.pkg.parts.insert("ppt/notesSlides/notesSlide1.xml".into(), raw.into());
    say(&mut d, 0, "굵은 & 새 글\n12\n끝");
    say(&mut d, 0, "굵은 & 새 글\n12!\n끝");
    let now = d.pkg.text("ppt/notesSlides/notesSlide1.xml").unwrap();
    assert!(now.contains("<a:rPr b=\"1\"/><a:t>굵은 &amp; 새 글</a:t></a:r><a:br/><a:fld><a:t>12</a:t></a:fld><a:r>") && now.contains("!</a:t>"), "{now}");
    // 노트를 한 번도 쓰지 않은 문서에는 마스터와 테마도 만든다.
    let b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/발표.pptx")).unwrap();
    let mut d = Deck::new(Package::open(1, b).unwrap(), false);
    say(&mut d, 1, "  ");
    assert!(!d.past.dirty());
    say(&mut d, 1, "가\n나");
    say(&mut d, 2, "다");
    let p = Package::open(2, d.bytes().unwrap()).unwrap();
    let count = |k: &str| p.list().iter().filter(|n| n.starts_with(k) && !n.contains("_rels")).count();
    assert_eq!((count("ppt/notesMasters/"), count("ppt/notesSlides/"), count("ppt/theme/")), (1, 2, 2));
    assert_eq!(told(&Deck::new(p, false))[1..3], ["가\n나", "다"]);
    if let Ok(to) = std::env::var("KEEP") { std::fs::write(format!("{to}/notes.pptx"), d.bytes().unwrap()).unwrap() }
    d.turn(false).unwrap();
    d.turn(false).unwrap();
    assert!(!d.past.dirty() && !Package::open(3, d.bytes().unwrap()).unwrap().list().iter().any(|n| n.contains("notes")));
}

/// 도형마다 가운데와 크기, 각도, 뒤집힌 것을 묶음까지 풀어 헤아린 값: 네 모서리의 자리
fn corners(d: &Deck, n: usize) -> Vec<Vec<[i64; 2]>> {
    type M = [f64; 6];
    let mul = |a: M, b: M| -> M { [a[0] * b[0] + a[2] * b[1], a[1] * b[0] + a[3] * b[1], a[0] * b[2] + a[2] * b[3], a[1] * b[2] + a[3] * b[3], a[0] * b[4] + a[2] * b[5] + a[4], a[1] * b[4] + a[3] * b[5] + a[5]] };
    let (h, mut out, mut open) = (html(d).swap_remove(n), vec![], vec![[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]]);
    for t in h.split('<').skip(1) {
        if t.starts_with("/div") { open.pop(); }
        if !t.starts_with("div") { continue }
        let mut m = *open.last().unwrap();
        let num = |k: &str| t.split(['"', ';']).find_map(|p| p.strip_prefix(k)?.strip_suffix("px")?.parse::<f64>().ok()).unwrap_or(0.0);
        if t.starts_with("div class=\"sp\"") {
            let (w, h) = (num("width:"), num("height:"));
            m = mul(m, [1.0, 0.0, 0.0, 1.0, num("left:") + w / 2.0, num("top:") + h / 2.0]);
            let css = t.split("transform:").nth(1).and_then(|c| c.split([';', '"']).next()).unwrap_or("");
            if let Some(a) = css.split("rotate(").nth(1).and_then(|a| a.split("deg").next()?.parse::<f64>().ok()) { let (s, c) = a.to_radians().sin_cos(); m = mul(m, [c, s, -s, c, 0.0, 0.0]) }
            if let Some((x, y)) = css.split("scale(").nth(1).and_then(|a| a.split(')').next()?.split_once(',')) { m = mul(m, [x.parse().unwrap(), 0.0, 0.0, y.parse().unwrap(), 0.0, 0.0]) }
            // 도형 자체를 뒤집은 것은 그림에만 적힌다. 자리는 네 모서리의 모임으로 견준다.
            let mut l = [[-w, -h], [w, -h], [w, h], [-w, h]].map(|[x, y]| [m[0] * x / 2.0 + m[2] * y / 2.0 + m[4], m[1] * x / 2.0 + m[3] * y / 2.0 + m[5]].map(|v| v.round() as i64)).to_vec();
            l.sort();
            out.push(l);
            m = mul(m, [1.0, 0.0, 0.0, 1.0, -w / 2.0, -h / 2.0]);
        }
        open.push(m);
    }
    out
}

#[test]
fn shapes_turn_and_groups_keep_their_places() {
    let shape = |id: usize, x: &str, rot: &str| format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"\"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm {rot}>{x}</a:xfrm><a:prstGeom prst=\"rtTriangle\"/><a:grpFill/></p:spPr></p:sp>");
    let area = |x: i64, y: i64, w: i64, h: i64| format!("<a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/>", x * 9525, y * 9525, w * 9525, h * 9525);
    let group = |id: usize, own: &str, inner: String| format!("<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"{id}\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm {own}>{}<a:chOff x=\"95250\" y=\"95250\"/><a:chExt cx=\"1905000\" cy=\"952500\"/></a:xfrm><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></p:grpSpPr>{inner}</p:grpSp>", area(100 * id as i64, 60, 300, 90));
    let kids = |n: usize| [shape(n, &area(10, 10, 80, 30), ""), shape(n + 1, &area(120, 20, 60, 20), "rot=\"5400000\""), shape(n + 2, &area(60, 60, 40, 30), "rot=\"1800000\" flipH=\"1\"")].concat();
    for own in ["", "rot=\"1800000\"", "flipH=\"1\"", "rot=\"2700000\" flipV=\"1\"", "rot=\"5400000\" flipH=\"1\" flipV=\"1\""] {
        let mut d = sample();
        let path = d.page(0).unwrap();
        let mut s = shape::Sheet::read(&d.pkg.parts[&path]).unwrap();
        let floor = s.floor().unwrap();
        floor.kids.retain(|k| !KINDS.contains(&k.name()));
        // 묶음 속의 묶음도 있다.
        floor.kids.push(node(&group(2, own, kids(11) + &group(3, "rot=\"600000\"", kids(21)))));
        d.pkg.parts.insert(path.clone(), s.text());
        let bare = |d: &Deck| { let mut l = corners(d, 0); l.sort(); l };
        let was = bare(&d);
        assert_eq!(was.len(), 8);
        let ask = |d: &mut Deck, v: Value| d.edit(&json!({ "shapes": v })).map(|v| v["at"]["shapes"].clone());
        assert_eq!(ask(&mut d, json!({ "slide": 0, "do": "ungroup", "pick": [0] })).unwrap(), json!([0, 1, 2, 3]));
        // 푼 묶음의 상자만 없어지고 나머지는 1화소 안에서 제자리다.
        let near = |a: &[Vec<[i64; 2]>], b: &[Vec<[i64; 2]>]| b.iter().all(|q| a.iter().any(|p| p.iter().zip(q).all(|(p, q)| (p[0] - q[0]).abs() <= 1 && (p[1] - q[1]).abs() <= 1) || { let mut left = q.clone(); p.iter().all(|p| left.iter().position(|q| (p[0] - q[0]).abs() <= 1 && (p[1] - q[1]).abs() <= 1).map(|i| left.remove(i)).is_some()) }));
        let now = bare(&d);
        assert!(now.len() == 7 && near(&was, &now), "{own}\n{was:?}\n{now:?}");
        assert_eq!(d.pkg.parts[&path].matches("grpFill").count(), 3);
        assert_eq!(ask(&mut d, json!({ "slide": 0, "do": "group", "pick": [3, 0, 1] })).unwrap(), json!([1]));
        let again = bare(&d);
        assert!(again.len() == 8 && near(&again, &now), "{own}\n{now:?}\n{again:?}");
        for _ in 0..2 { d.turn(false).unwrap(); }
        assert_eq!(bare(&d), was);
        // 네 번 돌리거나 두 번 뒤집으면 처음과 같다.
        let raw = d.pkg.parts[&path].clone();
        for by in [90, 90, 90, 90] { ask(&mut d, json!({ "slide": 0, "do": "turn", "pick": [0], "by": by })).unwrap(); }
        for way in ["h", "v", "h", "v"] { ask(&mut d, json!({ "slide": 0, "do": "flip", "pick": [0], "way": way })).unwrap(); }
        assert_eq!(near(&bare(&d), &was) && near(&was, &bare(&d)), true);
        if own.is_empty() { assert_eq!(d.pkg.parts[&path].replace("<a:xfrm>", "<a:xfrm >"), raw) }
    }
    // 레이아웃에서 자리를 물려받은 제목은 보이는 자리에서 돌고, 묶지는 못한다.
    let b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/samples/발표.pptx")).unwrap();
    let mut d = Deck::new(Package::open(1, b).unwrap(), false);
    let was = html(&d)[1].clone();
    d.edit(&json!({ "shapes": { "slide": 1, "do": "turn", "pick": [0], "by": 14.996, "boxes": [[10, 20, 300, 40]] } })).unwrap();
    let now = html(&d)[1].clone();
    assert!(now.contains("rotate(15.000deg)") && now != was, "{now}");
    let no = d.edit(&json!({ "shapes": { "slide": 1, "do": "group", "pick": [0, 1] } })).unwrap_err();
    assert!(no.contains("묶을 수 없습니다"), "{no}");
    assert!(d.edit(&json!({ "shapes": { "slide": 1, "do": "ungroup", "pick": [0] } })).is_err());
    assert_eq!(html(&d)[1], now);
}

#[test]
fn transitions_and_animations_join_what_is_there() {
    let see = |d: &Deck, n: usize| super::super::open(&d.pkg.snap(), true).unwrap()["slides"][n].clone();
    // 단계마다 [도형, 하는 일, 모양, 기다림]
    let steps = |d: &Deck, n: usize| -> Vec<Vec<String>> { see(d, n)["steps"].as_array().into_iter().flatten().map(|s| s.as_array().unwrap().iter().map(|f| format!("{}{}{}{}", f["s"].as_str().unwrap(), f["do"].as_str().unwrap(), f["fx"].as_str().unwrap(), f["at"])).collect()).collect() };
    let raw = |d: &Deck, n: usize| d.pkg.text(&d.paths().unwrap()[n]).unwrap();
    let mut d = sample();
    let n = d.paths().unwrap().len();
    let was: Vec<String> = (0..n).map(|i| raw(&d, i)).collect();
    // 전환: 모든 슬라이드에 한 번에 넣고 한 번에 되돌린다. 차례대로 있던 움직임은 그대로다.
    let old: Vec<_> = (0..n).map(|i| steps(&d, i)).collect();
    d.edit(&json!({ "slides": { "do": "trans", "at": 0, "way": "wipe", "all": true } })).unwrap();
    assert!((0..n).all(|i| see(&d, i)["trans"] == "wipe-l" && steps(&d, i) == old[i]));
    d.edit(&json!({ "slides": { "do": "trans", "at": 1, "way": "push" } })).unwrap();
    assert_eq!([0, 1].map(|i| see(&d, i)["trans"].clone()), ["wipe-l", "push-u"]);
    d.edit(&json!({ "slides": { "do": "trans", "at": 0, "way": "", "all": true } })).unwrap();
    assert_eq!((see(&d, 1)["trans"].clone(), d.edit(&json!({ "slides": { "do": "trans", "at": 0, "way": "?" } })).is_err()), (Value::Null, true));
    for _ in 0..3 { d.turn(false).unwrap(); }
    assert_eq!((0..n).map(|i| raw(&d, i)).collect::<Vec<_>>(), was);
    // 두 벌로 적은 전환은 하나로 바꾸되 넘어가는 때와 소리를 지킨다.
    let mut s = shape::Sheet::read("<p:sld xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"><p:cSld/><mc:AlternateContent><mc:Choice><p:transition advTm=\"3000\"><p14:vortex/><p:sndAc><p:endSnd/></p:sndAc></p:transition></mc:Choice><mc:Fallback><p:transition><p:fade/></p:transition></mc:Fallback></mc:AlternateContent><p:timing/></p:sld>").unwrap();
    motion::trans(&mut s, "fade").unwrap();
    assert!(s.text().ends_with("<p:cSld/><p:transition spd=\"med\" advTm=\"3000\"><p:fade/><p:sndAc><p:endSnd/></p:sndAc></p:transition><p:timing/></p:sld>"), "{}", s.text());

    // 애니메이션
    let ask = |d: &mut Deck, slide: usize, pick: Value, fx: &str, when: &str| d.edit(&json!({ "shapes": { "slide": slide, "pick": pick, "do": "anim", "fx": fx, "when": when } })).map(|_| ());
    let busy = (0..n).find(|i| old[*i].len() > 1).unwrap();
    let calm = (0..n).find(|i| old[*i].is_empty() && !was[*i].contains("timing") && was[*i].matches("<p:sp>").count() > 1).unwrap();
    let id = |d: &Deck, slide: usize, n: usize| { let mut s = shape::Sheet::read(&raw(d, slide)).unwrap(); let f = s.floor().unwrap(); let i = shape::spots(f)[n]; f.kids[i].kids.iter().find_map(|k| k.c("cNvPr")?.a("id")).unwrap() };
    let (a, b) = (id(&d, calm, 0), id(&d, calm, 1));
    ask(&mut d, calm, json!([0]), "in-fly", "click").unwrap();
    ask(&mut d, calm, json!([1]), "in-fade", "after").unwrap();
    ask(&mut d, calm, json!([0]), "em-pulse", "with").unwrap();
    ask(&mut d, calm, json!([0]), "em-grow", "after").unwrap();
    ask(&mut d, calm, json!([0, 1]), "out-wipe", "click").unwrap();
    let all = vec![vec![format!("{a}infly0.0"), format!("{b}infade500.0"), format!("{a}em500.0"), format!("{a}emgrow1000.0")], vec![format!("{a}outwipe0.0"), format!("{b}outwipe0.0")]];
    assert_eq!((steps(&d, calm), see(&d, calm)["auto"].clone()), (all, Value::Null));
    let ids: Vec<String> = { let mut l = vec![]; let t = tree(&raw(&d, calm)).unwrap(); fn go(n: &Node, l: &mut Vec<String>) { if n.name() == "cTn" { l.push(n.a("id").unwrap()) } n.kids.iter().for_each(|k| go(k, l)) } t.iter().for_each(|k| go(k, &mut l)); l };
    assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
    // 있던 차례에 덧붙고, 있던 것은 한 글자도 바뀌지 않는다.
    ask(&mut d, busy, json!([0]), "out-appear", "click").unwrap();
    let now = steps(&d, busy);
    assert_eq!((&now[..old[busy].len()], now.len()), (&old[busy][..], old[busy].len() + 1));
    let list = |t: &str| t[t.find("<p:timing").unwrap()..t.rfind("</p:childTnLst></p:cTn></p:seq>").unwrap()].to_string();
    assert!(raw(&d, busy).contains(&list(&was[busy])));
    if let Ok(to) = std::env::var("KEEP") { std::fs::write(format!("{to}/anim.pptx"), d.bytes().unwrap()).unwrap() }
    // 빼면 다음 것이 누르기를 이어받고, 다 빼면 처음과 같다.
    let off = |d: &mut Deck, slide: usize, pick: Value| d.edit(&json!({ "shapes": { "slide": slide, "pick": pick, "do": "still" } })).unwrap();
    d.turn(false).unwrap();
    assert_eq!(raw(&d, busy), was[busy]);
    off(&mut d, calm, json!([0]));
    assert_eq!((steps(&d, calm), see(&d, calm)["auto"].clone()), (vec![vec![format!("{b}infade0.0")], vec![format!("{b}outwipe0.0")]], Value::Null));
    off(&mut d, calm, json!([1]));
    assert_eq!(raw(&d, calm), was[calm]);
    // 첫 움직임이 누르기를 기다리지 않으면 슬라이드가 나올 때 시작한다.
    ask(&mut d, calm, json!([1]), "in-appear", "with").unwrap();
    assert_eq!((steps(&d, calm).len(), see(&d, calm)["auto"].clone()), (1, json!(true)));
    assert!(ask(&mut d, calm, json!([1]), "?", "click").is_err());
}
