//! BetterMS 문서 엔진. 창과 무관하게 `handle` 하나로 요청을 받아 응답을 돌려준다.

mod blank;
mod calc;
mod chart;
mod clip;
mod crypt;
mod docx;
mod drawing;
mod hwp;
mod hwp5;
mod hwpdraw;
mod hwpx;
mod numfmt;
mod old;
mod ole;
mod ooxml;
mod parts;
mod past;
mod pdf;
mod pptx;
mod raw;
mod text;
mod xlsx;

use ooxml::{Package, Res};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard};
use std::time::UNIX_EPOCH;

pub use old::modern;
pub use xlsx::{cramped, tall, Item, Sink};

/// 칸을 고칠 때 보일 글. 그대로 다시 넣으면 같은 값이 된다. `raw`는 시트가 준 글이고, `plain`이면 수식이나 수가 아니다.
pub fn entry(raw: &str, plain: bool) -> Cow<'_, str> {
    if !plain {
        return calc::shown(raw);
    }
    let first = |c: &[char]| raw.starts_with(c) && !raw[1..].starts_with([' ', '-']);
    let odd = raw.starts_with(['\'', '=']) || first(&['+', '-']) || calc::typed(raw, 0.0).is_some() || calc::error(raw).is_some() || matches!(raw.to_uppercase().as_str(), "TRUE" | "FALSE");
    if odd { format!("'{raw}").into() } else { raw.into() }
}

