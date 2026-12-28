use super::*;
use crate::ole::tests::build;
use std::sync::atomic::{AtomicUsize, Ordering};

fn part(zip: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(zip)).unwrap();
    let mut s = String::new();
    z.by_name(name).unwrap_or_else(|_| panic!("{name}")).read_to_string(&mut s).unwrap();
    s
}
fn has(text: &str, all: &[&str]) { for w in all { assert!(text.contains(w), "{w}\n{text}") } }
fn le(l: &[u16]) -> Vec<u8> { l.iter().flat_map(|v| v.to_le_bytes()).collect() }
fn rec(kind: u16, body: &[u8]) -> Vec<u8> { [&le(&[kind, body.len() as u16])[..], body].concat() }
fn utf(t: &str) -> Vec<u8> { le(&t.encode_utf16().collect::<Vec<_>>()) }

/// 시트 하나짜리 책. `cells`에는 시트에 들어갈 레코드를 준다.
fn book(ver: u16, name: &[u8], globals: Vec<Vec<u8>>, cells: Vec<Vec<u8>>) -> Vec<u8> {
    let font = |f: u16, color: u16| rec(0x31, &[&le(&[220, f, color, 400, 0, 0, 0])[..], &if ver == 0x600 { [&[3u8, 1][..], &utf("돋움체")].concat() } else { [&[6u8][..], &encoding_rs::EUC_KR.encode("돋움체").0].concat() }].concat());
    let xf = |font: u16, fmt: u16| rec(0xe0, &if ver == 0x600 { le(&[font, fmt, 1, 0x20, 0, 0, 0, 0, 0, 0x20c0]) } else { le(&[font, fmt, 1, 0x20, 0x20c0, 0, 0, 0]) });
    let mut all = [rec(0x809, &le(&[ver, 5, 0, 0, 0, 0, 6, 0])), rec(0x42, &le(&[if ver == 0x600 { 1200 } else { 949 }])), rec(0x3d, &le(&[0; 9])), font(0, 0x7fff), font(2, 10), xf(0, 0), xf(1, 4)].concat();
    all.extend(globals.concat());
    let size = all.len() + 4 + 6 + name.len() + 4;
    all.extend(rec(0x85, &[&(size as u32).to_le_bytes()[..], &[0, 0], name].concat()));
    all.extend(rec(0x0a, &[]));
    all.extend(rec(0x809, &le(&[ver, 0x10, 0, 0, 0, 0, 6, 0])));
    all.extend(cells.concat());
    all.extend(rec(0x0a, &[]));
    all
}
fn sheet97() -> Vec<u8> {
    // 글이 다음 레코드로 넘어가면서 한 바이트 글자로 바뀐다.
    let sst = [&[2u8, 0, 0, 0, 2, 0, 0, 0, 5, 0, 1][..], &utf("가나")].concat();
    let next = [&[0u8][..], b"abc", &[1, 0, 0, b'z']].concat();
    book(0x600, &[&[2u8, 1][..], &utf("표")].concat(), vec![rec(0xfc, &sst), rec(0x3c, &next)], vec![
        rec(0x203, &[&le(&[0, 0, 1])[..], &1234.5f64.to_le_bytes()].concat()),
        rec(0xfd, &le(&[1, 0, 0, 0, 0])),
        rec(0xfd, &le(&[1, 1, 0, 1, 0])),
        // A3 = A1*2+SUM(A1:B1), 값은 9
        rec(0x06, &[&le(&[2, 0, 0])[..], &9f64.to_le_bytes(), &[0; 6], &le(&[21]), &[0x44, 0, 0, 0, 0xc0, 0x1e, 2, 0, 0x05, 0x25, 0, 0, 0, 0, 0, 0xc0, 1, 0xc0, 0x19, 0x10, 0, 0][..], &[0x03][..]].concat()),
        rec(0x23e, &le(&[0x6be, 0, 0, 64, 0, 0, 0, 0, 0])),
        rec(0x41, &le(&[1, 2, 2, 1, 0])),
        rec(0xe5, &le(&[1, 4, 5, 0, 2])),
    ])
}

