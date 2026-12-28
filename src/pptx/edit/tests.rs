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