enum Doc {
    Word(Box<RwLock<docx::Word>>),
    Hwpx(Box<RwLock<hwpx::Hwpx>>),
    Deck(Box<RwLock<pptx::Deck>>),
    Book(Box<RwLock<xlsx::Book>>),
    Hwp(Box<RwLock<hwp5::Hwp>>),
    /// CSV. 화면이 시트를 달라고 할 때 디스크에서 읽어 JSON으로 바꾼다.
    Table(Mutex<xlsx::Table>),
    /// 메모와 표시를 더할 수 있게 연 PDF
    Pdf(RwLock<pdf::Pdf>),
    /// 브라우저가 직접 그리는 파일 (PDF·이미지). 달라고 할 때마다 디스크에서 읽고 메모리에는 남기지 않는다.
    File(PathBuf, &'static str),
    Text(RwLock<text::Text>),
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
    "webp", "bmp", "svg", "txt", "md", "log", "json", "xml", "hwp", "hwpx", "doc", "dot", "xls", "xlt", "ppt", "pps", "pot",
];

/// 화면이 아이콘과 색을 고르는 종류.
pub fn kind(ext: &str) -> &'static str {
    match old::modern(ext).unwrap_or(ext) {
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
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; font-src 'self'; connect-src 'self'; frame-src 'self'";
/// 문서 안의 파일(SVG 포함)은 어떤 것도 실행하지 못한다.
const CSP_MEDIA: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox";

fn reply(mime: &'static str, body: impl Into<Vec<u8>>) -> Reply {
    Reply { status: 200, mime, csp: CSP, body: body.into() }
}

/// 실행 파일에 담긴 화면 파일들.
macro_rules! ui {
    ($path:expr; $($name:literal)*) => {
        match $path { $(#[cfg(feature = "ui")] concat!("/", $name) => Some(include_bytes!(concat!("../ui/", $name)).as_slice()),)* _ => None }
    };
}

pub fn handle(path: &str, body: &[u8]) -> Reply {
    let path = match path.split(['?', '#']).next().unwrap_or("") {
        "/" => "/index.html",
        p => p,
    };
    let file: Option<&[u8]> = ui!(path; "index.html" "app.css" "doc.css" "book.css" "show.css" "plain.css" "app.js" "base.js" "frame.js" "word.js" "deck.js" "show.js" "aside.html" "aside.js" "aside.css" "book.js" "plain.js" "text.js" "md.js" "find.js" "print.js" "start.js" "panels.js" "match.js" "pretendard.woff2" "hwp.ttf");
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
        "/api/edit" => api(body, |v| on_doc(&v, |b| if v["take"]["pick"].is_array() { b.choices(&v) } else if v["take"]["pivot"].is_array() { b.pivot_info(&v) } else if v["take"].is_object() { b.take(&v) } else { b.edit(&v) }, |t| t.edit(&v), |w| if v["take"].is_object() { w.copy(&v) } else { w.edit(&v) }, |d| if v["take"].is_object() { d.take(&v["take"]) } else { d.edit(&v) }, |h| if v["take"].is_object() { h.copy(&v) } else { h.edit(&v) }, |h| if v["take"].is_object() { h.copy(&v) } else { h.edit(&v) }, |t| write(t).edit(&v), |p| p.edit(&v))),
        "/api/undo" => api(body, |v| on_doc(&v, |b| b.turn(v["again"] == true), |t| t.turn(v["again"] == true), |w| w.turn(v["again"] == true), |d| d.turn(v["again"] == true), |h| h.turn(v["again"] == true), |h| h.turn(v["again"] == true), |t| write(t).turn(v["again"] == true), |p| p.turn(v["again"] == true))),
        "/api/pages" => api(body, pages),
        "/api/save" => api(body, |v| {
            // 따로 적어 두는 것은 저장한 것으로 치지 않는다.
            let kept = |o: &Value| !o["stamp"].is_null() && v["copy"] != true;
            let book = |b: &mut xlsx::Book| { let o = save(&v, || b.bytes().map(Ok))?; if kept(&o) { b.saved() } Ok(o) };
            let table = |t: &mut xlsx::Table| { let o = save(&v, || if v["copy"] == true { t.copy() } else { t.bytes(v["utf8"] == true) })?; if kept(&o) { t.saved(Path::new(v["path"].as_str().unwrap_or(""))) } Ok(o) };
            let word = |w: &mut docx::Word| { let o = save(&v, || w.bytes().map(Ok))?; if kept(&o) { w.saved() } Ok(o) };
            let deck = |d: &mut pptx::Deck| { let o = save(&v, || d.bytes().map(Ok))?; if kept(&o) { d.saved() } Ok(o) };
            let hwpx = |h: &mut hwpx::Hwpx| { let o = save(&v, || h.bytes().map(Ok))?; if kept(&o) { h.saved() } Ok(o) };
            let hwp = |h: &mut hwp5::Hwp| { let o = save(&v, || h.bytes().map(Ok))?; if kept(&o) { h.saved() } Ok(o) };
            // 디스크에 적는 동안에도 계속 칠 수 있게 붙잡고 있지 않는다.
            let text = |t: &RwLock<text::Text>| { let o = save(&v, || if v["copy"] == true { write(t).copy() } else { write(t).bytes(v["utf8"] == true) })?; if kept(&o) { write(t).saved(Path::new(v["path"].as_str().unwrap_or(""))) } Ok(o) };
            let pdf = |p: &mut pdf::Pdf| { let o = save(&v, || Ok(Ok(p.bytes().0.to_vec())))?; if kept(&o) { p.saved() } Ok(o) };
            on_doc(&v, book, table, word, deck, hwpx, hwp, text, pdf)
        }),
        "/api/more" => api(body, |v| match store().docs.get(&(v["id"].as_u64().unwrap_or(0) as u32)).cloned().as_deref() {
            Some(Doc::Text(t)) => write(t).more().map(|s| json!(s).to_string()),
            _ => Err("이미 닫힌 문서입니다.".into()),
        }),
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

/// 깊은 문서를 위한 넉넉한 스택에서 한다. 손상된 파일이 패닉을 내도 앱은 살아남는다.
fn apart<T: Send>(f: impl FnOnce() -> Res<T> + Send) -> Res<T> {
    std::thread::scope(|s| {
        let t = std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(s, f);
        t.map_err(|e| e.to_string())?.join().map_err(|_| "문서를 해석하는 중 문제가 생겼습니다.".to_string())?
    })
}

/// 시트의 칸을 `to`에 바로 넘기고 나머지(너비, 합친 칸 등)를 돌려준다. `/api/sheet`와 달리 칸을 JSON으로 옮겨 적지 않는다.
/// `read`: CSV를 읽는 인코딩과 구분자. 비었으면 알아낸다.
pub fn cells(id: u64, sheet: usize, read: &[String; 2], to: &mut (dyn Sink + Send)) -> Result<Value, String> {
    let doc = store().docs.get(&(id as u32)).cloned().ok_or("이미 닫힌 문서입니다.")?;
    apart(|| match &*doc {
        Doc::Book(b) => self::read(b).each(sheet, to),
        Doc::Table(t) => t.lock().unwrap_or_else(|e| e.into_inner()).each(Some(read[0].as_str()).filter(|e| !e.is_empty()), read[1].bytes().next(), to),
        _ => Err("시트가 없는 문서입니다.".into()),
    })
}

fn api(body: &[u8], f: impl FnOnce(Value) -> Res<String> + Send) -> Reply {
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    reply("application/json; charset=utf-8", apart(|| f(v)).unwrap_or_else(|e| json!({ "locked": e == LOCKED || e == crypt::WRONG, "error": e }).to_string()))
}

/// 연 PDF의 지금 바이트와 새 객체에 쓸 번호. 화면이 저장할 것과 똑같은 것을 그리게 한다.
pub fn pdf(id: u64) -> Option<(Arc<Vec<u8>>, u32)> {
    match &**store().docs.get(&(id as u32))? { Doc::Pdf(p) => Some(read(p).bytes()), _ => None }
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
        Doc::File(p, mime) => {
            // PDF 뷰어는 sandbox 안에서 동작하지 않는다. PDF 자체의 스크립트는 뷰어가 격리한다.
            let csp = if *mime == "application/pdf" { "" } else { CSP_MEDIA };
            Some(Reply { csp, ..reply(mime, std::fs::read(p).ok()?) })
        }
        Doc::Text(t) => {
            let p = read(t).beside(&ooxml::url_decode(part))?;
            let mime = image_mime(&ext_of(&p))?;
            Some(Reply { csp: CSP_MEDIA, ..reply(mime, std::fs::read(p).ok()?) })
        }
        Doc::Word(w) => part_of(part, |f| read(w).pkg.read(f)),
        Doc::Deck(d) => part_of(part, |f| read(d).pkg.read(f)),
        Doc::Book(b) => part_of(part, |f| read(b).pkg.read(f)),
        Doc::Hwpx(h) => part_of(part, |f| read(h).pkg.read(f)),
        Doc::Hwp(h) => part_of(part, |f| read(h).read(f)),
        Doc::Table(_) | Doc::Pdf(_) => None,
    }
}

fn part_of(part: &str, read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Reply> {
    let path = ooxml::url_decode(part);
    let ext = path.rsplit('.').next()?;
    let mime = image_mime(ext).or(media_mime(ext)).or(film_mime(ext))?;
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

/// 웹뷰가 재생할 수 있는 영상·소리.
fn media_mime(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        _ => return None,
    })
}

/// 브라우저는 못 틀지만 Windows는 트는 영상과 소리
fn film_mime(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "wmv" | "asf" => "video/x-ms-wmv",
        "avi" => "video/x-msvideo",
        "mpg" | "mpeg" => "video/mpeg",
        "3gp" => "video/3gpp",
        "wma" => "audio/x-ms-wma",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        _ => return None,
    })
}

/// 고치다가 멈춘 적이 있어도 파일 내용은 다 고친 뒤에 한꺼번에 바꾸므로 읽을 수 있다.
fn read<T>(b: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    b.read().unwrap_or_else(|e| e.into_inner())
}

fn write<T>(b: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> { b.write().unwrap_or_else(|e| e.into_inner()) }

/// 고칠 수 있는 문서에 일을 시킨다.
fn on_doc(v: &Value, book: impl FnOnce(&mut xlsx::Book) -> Res<Value>, table: impl FnOnce(&mut xlsx::Table) -> Res<Value>, word: impl FnOnce(&mut docx::Word) -> Res<Value>, deck: impl FnOnce(&mut pptx::Deck) -> Res<Value>, hwpx: impl FnOnce(&mut hwpx::Hwpx) -> Res<Value>, hwp: impl FnOnce(&mut hwp5::Hwp) -> Res<Value>, text: impl FnOnce(&RwLock<text::Text>) -> Res<Value>, pdf: impl FnOnce(&mut pdf::Pdf) -> Res<Value>) -> Res<String> {
    let doc = store().docs.get(&(v["id"].as_u64().unwrap_or(0) as u32)).cloned().ok_or("이미 닫힌 문서입니다.")?;
    match &*doc {
        Doc::Book(b) => book(&mut b.write().unwrap_or_else(|e| e.into_inner())),
        Doc::Table(t) => table(&mut t.lock().unwrap_or_else(|e| e.into_inner())),
        Doc::Word(w) => word(&mut w.write().unwrap_or_else(|e| e.into_inner())),
        Doc::Deck(d) => deck(&mut d.write().unwrap_or_else(|e| e.into_inner())),
        Doc::Hwpx(h) => hwpx(&mut h.write().unwrap_or_else(|e| e.into_inner())),
        Doc::Hwp(h) => hwp(&mut h.write().unwrap_or_else(|e| e.into_inner())),
        Doc::Text(t) => text(t),
        Doc::Pdf(p) => pdf(&mut p.write().unwrap_or_else(|e| e.into_inner())),
        _ => Err("아직 고칠 수 없는 형식입니다.".into()),
    }
    .map(|v| v.to_string())
}

/// `stamp`는 열거나 마지막으로 저장했을 때의 표시. 그 뒤 다른 프로그램이 고쳤으면 쓰지 않고 알린다.
/// 지금 인코딩으로 적을 수 없는 글자가 있으면 쓰지 않고 그 글자를 알린다.
fn save(v: &Value, bytes: impl FnOnce() -> Res<Result<Vec<u8>, (char, &'static str)>>) -> Res<Value> {
    let path = Path::new(v["path"].as_str().unwrap_or(""));
    // 옛 형식은 읽기만 하고 새 형식으로만 저장한다. 원본을 덮지 않는다. 따로 적어 두는 것은 속만 새 형식이면 된다.
    if let (Some(new), false) = (old::modern(&ext_of(path)), v["copy"] == true) {
        return Err(format!("옛 형식(.{})으로는 저장할 수 없습니다. 새 형식(.{new})으로 저장해 주세요.", ext_of(path)));
    }
    let now = stamp(path);
    if v["force"] != true && !v["stamp"].is_null() && json!(now) != v["stamp"] && now.is_some() {
        return Ok(json!({ "changed": true }));
    }
    match bytes()? {
        Ok(b) => store_file(path, &b)?,
        Err((c, enc)) => return Ok(json!({ "bad": c, "enc": enc })),
    }
    Ok(json!({ "stamp": stamp(path) }))
}

/// 같은 폴더에 새 파일을 다 쓴 뒤 이름을 바꾼다. 도중에 멈춰도 원본은 그대로 남는다.
fn store_file(path: &Path, bytes: &[u8]) -> Res<()> {
    // 바로 가기(심볼릭 링크)를 파일로 바꿔 놓지 않는다.
    let path = std::fs::canonicalize(path).unwrap_or(path.into());
    let old = std::fs::metadata(&path).ok().map(|m| m.permissions());
    if old.as_ref().is_some_and(|p| p.readonly()) {
        return Err("읽기 전용 파일이라 저장할 수 없습니다. 다른 이름으로 저장해 주세요.".into());
    }
    let name = path.file_name().ok_or("저장할 이름이 없습니다.")?.to_string_lossy().into_owned();
    let temp = path.with_file_name(format!("~{}-{name}", std::process::id()));
    let write = || {
        let mut f = std::fs::File::create(&temp)?;
        std::io::Write::write_all(&mut f, bytes)?;
        if let Some(p) = old {
            f.set_permissions(p)?;
        }
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, &path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        match e.kind() {
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy => "저장할 수 없습니다. 다른 프로그램이 이 파일을 쓰고 있거나 저장할 권한이 없습니다.".into(),
            std::io::ErrorKind::StorageFull => "디스크에 남은 자리가 없어 저장하지 못했습니다.".into(),
            _ if matches!(e.raw_os_error(), Some(32 | 33)) => "다른 프로그램이 이 파일을 쓰고 있어 저장할 수 없습니다. 그 프로그램을 닫고 다시 저장해 주세요.".into(),
            _ => format!("저장하지 못했습니다: {e}"),
        }
    })
}

/// 고친 뒤의 쪽들. 그리는 동안에도 고칠 수 있게 지금 모습을 떠서 그린다.
fn pages(v: Value) -> Res<String> {
    let doc = store().docs.get(&(v["id"].as_u64().unwrap_or(0) as u32)).cloned().ok_or("이미 닫힌 문서입니다.")?;
    let (mut o, kind) = match &*doc {
        Doc::Word(w) => { let now = read(w).pkg.snap(); (docx::open(&now, true)?, "docx") }
        Doc::Hwpx(h) => { let now = read(h).pkg.snap(); (hwpx::open(&now, true)?, "hwp") }
        Doc::Hwp(h) => { let now = read(h).view(); (now()?, "hwp") }
        Doc::Deck(d) => {
            let now = read(d).pkg.snap();
            let mut o = pptx::open(&now, true)?;
            o["layouts"] = json!(read(d).layouts());
            (o, "pptx")
        }
        Doc::Text(t) => (write(t).now(&v)?, "text"),
        _ => return Err("쪽이 없는 문서입니다.".into()),
    };
    (o["id"], o["kind"]) = (v["id"].clone(), kind.into());
    Ok(o.to_string())
}

fn sheet(v: Value) -> Res<String> {
    let doc = store().docs.get(&(v["id"].as_u64().unwrap_or(0) as u32)).cloned().ok_or("이미 닫힌 문서입니다.")?;
    match &*doc {
        // 셀의 표시 형식을 빌려 숫자를 적는다: { style, nums }
        Doc::Book(b) if v["nums"].is_array() => {
            let nums: Vec<f64> = v["nums"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            Ok(json!(read(b).format(v["style"].as_u64().unwrap_or(0) as usize, &nums)).to_string())
        }
        Doc::Book(b) => read(b).sheet(v["sheet"].as_u64().unwrap_or(0) as usize),
        Doc::Table(t) => t.lock().unwrap_or_else(|e| e.into_inner()).sheet(v["enc"].as_str(), v["sep"].as_str().and_then(|s| s.bytes().next())),
        _ => Err("시트가 없는 문서입니다.".into()),
    }
}

/// `from`: 저장하지 못하고 꺼져 따로 적어 둔 내용. 이름과 저장할 곳은 `path`다.
fn open(v: &Value) -> Res<Value> {
    let path = v["path"].as_str().unwrap_or("");
    let p = Path::new(path);
    let from = v["from"].as_str().map(Path::new);
    let src = from.unwrap_or(p);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = ext_of(p);
    let seen = stamp(p);
    let id = {
        let mut s = store();
        s.next += 1;
        s.next
    };
    let (doc, mut o) = match kind(&ext) {
        "pdf" | "image" => {
            let (doc, o) = file(src, &ext)?;
            if ext == "pdf" && v["seats"] == true { (Doc::Pdf(RwLock::new(pdf::Pdf::new(std::fs::read(src).map_err(why)?, v["password"].as_str().unwrap_or("")))), o) } else { (doc, o) }
        }
        "text" if v["blank"] == true => { let mut t = text::Text::blank(p); let o = t.now(v)?; (Doc::Text(RwLock::new(t)), o) }
        "text" => {
            let (t, o) = text::open(src, EXTENSIONS.contains(&ext.as_str()), v).map_err(|e| match ext.as_str() {
                _ if e != text::BINARY => e,
                "" => "확장자가 없어 형식을 알 수 없습니다.".into(),
                e if EXTENSIONS.contains(&e) => text::BINARY.into(),
                _ => format!(".{ext} 파일은 지원하지 않습니다."),
            })?;
            (Doc::Text(RwLock::new(t)), o)
        }
        _ if matches!(ext.as_str(), "csv" | "tsv") => {
            std::fs::File::open(src).map_err(why)?;
            (Doc::Table(Mutex::new(xlsx::Table::new(src.into()))), xlsx::csv_meta(&name))
        }
        // 다 읽고 바로 닫는다. 파일을 잡아 두지 않으므로 다른 프로그램이 계속 저장할 수 있다.
        _ if v["blank"] == true => load(id, blank::file(&ext)?, &ext, v)?,
        _ => load(id, std::fs::read(src).map_err(why)?, &ext, v)?,
    };
    if from.is_some() {
        match &doc {
            Doc::Book(b) => b.write().unwrap_or_else(|e| e.into_inner()).edit.lose(),
            Doc::Table(t) => t.lock().unwrap_or_else(|e| e.into_inner()).lose(),
            Doc::Text(t) => write(t).lose(p)?,
            Doc::Word(w) => w.write().unwrap_or_else(|e| e.into_inner()).past.lose(),
            Doc::Deck(d) => d.write().unwrap_or_else(|e| e.into_inner()).past.lose(),
            Doc::Hwpx(h) => h.write().unwrap_or_else(|e| e.into_inner()).past.lose(),
            Doc::Hwp(h) => h.write().unwrap_or_else(|e| e.into_inner()).inner.past.lose(),
            Doc::Pdf(p) => p.write().unwrap_or_else(|e| e.into_inner()).lose(),
            _ => {}
        }
    }
    match &doc {
        Doc::Book(b) => o["info"] = json!(info(&read(b).pkg)),
        Doc::Word(w) => o["info"] = json!(info(&read(w).pkg)),
        Doc::Hwpx(h) => o["info"] = json!(info(&read(h).pkg)),
        Doc::Deck(d) => o["info"] = json!(info(&read(d).pkg)),
        _ => {}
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

/// 파일을 읽지 못한 까닭과 할 일.
fn why(e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "파일을 찾을 수 없습니다. 옮기거나 지운 파일일 수 있습니다.".into(),
        std::io::ErrorKind::PermissionDenied => "파일을 읽을 권한이 없습니다.".into(),
        _ if e.raw_os_error() == Some(32) => "다른 프로그램이 이 파일을 혼자 쓰고 있습니다. 그 프로그램을 닫고 다시 열어 주세요.".into(),
        _ => format!("파일을 읽지 못했습니다: {e}"),
    }
}

/// 파일의 마지막 64KB 안에 `mark`가 있는가
fn ends(f: &mut std::fs::File, mark: &[u8]) -> std::io::Result<bool> {
    let mut tail = Vec::new();
    f.seek(SeekFrom::Start(f.metadata()?.len().saturating_sub(65536)))?;
    f.take(65536).read_to_end(&mut tail)?;
    Ok(tail.windows(mark.len()).any(|w| w == mark))
}

/// PDF와 이미지는 열 수 있는지만 보고, 내용은 화면이 달라고 할 때 읽는다.
fn file(p: &Path, ext: &str) -> Res<(Doc, Value)> {
    let mut head = Vec::new();
    let mut f = std::fs::File::open(p).map_err(why)?;
    f.by_ref().take(1024).read_to_end(&mut head).map_err(why)?;
    match image_mime(ext) {
        // 받다 만 PNG는 브라우저가 말없이 앞부분만 그리므로 끝을 알리는 표시가 있는지 본다.
        Some(m) => Ok((Doc::File(p.into(), m), json!({ "type": "image", "torn": ext == "png" && !ends(&mut f, b"IEND").map_err(why)? }))),
        None if head.windows(5).any(|w| w == b"%PDF-") => Ok((Doc::File(p.into(), "application/pdf"), json!({ "type": "pdf" }))),
        None => Err("PDF 형식이 아니거나 손상된 파일입니다.".into()),
    }
}

fn load(id: u32, bytes: Vec<u8>, ext: &str, ask: &Value) -> Res<(Doc, Value)> {
    let (bytes, ext, locked) = match old::modern(ext) {
        Some(new) => { let (b, l) = old::convert(bytes, ext, ask["password"].as_str())?; (b, new, l) }
        None => (bytes, ext, false),
    };
    let pack = |bytes: Vec<u8>| Package::open(id, unlock(bytes, ask["password"].as_str())?);
    Ok(match ext {
        "docx" | "docm" | "dotx" => {
            let sealed = locked || bytes.starts_with(ole::MAGIC);
            let p = pack(bytes)?;
            let v = docx::open(&p, ask["seats"] == true)?;
            (Doc::Word(Box::new(RwLock::new(docx::Word::new(p, sealed)))), v)
        }
        "pptx" | "pptm" | "ppsx" | "potx" => {
            let sealed = locked || bytes.starts_with(ole::MAGIC);
            let p = pack(bytes)?;
            let mut v = pptx::open(&p, ask["seats"] == true)?;
            let d = pptx::Deck::new(p, sealed);
            v["layouts"] = json!(d.layouts());
            (Doc::Deck(Box::new(RwLock::new(d))), v)
        }
        "xlsx" | "xlsm" | "xltx" => {
            let sealed = locked || bytes.starts_with(ole::MAGIC);
            let (mut b, v) = xlsx::Book::open(pack(bytes)?)?;
            b.edit.sealed = sealed;
            (Doc::Book(Box::new(RwLock::new(b))), v)
        }
        // 확장자를 바꿔 저장한 파일이 흔하므로 내용으로 가른다.
        "hwp" | "hwpx" => {
            if bytes.starts_with(ole::MAGIC) {
                let (h, v) = hwp5::open(id, ole::Ole::open(bytes).ok_or("파일이 손상되어 열 수 없습니다.")?, ask["seats"] == true)?;
                return Ok((Doc::Hwp(Box::new(RwLock::new(h))), v));
            }
            if bytes.starts_with(b"HWP Document File V") {
                return Err("한글 97 이전 형식으로 저장된 문서입니다. 한글에서 새 형식으로 다시 저장해 주세요.".into());
            }
            let p = Package::open(id, bytes)?;
            let v = hwpx::open(&p, ask["seats"] == true)?;
            (Doc::Hwpx(Box::new(RwLock::new(hwpx::Hwpx::new(p)))), v)
        }
        _ => return Err(format!(".{ext} 파일은 지원하지 않습니다.")),
    })
}

/// 암호가 걸린 Office 파일은 ZIP이 아니라 OLE 컨테이너다. 메모리에서만 풀고 암호는 남기지 않는다.
fn unlock(bytes: Vec<u8>, password: Option<&str>) -> Res<Vec<u8>> {
    if !bytes.starts_with(ole::MAGIC) {
        return Ok(bytes);
    }
    let o = ole::Ole::open(bytes).ok_or(crypt::BROKEN)?;
    let data = o.read("EncryptedPackage").ok_or("확장자와 달리 옛 형식으로 저장된 파일입니다. 파일 이름의 끝을 .doc, .xls, .ppt로 바꿔서 열어 주세요.")?;
    let info = o.read("EncryptionInfo").ok_or(crypt::UNKNOWN)?;
    // Excel은 구조만 보호한 통합 문서를 정해진 암호로 잠근다. Office는 이 암호를 묻지 않는다.
    crypt::open(&info, &data, password.unwrap_or("VelvetSweatshop")).map_err(|e| if password.is_none() && e == crypt::WRONG { LOCKED.into() } else { e })
}

/// 한국어 Excel의 CSV는 대개 CP949다.
fn decode(b: &[u8]) -> (Cow<'_, str>, &'static str) {
    let enc = text::detect(b, b);
    (enc.decode_with_bom_removal(b).0, enc.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_read_back_as_the_same_text() {
        for (raw, shown) in [("007", "'007"), ("가나", "가나"), ("=a", "'=a"), ("+82-10", "'+82-10"), ("- 할 일", "- 할 일"), ("true", "'true"), ("2026-12-28", "'2026-12-28"), ("#N/A", "'#N/A"), ("'x", "''x"), ("", "")] {
            assert_eq!(entry(raw, true), shown);
        }
        assert_eq!(entry("=_xlfn.IFS(A1,1)", false), "=IFS(A1,1)");
    }

    #[test]
    fn the_default_excel_password_is_not_asked() {
        assert!(unlock(include_bytes!("../tests/samples/잠금기본암호.xlsx").to_vec(), None).unwrap().starts_with(b"PK"));
    }

    #[test]
    fn locked_office_files() {
        // 2010은 AES-128·SHA-1의 agile, 2007은 standard 방식으로 잠갔다.
        for file in [&include_bytes!("../tests/samples/잠금2010.xlsx")[..], include_bytes!("../tests/samples/잠금2007.xlsx")] {
            let open = |b: &[u8], password| unlock(b.to_vec(), password);
            assert!(open(file, Some("비밀번호1!")).unwrap().starts_with(b"PK"));
            assert_eq!(open(file, Some("비밀번호1")).unwrap_err(), crypt::WRONG);
            assert_eq!(open(file, None).unwrap_err(), LOCKED);
            for n in (0..file.len()).step_by(499) {
                let _ = open(&file[..n], Some("x"));
            }
            // 다룰 줄 모르는 방식을 틀린 암호라고 하지 않는다.
            let odd = |from: &[u8], to: &[u8]| {
                let mut b = file.to_vec();
                while let Some(i) = b.windows(from.len()).position(|w| w == from) {
                    b[i..i + from.len()].copy_from_slice(to);
                }
                open(&b, Some("비밀번호1!")).unwrap_err()
            };
            let e = if file.windows(4).any(|w| w == b"SHA1") { odd(b"SHA1", b"MD5 ") } else { odd(&[0x0e, 0x66, 0, 0], &[1, 0x68, 0, 0]) };
            assert_eq!(e, crypt::UNKNOWN);
        }
    }
}
