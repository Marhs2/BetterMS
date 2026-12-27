//! 프린터에 그린다.

use super::{fit, paper_no, Job};
use crate::pen::{on_white, Mark, Text};
use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{GetLastError, GlobalFree, COLORREF, ERROR_CANCELLED, HGLOBAL, HWND, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::*;

/// 그림을 찍는 촘촘함(인치마다 점). 화면용 그림에는 이보다 촘촘해도 달라 보이지 않는다.
const DPI: f32 = 300.0;

/// 인쇄 창이 준 것. 끝나면 돌려준다.
struct Printer { dc: HDC, mode: HGLOBAL, names: HGLOBAL }
impl Drop for Printer {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_invalid() { let _ = DeleteDC(self.dc); }
            for h in [self.mode, self.names] { if !h.is_invalid() { let _ = GlobalFree(Some(h)); } }
        }
    }
}

/// 프린터 설정을 고친다.
fn with_mode<T>(h: HGLOBAL, f: impl FnOnce(&mut DEVMODEW) -> T) -> Option<T> {
    if h.is_invalid() { return None }
    unsafe {
        let p = GlobalLock(h) as *mut DEVMODEW;
        let r = p.as_mut().map(f);
        let _ = GlobalUnlock(h);
        r
    }
}

fn turned(m: &DEVMODEW) -> bool { unsafe { m.Anonymous1.Anonymous1.dmOrientation == DMORIENT_LANDSCAPE as i16 } }
fn turn(m: &mut DEVMODEW, wide: bool) {
    m.dmFields |= DM_ORIENTATION;
    m.Anonymous1.Anonymous1.dmOrientation = if wide { DMORIENT_LANDSCAPE } else { DMORIENT_PORTRAIT } as i16;
}

/// 인쇄 창을 띄운다. 그만두면 None. 돌려주는 것은 (프린터, 첫 쪽, 끝 쪽)
fn ask(job: &Job, owner: Option<isize>) -> Result<Option<(Printer, usize, usize)>, String> {
    let n = job.count().min(u16::MAX as usize) as u16;
    let mut d = PRINTDLGW { lStructSize: size_of::<PRINTDLGW>() as u32, Flags: PD_RETURNDEFAULT, ..Default::default() };
    // 기본 프린터의 설정에 문서의 방향과 종이를 적어 두고 창을 연다. 기본 프린터가 없으면 창이 알린다.
    let _ = unsafe { PrintDlgW(&mut d) };
    let mut p = Printer { dc: HDC::default(), mode: d.hDevMode, names: d.hDevNames };
    let [w, h] = job.size(0);
    with_mode(p.mode, |m| {
        turn(m, w > h);
        if let Some(no) = paper_no([w, h]).filter(|_| !job.deck()) { m.dmFields |= DM_PAPERSIZE; m.Anonymous1.Anonymous1.dmPaperSize = no as i16 }
    });
    let mut d = PRINTDLGW {
        lStructSize: size_of::<PRINTDLGW>() as u32, hwndOwner: HWND(owner.unwrap_or(0) as _), hDevMode: p.mode, hDevNames: p.names,
        Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOSELECTION, nFromPage: 1, nToPage: n, nMinPage: 1, nMaxPage: n, nCopies: 1, ..Default::default()
    };
    let ok = unsafe { PrintDlgW(&mut d) }.as_bool();
    // 다른 프린터를 고르면 설정이 새것으로 바뀐다.
    (p.dc, p.mode, p.names) = (d.hDC, d.hDevMode, d.hDevNames);
    if !ok {
        let e = unsafe { CommDlgExtendedError() };
        return if e.0 == 0 { Ok(None) } else { Err(format!("인쇄 창을 열지 못했습니다 ({:#x})", e.0)) };
    }
    if p.dc.is_invalid() { return Err("프린터를 열지 못했습니다".into()) }
    let (from, to) = if d.Flags.contains(PD_PAGENUMS) { (d.nFromPage.min(d.nToPage).max(1), d.nToPage.max(d.nFromPage).min(n)) } else { (1, n) };
    let to = if d.Flags.contains(PD_PAGENUMS) { to as usize } else { job.count() };
    Ok(Some((p, from as usize - 1, to)))
}

