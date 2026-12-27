//! 그림 파일. 파일은 압축된 그대로 들고 있다가 화면에 놓일 크기로만 풀어 준다. 다 푼 것은 확대해서 보는 동안만 남긴다.

use super::{Canvas, Doc, Page, Pic, Slice};
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{imageops, AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::io::Cursor;
use std::sync::{Arc, Mutex};

pub const BAD: &str = "이미지가 손상되었거나 지원하지 않는 형식이라 표시할 수 없습니다.";
/// 움직이는 그림을 모두 푼 크기가 이보다 크면 첫 장면만 보인다.
const FILM: usize = 256 << 20;

struct Src { bytes: Vec<u8>, /** 다 푼 그림과 그때 돌린 방향 */ full: Mutex<Option<(u8, Arc<RgbaImage>)>> }

#[derive(Clone)]
pub struct Photo {
    pub w: u32, pub h: u32,
    /// 오른쪽으로 90도씩 돌린 횟수
    pub turn: u8,
    /// 파일이 잘렸다.
    pub torn: bool,
    /// 비치는 데가 있을 수 있다.
    pub clear: bool,
    /// 움직인다.
    pub film: bool,
    pub svg: bool,
    src: Arc<Src>,
}

fn reader(b: &[u8]) -> Option<ImageReader<Cursor<&[u8]>>> { ImageReader::new(Cursor::new(b)).with_guessed_format().ok() }

/// 움직이는 그림의 장면들
fn frames(b: &[u8]) -> Option<image::Frames<'_>> {
    let c = Cursor::new(b);
    match reader(b)?.format()? {
        ImageFormat::Gif => Some(GifDecoder::new(c).ok()?.into_frames()),
        ImageFormat::WebP => WebPDecoder::new(c).ok().filter(|d| d.has_animation()).map(|d| d.into_frames()),
        ImageFormat::Png => { let d = PngDecoder::new(c).ok()?; if d.is_apng().ok()? { Some(d.apng().ok()?.into_frames()) } else { None } }
        _ => None,
    }
}

/// 주소로 가리키는 다른 파일은 읽지 않는다. 네트워크 경로는 건드리기만 해도 로그인 정보가 나갈 수 있다.
pub fn clean(svg: &str) -> Option<String> {
    // 글자를 숫자로 적어 숨긴 선언은 받지 않는다.
    if let Some(d) = svg.find("<!DOCTYPE").map(|i| &svg[i..]) { if d[..d.find("<svg").unwrap_or(d.len())].contains("&#") { return None } }
    let (mut o, mut s) = (String::with_capacity(svg.len()), svg);
    while let Some(i) = s.find("href") {
        let (a, b) = s.split_at(i + 4);
        (o, s) = (o + a, b);
        let v = b.trim_start().strip_prefix('=').map(str::trim_start);
        let Some((q, v)) = v.and_then(|v| Some((v.chars().next().filter(|q| matches!(q, '"' | '\''))?, &v[1..]))) else { continue };
        let end = v.find(q)?;
        let to = v[..end].trim_start();
        if !to.starts_with('#') && !to.starts_with("data:") { o += "=\"\""; s = &v[end + 1..] }
    }
    Some(o + s)
}

