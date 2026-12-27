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

/// 발표하는 동안 화면이 꺼지거나 잠기지 않게 한다. 화면을 그리는 스레드에서만 부른다.
pub fn awake(on: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
        unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
    }
    #[cfg(not(windows))]
    let _ = on;
}
/// 마우스 화살표를 숨긴다. 움직이면 운영체제가 다시 보인다.
pub fn hide_mouse() {
    #[cfg(windows)]
    unsafe { windows::Win32::UI::WindowsAndMessaging::SetCursor(None) };
}

/// 글을 클립보드에 넣는다. `html`이 있으면 서식을 아는 앱(엑셀, 워드, 메일)은 그것을 붙인다.
pub fn copy(text: String, html: Option<String>, cx: &App) {
    #[cfg(windows)]
    if let Some(h) = &html { if put(&text, &cf_html(h)).is_some() { return } }
    #[cfg(not(windows))]
    let _ = html;
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
}
/// GPUI의 클립보드에는 HTML 형식이 없다. 하나라도 넣지 못하면 없음을 돌려주고, 부른 쪽이 글만 다시 넣는다.
#[cfg(windows)]
fn put(text: &str, html: &str) -> Option<()> {
    use windows::{core::w, Win32::{Foundation::{GlobalFree, HANDLE, HWND}, System::{DataExchange::*, Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE}, Ole::CF_UNICODETEXT}}};
    struct Open;
    impl Drop for Open { fn drop(&mut self) { unsafe { let _ = CloseClipboard(); } } }
    let wide: Vec<u8> = text.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let html: Vec<u8> = html.bytes().chain([0]).collect();
    unsafe {
        let kind = RegisterClipboardFormatW(w!("HTML Format"));
        let owner = crate::print::owner().map(|h| HWND(h as _));
        // 다른 앱이 잠깐 쥐고 있을 수 있다.
        (0..5).find(|i| OpenClipboard(owner).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(10 * i)); false })?;
        let _open = Open;
        EmptyClipboard().ok()?;
        for (kind, b) in [(CF_UNICODETEXT.0 as u32, wide), (kind, html)] {
            let m = GlobalAlloc(GMEM_MOVEABLE, b.len()).ok()?;
            let p = GlobalLock(m) as *mut u8;
            if p.is_null() { let _ = GlobalFree(Some(m)); return None }
            p.copy_from_nonoverlapping(b.as_ptr(), b.len());
            let _ = GlobalUnlock(m);
            // 넘긴 뒤에는 운영체제의 것이다.
            if SetClipboardData(kind, Some(HANDLE(m.0))).is_err() { let _ = GlobalFree(Some(m)); return None }
        }
    }
    Some(())
}
/// 클립보드의 "HTML Format": 앞에 조각이 시작하고 끝나는 바이트 자리를 적는다.
#[cfg_attr(not(windows), allow(dead_code))]
fn cf_html(body: &str) -> String {
    let (open, close) = ("<html><head><meta charset=\"utf-8\"></head><body><!--StartFragment-->", "<!--EndFragment--></body></html>");
    let head = |a: usize, b: usize, c: usize, d: usize| format!("Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n");
    let a = head(0, 0, 0, 0).len();
    let c = a + open.len();
    let d = c + body.len();
    head(a, d + close.len(), c, d) + open + body + close
}

#[cfg(test)]
#[test]
fn clipboard_offsets_are_bytes() {
    let h = cf_html("<b>가</b>");
    let at = |k: &str| h.split(k).nth(1).unwrap()[..10].parse::<usize>().unwrap();
    assert_eq!((&h[at("StartFragment:")..at("EndFragment:")], &h[at("StartHTML:")..][..6], at("EndHTML:")), ("<b>가</b>", "<html>", h.len()));
}
