use crate::place::{Place, Rect, Screen, MIN};
use serde_json::{json, Value};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::thread::{spawn, JoinHandle};
use tauri::http::Response;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, DragDropEvent, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry};
use webview2_com::AcceleratorKeyPressedEventHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, RECT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, SHOpenWithDialog, OAIF_EXEC, OPENASINFO};
use windows::Win32::UI::WindowsAndMessaging::*;

const HOST: &str = "bms.localhost";

/// 문서를 눌러 켰을 때 화면이 준비되는 동안 미리 읽는 첫 문서: (요청, 읽는 중인 일)
static AHEAD: Mutex<Option<(Value, JoinHandle<betterms::Reply>)>> = Mutex::new(None);

/// 화면이 준비되기 전에 온 문서들. 여럿을 골라 열면 문서마다 프로그램이 켜져 창보다 먼저 온다. 화면이 `hello`로 받아 간 뒤에는 None
static WAITING: Mutex<Option<Vec<String>>> = Mutex::new(Some(Vec::new()));

pub fn run() {
    tauri::Builder::default()
        // 탐색기에서 문서를 또 열면 새 창 대신 이미 떠 있는 창의 탭으로 보낸다.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            if let Some(w) = window(app) {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            send_files(app, files(argv, Path::new(&cwd)));
        }))
        .register_asynchronous_uri_scheme_protocol("bms", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            spawn(move || {
                let r = match req.uri().path() {
                    "/api/win" => {
                        let v = serde_json::from_slice(req.body()).unwrap_or(Value::Null);
                        let out = window(&app).and_then(|w| win(&w, &v)).unwrap_or_else(|| json!({ "error": "창 명령을 처리하지 못했습니다." }));
                        Response::builder().header("Content-Type", "application/json; charset=utf-8").body(out.to_string().into_bytes())
                    }
                    path => {
                        let r = ahead(path, req.body()).unwrap_or_else(|| betterms::handle(path, req.body()));
                        let mut b = Response::builder().status(r.status).header("Content-Type", r.mime).header("X-Content-Type-Options", "nosniff");
                        if !r.csp.is_empty() {
                            b = b.header("Content-Security-Policy", r.csp);
                        }
                        b.body(r.body)
                    }
                };
                responder.respond(r.expect("고정된 헤더만 쓰므로 실패하지 않는다"));
            });
        })
        .setup(|app| {
            if let Some(path) = opened().first() {
                let ask = json!({ "path": path });
                let body = ask.to_string();
                *lock(&AHEAD) = Some((ask, spawn(move || betterms::handle("/api/open", body.as_bytes()))));
            }
            let app = app.handle();
            let last = std::fs::read_to_string(memo(app)?).ok().and_then(|t| Place::read(&t));
            let w = page(app, "main", "", last.as_ref().is_some_and(|p| p.max))?
                .title("BetterMS")
                .inner_size(1280., 820.)
                .min_inner_size(MIN.0, MIN.1)
                .center()
                .prevent_overflow()
                .decorations(false)
                .build()?;
            if let Some(p) = last {
                let all = w.primary_monitor()?.into_iter().chain(w.available_monitors()?);
                if let Some(r) = p.fit(&all.map(|m| screen(&m)).collect::<Vec<_>>()) {
                    put(&w, r);
                }
            }
            tune(&w);
            let (target, max, min) = (w.clone(), Cell::new(false), Cell::new(false));
            w.on_window_event(move |e| match e {
                WindowEvent::DragDrop(DragDropEvent::Enter { .. }) => drop(target.eval("bms.drag(true)")),
                WindowEvent::DragDrop(DragDropEvent::Leave) => drop(target.eval("bms.drag(false)")),
                WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                    let files: Vec<_> = paths.iter().filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned()).collect();
                    if files.is_empty() {
                        let _ = target.eval("bms.drag(false);import(location.origin+'/base.js').then(m=>m.toast('폴더는 열 수 없습니다. 파일을 놓아 주세요.',{key:'drop'}))");
                    } else {
                        send_files(target.app_handle(), files);
                    }
                }
                WindowEvent::Resized(_) => {
                    let small = target.is_minimized().unwrap_or(false);
                    if min.replace(small) != small {
                        rest(&target, small);
                    }
                    let now = target.is_maximized().unwrap_or(false);
                    if max.replace(now) != now {
                        tell_max(&target, now);
                    }
                }
                WindowEvent::CloseRequested { .. } => {
                    let _ = keep(&target);
                    // 발표자 화면만 남아 앱이 계속 떠 있지 않게 한다.
                    if let Some(a) = target.get_webview_window("aside") {
                        let _ = a.destroy();
                    }
                }
                _ => {}
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("BetterMS를 시작하지 못했습니다. WebView2 런타임이 설치되어 있는지 확인해 주세요.");
}

/// 우리 화면을 띄우는 창의 공통 설정. 첫 화면이 그려진 뒤에 보여 흰 깜빡임을 막는다.
fn page<'a>(app: &'a AppHandle, label: &str, path: &str, max: bool) -> tauri::Result<WebviewWindowBuilder<'a, Wry, AppHandle>> {
    let max = AtomicBool::new(max);
    Ok(WebviewWindowBuilder::new(app, label, WebviewUrl::CustomProtocol(format!("bms://localhost/{path}").parse().map_err(tauri::Error::InvalidUrl)?))
        .visible(false)
        .data_directory(app.path().app_local_data_dir()?)
        // 단축키는 화면이 맡는다. 복사·붙여넣기·실행 취소는 이 설정과 관계없이 된다.
        .browser_accelerator_keys(false)
        .general_autofill_enabled(false)
        .on_navigation(|u| u.host_str() == Some(HOST) || u.scheme() == "bms" || u.scheme() == "about")
        .on_new_window(|u, _| {
            if u.host_str() != Some(HOST) {
                browse(u.as_str());
            }
            NewWindowResponse::Deny
        })
        // 작업 표시줄에도 보고 있는 문서 이름이 나온다.
        .on_document_title_changed(|w, title| drop(w.set_title(&title)))
        .on_page_load(move |w, p| {
            if p.event() != PageLoadEvent::Finished {
                return;
            }
            // 숨은 창은 최대화해도 크기가 바뀌지 않으므로 보이는 순간에 한다.
            if let (true, Ok(h)) = (max.swap(false, Relaxed), w.hwnd()) {
                let _ = unsafe { ShowWindow(h, SW_SHOWMAXIMIZED) };
            }
            let _ = w.show();
            // 발표자 화면이 떠도 글쇠는 슬라이드가 있는 주 창이 받는다.
            if let Some(main) = window(w.app_handle()) {
                let _ = main.set_focus();
                tell_max(&main, main.is_maximized().unwrap_or(false));
            }
        }))
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 미리 읽어 둔 문서를 달라는 요청이면 그 결과를 준다.
fn ahead(path: &str, body: &[u8]) -> Option<betterms::Reply> {
    if path != "/api/open" {
        return None;
    }
    let ask: Value = serde_json::from_slice(body).ok()?;
    let (_, job) = lock(&AHEAD).take_if(|(a, _)| *a == ask)?;
    job.join().ok()
}