#[test]
fn excel97_becomes_xlsx() {
    let (b, sealed) = convert(build(&[("Workbook", sheet97())]), "xls", None).unwrap();
    assert!(!sealed);
    let s = part(&b, "xl/worksheets/sheet1.xml");
    has(&s, &["<c r=\"A1\" s=\"1\"><v>1234.5</v></c>", "A2\" t=\"s\"><v>0</v>", "<v>9</v>", "xSplit=\"1\" ySplit=\"2\" topLeftCell=\"B3\"", "<mergeCell ref=\"A5:C6\"/>"]);
    has(&part(&b, "xl/sharedStrings.xml"), &["가나abc", ">z<"]);
    has(&part(&b, "xl/styles.xml"), &["돋움체", "<i/>", "FFFF0000"]);
    has(&part(&b, "xl/workbook.xml"), &["name=\"표\""]);
}

#[test]
fn excel95_becomes_xlsx() {
    let name = encoding_rs::EUC_KR.encode("실적").0.into_owned();
    let text = encoding_rs::EUC_KR.encode("한글 값").0.into_owned();
    let b = book(0x500, &[&[name.len() as u8][..], &name].concat(), vec![], vec![
        rec(0x204, &[&le(&[0, 0, 1, text.len() as u16])[..], &text].concat()),
        rec(0x27e, &[&le(&[0, 1, 0])[..], &(7u32 << 2 | 2).to_le_bytes()].concat()),
        // C1 = B1/2
        rec(0x06, &[&le(&[0, 2, 0])[..], &3.5f64.to_le_bytes(), &[0; 6], &le(&[8]), &[0x44, 0, 0xc0, 1, 0x1e, 2, 0, 0x06]].concat()),
    ]);
    let (b, _) = convert(build(&[("Book", b)]), "xls", None).unwrap();
    has(&part(&b, "xl/worksheets/sheet1.xml"), &["<v>7</v>", "<f>B1/2</f><v>3.5</v>"]);
    has(&part(&b, "xl/sharedStrings.xml"), &["한글 값"]);
    has(&part(&b, "xl/workbook.xml"), &["name=\"실적\""]);
}

#[test]
fn locked_excel97_asks_for_the_password() {
    // 암호 정보를 만들고, 레코드 머리를 뺀 내용을 잠근다.
    let salt = [7u8; 16];
    let c = Cipher { base: md5(&[&md5(&utf("열려라"))[..5], &salt].concat().repeat(16))[..5].to_vec(), len: 0 };
    let mut check = [&[9u8; 16][..], &md5(&[9; 16])].concat();
    c.turn(0, 0, &mut check);
    let plain = sheet97();
    let head = 4 + u16_at(&plain, 2) as usize;
    let pass = rec(0x2f, &[&le(&[1, 1, 1])[..], &salt, &check].concat());
    let mut all = [&plain[..head], &pass, &plain[head..]].concat();
    let (open, mut at) = (all.clone(), head + pass.len());
    c.stream(&mut all, at, 1024);
    let moved = pass.len() as u32;
    while at < open.len() {
        let (kind, n) = (u16_at(&open, at), u16_at(&open, at + 2) as usize);
        let keep = 4 + match kind { 0x809 => n, 0x85 => 4, _ => 0 };
        all[at..at + keep].copy_from_slice(&open[at..at + keep]);
        // 시트의 자리는 암호 정보만큼 뒤로 밀린다.
        if kind == 0x85 { all[at + 4..at + 8].copy_from_slice(&(u32_at(&open, at + 4) + moved).to_le_bytes()) }
        at += 4 + n;
    }
    let f = build(&[("Workbook", all)]);
    assert_eq!(convert(f.clone(), "xls", None).unwrap_err(), crate::LOCKED);
    assert_eq!(convert(f.clone(), "xls", Some("아니다")).unwrap_err(), crypt::WRONG);
    let (b, sealed) = convert(f, "xls", Some("열려라")).unwrap();
    assert!(sealed);
    has(&part(&b, "xl/sharedStrings.xml"), &["가나abc"]);
}

