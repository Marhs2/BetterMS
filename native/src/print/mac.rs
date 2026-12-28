//! 맥에서는 PDF를 만들어 시스템의 인쇄 창에 넘긴다. PDF로 저장하는 것도 그 창이 한다.

use super::{paper_no, Job, Mark};
use crate::pen::{Board, Text};
use dispatch2::DispatchQueue;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSPaperOrientation, NSPrintInfo};
use objc2_core_foundation::{CFData, CFMutableData, CFRange, CFRetained, CFString, CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGContext, CGDataConsumer, CGDataProvider, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, CGPDFContextClose, CGPDFContextCreate};
use objc2_core_text::{CTFont, CTFontOrientation, CTFontSymbolicTraits};
use objc2_foundation::{NSCopying, NSData, NSString};
use objc2_pdf_kit::{PDFDocument, PDFPrintScalingMode};
use std::path::Path;
use std::ptr::{null, NonNull};

/// 그림을 찍는 촘촘함(1/96인치에 놓을 점의 수). 300dpi
const FINE: f32 = 300.0 / 96.0;

fn rect([x, y, w, h]: [f32; 4]) -> CGRect { CGRect { origin: CGPoint { x: x as f64, y: y as f64 }, size: CGSize { width: w as f64, height: h as f64 } } }

/// `to`가 있으면 묻지 않고 그 PDF 파일로 저장한다.
pub fn run(job: &Job, to: Option<&Path>) -> Result<bool, String> {
    let pdf = pdf(job).ok_or("인쇄할 PDF를 만들지 못했습니다")?;
    if let Some(to) = to { return std::fs::write(to, pdf).map(|_| true).map_err(|e| e.to_string()) }
    let ([w, h], deck, name) = (job.size(0), job.deck(), job.name.clone());
    // 인쇄 창은 화면을 그리는 스레드에서만 띄울 수 있다. 창에 붙어 떠서 그동안에도 화면은 움직인다.
    DispatchQueue::main().exec_async(move || {
        let Some(m) = MainThreadMarker::new() else { return };
        let app = NSApplication::sharedApplication(m);
        let (Some(window), Some(doc)) = (app.keyWindow().or_else(|| app.mainWindow()), unsafe { PDFDocument::initWithData(PDFDocument::alloc(), &NSData::with_bytes(&pdf)) }) else { return };
        let info = NSPrintInfo::sharedPrintInfo().copy();
        if !deck && paper_no([w, h]).is_some() { info.setPaperSize(rect([0.0, 0.0, w * 0.75, h * 0.75]).size) }
        info.setOrientation(if w > h { NSPaperOrientation::Landscape } else { NSPaperOrientation::Portrait });
        // 둘레의 빈자리는 문서에 이미 있다.
        for set in [NSPrintInfo::setLeftMargin, NSPrintInfo::setRightMargin, NSPrintInfo::setTopMargin, NSPrintInfo::setBottomMargin] { set(&info, 0.0) }
        let fit = if deck { PDFPrintScalingMode::PageScaleToFit } else { PDFPrintScalingMode::PageScaleDownToFit };
        let Some(op) = (unsafe { doc.printOperationForPrintInfo_scalingMode_autoRotate(Some(&info), fit, true, m) }) else { return };
        op.setJobTitle(Some(&NSString::from_str(&name)));
        unsafe { op.runOperationModalForWindow_delegate_didRunSelector_contextInfo(&window, None, None, std::ptr::null_mut()) };
    });
    Ok(true)
}

fn pdf(job: &Job) -> Option<Vec<u8>> {
    let data = CFMutableData::new(None, 0)?;
    let to = CGDataConsumer::with_cf_data(Some(&data))?;
    let c = unsafe { CGPDFContextCreate(Some(&to), null(), None) }?;
    for i in 0..job.count() {
        let size = job.size(i);
        // PDF의 단위는 1/72인치이고 아래에서 위로 잰다.
        let page = rect([0.0, 0.0, size[0] * 0.75, size[1] * 0.75]);
        unsafe { CGContext::begin_page(Some(&c), &page) };
        CGContext::scale_ctm(Some(&c), 0.75, 0.75);
        // shortcut: 아주 큰 종이는 그림판이 60메가픽셀을 넘지 않게 덜 촘촘히 찍는다. Windows 쪽과 같다.
        let (board, marks) = job.board(i, FINE.min((60e6 / (size[0] * size[1])).sqrt()));
        if let Some(b) = board { CGContext::draw_image(Some(&c), rect([0.0, 0.0, size[0], size[1]]), Some(&*image(b)?)) }
        CGContext::translate_ctm(Some(&c), 0.0, size[1] as f64);
        CGContext::scale_ctm(Some(&c), 1.0, -1.0);
        CGContext::save_g_state(Some(&c));
        // 바로 앞에 찍은 글의 기준선과 끝
        let mut last = [f32::NAN; 2];
        for m in &marks {
            match m {
                Mark::Fill(q, k) => { ink(&c, *k); CGContext::fill_rect(Some(&c), rect(*q)) }
                Mark::Clip(q) => {
                    CGContext::restore_g_state(Some(&c));
                    CGContext::save_g_state(Some(&c));
                    if let Some(q) = q { CGContext::clip_to_rect(Some(&c), rect(*q)) }
                }
                Mark::Text(t) => { ink(&c, t.color); last = [t.y, words(&c, t, last)] }
                Mark::Pic(..) => {}
            }
        }
        CGContext::restore_g_state(Some(&c));
        CGContext::end_page(Some(&c));
    }
    CGPDFContextClose(Some(&c));
    Some(data.to_vec())
}