/// SVG의 크기: 적힌 너비와 높이, 없으면 `viewBox`
pub fn extent(svg: &str) -> Option<[f32; 2]> {
    let root = &svg[svg.find("<svg")?..];
    let root = &root[..root.find('>')?];
    let get = |k: &str| root.match_indices(k).find_map(|(i, _)| {
        let v = root[i + k.len()..].trim_start().strip_prefix('=')?.trim_start();
        let q = v.chars().next().filter(|q| matches!(q, '"' | '\''))?;
        root[..i].ends_with(char::is_whitespace).then(|| v[1..].split(q).next()).flatten()
    });
    let len = |v: &str| {
        let n = v.trim().trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
        let k = match &v.trim()[n.len()..] { "" | "px" => 1.0, "pt" => 4.0 / 3.0, "pc" => 16.0, "mm" => 96.0 / 25.4, "cm" => 96.0 / 2.54, "in" => 96.0, "em" => 16.0, _ => return None };
        n.trim().parse::<f32>().ok().map(|n| n * k).filter(|n| *n > 0.0 && n.is_finite())
    };
    let view: Option<Vec<f32>> = get("viewBox").map(|v| v.split([' ', ',', '\n', '\t']).filter_map(|n| n.parse().ok()).collect());
    let view = view.filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
    Some(match (get("width").and_then(len), get("height").and_then(len), view) {
        (Some(w), Some(h), _) => [w, h],
        (Some(w), _, Some(v)) => [w, w * v[3] / v[2]],
        (_, Some(h), Some(v)) => [h * v[2] / v[3], h],
        (.., Some(v)) => [v[2], v[3]],
        _ => [300.0, 150.0],
    })
}

/// 그림의 크기만 읽는다.
pub fn measure(b: &[u8], mime: &str) -> Option<[f32; 2]> {
    if mime == "image/svg+xml" { return extent(&String::from_utf8_lossy(b)) }
    let mut d = reader(b)?.into_decoder().ok()?;
    let (w, h) = d.dimensions();
    let side = d.orientation().is_ok_and(|o| (5..=8).contains(&o.to_exif()));
    Some(if side { [h as f32, w as f32] } else { [w as f32, h as f32] })
}