/// 빨리 저장한 파일: 글이 두 조각으로 뒤바뀌어 있고 꾸밈이 조각에도 붙는다.
#[test]
fn fast_saved_word97_becomes_docx() {
    let (mut main, mut table) = (vec![0u8; 3072], vec![]);
    let put = |b: &mut Vec<u8>, at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
    put(&mut main, 0, &le(&[0xa5ec, 0xc1, 0, 0, 0, 0x200]));
    put(&mut main, 76, &9u32.to_le_bytes());
    put(&mut main, 1024, &utf("둘째\r"));
    put(&mut main, 2048, b"one\x93x\r");
    // 글자 꾸밈 한 쪽: 2048부터 세 글자가 굵다.
    put(&mut main, 2560, &[2048u32.to_le_bytes(), 2051u32.to_le_bytes()].concat());
    put(&mut main, 2568, &[20]);
    put(&mut main, 2600, &[3, 0x35, 8, 1]);
    main[2560 + 511] = 1;
    let mut add = |n: usize, b: Vec<u8>| { let at = table.len() as u32; put(&mut main, 154 + n * 8, &[at.to_le_bytes(), (b.len() as u32).to_le_bytes()].concat()); table.extend(b) };
    let mut pieces: Vec<u8> = [0u32, 6, 9].iter().flat_map(|v| v.to_le_bytes()).collect();
    pieces.extend([&[0u8, 0][..], &(4096u32 | 1 << 30).to_le_bytes(), &[0, 0], &[0, 0], &1024u32.to_le_bytes(), &[1, 0]].concat());
    add(33, [&[1u8, 3, 0, 0x36, 8, 1, 2][..], &(pieces.len() as u32).to_le_bytes(), &pieces].concat());
    add(12, [2048u32, 2051, 5].iter().flat_map(|v| v.to_le_bytes()).collect());
    let (b, _) = convert(build(&[("WordDocument", main.clone()), ("1Table", table.clone())]), "doc", None).unwrap();
    has(&part(&b, "word/document.xml"), &["<w:r><w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">one</w:t></w:r><w:r><w:t xml:space=\"preserve\">\u{201c}x</w:t></w:r></w:p>", "<w:i/></w:rPr><w:t xml:space=\"preserve\">둘째</w:t>"]);
    // 암호가 걸렸는데 방식을 모르면 말로 끝난다.
    main[11] |= 0x81;
    assert_eq!(convert(build(&[("WordDocument", main), ("1Table", table)]), "doc", None).unwrap_err(), crypt::UNKNOWN);
}

/// PowerPoint 레코드 하나
fn atom(kind: u16, inst: u16, b: Vec<u8>) -> Vec<u8> { [&(inst << 4).to_le_bytes()[..], &kind.to_le_bytes(), &(b.len() as u32).to_le_bytes(), &b].concat() }
fn nest(kind: u16, inst: u16, l: &[Vec<u8>]) -> Vec<u8> { let mut b = atom(kind, inst, l.concat()); b[0] |= 15; b }

