//! BetterMS 문서 엔진. 창과 무관하게 `handle` 하나로 요청을 받아 응답을 돌려준다.

mod chart;
mod docx;
mod drawing;
mod numfmt;
mod ooxml;
mod pptx;
mod xlsx;

use ooxml::{Package, Res};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

enum Doc {
    Pack(Package),
    Book(Box<xlsx::Book>),
    /// CSV 시트 하나 (JSON)
    Table(String),
    /// 브라우저가 직접 그리는 파일 (PDF·이미지)
    Raw(Vec<u8>, &'static str),
}

#[derive(Default)]
struct Store {
    next: u32,
    docs: HashMap<u32, Arc<Doc>>,
}

fn store() -> std::sync::MutexGuard<'static, Store> {
    static S: OnceLock<Mutex<Store>> = OnceLock::new();
    S.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// 열 수 있는 확장자. 파일 선택 창과 화면이 함께 쓴다.
pub const EXTENSIONS: &[&str] = &[
    "docx", "docm", "dotx", "xlsx", "xlsm", "xltx", "pptx", "pptm", "ppsx", "potx", "csv", "tsv", "pdf", "png", "jpg", "jpeg", "gif",
    "webp", "bmp", "svg", "txt", "md", "log", "json", "xml",
];

pub struct Reply {
    pub status: u16,
    pub mime: &'static str,
    pub csp: &'static str,
    pub body: Vec<u8>,
}

/// 문서에서 온 HTML이 섞이므로 스크립트는 우리 파일만 허용한다.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; frame-src 'self'";
/// 문서 안의 파일(SVG 포함)은 어떤 것도 실행하지 못한다.
const CSP_MEDIA: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";

fn reply(mime: &'static str, body: impl Into<Vec<u8>>) -> Reply {
    Reply { status: 200, mime, csp: CSP, body: body.into() }
}

pub fn handle(path: &str, body: &[u8]) -> Reply {
    let path = path.split(['?', '#']).next().unwrap_or("");
    match path {
        "/" | "/index.html" => reply("text/html; charset=utf-8", include_str!("../ui/index.html")),
        "/app.css" => reply("text/css; charset=utf-8", include_str!("../ui/app.css")),
        "/app.js" => reply("text/javascript; charset=utf-8", include_str!("../ui/app.js")),
        "/reader.js" => reply("text/javascript; charset=utf-8", include_str!("../ui/reader.js")),
        "/book.js" => reply("text/javascript; charset=utf-8", include_str!("../ui/book.js")),
        "/pretendard.woff2" => reply("font/woff2", include_bytes!("../ui/pretendard.woff2").as_slice()),
        "/api/open" => api(body, |v| open(v["path"].as_str().unwrap_or("")).map(|v| v.to_string())),
        "/api/sheet" => api(body, sheet),
        "/api/close" => api(body, |v| {
            store().docs.remove(&(v["id"].as_u64().unwrap_or(0) as u32));
            Ok("null".into())
        }),
        _ => media(path).unwrap_or(Reply { status: 404, ..reply("text/plain", "") }),
    }
}

fn api(body: &[u8], f: impl FnOnce(Value) -> Res<String> + Send) -> Reply {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    // 깊은 문서를 위한 넉넉한 스택. 손상된 파일이 패닉을 내도 앱은 살아남는다.
    let out = std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || f(v));
        t.map_err(|e| e.to_string())?.join().map_err(|_| "문서를 해석하는 중 문제가 생겼습니다.".to_string())?
    });
    reply("application/json; charset=utf-8", out.unwrap_or_else(|e| json!({ "error": e }).to_string()))
}

fn media(path: &str) -> Option<Reply> {
    let (id, part) = path.strip_prefix("/m/")?.split_once('/')?;
    let doc = store().docs.get(&id.parse().ok()?)?.clone();
    match &*doc {
        Doc::Raw(b, mime) => {
            // PDF 뷰어는 sandbox 안에서 동작하지 않는다. PDF 자체의 스크립트는 뷰어가 격리한다.
            let csp = if *mime == "application/pdf" { "" } else { CSP_MEDIA };
            Some(Reply { csp, ..reply(mime, b.clone()) })
        }
        Doc::Pack(p) => part_of(p, part),
        Doc::Book(b) => part_of(&b.pkg, part),
        Doc::Table(_) => None,
    }
}