/// `to`가 있으면 묻지 않고 그 PDF 파일로 찍는다.
pub fn run(job: &Job, owner: Option<isize>, to: Option<&Path>) -> Result<bool, String> {
    // 요즘 인쇄 창은 COM을 쓴다.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let (p, from, end) = if to.is_some() {
        let dc = unsafe { CreateDCW(w!("WINSPOOL"), w!("Microsoft Print to PDF"), PCWSTR::null(), None) };
        if dc.is_invalid() { return Err("Microsoft Print to PDF 프린터가 없습니다".into()) }
        (Printer { dc, mode: HGLOBAL::default(), names: HGLOBAL::default() }, 0, job.count())
    } else {
        let Some(p) = ask(job, owner)? else { return Ok(false) };
        p
    };
    let (name, out) = (HSTRING::from(&job.name), to.map(|t| HSTRING::from(t.as_os_str())));
    let info = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(name.as_ptr()), lpszOutput: out.as_ref().map_or(PCWSTR::null(), |o| PCWSTR(o.as_ptr())), ..Default::default() };
    if unsafe { StartDocW(p.dc, &info) } <= 0 {
        // PDF로 저장할 자리를 고르다 그만둔 것은 실패가 아니다.
        let e = unsafe { GetLastError() };
        return if e == ERROR_CANCELLED { Ok(false) } else { Err(format!("인쇄를 시작하지 못했습니다 ({})", e.0)) };
    }
    let first = job.size(0);
    let base = with_mode(p.mode, |m| turned(m));
    let mut now = base;
    for i in from..end {
        // 방향이 다른 쪽은 종이도 돌린다. 인쇄 창에서 방향을 바꿨으면 그만큼 함께 바뀐다.
        let [w, h] = job.size(i);
        let want = base.map(|b| b ^ ((w > h) != (first[0] > first[1])));
        if want != now {
            with_mode(p.mode, |m| { turn(m, want == Some(true)); unsafe { ResetDCW(p.dc, m) } });
            now = want;
        }
        if unsafe { StartPage(p.dc) } <= 0 || !page(job, i, p.dc) || unsafe { EndPage(p.dc) } <= 0 {
            unsafe { AbortDoc(p.dc) };
            return Err(format!("{}쪽을 인쇄하지 못했습니다", i + 1));
        }
    }
    if unsafe { EndDoc(p.dc) } <= 0 { return Err("인쇄를 마치지 못했습니다".into()) }
    Ok(true)
}