/// 두 번 저장한 파일: 둘째 저장이 슬라이드를 새로 썼고, 제목은 문서 쪽에 따로 적혀 있다.
#[test]
fn powerpoint97_becomes_pptx() {
    let four = |l: &[u32]| l.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let hues = |bg: u32| atom(0x7f0, 1, four(&[bg, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77]));
    let shape = |id: u32, kind: u16, holder: Option<u8>, text: &[Vec<u8>]| {
        let mut l = vec![atom(0xf00a, kind, { let mut b = four(&[id, 0xa00]); b.truncate(8); b }).into_iter().enumerate().map(|(i, v)| if i == 0 { v | 2 } else { v }).collect::<Vec<u8>>(), atom(0xf010, 0, le(&[100, 200, 1200, 500]))];
        if let Some(h) = holder { l.push(nest(0xf011, 0, &[atom(0xbc3, 0, [&four(&[0])[..], &[h, 0, 0, 0]].concat())])) }
        if !text.is_empty() { l.push(nest(0xf00d, 0, text)) }
        nest(0xf004, 0, &l)
    };
    let draw = |l: Vec<Vec<u8>>| nest(0x40c, 0, &[nest(0xf002, 0, &[nest(0xf003, 0, &[vec![nest(0xf004, 0, &[atom(0xf009, 0, vec![0; 16]), atom(0xf00a, 0, four(&[1, 5]))])], l].concat())])]);
    let head = |master: u32, notes: u32, flags: u16| atom(0x3ef, 0, [&four(&[0, 0, 0, master, notes])[..], &le(&[flags, 0])].concat());
    // 제목 글꼴 44pt 굵게, 가운데
    let style = atom(0xfa3, 0, [&le(&[1])[..], &four(&[0x800]), &le(&[1]), &four(&[0x2_0001]), &le(&[1, 44])].concat());
    let master = nest(0x3f8, 0, &[head(0, 0, 0), style, draw(vec![shape(2, 1, Some(1), &[atom(0xf9f, 0, four(&[0])), atom(0xfa8, 0, b"Master".to_vec())])]), hues(0xffffff)]);
    let slide = |text: &str| nest(0x3ee, 0, &[head(0x8000_0001, 0x101, 5), atom(0x3f9, 0, { let mut b = vec![0; 16]; b[10] = 4; b }), draw(vec![
        shape(2, 1, Some(13), &[atom(0xf9e, 0, four(&[0]))]),
        shape(3, 3, None, &[atom(0xf9f, 0, four(&[4])), atom(0xfa0, 0, utf(text)), atom(0xfa1, 0, [&four(&[6])[..], &le(&[1]), &four(&[0]), &four(&[2, 0x4_0002]), &le(&[2]), &[0xff, 0, 0, 0xfe], &four(&[4, 0])].concat())]),
    ]), hues(0x0000ff)]);
    let notes = nest(0x3f0, 0, &[atom(0x3f1, 0, four(&[0x100, 0])), draw(vec![shape(2, 1, Some(12), &[atom(0xf9f, 0, four(&[2])), atom(0xfa0, 0, utf("할 말"))])])]);
    let listed = |inst: u16, seat: u32, id: u32, text: &[Vec<u8>]| nest(0xff0, inst, &[&[atom(0x3f3, 0, four(&[seat, 0, 1, id, 0]))][..], text].concat());
    let doc = nest(0x3e8, 0, &[atom(0x3e9, 0, [&four(&[5760, 3240, 4320, 5760, 5, 10, 0, 0])[..], &le(&[3, 0, 0, 0])].concat()), listed(1, 2, 0x8000_0001, &[]), listed(0, 3, 0x100, &[atom(0xf9f, 0, four(&[0])), atom(0xfa0, 0, utf("큰 제목"))]), listed(2, 4, 0x101, &[])]);
    let mut b = vec![];
    let mut put = |r: Vec<u8>| { let at = b.len() as u32; b.extend(r); at };
    let l = [put(doc), put(master), put(slide("옛글\r가나")), put(notes)];
    let seats = put(atom(0x1772, 0, [four(&[4 << 20 | 1]), four(&l)].concat()));
    let first = put(atom(0xff5, 0, four(&[0, 0, 0, seats, 1, 5, 0])));
    let again = put(slide("새글\r가나"));
    let seats = put(atom(0x1772, 0, four(&[1 << 20 | 3, again])));
    let last = put(atom(0xff5, 0, four(&[0, 0, first, seats, 1, 5, 0])));
    let user = |key: u32| atom(0xff6, 0, four(&[20, key, last]));
    let (o, _) = convert(build(&[("PowerPoint Document", b.clone()), ("Current User", user(0xe391_c05f))]), "ppt", None).unwrap();
    let x = part(&o, "ppt/slides/slide1.xml");
    has(&x, &["show=\"0\"", "type=\"title\"", "큰 제목", "<a:off x=\"317500\" y=\"158750\"/><a:ext cx=\"1587500\" cy=\"635000\"/>", "prst=\"ellipse\"", "i=\"1\"><a:solidFill><a:srgbClr val=\"FF0000\"></a:srgbClr></a:solidFill></a:rPr><a:t>새글</a:t>", "<a:pPr lvl=\"1\"", "<a:t>가나</a:t>"]);
    assert!(!x.contains("옛글"));
    has(&part(&o, "ppt/presentation.xml"), &["<p:sldSz cx=\"9144000\" cy=\"5143500\"/>", "firstSlideNum=\"3\""]);
    has(&part(&o, "ppt/slideMasters/slideMaster1.xml"), &["algn=\"ctr\"", "sz=\"4400\" b=\"1\""]);
    // 슬라이드가 제 색표를 쓰면 그 색의 테마가 따로 생긴다.
    has(&part(&o, "ppt/theme/theme1.xml"), &["<a:lt1><a:srgbClr val=\"FF0000\"/></a:lt1>"]);
    has(&part(&o, "ppt/notesSlides/notesSlide1.xml"), &["할 말"]);
    let e = convert(build(&[("PowerPoint Document", b), ("Current User", user(0xf3d1_c4df))]), "ppt", None).unwrap_err();
    assert!(e.contains("암호"), "{e}");
    assert!(convert(build(&[("PP40", vec![0; 9])]), "ppt", None).unwrap_err().contains("95"));
}

