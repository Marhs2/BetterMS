//! BetterMS 문서 엔진. 창과 무관하게 `handle` 하나로 요청을 받아 응답을 돌려준다.

mod chart;
mod docx;
mod drawing;
mod hwp;
mod hwp5;
mod hwpdraw;
mod hwpx;
mod numfmt;
mod ole;
mod ooxml;
mod pptx;
mod xlsx;

use ooxml::{Package, Res};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

enum Doc {
    Pack(Package),
    Book(Box<xlsx::Book>),
    Hwp(hwp5::Media),
    /// CSV 원본. 화면이 시트를 달라고 할 때 JSON으로 바꾼다.
    Table(Vec<u8>),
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
    "webp", "bmp", "svg", "txt", "md", "log", "json", "xml", "hwp", "hwpx",
];

/// 화면이 아이콘과 색을 고르는 종류.
fn kind(ext: &str) -> &'static str {
    match ext {
        "docx" | "docm" | "dotx" => "docx",
        "xlsx" | "xlsm" | "xltx" | "csv" | "tsv" => "xlsx",
        "pptx" | "pptm" | "ppsx" | "potx" => "pptx",
        "hwp" | "hwpx" => "hwp",
        "pdf" => "pdf",
        e if image_mime(e).is_some() => "image",
        _ => "text",
    }
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub struct Reply {
    pub status: u16,
    pub mime: &'static str,
    pub csp: &'static str,
    pub body: Vec<u8>,
}

/// 문서에서 온 HTML이 섞이므로 스크립트는 우리 파일만 허용한다.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self'; font-src 'self'; connect-src 'self'; frame-src 'self'";
/// 문서 안의 파일(SVG 포함)은 어떤 것도 실행하지 못한다.
const CSP_MEDIA: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";

fn reply(mime: &'static str, body: impl Into<Vec<u8>>) -> Reply {
    Reply { status: 200, mime, csp: CSP, body: body.into() }
}

/// 실행 파일에 담긴 화면 파일들.
macro_rules! ui {
    ($path:expr; $($name:literal)*) => {
        match $path { $(concat!("/", $name) => Some(include_bytes!(concat!("../ui/", $name)).as_slice()),)* _ => None }
    };
}

pub fn handle(path: &str, body: &[u8]) -> Reply {
    let path = match path.split(['?', '#']).next().unwrap_or("") {
        "/" => "/index.html",
        p => p,
    };
    let file = ui!(path; "index.html" "app.css" "doc.css" "book.css" "show.css" "plain.css" "app.js" "base.js" "frame.js" "word.js" "deck.js" "book.js" "plain.js" "find.js" "print.js" "start.js" "panels.js" "pretendard.woff2" "hwp.ttf");
    if let Some(b) = file {
        let mime = match path.rsplit('.').next() {
            Some("html") => "text/html; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("ttf") => "font/ttf",
            _ => "font/woff2",
        };
        return reply(mime, b);
    }
    match path {
        "/api/open" => api(body, |v| open(&v).map(|v| v.to_string())),
        "/api/sheet" => api(body, sheet),
        "/api/close" => api(body, |v| {
            store().docs.remove(&(v["id"].as_u64().unwrap_or(0) as u32));
            Ok("null".into())
        }),
        "/api/stat" => api(body, |v| {
            let paths = v["paths"].as_array().cloned().unwrap_or_default();
            Ok(json!(paths.iter().map(|p| stamp(Path::new(p.as_str()?))).collect::<Vec<_>>()).to_string())
        }),
        "/api/folder" => api(body, |v| folder(Path::new(v["path"].as_str().unwrap_or(""))).map(|v| v.to_string())),
        _ => media(path).unwrap_or(Reply { status: 404, ..reply("text/plain", "") }),
    }
}

/// 암호를 물어야 하는 문서. 화면은 `locked`를 보고 암호 칸을 띄운다.
const LOCKED: &str = "암호가 걸린 문서입니다.";
const WRONG: &str = "암호가 맞지 않습니다.";

fn api(body: &[u8], f: impl FnOnce(Value) -> Res<String> + Send) -> Reply {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    // 깊은 문서를 위한 넉넉한 스택. 손상된 파일이 패닉을 내도 앱은 살아남는다.
    let out = std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, || f(v));
        t.map_err(|e| e.to_string())?.join().map_err(|_| "문서를 해석하는 중 문제가 생겼습니다.".to_string())?
    });
    reply("application/json; charset=utf-8", out.unwrap_or_else(|e| json!({ "locked": e == LOCKED || e == WRONG, "error": e }).to_string()))
}

