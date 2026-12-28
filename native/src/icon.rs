//! 파일 그림과 작은 그림, 처음 화면의 종이 세 장. 모양은 지금 앱(ui/index.html, ui/app.css)과 같다.

use gpui::{canvas, img, point, prelude::*, px, rgba, Image, ImageFormat, Img, PathBuilder};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

thread_local!(static MADE: RefCell<HashMap<(&'static str, u32), Arc<Image>>> = Default::default());

/// 16×16 자리에 그린 선 그림
pub fn line(name: &'static str, color: u32, w: f32) -> Img {
    let d = match name {
        "x" => "M4 4l8 8M12 4l-8 8",
        "plus" => "M8 3v10M3 8h10",
        "minus" => "M3 8h10",
        "check" => "M3 8.5l3.2 3.2L13 5",
        "find" => "M11 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0zM10 10l4 4",
        "split" => "M2 3h12v10H2zM8 3v10",
        "swap" => "M3 5.5h9M9.5 3L12 5.5 9.5 8M13 10.5H4M6.5 8L4 10.5 6.5 13",
        "list" => "M2 4h12M5 8h9M5 12h9",
        "pause" => "M5 3v10M11 3v10",
        "sound" => "M2.5 6H5l3.5-3v10L5 10H2.5zM11 6a3 3 0 0 1 0 4M12.7 4a6 6 0 0 1 0 8",
        "mute" => "M2.5 6H5l3.5-3v10L5 10H2.5zM11 6l3.5 4M14.5 6L11 10",
        "play" => "M5 3l8 5-8 5z",
        "fit" => "M2 5V2h3M14 5V2h-3M2 11v3h3M14 11v3h-3",
        "up" => "M3.5 10L8 5.5l4.5 4.5",
        "down" => "M3.5 6L8 10.5 12.5 6",
        "left" => "M10 3.5L5.5 8l4.5 4.5",
        "right" => "M6 3.5L10.5 8 6 12.5",
        "all" => "M2.5 3h4.5v4H2.5zM9 3h4.5v4H9zM2.5 9h4.5v4H2.5zM9 9h4.5v4H9z",
        "dot" => "M8 8h.01M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2",
        "pen" => "M3 13l.7-3L10.8 2.9l2.3 2.3L6 12.3zM9.3 4.4l2.3 2.3",
        "rub" => "M6 13.5L2.5 10 9 3.5 13 7.5 7 13.5zM5.7 6.8l4 4M7 13.5h6.5",
        "pour" => "M7.2 2.2l5.6 5.6-5 5-5.6-5.6zM5 .9l4 4M13.6 10.2c.9 1.3 1.2 2 1.2 2.5a1.2 1.2 0 0 1-2.4 0c0-.5.3-1.2 1.2-2.5z",
        "edges" => "M2.5 2.5h11v11h-11zM8 2.5v11M2.5 8h11",
        "textbox" => "M2.5 3h11v10h-11zM5.3 6h5.4M8 6v4.5",
        "shapes" => "M2 2.5h7v7H2zM14.2 10.4a3.8 3.8 0 1 1-7.6 0 3.8 3.8 0 0 1 7.6 0z",
        "photo" => "M2 3h12v10H2zM2.3 11.5l3.4-3.6 2.6 2.6 2-2 3.4 3.4M10.6 5.8h.01",
        "rims" => "M2.5 2.5h11v11h-11zM5.5 8h.01M8 8h.01M10.5 8h.01M8 5.5h.01M8 10.5h.01",
        "chart" => "M2.5 2.5v11h11M5.5 11V8M8.5 11V4.5M11.5 11V6.5",
        "pivot" => "M2.5 2.5h11v11h-11zM2.5 6h11M6 2.5v11M8.5 11.3V8.5h2.8M10 9.9l1.3-1.4",
        "again" => "M13 8a5 5 0 1 1-1.6-3.7M13.2 2v3h-3",
        "bin" => "M3 4.5h10M6.2 4.3V2.8h3.6v1.5M4.3 4.5l.6 8.7h6.2l.6-8.7",
        "sift" => "M2.5 3.5h11L9.5 8.3v4.2l-3-1.5V8.3z",
        "rule" => "M2 3.5h5M2 8h12M2 12.5h8M2 3.5v9",
        "choice" => "M2 4.5h12v7H2zM8.2 7l1.5 1.8L11.2 7M4.5 8h1.5",
        "note" => "M2.5 3h11v8h-6l-3 2.5V11h-2zM5 5.8h6M5 8.2h4",
        "link" => "M6.6 9.4a2.6 2.6 0 0 0 3.7 0l2.5-2.5a2.6 2.6 0 0 0-3.7-3.7L8 4.3M9.4 6.6a2.6 2.6 0 0 0-3.7 0L3.2 9.1a2.6 2.6 0 0 0 3.7 3.7L8 11.7",
        "wide" => "M2 3.5h12M2 7.2h12M2 7.8h12M2 11.6h12M2 12.2h12M2 12.8h12",
        "front" => "M5.5 5.5h8v8h-8zM3.5 10.5h-1v-8h8v1",
        "motion" => "M8 3l1.5 3.2 3.5.5-2.5 2.4.6 3.4L8 10.9l-3.1 1.6.6-3.4L3 6.7l3.5-.5zM1 4h2M.5 10h1.5",
        "align" => "M2.5 2v12M5 3.5h8.5v3.5h-8.5zM5 9h5v3.5h-5z",
        "back" => "M2.5 2.5h8v8h-8zM12.5 5.5h1v8h-8v-1",
        "lefts" => "M2 3.5h12M2 8h7M2 12.5h10",
        "mids" => "M2 3.5h12M4.5 8h7M3 12.5h10",
        "rights" => "M2 3.5h12M7 8h7M4 12.5h10",
        "fulls" => "M2 3.5h12M2 8h12M2 12.5h12",
        "heading" => "M3.5 3v10M12.5 3v10M3.5 8h9",
        "code" => "M5.2 4.5L1.8 8l3.4 3.5M10.8 4.5L14.2 8l-3.4 3.5M9.2 3.2L6.8 12.8",
        "bullets" => "M6.5 4h7.5M6.5 8h7.5M6.5 12h7.5M2.8 4h.01M2.8 8h.01M2.8 12h.01",
        "numbers" => "M7 4h7M7 8h7M7 12h7M2.2 3l1.2-.6v3.8M2 10.2c.5-.9 2-.7 2 .3 0 .9-2 1.7-2 2.7h2.2",
        "less" => "M2 3h12M8 6.4h6M8 9.7h6M2 13h12M5 6L2.8 8 5 10",
        "deeper" => "M2 3h12M8 6.4h6M8 9.7h6M2 13h12M2.8 6L5 8l-2.2 2",
        "space" => "M7.5 3.5H14M7.5 8H14M7.5 12.5H14M3.5 2.5v11M1.6 4.4l1.9-1.9 1.9 1.9M1.6 11.6l1.9 1.9 1.9-1.9",
        "wrap" => "M2 3.5h12M2 8h9.5a2.2 2.2 0 0 1 0 4.5H9M10.6 10.7L8.8 12.5l1.8 1.8M2 12.5h3.5",
        "merge" => "M2 3h12v10H2zM4.2 8h2.6M5.6 6.7L6.9 8 5.6 9.3M11.8 8H9.2M10.4 6.7L9.1 8l1.3 1.3",
        "dark" => "M2 3h12v8.5H2zM6 14h4",
        "help" => "M6 6a2 2 0 1 1 2.8 1.9c-.5.3-.8.6-.8 1.3M8 11.7h.01",
        "more" => "M3 8h.01M8 8h.01M13 8h.01",
        "pin" | "pinned" => "M5.5 2.5h5M6.3 2.5v4L4 9.5h8L9.7 6.5v-4M8 9.5v4.2",
        _ => "",
    };
    make(name, color, || format!("<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32' viewBox='0 0 16 16'><path d='{d}' fill='{}' fill-opacity='.35' stroke='#{:06x}' stroke-width='1.5' stroke-linecap='round' stroke-linejoin='round'/></svg>", if name == "pinned" { format!("#{:06x}", color >> 8) } else { "none".into() }, color >> 8)).w(px(w)).h(px(w))
}

/// 문서 종류를 나타내는 그림. 높이는 너비의 1.2배.
pub fn file(kind: &'static str, w: f32) -> Img {
    let (color, d) = match kind {
        "docx" => (0x1f5fd0ff, "<path d='M5 10h10M5 14h10M5 18h6'/>"),
        "xlsx" => (0x0e7a48ff, "<path d='M5 10h10v9H5zM5 14.5h10M10 10v9'/>"),
        "pptx" => (0xc4461dff, "<path d='M4.5 10h11v7h-11zM10 17v3'/>"),
        "hwp" => (0x0a6f9eff, "<path d='M6 9.5h8M10 7.5v2M5 20h10M10 17v3'/><circle cx='10' cy='14.2' r='2.4'/>"),
        "pdf" => (0xb0213bff, "<path d='M6 19v-8h4a2.5 2.5 0 0 1 0 5H6'/>"),
        "image" => (0x0f7480ff, "<path d='M4 19l4-6 3 4 2-2 3 4zM12.5 10.5h.01'/>"),
        _ => (0x56606fff, "<path d='M5 11h10M10 11v8'/>"),
    };
    make(kind, color, || format!("<svg xmlns='http://www.w3.org/2000/svg' width='40' height='48' viewBox='0 0 20 24'><path fill='#{:06x}' d='M2 1h11l5 5v16a1 1 0 0 1-1 1H2a1 1 0 0 1-1-1V2a1 1 0 0 1 1-1z'/><g fill='none' stroke='#fff' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'>{d}</g></svg>", color >> 8)).w(px(w)).h(px(w * 1.2))
}

fn make(name: &'static str, color: u32, svg: impl FnOnce() -> String) -> Img {
    img(MADE.with_borrow_mut(|m| m.entry((name, color)).or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, svg().into_bytes()))).clone())).flex_none()
}