fn page(job: &Job, i: usize, dc: HDC) -> bool {
    let cap = |c| unsafe { GetDeviceCaps(Some(dc), c) } as f32;
    let (dx, dy) = (cap(LOGPIXELSX) / 96.0, cap(LOGPIXELSY) / 96.0);
    if dx <= 0.0 || dy <= 0.0 { return false }
    let size = job.size(i);
    let (k, at) = fit(size, [cap(PHYSICALWIDTH) / dx, cap(PHYSICALHEIGHT) / dy], job.deck());
    let (ox, oy) = (cap(PHYSICALOFFSETX), cap(PHYSICALOFFSETY));
    let x = |v: f32| (at[0] + v * k) * dx - ox;
    let y = |v: f32| (at[1] + v * k) * dy - oy;
    let area = |[l, t, w, h]: [f32; 4]| { let (l1, t1) = (x(l).round() as i32, y(t).round() as i32); RECT { left: l1, top: t1, right: (x(l + w).round() as i32).max(l1 + 1), bottom: (y(t + h).round() as i32).max(t1 + 1) } };
    // shortcut: 아주 큰 종이는 그림판이 60메가픽셀을 넘지 않게 덜 촘촘히 찍는다. 도면을 크게 뽑을 일이 많으면 띠로 나눠 찍는다.
    let scale = (DPI.min(dx * 96.0) / 96.0 * k).min((60e6 / (size[0] * size[1])).sqrt());
    let (board, marks) = job.board(i, scale);
    unsafe {
        SetBkMode(dc, TRANSPARENT);
        SetTextAlign(dc, TA_BASELINE | TA_LEFT);
    }
    if let Some(mut b) = board {
        // 아래 줄부터 적은 그림만 받는 프린터가 있다.
        let row = b.w * 4;
        for r in 0..b.h / 2 { let (top, low) = b.px.split_at_mut((b.h - 1 - r) * row); top[r * row..(r + 1) * row].swap_with_slice(&mut low[..row]) }
        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: b.w as i32, biHeight: b.h as i32, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let r = area([0.0, 0.0, size[0], size[1]]);
        if unsafe { StretchDIBits(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, 0, 0, b.w as i32, b.h as i32, Some(b.px.as_ptr() as _), &info, DIB_RGB_COLORS, SRCCOPY) } <= 0 { return false }
    }
    let color = |c| { let [r, g, b] = on_white(c); COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16) };
    for m in &marks {
        match m {
            Mark::Fill(q, c) => unsafe {
                SetBkColor(dc, color(*c));
                let _ = ExtTextOutW(dc, 0, 0, ETO_OPAQUE, Some(&area(*q)), PCWSTR::null(), 0, None);
                SetBkMode(dc, TRANSPARENT);
            },
            Mark::Clip(q) => unsafe {
                SelectClipRgn(dc, None);
                if let Some(q) = q { let r = area(*q); IntersectClipRect(dc, r.left, r.top, r.right, r.bottom); }
            },
            Mark::Text(t) => { unsafe { SetTextColor(dc, color(t.color)) }; words(dc, t, x(t.x), y(t.y), k * dx, k * dy) }
            Mark::Pic(..) => {}
        }
    }
    unsafe { SelectClipRgn(dc, None) };
    true
}

/// 오른쪽에서 왼쪽으로 쓰는 글자
fn rtl(c: char) -> bool { matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff) }

fn words(dc: HDC, t: &Text, x: f32, y: f32, kx: f32, ky: f32) {
    let mut f = LOGFONTW { lfHeight: -(t.size * ky).round().max(1.0) as i32, lfWeight: t.font.weight.0 as i32, lfItalic: (t.font.style != gpui::FontStyle::Normal) as u8, lfCharSet: DEFAULT_CHARSET, ..Default::default() };
    for (o, c) in f.lfFaceName[..31].iter_mut().zip(t.font.family.encode_utf16()) { *o = c }
    let at = |i: usize| (x + t.at[i] * kx).round() as i32;
    let chars: Vec<char> = t.text.chars().collect();
    // 이미 보이는 차례로 놓았으므로 GDI가 다시 뒤집지 않게 한 글자씩 찍는다.
    let step = if chars.iter().any(|c| rtl(*c)) { 1 } else { chars.len().max(1) };
    unsafe {
        let font = CreateFontIndirectW(&f);
        let old = SelectObject(dc, font.into());
        for from in (0..chars.len()).step_by(step) {
            let to = (from + step).min(chars.len());
            let (mut s, mut dx) = (vec![], vec![]);
            for i in from..to {
                let n = chars[i].encode_utf16(&mut [0; 2]).len();
                s.extend_from_slice(chars[i].encode_utf16(&mut [0; 2]));
                dx.push(if i + 1 < to { at(i + 1) - at(i) } else { 0 });
                if n == 2 { dx.push(0) }
            }
            let _ = ExtTextOutW(dc, at(from), y.round() as i32, ETO_OPTIONS(0), None, PCWSTR(s.as_ptr()), s.len() as u32, Some(dx.as_ptr()));
        }
        SelectObject(dc, old);
        let _ = DeleteObject(font.into());
    }
}
