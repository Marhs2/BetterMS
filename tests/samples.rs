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
fn powerpoint() {
    let v = open("발표.pptx");
    assert_eq!(v["slides"].as_array().map(Vec::len), Some(5), "{v}");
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
