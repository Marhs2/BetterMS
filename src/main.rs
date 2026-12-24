//! Windows 창. Tauri가 창과 WebView2를 맡고, 화면과 문서는 모두 `betterms::handle`이 만든다.
#![windows_subsystem = "windows"]

#[cfg(any(windows, test))]
mod place;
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

#[cfg(test)]
#[test]
fn 설치하면_문서_형식이_모두_연결_프로그램에_오른다() {
    let nsh = include_str!("../installer.nsh");
    for e in betterms::EXTENSIONS.iter().filter(|e| !matches!(betterms::kind(e), "image" | "text")) {
        assert!(nsh.contains(&format!("${{DO}} \"{e}\"")), "installer.nsh에 {e}가 없다");
    }
}
