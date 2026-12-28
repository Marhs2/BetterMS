//! 지금 쓸 수 있는 기능 하나. 단축키, 오른쪽 클릭 메뉴, 검색 상자, 단축키 창이 모두 이것을 본다.

use gpui::{App, Context, Entity, Keystroke, Modifiers, SharedString, Window};
use std::rc::Rc;

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct Cmd {
    pub group: &'static str,
    /// 비어 있으면 나누는 줄
    pub name: SharedString,
    /// 빈칸으로 여럿을 적을 수 있고 첫 번째만 보인다.
    pub key: &'static str,
    /// 켜고 끄는 것이면 지금 켜졌는지
    pub on: Option<bool>,
    pub off: bool,
    /// 키를 문서가 직접 받는다. 다른 입력칸에 초점이 있으면 그 칸의 것이다.
    pub own: bool,
    /// 앞에 놓을 파일 그림
    pub kind: &'static str,
    /// 없으면 메뉴의 제목
    pub run: Option<Act>,
}

impl Cmd {
    pub fn new(name: impl Into<SharedString>, key: &'static str, run: Act) -> Cmd { Cmd { group: "", name: name.into(), key, on: None, off: false, own: false, kind: "", run: Some(run) } }
    pub fn line() -> Cmd { Cmd { run: None, ..Cmd::new("", "", Rc::new(|_, _| {})) } }
    pub fn head(name: &'static str) -> Cmd { Cmd { name: name.into(), ..Cmd::line() } }
    pub fn on(self, on: bool) -> Cmd { Cmd { on: Some(on), ..self } }
    pub fn off(self, off: bool) -> Cmd { Cmd { off, ..self } }
    pub fn own(self) -> Cmd { Cmd { own: true, ..self } }
    pub fn of(self, group: &'static str) -> Cmd { Cmd { group, ..self } }
    /// 입력기는 이름이 빈 키를 보내기도 한다. 단축키가 없는 일이 그것을 받으면 안 된다.
    pub fn takes(&self, combo: &str) -> bool { !combo.is_empty() && self.key.split(' ').any(|k| k.eq_ignore_ascii_case(combo)) }
}

/// 화면이 사라졌으면 아무 일도 하지 않는 일
pub fn act<T: 'static>(e: &Entity<T>, f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static) -> Act {
    let e = e.downgrade();
    Rc::new(move |w, cx| { let _ = e.update(cx, |s, cx| f(s, w, cx)); })
}

pub const MAC: bool = cfg!(target_os = "macos");

/// 단축키의 `Ctrl`. 맥에서는 ⌘이다.
pub fn ctrl(m: Modifiers) -> bool { if MAC { m.platform } else { m.control } }

/// 글 속의 키 이름을 맥의 자판에 맞춘다: `지우개 (Ctrl+E)` → `지우개 (⌘E)`
pub fn keys(s: &str) -> String { if MAC { s.replace("Ctrl+", "⌘").replace("Alt+", "⌥").replace("Shift+", "⇧") } else { s.into() } }

/// 누른 키: `Ctrl+Shift+t`
pub fn combo(k: &Keystroke) -> String {
    let m = k.modifiers;
    // 맥에서 ⌘Tab은 앱을 바꾸는 키라, 탭은 다른 맥 앱처럼 ⌃Tab으로 넘긴다. 다른 ⌃ 키는 ⌘과 섞이지 않게 따로 적는다.
    let tab = MAC && m.control && k.key == "tab";
    [(MAC && m.control && !tab, "^+"), (ctrl(m) || tab, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")].iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + &k.key
}

/// 자판에 적힌 이름: `Alt+Left` → [Alt, ←]
pub fn caps(key: &str) -> Vec<&str> {
    let Some(key) = key.split(' ').next().filter(|k| !k.is_empty()) else { return vec![] };
    key.split('+').map(|k| match k { "Left" => "←", "Right" => "→", "Up" => "↑", "Down" => "↓", "PageUp" => "PgUp", "PageDown" => "PgDn", "Escape" => "Esc", "" => "+", "^" => "⌃", "Ctrl" if MAC && key.ends_with("Tab") => "⌃", "Ctrl" if MAC => "⌘", "Alt" if MAC => "⌥", "Shift" if MAC => "⇧", k => k }).collect()
}

/// 잠깐 떴다 사라지는 말. 같은 `key`의 것은 새것으로 바뀐다.
pub struct Note { pub key: String, pub text: String, pub act: Option<(&'static str, Act)> }
impl Note {
    pub fn new(key: impl Into<String>, text: impl Into<String>) -> Note { Note { key: key.into(), text: text.into(), act: None } }
    pub fn act(self, name: &'static str, act: Act) -> Note { Note { act: Some((name, act)), ..self } }
}

#[cfg(test)]
#[test]
fn keys_follow_the_machine() {
    assert!(!Cmd::new("", "", Rc::new(|_, _| {})).takes("") && Cmd::new("", "F2 Ctrl+D", Rc::new(|_, _| {})).takes("ctrl+d"));
    fn press(s: &'static str) -> String { combo(&Keystroke::parse(s).unwrap()) }
    let (main, tab) = if MAC { ("cmd-shift-t", "⌃") } else { ("ctrl-shift-t", "Ctrl") };
    assert_eq!((press(main).as_str(), press("ctrl-tab").as_str()), ("Ctrl+Shift+t", "Ctrl+tab"));
    assert_eq!(caps("Ctrl+Tab Ctrl+W"), [tab, "Tab"]);
    if MAC { assert_eq!((press("ctrl-c").as_str(), caps("Ctrl+C"), keys("지우개 (Ctrl+E)").as_str()), ("^+c", vec!["⌘", "C"], "지우개 (⌘E)")) }
}
