//! Windows 창. Tauri가 창과 WebView2를 맡고, 화면과 문서는 모두 `betterms::handle`이 만든다.
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod shell;

#[cfg(windows)]
fn main() {
    shell::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("BetterMS 창은 Windows에서만 열립니다. 화면만 보려면: cargo run --example serve");
}