fn send_files(app: &AppHandle, files: Vec<String>) {
    if let Some(list) = &mut *lock(&WAITING) {
        return list.extend(files);
    }
    if let Some(w) = window(app) {
        let _ = w.eval(format!("bms.drop({})", json!(files)));
    }
}

fn tell_max(w: &WebviewWindow, on: bool) {
    let _ = w.eval(format!("window.bms?.max?.({on})"));
}

/// 명령줄에서 실제로 있는 파일만 고른다. 첫 값은 실행 파일 자신이다.
fn files(argv: impl IntoIterator<Item = String>, cwd: &Path) -> Vec<String> {
    let paths = argv.into_iter().skip(1).map(|a| cwd.join(a));
    paths.filter(|p: &PathBuf| p.is_file()).map(|p| p.to_string_lossy().into_owned()).collect()
}

/// 이 프로그램을 켜면서 연 문서들
fn opened() -> Vec<String> {
    let argv = std::env::args_os().map(|a| a.to_string_lossy().into_owned());
    files(argv, &std::env::current_dir().unwrap_or_default())
}

/// 기본 브라우저로 연다. 셸을 거치지 않으므로 주소에 섞인 명령은 실행되지 않는다.
/// rundll32는 시스템 코드 페이지에 없는 글자를 잃으므로 %로 적은 주소를 넘긴다.
fn browse(url: &str) -> bool {
    tauri::Url::parse(url).is_ok_and(|u| {
        ["http", "https", "mailto"].contains(&u.scheme()) && std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", u.as_str()]).spawn().is_ok()
    })
}