impl Photo {
    fn new(path: &str, torn: bool) -> Result<Photo, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let svg = path.to_lowercase().ends_with(".svg");
        let (size, clear, film) = if svg { (measure(&bytes, "image/svg+xml"), true, false) } else {
            let alpha = reader(&bytes).and_then(|r| r.into_decoder().ok()).is_some_and(|d| d.color_type().has_alpha());
            (measure(&bytes, ""), alpha, frames(&bytes).is_some_and(|f| f.take(2).filter(Result::is_ok).count() > 1))
        };
        let [w, h] = size.ok_or(BAD)?.map(|n| n.ceil().max(1.0) as u32);
        // 받다 만 JPEG은 뒷부분만 비므로 끝을 알리는 표시가 있는지 본다.
        let jpeg = bytes.starts_with(&[0xff, 0xd8]) && !bytes[bytes.len().saturating_sub(65536)..].windows(2).any(|w| w == [0xff, 0xd9]);
        Ok(Photo { w, h, turn: 0, torn: torn || jpeg, clear, film, svg, src: Arc::new(Src { bytes, full: Mutex::new(None) }) })
    }

    /// 돌린 모습의 크기
    pub fn size(&self) -> [f32; 2] { let (w, h) = (self.w as f32, self.h as f32); if self.turn % 2 == 1 { [h, w] } else { [w, h] } }

    /// 돌린 모습으로 놓은 문서
    pub fn doc(self) -> Result<Doc, String> {
        let [w, h] = self.size();
        let c = Canvas { pics: vec![Pic { x: 0.0, y: 0.0, w, h, src: 0 }], ..Canvas::default() };
        let s = Slice { canvas: 0, from: f32::MIN, to: f32::MAX, x: 0.0, y: 0.0, lines: 0..0, rects: 0..0, pics: 0..1, body: false };
        let pics = if self.svg {
            let t = clean(&String::from_utf8_lossy(&self.src.bytes)).ok_or(BAD)?;
            let at = match self.turn { 0 => None, 1 => Some(format!("translate({w} 0) rotate(90)")), 2 => Some(format!("translate({w} {h}) rotate(180)")), _ => Some(format!("translate(0 {h}) rotate(270)")) };
            vec![match at { None => t, Some(at) => format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><g transform=\"{at}\">{}</g></svg>", &t[t.find("<svg").ok_or(BAD)?..]) }]
        } else { vec![] };
        let mut d = Doc::default();
        (d.canvases, d.pages, d.pics, d.photo) = (vec![c], vec![Page { w, h, y: 0.0, slices: vec![s] }], pics, Some(self));
        Ok(d)
    }

    /// 다 푼 그림. 확대한 채로 옮겨 다니는 동안에는 다시 풀지 않는다.
    pub fn full(&self) -> Option<Arc<RgbaImage>> {
        let mut had = self.src.full.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, i)) = had.as_ref().filter(|h| h.0 == self.turn) { return Some(i.clone()) }
        *had = None;
        let mut d = reader(&self.src.bytes)?.into_decoder().ok()?;
        let way = d.orientation().ok();
        let mut i = DynamicImage::from_decoder(d).ok().or_else(|| part(&self.src.bytes))?;
        if let Some(w) = way { i.apply_orientation(w) }
        let i = Arc::new(match self.turn { 1 => i.rotate90(), 2 => i.rotate180(), 3 => i.rotate270(), _ => i }.into_rgba8());
        *had = Some((self.turn, i.clone()));
        Some(i)
    }
    pub fn forget(&self) { *self.src.full.lock().unwrap_or_else(|e| e.into_inner()) = None }

    /// 그림의 [x, y, 너비, 높이]를 `n`점으로. `hard`면 키울 때 점이 네모로 보이게 한다.
    pub fn draw(&self, area: [f32; 4], n: [u32; 2], hard: bool) -> Option<gpui::RenderImage> {
        let full = self.full()?;
        let [x, y, w, h] = area.map(|n| n.round() as u32);
        let whole = (x, y) == (0, 0) && w >= full.width() && h >= full.height();
        let i = if whole { fit(&full, n, hard) } else { fit(&imageops::crop_imm(&*full, x, y, w.max(1), h.max(1)).to_image(), n, hard) };
        Some(gpui::RenderImage::new(vec![Frame::new(i)]))
    }

    /// 움직이는 그림의 모든 장면
    pub fn reel(&self, n: [u32; 2]) -> Option<gpui::RenderImage> {
        let (mut all, mut size) = (vec![], 0);
        for f in frames(&self.src.bytes)?.map_while(Result::ok) {
            let (delay, i) = (f.delay(), f.into_buffer());
            let i = match self.turn { 1 => imageops::rotate90(&i), 2 => imageops::rotate180(&i), 3 => imageops::rotate270(&i), _ => i };
            let i = fit(&i, n, false);
            size += i.len();
            if size > FILM { all.truncate(1); break }
            all.push(Frame::from_parts(i, 0, 0, delay));
        }
        (!all.is_empty()).then(|| gpui::RenderImage::new(all))
    }

    /// 클립보드에 넣을 PNG
    pub fn png(&self) -> Option<Vec<u8>> {
        let mut o = Cursor::new(vec![]);
        self.full()?.write_to(&mut o, ImageFormat::Png).ok()?;
        self.forget();
        Some(o.into_inner())
    }
}

/// 받다 만 파일에서 읽을 수 있는 데까지. 나머지는 비워 둔다.
fn part(b: &[u8]) -> Option<DynamicImage> {
    let d = reader(b)?.into_decoder().ok()?;
    let ((w, h), color) = (d.dimensions(), d.color_type());
    let mut b = vec![0; usize::try_from(d.total_bytes()).ok().filter(|n| *n <= 512 << 20)?];
    let _ = d.read_image(&mut b);
    if b.iter().all(|n| *n == 0) { return None }
    use image::ColorType::*;
    Some(match color {
        L8 => DynamicImage::ImageLuma8(image::ImageBuffer::from_raw(w, h, b)?),
        La8 => DynamicImage::ImageLumaA8(image::ImageBuffer::from_raw(w, h, b)?),
        Rgb8 => DynamicImage::ImageRgb8(image::ImageBuffer::from_raw(w, h, b)?),
        Rgba8 => DynamicImage::ImageRgba8(image::ImageBuffer::from_raw(w, h, b)?),
        _ => return None,
    })
}