/// 종이의 자리: [기울기(도), 오른쪽, 아래, 크기]. 가만히 있을 때, 가리킬 때, 파일을 끌어 올 때
const PLACES: [[[f32; 4]; 3]; 3] = [
    [[-13.0, -30.0, 0.0, 1.0], [-18.0, -42.0, -8.0, 1.0], [-24.0, -56.0, -34.0, 1.0]],
    [[13.0, 30.0, 0.0, 1.0], [18.0, 42.0, -8.0, 1.0], [24.0, 56.0, -34.0, 1.0]],
    [[0.0, 0.0, -9.0, 1.0], [0.0, 0.0, -19.0, 1.0], [0.0, 0.0, -46.0, 1.05]],
];

/// 종이 한 장(126×166)에 그린 것: [왼쪽, 위, 너비, 높이], 색
fn marks(sheet: usize) -> Vec<([f32; 4], u32)> {
    match sheet {
        0 => {
            let grid = (0..5).map(|i| ([15.0 + i as f32 * 24.0, 22.0, 1.0, 128.0], 0xb9d3c6ff)).chain((0..9).map(|i| ([15.0, 22.0 + i as f32 * 16.0, 96.0, 1.0], 0xb9d3c6ff)));
            [([0.0, 0.0, 126.0, 6.0], 0x0e7a48ff), ([15.0, 22.0, 96.0, 16.0], 0x0e7a4833)].into_iter().chain(grid).chain([([110.0, 22.0, 1.0, 128.0], 0xb9d3c6ff)]).collect()
        }
        1 => [(0.0, 0.34, 0xc4461dff), (0.26, 0.58, 0xe08b6cff), (0.52, 0.46, 0xc4461dff), (0.82, 0.78, 0xe08b6cff)].map(|(x, h, c)| ([15.0 + x * 96.0, 22.0 + 128.0 * (1.0 - h), 17.0, 128.0 * h], c)).into_iter().chain([([0.0, 0.0, 126.0, 6.0], 0xc4461dff)]).collect(),
        _ => (0..5).map(|i| ([15.0, 46.0 + i as f32 * 13.0, 96.0, 4.0], 0xcfd6e2ff)).chain([([0.0, 0.0, 126.0, 6.0], 0x1f5fd0ff), ([15.0, 22.0, 56.0, 9.0], 0x1f5fd0ff), ([15.0, 124.0, 61.0, 4.0], 0xcfd6e2ff)]).collect(),
    }
}

