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
    let s = call("/api/sheet", json!({ "id": v["id"], "sheet": 0 }));
    // 행 = [번호, [[열, 스타일, 글자, …]]]
    let texts: Vec<&str> = s["rows"][2][1].as_array().unwrap().iter().filter_map(|c| c[2].as_str()).collect();
    assert_eq!(texts, ["2026-01-01", "대전", "151", "₩1,359", "₩205,209", "94.4%"]);
}

#[test]
fn powerpoint() {
    let v = open("발표.pptx");
    assert_eq!(v["slides"].as_array().map(Vec::len), Some(5), "{v}");
}

#[test]
fn bad_files_become_messages() {
    for name in ["없는 파일.docx", "make.py", "옛날.xls"] {
        assert!(open(name)["error"].is_string(), "{name}");
    }
}
