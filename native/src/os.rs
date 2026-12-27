//! 문서 밖의 일: 탐색기에서 보이기, 다른 앱으로 열기, 브라우저로 링크 열기.

use gpui::App;

/// 웹과 메일 주소만 연다. 문서 안의 링크로 이 컴퓨터의 프로그램을 띄우지 못하게 한다.
pub fn browse(url: &str, cx: &App) -> bool {
    let low = url.trim().to_ascii_lowercase();
    let ok = ["http://", "https://", "mailto:"].iter().any(|s| low.starts_with(s)) && !url.chars().any(|c| c.is_control() || c == '"');
    if ok { cx.open_url(url.trim()) }
    ok
}

pub fn reveal(path: &str, cx: &App) { cx.reveal_path(std::path::Path::new(path)) }

/// 어떤 앱으로 열지 묻는 창을 띄운다.
#[cfg(windows)]
pub fn launch(path: &str, _: &App) {
    use windows::{core::{HSTRING, PCWSTR}, Win32::{System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED}, UI::Shell::{SHOpenWithDialog, OAIF_EXEC, OPENASINFO}}};
    let (path, owner) = (HSTRING::from(path), crate::print::owner());
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let ask = OPENASINFO { pcszFile: PCWSTR(path.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC };
        // 고르지 않고 닫은 것도 오류로 돌아온다.
        let _ = SHOpenWithDialog(owner.map(|h| windows::Win32::Foundation::HWND(h as _)), &ask);
        if com.is_ok() { CoUninitialize() }
    });
}
#[cfg(not(windows))]
pub fn launch(path: &str, cx: &App) { cx.open_with_system(std::path::Path::new(path)) }
