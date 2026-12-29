//! 실제 파일을 끝까지 열어 본다: 요청 → 해석 → 화면용 JSON.
use serde_json::{json, Value};

fn call(api: &str, body: Value) -> Value {
    let r = betterms::handle(api, body.to_string().as_bytes());
    assert_eq!(r.status, 200);
    serde_json::from_slice(&r.body).unwrap()
}

fn open(name: &str) -> Value {
    call("/api/open", json!({ "path": format!("{}/tests/samples/{name}", env!("CARGO_MANIFEST_DIR")) }))
}

/// 시트 응답은 첫 줄이 틀, 나머지 줄이 셀이다.
fn sheet(v: &Value, i: usize) -> (Value, Vec<Value>) {
    let r = betterms::handle("/api/sheet", json!({ "id": v["id"], "sheet": i }).to_string().as_bytes());
    let text = String::from_utf8(r.body).unwrap();
    let mut lines = text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap());
    let head = lines.next().unwrap();
    (head, lines.flat_map(|l| l.as_array().unwrap().clone()).collect())
}

#[test]
fn word() {
    let v = open("보고서.docx");
    assert_eq!(v["kind"], "docx", "{v}");
    let all = v.to_string();
    assert!(all.contains("하반기 운영 보고서"));
    // 문서 속 그림은 우리 주소로만 나가고, 실행되지 않는 응답으로 온다.
    let at = all.find("/m/").expect("그림 주소");
    let src: String = all[at..].chars().take_while(|c| !"\\\"')".contains(*c)).collect();
    let img = betterms::handle(&src, b"");
    assert_eq!((img.status, img.mime), (200, "image/png"));
    assert!(img.csp.contains("sandbox"));
    call("/api/close", json!({ "id": v["id"] }));
    assert_eq!(betterms::handle(&src, b"").status, 404);
}

#[test]
fn excel() {
    let v = open("매출.xlsx");
    assert_eq!(v["sheets"], json!(["매출", "분기 요약"]), "{v}");
    let rows = sheet(&v, 0).1;
    // 행 = [번호, [[열, 스타일, 글자, …]]]
    let texts: Vec<&str> = rows[2][1].as_array().unwrap().iter().filter_map(|c| c[2].as_str()).collect();
    assert_eq!(texts, ["2026-01-01", "대전", "151", "₩1,359", "₩205,209", "94.4%"]);
}

#[test]
fn sheet_extras() {
    let v = open("시트.xlsx");
    assert_eq!(v["hide"], json!([0, 0, 0, 0, 1, 2]));
    assert_eq!((&v["tint"][0], &v["tint"][2]), (&json!("#c00000"), &Value::Null));
    // 답글이 있는 메모는 옛 Excel을 위한 안내 글 대신 대화 그대로 온다.
    let note = |r, c| v["notes"].as_array().unwrap().iter().find(|n| n[0] == 0 && n[1] == r && n[2] == c).unwrap()[3].clone();
    assert_eq!(note(3, 1), json!([["박지훈", "", "주소가 바뀌었는지 확인"]]));
    assert_eq!(note(5, 4), json!([["최유진", "2026-03-02 09:12", "수량이 맞나요?"], ["정민호", "2026-03-02 10:40", "네, 전화로 확인했습니다."]]));
    let (head, _) = sheet(&v, 0);
    assert_eq!((head["hidden"].as_array().unwrap().len(), &head["page"]["wide"], &head["page"]["titles"], &head["page"]["area"]), (3, &json!(true), &json!([2, 2]), &json!([[0, 0, 242, 7]])));
    // 걸러 둔 표는 숨은 행을 원래 높이와 함께 알린다.
    let (head, _) = sheet(&v, 1);
    assert_eq!(head["tables"], json!([{ "at": [0, 0, 20, 1], "loose": true, "on": [0], "rules": [[0, { "blank": false, "vals": ["서울"] }]] }]));
    assert_eq!(head["hidden"].as_array().unwrap().len(), 16);
    assert_eq!(head["links"]["0,3"], "#'주문'!C20");
    // 통계는 칸과 같은 표시 형식으로 적는다.
    let (_, rows) = sheet(&v, 0);
    let style = rows.iter().find(|r| r[0] == 3).unwrap()[1].as_array().unwrap().iter().find(|c| c[0] == 5).unwrap()[1].clone();
    assert_eq!(call("/api/sheet", json!({ "id": v["id"], "sheet": 0, "style": style, "nums": [1234.5] })), json!(["₩1,235"]));
}

#[test]
fn powerpoint() {
    let v = open("발표.pptx");
    assert_eq!(v["slides"].as_array().map(Vec::len), Some(5), "{v}");
}