// ───────── 창 자리 ─────────
fn memo(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_local_data_dir()?.join("window.json"))
}

fn rect(at: PhysicalPosition<i32>, size: PhysicalSize<u32>) -> Rect {
    [at.x.into(), at.y.into(), size.width.into(), size.height.into()]
}

fn screen(m: &Monitor) -> Screen {
    let a = m.work_area();
    Screen { work: rect(a.position, a.size), scale: m.scale_factor() }
}

/// 배율이 다른 모니터로 옮기면 Windows가 크기를 바꾸므로 옮긴 뒤 한 번 더 맞춘다.
fn put(w: &WebviewWindow, r: Rect) {
    let Ok(h) = w.hwnd() else { return };
    let [x, y, cx, cy] = r.map(|n| n as i32);
    for _ in 0..2 {
        let _ = unsafe { SetWindowPos(h, None, x, y, cx, cy, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}

/// 창 자리를 적어 둔다. 전체 화면에서는 들어가기 전에 적은 것이 맞으므로 건드리지 않는다.
fn keep(w: &WebviewWindow) -> Option<()> {
    if w.is_fullscreen().ok()? {
        return None;
    }
    let h = w.hwnd().ok()?;
    let on = w.current_monitor().ok()??;
    let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    let mut r = RECT::default();
    unsafe {
        GetWindowPlacement(h, &mut p).ok()?;
        GetWindowRect(h, &mut r).ok()?;
    }
    let (max, min) = (p.showCmd == SW_SHOWMAXIMIZED.0 as u32, p.showCmd == SW_SHOWMINIMIZED.0 as u32);
    let mut rect = [r.left, r.top, r.right - r.left, r.bottom - r.top];
    if max || min {
        // 되돌아갈 자리는 작업 표시줄을 뺀 자리를 기준으로 적혀 있다.
        let (n, work, all) = (p.rcNormalPosition, on.work_area().position, on.position());
        rect = [n.left + work.x - all.x, n.top + work.y - all.y, n.right - n.left, n.bottom - n.top];
    }
    let max = max || min && p.flags.contains(WPF_RESTORETOMAXIMIZED);
    let place = Place { rect: rect.map(Into::into), scale: w.scale_factor().ok()?, max };
    std::fs::write(memo(w.app_handle()).ok()?, place.write()).ok()
}

// ───────── 발표 ─────────
/// 발표하기 전의 주 창: 있던 모니터, 전체 화면, 최대화, 둘 다 풀었을 때의 자리
static BEFORE: Mutex<Option<(Monitor, bool, bool, Rect)>> = Mutex::new(None);

/// 주 창은 다른 모니터를 꽉 채우고, 보던 모니터에는 발표자 화면이 뜬다.
/// 모니터가 하나면 `force`일 때만, 발표자 화면을 슬라이드 위에 작게 띄운다.
fn present(w: &WebviewWindow, on: bool, force: bool) -> Option<Value> {
    let app = w.app_handle();
    let mut before = lock(&BEFORE);
    let all = w.available_monitors().ok()?;
    let done = Some(json!({ "n": all.len() }));
    let aside = app.get_webview_window("aside");
    if !on {
        if let Some(a) = aside {
            let _ = a.destroy();
        }
        if let Some((home, full, max, was)) = before.take() {
            w.set_fullscreen(false).ok()?;
            // 창 명령은 줄을 서므로 값을 물어 앞의 일이 끝나기를 기다린다.
            w.is_fullscreen().ok()?;
            // 그사이 모니터가 없어졌으면 Windows가 옮겨 준 자리에 둔다.
            if all.iter().any(|m| m.position() == home.position()) {
                put(w, was);
            }
            if max {
                w.maximize().ok()?;
            }
            if full {
                w.set_fullscreen(true).ok()?;
            }
            let _ = w.set_focus();
        }
        return done;
    }
    let alone = all.len() < 2;
    if alone && !force {
        return done;
    }
    let home = match &*before {
        Some((m, ..)) => m.clone(),
        None => w.current_monitor().ok()??,
    };
    if aside.is_none() {
        let a = page(app, "aside", "aside.html", !alone).ok()?.title("발표자 화면").min_inner_size(480., 320.).focused(false).always_on_top(alone).build().ok()?;
        tune(&a);
        // 오른쪽 아래 구석. 모니터가 둘이면 여기서 최대화된다.
        let Screen { work: [x, y, cx, cy], scale } = screen(&home);
        let (aw, ah) = ((960. * scale) as i64, (600. * scale) as i64);
        put(&a, [x + (cx - aw).max(0), y + (cy - ah).max(0), aw.min(cx), ah.min(cy)]);
    }
    if before.is_none() {
        let full = w.is_fullscreen().ok()?;
        if full {
            w.set_fullscreen(false).ok()?;
        } else {
            let _ = keep(w);
        }
        // 최대화한 채로 옮기면 원래 모니터로 돌아오지 못할 수 있어 풀었다가 끝날 때 다시 한다.
        let max = w.is_maximized().ok()?;
        if max {
            w.unmaximize().ok()?;
        }
        let was = rect(w.outer_position().ok()?, w.outer_size().ok()?);
        let to = all.iter().find(|m| m.position() != home.position()).unwrap_or(&home);
        let (at, size) = (*to.position(), *to.size());
        *before = Some((home, full, max, was));
        w.set_fullscreen_on_monitor(PhysicalPosition::new(at.x.into(), at.y.into())).ok()?;
        w.is_fullscreen().ok()?;
        put(w, rect(at, size));
        let _ = w.set_focus();
    }
    done
}

// ───────── WebView2 ─────────
/// 방문한 주소를 Microsoft에 묻는 검사를 끄고, PDF를 누른 뒤에도 앱 단축키가 듣게 한다.
fn tune(w: &WebviewWindow) {
    let me = w.clone();
    let _ = w.with_webview(move |v| unsafe {
        let c = v.controller();
        let set = c.CoreWebView2().and_then(|v| v.Settings()).and_then(|s| s.cast::<ICoreWebView2Settings8>());
        if let Ok(s) = set {
            let _ = s.SetIsReputationCheckingRequired(false);
        }
        let on_key = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, e| {
            if let Some(e) = e {
                key(&me, &e)?;
            }
            Ok(())
        }));
        let _ = c.add_AcceleratorKeyPressed(&on_key, &mut 0);
    });
}

/// 창을 내려 둔 동안에는 WebView2가 쓰지 않는 메모리를 내놓게 한다. 이 기능이 없는 옛 런타임에서는 그대로 둔다.
fn rest(w: &WebviewWindow, on: bool) {
    let _ = w.with_webview(move |v| unsafe {
        if let Ok(v) = v.controller().CoreWebView2().and_then(|v| v.cast::<ICoreWebView2_19>()) {
            let _ = v.SetMemoryUsageTargetLevel(if on { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL });
        }
    });
}

/// PDF 뷰어(iframe) 안에서 누른 글쇠는 우리 화면에 오지 않으므로 창이 받아 넘긴다.
unsafe fn key(w: &WebviewWindow, e: &ICoreWebView2AcceleratorKeyPressedEventArgs) -> windows::core::Result<()> {
    let (mut kind, mut vk) = Default::default();
    e.KeyEventKind(&mut kind)?;
    e.VirtualKey(&mut vk)?;
    let down = |k: VIRTUAL_KEY| GetKeyState(k.0.into()) < 0;
    let (ctrl, alt, shift) = (down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT));
    let f = (VK_F1.0..=VK_F12.0).contains(&(vk as u16));
    if ![COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN].contains(&kind) || !(ctrl || alt || f) {
        return Ok(());
    }
    let ch = char::from(vk as u8);
    let name = match VIRTUAL_KEY(vk as u16) {
        _ if ch.is_ascii_uppercase() => format!("Key{ch}"),
        _ if ch.is_ascii_digit() => format!("Digit{ch}"),
        _ if f => format!("F{}", vk as u16 - VK_F1.0 + 1),
        VK_TAB => "Tab".into(),
        VK_PRIOR => "PageUp".into(),
        VK_NEXT => "PageDown".into(),
        VK_LEFT => "ArrowLeft".into(),
        VK_RIGHT => "ArrowRight".into(),
        VK_OEM_5 => "Backslash".into(),
        VK_OEM_COMMA => "Comma".into(),
        _ => return Ok(()),
    };
    // PDF 안에서 찾기는 브라우저의 찾기 상자가 맡는다.
    if (ctrl && ch == 'F' || name == "F3") && w.title().is_ok_and(|t| t.to_lowercase().contains(".pdf")) {
        e.cast::<ICoreWebView2AcceleratorKeyPressedEventArgs2>()?.SetIsBrowserAcceleratorKeyEnabled(true)?;
    }
    let init = json!({ "code": name, "key": name, "ctrlKey": ctrl, "altKey": alt, "shiftKey": shift, "bubbles": true, "cancelable": true });
    let _ = w.eval(format!("{{const f=document.activeElement;if(f?.tagName==='IFRAME')f.dispatchEvent(new KeyboardEvent('keydown',{init}))}}"));
    Ok(())
}