/// 바뀌었는지 알아보는 표시: [고친 시각(ms), 크기]
fn stamp(p: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(p).ok().filter(|m| m.is_file())?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    Some((t, m.len()))
}

/// 같은 폴더에서 열 수 있는 파일들. `path`는 폴더이거나 그 안의 파일이다.
fn folder(path: &Path) -> Res<Value> {
    let dir = if path.is_dir() { path } else { path.parent().ok_or("폴더를 찾을 수 없습니다.")? };
    let read = std::fs::read_dir(dir).map_err(|_| "폴더를 읽을 수 없습니다.")?;
    let files: Vec<Value> = read
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let (name, ext) = (e.file_name().to_string_lossy().into_owned(), ext_of(&p));
            // `~$`는 Office가 편집 중에 두는 잠금 파일이다.
            if name.starts_with("~$") || !EXTENSIONS.contains(&ext.as_str()) {
                return None;
            }
            let (t, size) = stamp(&p)?;
            Some(json!({ "name": name, "path": p.to_string_lossy(), "kind": kind(&ext), "t": t, "size": size }))
        })
        .collect();
    Ok(json!({ "dir": dir.to_string_lossy(), "files": files }))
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
        Doc::Pack(p) => part_of(part, |f| p.read(f)),
        Doc::Book(b) => part_of(part, |f| b.pkg.read(f)),
        Doc::Hwp(m) => part_of(part, |f| m.read(f)),
        Doc::Table(_) => None,
    }
}

fn part_of(part: &str, read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Reply> {
    let path = ooxml::url_decode(part);
    let mime = image_mime(path.rsplit('.').next()?)?;
    Some(Reply { csp: CSP_MEDIA, ..reply(mime, read(&path)?) })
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
        Doc::Table(t) => Ok(xlsx::csv(&decode(t).0)),
        _ => Err("시트가 없는 문서입니다.".into()),
    }
}

fn open(v: &Value) -> Res<Value> {
    let path = v["path"].as_str().unwrap_or("");
    let p = Path::new(path);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = ext_of(p);
    let known = EXTENSIONS.contains(&ext.as_str());
    if matches!(ext.as_str(), "doc" | "xls" | "ppt") {
        return Err(format!("옛 형식(.{ext})은 열 수 없습니다. Office에서 .{ext}x로 다시 저장해 주세요."));
    }
    let seen = stamp(p);
    // 다 읽고 바로 닫는다. 파일을 잡아 두지 않으므로 다른 프로그램이 계속 저장할 수 있다.
    let bytes = std::fs::read(p).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "파일을 찾을 수 없습니다. 옮기거나 지운 파일일 수 있습니다.".to_string(),
        std::io::ErrorKind::PermissionDenied => "파일을 읽을 권한이 없습니다.".into(),
        _ if e.raw_os_error() == Some(32) => "다른 프로그램이 이 파일을 혼자 쓰고 있습니다. 그 프로그램을 닫고 다시 열어 주세요.".into(),
        _ => format!("파일을 읽지 못했습니다: {e}"),
    })?;
    if !known && !looks_like_text(&bytes) {
        return Err(match ext.as_str() {
            "" => "확장자가 없어 형식을 알 수 없습니다.".into(),
            _ => format!(".{ext} 파일은 지원하지 않습니다."),
        });
    }
    let id = {
        let mut s = store();
        s.next += 1;
        s.next
    };
    let (doc, mut o) = load(id, bytes, &ext, &name, v)?;
    let pkg = match &doc {
        Doc::Pack(p) => Some(p),
        Doc::Book(b) => Some(&b.pkg),
        _ => None,
    };
    if let Some(p) = pkg {
        o["info"] = json!(info(p));
    }
    o["id"] = json!(id);
    o["name"] = json!(name);
    o["path"] = json!(path);
    o["kind"] = json!(kind(&ext));
    o["stamp"] = json!(seen);
    store().docs.insert(id, Arc::new(doc));
    Ok(o)
}