#[test]
fn powerpoint_show() {
    let v = open("발표연습.pptx");
    let s = &v["slides"];
    assert_eq!(v["sections"], json!([{ "name": "도입", "at": 0 }, { "name": "본론", "at": 2 }]), "{v}");
    assert_eq!(s[1]["steps"].as_array().map(Vec::len), Some(3));
    assert_eq!((&s[1]["trans"], &s[2]["auto"], &s[3]["hidden"]), (&json!("push-l"), &json!(true), &json!(true)));
    assert_eq!((&s[1]["comments"][1]["re"], &s[5]["comments"][0]["who"]), (&json!(true), &json!("김하늘")));
    assert!(s[0]["notes"].as_str().unwrap().starts_with("첫인사"));
    // 영상은 재생할 수 있는 형식으로만 나가고, 실행되지 않는 응답으로 온다.
    let html = s[4]["html"].as_str().unwrap();
    let src = html.split("<video").nth(1).and_then(|t| t.split("src=\"").nth(1)?.split('"').next()).expect("영상 주소");
    let r = betterms::handle(src, b"");
    assert_eq!((r.status, r.mime), (200, "video/webm"));
    assert!(r.csp.contains("sandbox") && html.contains("WMV 영상은"));
    // 브라우저가 못 트는 형식은 주소만 적어 둔다.
    let src = html.split("data-video=\"").nth(1).and_then(|t| t.split('"').next()).expect("WMV 주소");
    assert_eq!(betterms::handle(src, b"").mime, "video/x-ms-wmv");
}

#[test]
fn hangul() {
    let v = open("공문.hwpx");
    assert_eq!((&v["kind"], v["sections"].as_array().map(Vec::len)), (&json!("hwp"), Some(2)), "{v}");
    let first = v["sections"][0]["html"].as_str().unwrap();
    for s in ["도서관 이용 시간 변경 안내", "rowspan=\"5\"", "colspan=\"3\"", "https://example.com/library", "하람 작은도서관"] {
        assert!(first.contains(s), "{s}");
    }
    // 둘째 구역은 눕힌 종이다.
    let last = &v["sections"][1];
    assert!(last["w"].as_f64() > last["h"].as_f64());
    let html = last["html"].as_str().unwrap();
    let at = html.find("/m/").expect("그림 주소");
    let src: String = html[at..].chars().take_while(|c| !"\"')".contains(*c)).collect();
    let img = betterms::handle(&src, b"");
    assert_eq!((img.status, img.mime), (200, "image/png"));
    // 이름을 바꾼 파일도 내용으로 알아본다.
    let copy = std::env::temp_dir().join(format!("bms-{}.hwp", std::process::id()));
    std::fs::copy(format!("{}/tests/samples/공문.hwpx", env!("CARGO_MANIFEST_DIR")), &copy).unwrap();
    let v = call("/api/open", json!({ "path": copy }));
    std::fs::remove_file(&copy).unwrap();
    assert_eq!(v["sections"].as_array().map(Vec::len), Some(2), "{v}");
}

#[test]
fn bad_files_become_messages() {
    for name in ["없는 파일.docx", "옛날.xls"] {
        assert!(open(name)["error"].is_string(), "{name}");
    }
}

#[test]
fn old_formats_open_but_are_not_overwritten() {
    for (name, kind) in [("옛 매출.xls", "book"), ("옛 보고서.doc", "pages"), ("옛 발표.ppt", "slides")] {
        let v = open(name);
        assert_eq!(v["type"], kind, "{name} {}", v["error"]);
        let path = std::env::temp_dir().join(format!("betterms-{}-{name}", std::process::id()));
        let no = call("/api/save", json!({ "id": v["id"], "path": path }));
        assert!(no["error"].as_str().is_some_and(|e| e.contains("새 형식")) && !path.exists(), "{no}");
        // 꺼지기 전에 적어 두는 것은 그 이름으로 된다.
        let kept = call("/api/save", json!({ "id": v["id"], "path": path, "copy": true }));
        assert!(kept["error"].is_null() && std::fs::read(&path).unwrap().starts_with(b"PK"), "{kept}");
        assert_eq!(call("/api/open", json!({ "path": path }))["type"], kind);
        std::fs::remove_file(&path).unwrap();
    }
}

#[test]
fn unknown_text_opens() {
    let v = open("make.py");
    assert_eq!((v["type"].as_str(), v["kind"].as_str()), (Some("text"), Some("text")), "{v}");
}

#[test]
fn folder_lists_what_opens() {
    let v = call("/api/folder", json!({ "path": format!("{}/tests/samples/매출.xlsx", env!("CARGO_MANIFEST_DIR")) }));
    let names: Vec<&str> = v["files"].as_array().unwrap().iter().filter_map(|f| f["name"].as_str()).collect();
    assert!(names.contains(&"보고서.docx") && !names.contains(&"make.py"), "{names:?}");
}