fn part_of(p: &Package, part: &str) -> Option<Reply> {
    let path = ooxml::url_decode(part);
    let mime = image_mime(path.rsplit('.').next()?)?;
    Some(Reply { csp: CSP_MEDIA, ..reply(mime, p.read(&path)?) })
}

fn image_mime(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" | "jfif" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

fn sheet(v: Value) -> Res<String> {
    let doc = store().docs.get(&(v["id"].as_u64().unwrap_or(0) as u32)).cloned().ok_or("이미 닫힌 문서입니다.")?;
    match &*doc {
        Doc::Book(b) => b.sheet(v["sheet"].as_u64().unwrap_or(0) as usize),
        Doc::Table(t) => Ok(t.clone()),
        _ => Err("시트가 없는 문서입니다.".into()),
    }
}

fn open(path: &str) -> Res<Value> {
    let p = Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(match ext.as_str() {
            "doc" | "xls" | "ppt" => format!("옛 형식(.{ext})은 열 수 없습니다. Office에서 .{ext}x로 다시 저장해 주세요."),
            "hwp" | "hwpx" => "한글 문서는 아직 지원하지 않습니다.".into(),
            _ => format!(".{ext} 파일은 지원하지 않습니다."),
        });
    }
    let bytes = std::fs::read(p).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "파일을 찾을 수 없습니다. 옮기거나 지운 파일일 수 있습니다.".to_string(),
        std::io::ErrorKind::PermissionDenied => "파일을 읽을 권한이 없습니다.".into(),
        _ => format!("파일을 읽지 못했습니다: {e}"),
    })?;
    let id = {
        let mut s = store();
        s.next += 1;
        s.next
    };
    let (doc, mut v) = load(id, bytes, &ext, &name)?;
    v["id"] = json!(id);
    v["name"] = json!(name);
    v["path"] = json!(path);
    v["kind"] = json!(match ext.as_str() {
        "docx" | "docm" | "dotx" => "docx",
        "xlsx" | "xlsm" | "xltx" | "csv" | "tsv" => "xlsx",
        "pptx" | "pptm" | "ppsx" | "potx" => "pptx",
        "pdf" => "pdf",
        e if image_mime(e).is_some() => "image",
        _ => "text",
    });
    store().docs.insert(id, Arc::new(doc));
    Ok(v)
}

fn load(id: u32, bytes: Vec<u8>, ext: &str, name: &str) -> Res<(Doc, Value)> {
    let pack = |bytes: Vec<u8>| {
        // 암호가 걸린 Office 파일은 ZIP이 아니라 OLE 컨테이너다.
        if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            return Err("암호가 걸렸거나 옛 형식으로 저장된 파일입니다. Office에서 암호를 풀고 다시 저장해 주세요.".to_string());
        }
        Package::open(id, bytes)
    };
    Ok(match ext {
        "docx" | "docm" | "dotx" => {
            let p = pack(bytes)?;
            let v = docx::open(&p)?;
            (Doc::Pack(p), v)
        }
        "pptx" | "pptm" | "ppsx" | "potx" => {
            let p = pack(bytes)?;
            let v = pptx::open(&p)?;
            (Doc::Pack(p), v)
        }
        "xlsx" | "xlsm" | "xltx" => {
            let (b, v) = xlsx::Book::open(pack(bytes)?)?;
            (Doc::Book(Box::new(b)), v)
        }
        "csv" | "tsv" => {
            let (meta, sheet) = xlsx::csv(&decode(&bytes), name);
            (Doc::Table(sheet.to_string()), meta)
        }
        "pdf" => (Doc::Raw(bytes, "application/pdf"), json!({ "type": "pdf" })),
        e => match image_mime(e) {
            Some(m) => (Doc::Raw(bytes, m), json!({ "type": "image" })),
            None => (Doc::Table("null".into()), json!({ "type": "text", "text": decode(&bytes) })),
        },
    })
}

/// BOM → UTF-8 → EUC-KR(CP949) 순으로 시도한다. 한국어 Excel의 CSV는 대개 CP949다.
fn decode(b: &[u8]) -> String {
    if let Some((enc, n)) = encoding_rs::Encoding::for_bom(b) {
        return enc.decode_without_bom_handling(&b[n..]).0.into_owned();
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.into(),
        Err(_) => encoding_rs::EUC_KR.decode(b).0.into_owned(),
    }
}