/// 종이 세 장. `open`은 0(모음)~1(가리킴)~2(끌어 옴)만큼 벌어지고, `k`배로 그린다.
pub fn fan(open: f32, k: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, window, _| {
        for (i, place) in PLACES.iter().enumerate() {
            let at = (open.clamp(0.0, 1.999)) as usize;
            let [turn, dx, dy, big] = std::array::from_fn(|n| place[at][n] + (place[at + 1][n] - place[at][n]) * (open - at as f32));
            let (sin, cos) = turn.to_radians().sin_cos();
            // 종이 아래 한 점을 가운데로 돌린다.
            let spot = |x: f32, y: f32| {
                let (x, y) = ((x - 63.0) * big + dx, (y - 215.8) * big + dy);
                point(b.origin.x + px((125.0 + x * cos - y * sin) * k), b.origin.y + px((237.8 + x * sin + y * cos) * k))
            };
            // 모서리마다 세 점으로 둥글린다.
            let mut shape = |[x, y, w, h]: [f32; 4], r: f32, color: u32| {
                let mut p = PathBuilder::fill();
                let round = [(x + r, y + r, 180.0f32), (x + w - r, y + r, 270.0), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0)].into_iter().flat_map(|(cx, cy, from)| [0.0, 30.0, 60.0, 90.0].map(|a| { let (s, c) = (from + a).to_radians().sin_cos(); spot(cx + r * c, cy + r * s) }));
                p.add_polygon(&round.collect::<Vec<_>>(), true);
                if let Ok(p) = p.build() { window.paint_path(p, rgba(color)) }
            };
            for n in 0..6 { let n = n as f32 * 2.6; shape([-n + 3.0, 4.0 - n + 3.0, 120.0 + n * 2.0, 162.0 + n * 2.0], 4.0 + n, 0x1a1f2809) }
            shape([0.0, 0.0, 126.0, 166.0], 3.5, 0xffffffff);
            for (a, c) in marks(i) { shape(a, if a[1] == 0.0 { 2.0 } else { 0.1 }, c) }
        }
    }).w(px(250.0 * k)).h(px(188.0 * k)).flex_none()
}
