use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::http::Response;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, DragDropEvent, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

const HOST: &str = "bms.localhost";

pub fn run() {
    tauri::Builder::default()
        // 탐색기에서 문서를 또 열면 새 창 대신 이미 떠 있는 창의 탭으로 보낸다.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            if let Some(w) = window(app) {
                let _ = w.unminimize();
                let _ = w.set_focus();
                send_files(&w, files(argv, Path::new(&cwd)));
            }
        }))
        .register_asynchronous_uri_scheme_protocol("bms", |ctx, req, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || {
                let r = match req.uri().path() {
                    "/api/win" => {
                        let v = serde_json::from_slice(req.body()).unwrap_or(Value::Null);
                        let out = window(&app).and_then(|w| win(&w, &v)).unwrap_or_else(|| json!({ "error": "창 명령을 처리하지 못했습니다." }));
                        Response::builder().header("Content-Type", "application/json; charset=utf-8").body(out.to_string().into_bytes())
                    }
                    path => {
                        let r = betterms::handle(path, req.body());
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
            let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::CustomProtocol("bms://localhost/".parse()?))
                .title("BetterMS")
                .inner_size(1280.0, 820.0)
                .min_inner_size(720.0, 480.0)
                .center()
                .decorations(false)
                .visible(false)
                .data_directory(app.path().app_local_data_dir()?)
                .on_navigation(|u| u.host_str() == Some(HOST) || u.scheme() == "bms" || u.scheme() == "about")
                .on_new_window(|u, _| {
                    browse(u.as_str());
                    NewWindowResponse::Deny
                })
                // 작업 표시줄에도 보고 있는 문서 이름이 나온다.
                .on_document_title_changed(|w, title| drop(w.set_title(&title)))
                // 첫 화면이 그려진 뒤에 창을 띄워 흰 깜빡임을 막는다.
                .on_page_load(|w, p| {
                    if p.event() == PageLoadEvent::Finished {
                        let _ = w.show();
                        let _ = w.set_focus();
                    }
                })
                .build()?;
            let target = w.clone();
            w.on_window_event(move |e| {
                let WindowEvent::DragDrop(e) = e else { return };
                match e {
                    DragDropEvent::Enter { .. } => drop(target.eval("bms.drag(true)")),
                    DragDropEvent::Leave => drop(target.eval("bms.drag(false)")),
                    DragDropEvent::Drop { paths, .. } => send_files(&target, paths.iter().map(|p| p.to_string_lossy().into_owned()).collect()),
                    _ => {}
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("BetterMS를 시작하지 못했습니다. WebView2 런타임이 설치되어 있는지 확인해 주세요.");
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

fn send_files(w: &WebviewWindow, files: Vec<String>) {
    let _ = w.eval(format!("bms.drop({})", json!(files)));
}

/// 명령줄에서 실제로 있는 파일만 고른다. 첫 값은 실행 파일 자신이다.
fn files(argv: impl IntoIterator<Item = String>, cwd: &Path) -> Vec<String> {
    let paths = argv.into_iter().skip(1).map(|a| cwd.join(a));
    paths.filter(|p: &PathBuf| p.is_file()).map(|p| p.to_string_lossy().into_owned()).collect()
}

/// 기본 브라우저로 연다. 셸을 거치지 않으므로 주소에 섞인 명령은 실행되지 않는다.
fn browse(url: &str) {
    let low = url.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|s| low.starts_with(s)) {
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    }
}

fn win(w: &WebviewWindow, v: &Value) -> Option<Value> {
    let ok = Some(json!({ "ok": true }));
    match v["op"].as_str()? {
        "hello" => {
            let argv = std::env::args_os().map(|a| a.to_string_lossy().into_owned());
            Some(json!({ "files": files(argv, &std::env::current_dir().unwrap_or_default()) }))
        }
        "pick" => {
            let picked = rfd::FileDialog::new()
                .set_parent(w)
                .add_filter("모든 문서", betterms::EXTENSIONS)
                .add_filter("Word", &["docx", "docm", "dotx"])
                .add_filter("Excel", &["xlsx", "xlsm", "xltx", "csv", "tsv"])
                .add_filter("PowerPoint", &["pptx", "pptm", "ppsx", "potx"])
                .add_filter("한글", &["hwp", "hwpx"])
                .pick_files();
            Some(json!({ "files": picked.unwrap_or_default() }))
        }
        "min" => w.minimize().ok().and(ok),
        "max" if w.is_maximized().ok()? => w.unmaximize().ok().and(ok),
        "max" => w.maximize().ok().and(ok),
        "close" => w.close().ok().and(ok),
        "full" => w.set_fullscreen(v["on"].as_bool()?).ok().and(ok),
        "link" => {
            browse(v["url"].as_str()?);
            ok
        }
        _ => None,
    }
}