/// 문서 정보 창에 보일 [이름, 값] 목록.
fn info(p: &Package) -> Vec<(&'static str, String)> {
    let hwp = hwpx::info(p);
    if !hwp.is_empty() {
        return hwp;
    }
    let core = p.xml("docProps/core.xml").unwrap_or_default();
    let app = p.xml("docProps/app.xml").unwrap_or_default();
    let at = |x: &ooxml::El, n: &str| x.c(n).map(|e| e.text.trim().to_string()).filter(|t| !t.is_empty());
    let list = [
        ("제목", at(&core, "title")),
        ("만든 사람", at(&core, "creator")),
        ("마지막으로 저장한 사람", at(&core, "lastModifiedBy")),
        ("만든 때", at(&core, "created")),
        ("고친 때", at(&core, "modified")),
        ("만든 프로그램", at(&app, "Application")),
    ];
    list.into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
}

/// 확장자를 모르는 파일도 글자로만 되어 있으면 텍스트로 보여준다.
fn looks_like_text(b: &[u8]) -> bool {
    let head = &b[..b.len().min(8192)];
    let ctrl = |c: &u8| *c < 32 && !matches!(c, b'\t' | b'\n' | b'\r' | 0x0c | 0x1b);
    !b.is_empty() && b.len() < 200 << 20 && (encoding_rs::Encoding::for_bom(b).is_some() || !head.iter().any(|c| ctrl(c)))
}

fn load(id: u32, bytes: Vec<u8>, ext: &str, name: &str, ask: &Value) -> Res<(Doc, Value)> {
    let pack = |bytes: Vec<u8>| Package::open(id, unlock(bytes, ask["password"].as_str())?);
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
        // 확장자를 바꿔 저장한 파일이 흔하므로 내용으로 가른다.
        "hwp" | "hwpx" => {
            if bytes.starts_with(ole::MAGIC) {
                let (m, v) = hwp5::open(id, ole::Ole::open(bytes).ok_or("파일이 손상되어 열 수 없습니다.")?)?;
                return Ok((Doc::Hwp(m), v));
            }
            if bytes.starts_with(b"HWP Document File V") {
                return Err("한글 97 이전 형식으로 저장된 문서입니다. 한글에서 새 형식으로 다시 저장해 주세요.".into());
            }
            let p = Package::open(id, bytes)?;
            let v = hwpx::open(&p)?;
            (Doc::Pack(p), v)
        }
        "csv" | "tsv" => (Doc::Table(bytes), xlsx::csv_meta(name)),
        "pdf" => (Doc::Raw(bytes, "application/pdf"), json!({ "type": "pdf" })),
        e => match image_mime(e) {
            Some(m) => (Doc::Raw(bytes, m), json!({ "type": "image" })),
            None => (Doc::Table(vec![]), json!({ "type": "text", "text": decode(&bytes).0 })),
        },
    })
}

/// 암호가 걸린 Office 파일은 ZIP이 아니라 OLE 컨테이너다. 메모리에서만 풀고 암호는 남기지 않는다.
fn unlock(bytes: Vec<u8>, password: Option<&str>) -> Res<Vec<u8>> {
    if !bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Ok(bytes);
    }
    let mark: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
    if !bytes.windows(mark.len()).any(|w| w == mark) {
        return Err("확장자와 달리 옛 형식으로 저장된 파일입니다. Office에서 새 형식으로 다시 저장해 주세요.".into());
    }
    let password = password.ok_or(LOCKED)?;
    match office_crypto::decrypt_from_bytes(bytes, password) {
        Ok(b) if b.starts_with(b"PK") => Ok(b),
        Err(office_crypto::DecryptError::Unimplemented(_)) => Err("이 암호 방식은 아직 풀 수 없습니다. Office에서 암호를 풀고 다시 저장해 주세요.".into()),
        _ => Err(WRONG.into()),
    }
}

/// BOM → UTF-8 → EUC-KR(CP949) 순으로 시도한다. 한국어 Excel의 CSV는 대개 CP949다.
fn decode(b: &[u8]) -> (Cow<'_, str>, &'static str) {
    if let Some((enc, n)) = encoding_rs::Encoding::for_bom(b) {
        return (enc.decode_without_bom_handling(&b[n..]).0, enc.name());
    }
    match std::str::from_utf8(b) {
        Ok(s) => (s.into(), "UTF-8"),
        Err(_) => (encoding_rs::EUC_KR.decode(b).0, "EUC-KR"),
    }
}
