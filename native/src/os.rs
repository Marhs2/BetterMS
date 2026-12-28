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

/// 이 맥에 있는 글꼴인지. 목록은 처음 물을 때 한 번만 읽는다.
#[cfg(target_os = "macos")]
pub fn has_font(name: &str) -> bool {
    static ALL: std::sync::LazyLock<std::collections::HashSet<String>> = std::sync::LazyLock::new(|| {
        let all = unsafe { objc2_core_text::CTFontManagerCopyAvailableFontFamilyNames() };
        // 이 함수는 글의 목록만 준다.
        unsafe { all.cast_unchecked::<objc2_core_foundation::CFString>() }.iter().map(|n| n.to_string()).collect()
    });
    ALL.contains(name)
}

/// Finder가 넘긴 `file://` 주소의 경로
#[cfg(target_os = "macos")]
pub fn from_url(url: &str) -> Option<String> { Some(url::Url::parse(url).ok()?.to_file_path().ok()?.to_string_lossy().into_owned()) }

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
    #[cfg(target_os = "macos")]
    {
        use objc2::{rc::Retained, runtime::{NSObjectProtocol, ProtocolObject}};
        use objc2_foundation::{ns_string, NSActivityOptions, NSProcessInfo};
        thread_local!(static HELD: std::cell::RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> = Default::default());
        let info = NSProcessInfo::processInfo();
        let next = on.then(|| info.beginActivityWithOptions_reason(NSActivityOptions::UserInitiated | NSActivityOptions::IdleDisplaySleepDisabled, ns_string!("발표")));
        if let Some(old) = HELD.replace(next) { unsafe { info.endActivity(&old) } }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = on;
}
/// 마우스 화살표를 숨긴다. 움직이면 운영체제가 다시 보인다.
pub fn hide_mouse() {
    #[cfg(windows)]
    unsafe { windows::Win32::UI::WindowsAndMessaging::SetCursor(None) };
    #[cfg(target_os = "macos")]
    objc2_app_kit::NSCursor::setHiddenUntilMouseMoves(true);
}

/// 글을 클립보드에 넣는다. `html`이 있으면 서식을 아는 앱(엑셀, 워드, 메일)은 그것을 붙인다.
/// `mark`는 HTML을 넣지 못했을 때 우리가 복사한 것임을 알아볼 표시다.
pub fn copy(text: String, html: Option<String>, mark: Option<String>, cx: &App) {
    // 시험의 붙여넣기는 GPUI의 가짜 클립보드를 읽는다.
    let html = html.filter(|_| !cfg!(test));
    #[cfg(windows)]
    if let Some(h) = &html { if put(&text, &cf_html(h)).is_some() { return } }
    #[cfg(target_os = "macos")]
    if let Some(h) = &html {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeHTML, NSPasteboardTypeString};
        use objc2_foundation::NSString;
        let (b, h) = (NSPasteboard::generalPasteboard(), format!("<html><head><meta charset=\"utf-8\"></head><body>{h}</body></html>"));
        b.clearContents();
        if unsafe { b.setString_forType(&NSString::from_str(&text), NSPasteboardTypeString) && b.setString_forType(&NSString::from_str(&h), NSPasteboardTypeHTML) } { return }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = html;
    cx.write_to_clipboard(match mark { Some(m) => gpui::ClipboardItem::new_string_with_metadata(text, m), None => gpui::ClipboardItem::new_string(text) });
}
/// 다른 앱이 서식과 함께 복사한 것의 HTML
#[cfg(not(test))]
pub fn html() -> Option<String> {
    #[cfg(windows)]
    return read_html().map(|b| from_cf(&b));
    #[cfg(target_os = "macos")]
    return unsafe { objc2_app_kit::NSPasteboard::generalPasteboard().stringForType(objc2_app_kit::NSPasteboardTypeHTML) }.map(|s| s.to_string());
    // shortcut: 리눅스에서는 글만 읽는다. GPUI가 HTML 형식을 내주면 여기서 읽는다.
    #[cfg(not(any(windows, target_os = "macos")))]
    None
}
#[cfg(test)]
thread_local!(pub static HTML: std::cell::RefCell<Option<String>> = Default::default());
#[cfg(test)]
pub fn html() -> Option<String> { HTML.with_borrow(Clone::clone) }
#[cfg(all(windows, not(test)))]
fn read_html() -> Option<Vec<u8>> {
    use windows::{core::w, Win32::{Foundation::{HGLOBAL, HWND}, System::{DataExchange::*, Memory::{GlobalLock, GlobalSize, GlobalUnlock}}}};
    struct Open;
    impl Drop for Open { fn drop(&mut self) { unsafe { let _ = CloseClipboard(); } } }
    unsafe {
        let kind = RegisterClipboardFormatW(w!("HTML Format"));
        IsClipboardFormatAvailable(kind).ok()?;
        let owner = crate::print::owner().map(|h| HWND(h as _));
        (0..5).find(|i| OpenClipboard(owner).is_ok() || { std::thread::sleep(std::time::Duration::from_millis(10 * i)); false })?;
        let _open = Open;
        let m = HGLOBAL(GetClipboardData(kind).ok()?.0);
        let p = GlobalLock(m) as *const u8;
        if p.is_null() { return None }
        let b = std::slice::from_raw_parts(p, GlobalSize(m)).to_vec();
        let _ = GlobalUnlock(m);
        Some(b)
    }
}
/// "HTML Format"에서 HTML만 꺼낸다. 적힌 자리는 바이트이고 믿을 수 없다.
#[cfg_attr(not(windows), allow(dead_code))]
fn from_cf(b: &[u8]) -> String {
    let head = String::from_utf8_lossy(&b[..b.len().min(1000)]).into_owned();
    let at = |k: &str| head.split_once(k).and_then(|(_, t)| t.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok());
    let two = |a: &str, z: &str| b.get(at(a)?..at(z)?);
    let hit = two("StartHTML:", "EndHTML:").filter(|h| !h.is_empty()).or_else(|| two("StartFragment:", "EndFragment:")).unwrap_or(b);
    String::from_utf8_lossy(hit).trim_end_matches('\0').to_string()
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
    assert!(from_cf(h.as_bytes()).starts_with("<html>") && from_cf(h.as_bytes()).ends_with("</html>"));
    for bad in ["", "StartHTML:-1\r\nEndHTML:-1\r\n<b>", "StartHTML:99999\r\nEndHTML:3\r\n", "StartHTML:99999999999999999999999"] { from_cf(bad.as_bytes()); }
}