#[test]
fn other_files_with_old_names_are_explained() {
    for (b, word) in [(&b"<html><table>"[..], "HTML"), (b"{\\rtf1 a}", "rtf"), (b"\x09\x04\x06\x00", "Excel 4"), (b"abc", "손상")] {
        let e = convert(b.to_vec(), "xls", None).unwrap_err();
        assert!(e.contains(word), "{e}");
    }
    // 이름만 옛 형식인 새 파일
    assert_eq!(convert(b"PK\x03\x04".to_vec(), "doc", None).unwrap(), (b"PK\x03\x04".to_vec(), false));
}

/// 바이트가 뒤집히거나 잘린 파일은 읽은 데까지 열리거나 말로 끝난다. `FUZZ`로 더 돌린다.
#[test]
fn broken_files_never_panic() {
    let dir = format!("{}/tests/samples", env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![("xls".to_string(), build(&[("Workbook", sheet97())]))];
    let more = std::env::var("OLD").unwrap_or_default();
    let own = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path().to_string_lossy().into_owned());
    files.extend(own.chain(more.split_ascii_whitespace().map(String::from)).filter_map(|p| { let e = p.rsplit('.').next()?.to_string(); modern(&e)?; Some((e, std::fs::read(p).ok()?)) }));
    let rounds: usize = std::env::var("FUZZ").ok().and_then(|n| n.parse().ok()).unwrap_or(40);
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| for _ in 0..4 {
        s.spawn(|| loop {
            let k = next.fetch_add(1, Ordering::Relaxed);
            let Some((ext, b)) = files.get(k / rounds) else { break };
            let mut seed = (k as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut dice = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed >> 11) as usize % n.max(1) };
            let mut b = b.clone();
            // 묶음의 목록(앞 512바이트)은 가끔만 건드려야 속까지 들어간다.
            let from = if k % 8 == 0 { 0 } else { 512 };
            for _ in 0..1 + dice(30) { let at = from + dice(b.len() - from); b[at] = [0, 1, 0x7f, 0x80, 0xff, dice(256) as u8][dice(6)]; }
            if k % 5 == 0 { let n = dice(b.len()); b.truncate(n) }
            let began = std::time::Instant::now();
            if let Ok((zip, _)) = convert(b, ext, Some("a")) { let _ = crate::load(0, zip, modern(ext).unwrap(), &serde_json::json!({})); }
            assert!(began.elapsed().as_secs() < 20, "{ext} {k}: {:?}", began.elapsed());
        });
    });
}