// ───────── 창 명령 ─────────
/// 화면이 넘긴 경로. 실제로 있는 파일의 온전한 경로만 받는다.
fn real(v: &Value) -> Option<HSTRING> {
    let p = Path::new(v["path"].as_str()?);
    // 탐색기는 `/`를 알아듣지 못하므로 Windows의 표기로 바꾼다.
    (p.is_absolute() && p.is_file()).then(|| std::path::absolute(p).ok()).flatten().map(|p| HSTRING::from(p.as_os_str()))
}

/// 탐색기 기능은 COM을 켠 스레드에서만 된다. 명령마다 새 스레드에서 돌므로 여기서 켜고 끈다.
fn shell(f: impl FnOnce() -> windows::core::Result<()>) -> Option<Value> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let r = f();
        CoUninitialize();
        r.ok().map(|_| json!({ "ok": true }))
    }
}

fn win(w: &WebviewWindow, v: &Value) -> Option<Value> {
    let ok = Some(json!({ "ok": true }));
    match v["op"].as_str()? {
        "hello" => {
            let mut files = opened();
            files.extend(lock(&WAITING).take().unwrap_or_default());
            Some(json!({ "files": files, "ver": env!("CARGO_PKG_VERSION") }))
        }
        "pick" => {
            let of = |k: &str| betterms::EXTENSIONS.iter().copied().filter(|e| betterms::kind(e) == k).collect::<Vec<_>>();
            let mut d = rfd::FileDialog::new().set_parent(w).add_filter("모든 문서", betterms::EXTENSIONS);
            for (name, k) in [("Word", "docx"), ("Excel", "xlsx"), ("PowerPoint", "pptx"), ("한글", "hwp"), ("PDF", "pdf"), ("이미지", "image"), ("텍스트", "text")] {
                let list = of(k);
                if !list.is_empty() {
                    d = d.add_filter(name, &list);
                }
            }
            Some(json!({ "files": d.pick_files().unwrap_or_default() }))
        }
        "min" => w.minimize().ok().and(ok),
        "max" if w.is_maximized().ok()? => w.unmaximize().ok().and(ok),
        "max" => w.maximize().ok().and(ok),
        "close" => w.close().ok().and(ok),
        "full" => {
            let (on, was) = (v["on"].as_bool()?, w.is_fullscreen().ok()?);
            if on {
                let _ = keep(w);
            }
            w.set_fullscreen(on).ok().map(|_| json!({ "ok": true, "was": was }))
        }
        "link" => Some(json!({ "ok": browse(v["url"].as_str()?) })),
        "reveal" => {
            let path = real(v)?;
            shell(|| unsafe {
                let id = ILCreateFromPathW(&path);
                if id.is_null() {
                    return Err(windows::core::Error::from_thread());
                }
                let r = SHOpenFolderAndSelectItems(id, None, 0);
                ILFree(Some(id));
                r
            })
        }
        "launch" => {
            let (path, parent) = (real(v)?, w.hwnd().ok()?);
            let ask = OPENASINFO { pcszFile: PCWSTR(path.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC };
            // 고르지 않고 닫은 것은 오류가 아니다.
            shell(|| unsafe { SHOpenWithDialog(Some(parent), &ask) }.or_else(|e| if e.code() == ERROR_CANCELLED.to_hresult() { Ok(()) } else { Err(e) }))
        }
        "scale" => w.set_zoom(v["ui"].as_f64()?.clamp(0.8, 2.)).ok().and(ok),
        "screens" => Some(json!({ "n": w.available_monitors().ok()?.len() })),
        "present" => present(w, v["on"].as_bool()?, v["force"] == true),
        _ => None,
    }
}