fn ink(c: &CGContext, k: u32) {
    let [r, g, b, a] = k.to_be_bytes().map(|n| n as f64 / 255.0);
    CGContext::set_rgb_fill_color(Some(c), r, g, b, a);
}

fn image(b: Board) -> Option<CFRetained<CGImage>> {
    let from = CGDataProvider::with_cf_data(Some(&*CFData::from_bytes(&b.px)))?;
    let kind = CGBitmapInfo(CGImageAlphaInfo::NoneSkipFirst.0 | CGImageByteOrderInfo::Order32Little.0);
    unsafe { CGImage::new(b.w, b.h, 8, 32, b.w * 4, Some(&*CGColorSpace::new_device_rgb()?), kind, Some(&from), null(), true, CGColorRenderingIntent::RenderingIntentDefault) }
}

/// 글의 오른쪽 끝을 돌려준다.
fn words(c: &CGContext, t: &Text, [y, end]: [f32; 2]) -> f32 {
    let mut want = CTFontSymbolicTraits(0);
    if t.font.weight.0 >= 600.0 { want |= CTFontSymbolicTraits::TraitBold }
    if t.font.style != gpui::FontStyle::Normal { want |= CTFontSymbolicTraits::TraitItalic }
    let base = unsafe { CTFont::with_name(&CFString::from_str(&t.font.family), t.size as f64, null()) };
    let base = unsafe { base.copy_with_symbolic_traits(0.0, null(), want, want) }.unwrap_or(base);
    // 종이를 뒤집어 놓았으므로 글자는 다시 바로 세운다.
    CGContext::set_text_matrix(Some(c), CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: 0.0 });
    let glyph = |f: &CTFont, s: &[u16]| { let mut g = [0u16; 2]; unsafe { f.glyphs_for_characters(NonNull::from(&s[0]), NonNull::from(&mut g[0]), s.len() as isize) }; g[0] };
    let long = |f: &CTFont, g: u16| unsafe { f.advances_for_glyphs(CTFontOrientation::Horizontal, NonNull::from(&g), std::ptr::null_mut(), 1) };
    let draw = |f: &CTFont, g: &[u16], at: &[CGPoint]| if let (Some(a), Some(b)) = (g.first(), at.first()) { unsafe { f.draw_glyphs(NonNull::from(a), NonNull::from(b), g.len(), c) } };
    let (mut run, mut at) = (vec![], vec![]);
    // 글은 낱말마다 따로 온다. 맥의 PDF 앱은 벌어진 자리를 빈칸으로 치지 않으므로, 복사할 때 붙지 않게 빈칸을 찍어 둔다.
    if y == t.y && t.x - end > t.size * 0.12 { draw(&base, &[glyph(&base, &[32])], &[CGPoint { x: end as f64, y: -t.y as f64 }]) }
    let mut wide = 0.0;
    for (k, x) in t.text.chars().zip(&t.at) {
        let (mut b, p) = ([0; 2], CGPoint { x: (t.x + x) as f64, y: -t.y as f64 });
        let s: &[u16] = k.encode_utf16(&mut b);
        match glyph(&base, s) {
            // 이 글꼴에 없는 글자는 시스템이 고른 글꼴로 찍는다.
            0 if !k.is_whitespace() => {
                let f = unsafe { base.for_string(&CFString::from_str(&k.to_string()), CFRange { location: 0, length: s.len() as isize }) };
                let g = glyph(&f, s);
                draw(&f, &[g], &[p]);
                wide = long(&f, g);
            }
            g => { run.push(g); at.push(p); wide = long(&base, g) }
        }
    }
    draw(&base, &run, &at);
    t.x + t.at.last().unwrap_or(&0.0) + wide as f32
}