/// 크기를 맞추고 GPUI가 읽는 차례(파랑, 초록, 빨강)로 바꾼다.
fn fit(i: &RgbaImage, [w, h]: [u32; 2], hard: bool) -> RgbaImage {
    let mut o = if (i.width(), i.height()) == (w, h) { i.clone() } else if w < i.width() { imageops::thumbnail(i, w, h) } else { imageops::resize(i, w, h, if hard { imageops::Nearest } else { imageops::Triangle }) };
    for p in o.chunks_exact_mut(4) { p.swap(0, 2) }
    o
}

/// 그림 파일을 연다.
pub fn open(path: &str, torn: bool) -> Result<Doc, String> { Photo::new(path, torn)?.doc() }

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, b: &[u8]) -> String {
        let p = std::env::temp_dir().join(format!("betterms-{}-{name}", std::process::id()));
        std::fs::write(&p, b).unwrap();
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn turns_cuts_and_moves() {
        let i = RgbaImage::from_fn(40, 20, |x, y| image::Rgba([x as u8, y as u8, 7, 255]));
        let mut b = Cursor::new(vec![]);
        i.write_to(&mut b, ImageFormat::Png).unwrap();
        let b = b.into_inner();
        // 앞부분만 받은 파일은 받은 데까지 보인다.
        let p = file("c.png", &b[..b.len() * 2 / 3]);
        assert_eq!(open(&p, true).unwrap().photo.as_ref().unwrap().full().unwrap().get_pixel(3, 0).0, [3, 0, 7, 255]);
        std::fs::remove_file(p).unwrap();
        let p = file("a.png", &b);
        let d = open(&p, false).unwrap();
        let mut f = d.photo.clone().unwrap();
        assert_eq!(((d.pages[0].w, d.pages[0].h), f.film, f.clear), ((40.0, 20.0), false, true));
        // 크게 키우면 점 하나가 네모가 된다. 파랑과 빨강은 자리를 바꾼다.
        assert_eq!(f.draw([10.0, 5.0, 2.0, 1.0], [16, 8], true).unwrap().as_bytes(0).unwrap()[..36], [[7u8, 5, 10, 255].repeat(8), vec![7, 5, 11, 255]].concat());
        f.turn = 1;
        let d = f.doc().unwrap();
        assert_eq!(((d.pages[0].w, d.pages[0].h), d.photo.as_ref().unwrap().full().unwrap().get_pixel(0, 0).0), ((20.0, 40.0), [0, 19, 7, 255]));
        assert!(d.photo.as_ref().unwrap().png().unwrap().starts_with(b"\x89PNG"));
        std::fs::remove_file(p).unwrap();

        let mut b = vec![];
        let mut g = image::codecs::gif::GifEncoder::new(&mut b);
        g.encode_frames((0..3).map(|n| Frame::from_parts(RgbaImage::from_pixel(8, 8, image::Rgba([n * 90, 0, 0, 255])), 0, 0, image::Delay::from_numer_denom_ms(50, 1)))).unwrap();
        drop(g);
        let p = file("b.gif", &b);
        let f = open(&p, false).unwrap().photo.clone().unwrap();
        assert!(f.film && f.reel([4, 4]).unwrap().frame_count() == 3);
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn drawings_never_reach_outside() {
        let s = "<svg width='10mm' height=\"20\"><image xlink:href = '\\\\host\\x.png'/><use href=\"#a\"/><image href=\"data:image/png;base64,AA\"/></svg>";
        assert_eq!(clean(s).unwrap(), "<svg width='10mm' height=\"20\"><image xlink:href=\"\"/><use href=\"#a\"/><image href=\"data:image/png;base64,AA\"/></svg>");
        assert!(clean("<!DOCTYPE svg [<!ENTITY a '<image h&#114;ef=\"x\"/>'>]><svg/>").is_none());
        assert_eq!([extent(s), extent("<svg viewBox='0 0 30,60' width=\"15\">"), extent("<svg stroke-width='3' >"), extent("x")], [Some([10.0 * 96.0 / 25.4, 20.0]), Some([15.0, 30.0]), Some([300.0, 150.0]), None]);
    }
}
