//! 최근 문서와 지난번에 열어 둔 문서. 이 컴퓨터의 사용자 폴더에 JSON 하나로 둔다.

use jiff::{civil::Weekday, tz::TimeZone, Timestamp, Zoned};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 고정하지 않은 것을 남기는 개수. 지금 앱과 같다.
const KEEP: usize = 60;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Doc { pub path: String, /** 마지막으로 연 때(ms) */ pub t: i64, #[serde(default)] pub pin: bool, #[serde(default)] pub at: Option<Place> }

/// 문서에서 보던 자리
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Place { pub tab: String, pub zoom: f64, pub scroll: [f64; 2], pub sel: [u32; 4], pub text: [u32; 2], /** 텍스트에서 맨 위에 보이던 글자. 창의 폭이 달라져도 찾아간다. */ pub top: u32, /** 슬라이드 아래에 노트를 열어 두었는지 */ pub notes: bool, /** 시트마다 바꾼 것 */ #[serde(skip_serializing_if = "BTreeMap::is_empty")] pub sheets: BTreeMap<String, Mine>, /** CSV를 읽는 인코딩과 구분자 */ pub read: [String; 2] }

/// 시트 하나에서 바꾼 것: 열 너비, 행 높이, 틀 고정(파일의 행과 열)
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct Mine { pub w: BTreeMap<u32, f64>, pub h: BTreeMap<u32, f64>, pub fz: Option<[u32; 2]> }

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Recent {
    #[serde(default)]
    pub docs: Vec<Doc>,
    /// 지금 열어 둔 문서. 다음에 켤 때 다시 열 수 있다.
    #[serde(default)]
    pub open: Vec<String>,
}

/// 지금 앱의 자료가 있는 폴더를 같이 쓴다.
pub fn file() -> Option<PathBuf> {
    let (env, home) = if cfg!(windows) { ("LOCALAPPDATA", "AppData/Local") } else if crate::cmd::MAC { ("", "Library/Application Support") } else { ("XDG_DATA_HOME", ".local/share") };
    let base = Some(env).filter(|e| !e.is_empty()).and_then(std::env::var_os).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(home)));
    Some(base?.join("com.betterms.viewer").join("native.json"))
}

impl Recent {
    /// 없거나 못 읽으면 빈 목록
    pub fn load(at: &Path) -> Recent {
        std::fs::read(at).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    /// 다른 창이 그 사이에 적은 것을 지우지 않도록 다시 읽고 고쳐서 적는다.
    /// shortcut: 두 창이 같은 순간에 적으면 하나가 빠진다. 창을 하나로 모으면 없어진다.
    pub fn change(&mut self, at: Option<&Path>, f: impl FnOnce(&mut Recent)) {
        let Some(at) = at else { return f(self) };
        if at.exists() { *self = Recent::load(at) }
        f(self);
        let _ = at.parent().map(std::fs::create_dir_all);
        let tmp = at.with_extension(format!("{}.tmp", std::process::id()));
        // 적다가 꺼져도 앞의 목록이 남는다. 목록을 못 적어도 문서를 보는 데는 지장이 없다.
        if serde_json::to_vec(self).is_ok_and(|b| std::fs::write(&tmp, b).is_ok()) { let _ = std::fs::rename(&tmp, at); }
    }
    pub fn add(&mut self, path: &str, t: i64) {
        let (pin, at) = self.docs.iter().find(|d| d.path == path).map_or((false, None), |d| (d.pin, d.at.clone()));
        self.docs.retain(|d| d.path != path);
        self.docs.insert(0, Doc { path: path.into(), t, pin, at });
        let mut n = 0;
        self.docs.retain(|d| d.pin || { n += 1; n <= KEEP });
    }
}

/// 묶음 이름과 그 안에서 쓸 시각. 한 주는 월요일에 시작한다.
pub fn when(t: i64, now: &Zoned) -> (&'static str, String) {
    let Ok(at) = Timestamp::from_millisecond(t) else { return ("이전", String::new()) };
    let (at, today) = (at.to_zoned(now.time_zone().clone()), now.date());
    let ago = (today - at.date()).get_days();
    if ago <= 0 {
        let m = (now.timestamp().as_millisecond() - t).max(0) / 60_000;
        return ("오늘", match m { 0 => "방금".into(), 1..60 => format!("{m}분 전"), _ => format!("{}시간 전", m / 60) });
    }
    if ago == 1 { return ("어제", format!("{} {}:{:02}", if at.hour() < 12 { "오전" } else { "오후" }, (at.hour() + 11) % 12 + 1, at.minute())) }
    if ago <= today.weekday().to_monday_zero_offset() as i32 {
        return ("이번 주", match at.weekday() { Weekday::Monday => "월요일", Weekday::Tuesday => "화요일", Weekday::Wednesday => "수요일", Weekday::Thursday => "목요일", Weekday::Friday => "금요일", Weekday::Saturday => "토요일", Weekday::Sunday => "일요일" }.into());
    }
    let day = format!("{}월 {}일", at.month(), at.day());
    ("이전", if at.year() == now.year() { day } else { format!("{}년 {day}", at.year()) })
}

pub fn now() -> Zoned { Timestamp::now().to_zoned(TimeZone::system()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_pins_and_what_other_windows_wrote() {
        let dir = std::env::temp_dir().join(format!("betterms-recent-{}", std::process::id()));
        let at = dir.join("a/native.json");
        let (mut a, mut b) = (Recent::default(), Recent::default());
        a.change(Some(&at), |r| r.add("하나.docx", 1));
        a.change(Some(&at), |r| r.docs[0].pin = true);
        b.change(Some(&at), |r| for i in 0..70 { r.add(&format!("{i}.pdf"), i) });
        a.change(Some(&at), |r| r.add("하나.docx", 99));
        assert_eq!((a.docs.len(), &a.docs[0], a.docs[1].path.as_str()), (KEEP + 1, &Doc { path: "하나.docx".into(), t: 99, pin: true, at: None }, "69.pdf"));
        std::fs::write(&at, "깨짐").unwrap();
        assert!(Recent::load(&at).docs.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn groups_by_day() {
        // 2026-12-24 목요일 15:00
        let now = jiff::civil::date(2026, 12, 24).at(15, 0, 0, 0).to_zoned(TimeZone::fixed(jiff::tz::offset(9))).unwrap();
        let say = |hours: i64| { let (a, b) = when(now.timestamp().as_millisecond() - hours * 3_600_000, &now); format!("{a} {b}") };
        assert_eq!([0, 2, 15, 26, 50, 72, 96, 24 * 400].map(say), ["오늘 방금", "오늘 2시간 전", "오늘 15시간 전", "어제 오후 1:00", "이번 주 화요일", "이번 주 월요일", "이전 12월 20일", "이전 2025년 11월 19일"]);
    }
}
