//! 고른 보기 설정과 창이 있던 자리. 최근 문서처럼 사용자 폴더에 JSON 하나로 둔다.

use gpui::{App, Global, WindowAppearance};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Default, Debug)]
pub enum Tone { #[default] White, Sepia, Grey, Dark }

/// 어두운 종이에서 가장 밝은 글자
const PALE: [u32; 3] = [0xe3, 0xe5, 0xe9];

impl Tone {
    pub fn paper(self) -> u32 { match self { Tone::White => 0xffffffff, Tone::Sepia => 0xf4ead6ff, Tone::Grey => 0xdadde1ff, Tone::Dark => 0x24262bff } }
    /// 시트의 눈금선
    pub fn rule(self) -> u32 { match self { Tone::White => 0xe2e4e8ff, Tone::Sepia => 0xddd0b4ff, Tone::Grey => 0xc3c8cfff, Tone::Dark => 0x3a3e46ff } }
    /// 종이 위의 색을 종이 색에 맞춘다. 어두운 종이에서는 색상은 두고 밝기만 뒤집는다.
    pub fn turn(self, c: u32) -> u32 {
        let p = self.paper();
        let [r, g, b] = [24, 16, 8].map(|n| (c >> n) & 255);
        let flip = 255 - (r.max(g).max(b) + r.min(g).min(b)) as i32;
        let mut k = 0;
        let o = [r, g, b].map(|v| {
            let lo = (p >> (24 - k * 8)) & 255;
            k += 1;
            if self == Tone::Dark { let v = (v as i32 + flip).clamp(0, 255) as u32; (lo * (255 - v) + PALE[k - 1] * v) / 255 } else { v * lo / 255 }
        });
        o[0] << 24 | o[1] << 16 | o[2] << 8 | c & 255
    }
    /// 채우지 않은 칸의 글과 선. 밝은 종이에서는 그대로 둔다.
    pub fn lift(self, c: u32) -> u32 { if self == Tone::Dark { let [r, g, b] = [24, 16, 8].map(|n| (c >> n) & 255); if r.max(g).max(b) + r.min(g).min(b) < 330 { self.turn(c) } else { c } } else { c } }
    /// 그림의 점(파랑, 초록, 빨강, 알파)을 모두 바꾼다.
    pub fn wash(self, px: &mut [u8]) {
        if self == Tone::White { return }
        // 쪽의 대부분은 같은 색이 이어진다.
        let mut last = ([0u8; 4], [0u8; 4]);
        for p in px.chunks_exact_mut(4) {
            if p != last.0 { let c = self.turn((p[2] as u32) << 24 | (p[1] as u32) << 16 | (p[0] as u32) << 8 | p[3] as u32).to_be_bytes(); last = ([p[0], p[1], p[2], p[3]], [c[2], c[1], c[0], c[3]]) }
            p.copy_from_slice(&last.1);
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// 정하지 않으면 시스템을 따른다.
    pub dark: Option<bool>,
    pub tone: Tone,
    /// 켤 때 지난번 문서를 연다.
    pub restore: bool,
    /// 바뀐 파일을 저절로 다시 읽는다.
    pub reload: bool,
    /// 같은 폴더의 파일 목록
    pub folder: bool,
    pub by_date: bool,
    /// 검색 상자에서 최근에 쓴 기능
    pub ran: Vec<String>,
    /// 문서에서 찾은 말. 새것부터
    pub finds: Vec<String>,
    /// 창의 [왼쪽, 위, 너비, 높이]와 최대화
    pub place: Option<[f32; 4]>,
    pub max: bool,
    /// 글과 코드를 볼 때: [줄 바꿈, 줄 번호, 고정폭 글꼴]
    pub prose: [bool; 3],
    pub code: [bool; 3],
    /// 시트의 서식 도구 줄
    pub tools: bool,
    /// 문서 옆 목록의 폭
    pub side: f32,
    /// 새 버전을 스스로 찾는다. 마지막으로 찾은 때(초)와, 바꾸고 다시 켜는 중인지
    pub update: bool,
    pub sought: i64,
    pub back: bool,
    /// 발표에서 누를 때마다 하나씩 보인다.
    pub stepped: bool,
    /// 슬라이드 아래 노트의 높이와 글자 크기, 발표자 보기의 노트 글자 크기
    pub notes: [f32; 3],
}

impl Default for Prefs {
    fn default() -> Prefs { Prefs { update: true, sought: 0, back: false, dark: None, tone: Tone::White, restore: false, reload: true, tools: true, folder: false, by_date: false, ran: vec![], finds: vec![], place: None, max: false, prose: [true, false, false], code: [true, true, true], side: 212.0, stepped: true, notes: [170.0, 15.0, 26.0] } }
}
impl Global for Prefs {}

fn file() -> Option<std::path::PathBuf> { Some(crate::recent::file()?.with_file_name("native-prefs.json")) }

impl Prefs {
    pub fn load() -> Prefs { file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }
    pub fn night(&self, w: WindowAppearance) -> bool { self.dark.unwrap_or(matches!(w, WindowAppearance::Dark | WindowAppearance::VibrantDark)) }
}

/// 설정을 바꾸고 적는다. 못 적어도 이번에 보는 데는 지장이 없다.
pub fn change(cx: &mut App, f: impl FnOnce(&mut Prefs)) {
    let mut p = cx.global::<Prefs>().clone();
    f(&mut p);
    if !cfg!(test) { if let (Some(at), Ok(b)) = (file(), serde_json::to_vec(&p)) { let _ = at.parent().map(std::fs::create_dir_all); let _ = std::fs::write(at, b); } }
    cx.set_global(p);
}

#[cfg(test)]
mod tests {
    use super::Tone;

    #[test]
    fn colours_follow_the_paper() {
        assert_eq!([Tone::White, Tone::Sepia, Tone::Grey, Tone::Dark].map(|t| t.turn(0xffffffff) == t.paper()), [true; 4]);
        assert_eq!([Tone::White.turn(0x123456ff), Tone::Sepia.turn(0xff), Tone::Dark.turn(0xff)], [0x123456ff, 0xff, 0xe3e5e9ff]);
        // 파랑은 밝기만 달라지고 여전히 파랑이다.
        let c = Tone::Dark.turn(0x1f3864ff);
        assert!(c >> 8 & 255 > c >> 24 && c >> 24 > 0x60, "{c:x}");
        let mut px = [255, 255, 255, 255, 0, 0, 0, 9];
        Tone::Dark.wash(&mut px);
        assert_eq!(px, [0x2b, 0x26, 0x24, 255, 0xe9, 0xe5, 0xe3, 9]);
    }
}
