//! 지금 쓸 수 있는 기능 하나. 단축키, 오른쪽 클릭 메뉴, 검색 상자, 단축키 창이 모두 이것을 본다.

use gpui::{App, Context, Entity, Keystroke, SharedString, Window};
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
    /// 앞에 놓을 파일 그림
    pub kind: &'static str,
    /// 없으면 메뉴의 제목
    pub run: Option<Act>,
}

impl Cmd {
    pub fn new(name: impl Into<SharedString>, key: &'static str, run: Act) -> Cmd { Cmd { group: "", name: name.into(), key, on: None, off: false, kind: "", run: Some(run) } }
    pub fn line() -> Cmd { Cmd { run: None, ..Cmd::new("", "", Rc::new(|_, _| {})) } }
    pub fn head(name: &'static str) -> Cmd { Cmd { name: name.into(), ..Cmd::line() } }
    pub fn on(self, on: bool) -> Cmd { Cmd { on: Some(on), ..self } }
    pub fn off(self, off: bool) -> Cmd { Cmd { off, ..self } }
    pub fn of(self, group: &'static str) -> Cmd { Cmd { group, ..self } }
    pub fn takes(&self, combo: &str) -> bool { self.key.split(' ').any(|k| k.eq_ignore_ascii_case(combo)) }
}

/// 화면이 사라졌으면 아무 일도 하지 않는 일
pub fn act<T: 'static>(e: &Entity<T>, f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static) -> Act {
    let e = e.downgrade();
    Rc::new(move |w, cx| { let _ = e.update(cx, |s, cx| f(s, w, cx)); })
}

/// 누른 키: `Ctrl+Shift+t`
pub fn combo(k: &Keystroke) -> String {
    let m = k.modifiers;
    [(m.control, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")].iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + &k.key
}

/// 자판에 적힌 이름: `Alt+Left` → [Alt, ←]
pub fn caps(key: &str) -> Vec<&str> {
    let Some(k) = key.split(' ').next().filter(|k| !k.is_empty()) else { return vec![] };
    k.split('+').map(|k| match k { "Left" => "←", "Right" => "→", "Up" => "↑", "Down" => "↓", "PageUp" => "PgUp", "PageDown" => "PgDn", "Escape" => "Esc", "" => "+", k => k }).collect()
}

/// 잠깐 떴다 사라지는 말. 같은 `key`의 것은 새것으로 바뀐다.
pub struct Note { pub key: String, pub text: String, pub act: Option<(&'static str, Act)> }
impl Note {
    pub fn new(key: impl Into<String>, text: impl Into<String>) -> Note { Note { key: key.into(), text: text.into(), act: None } }
    pub fn act(self, name: &'static str, act: Act) -> Note { Note { act: Some((name, act)), ..self } }
}
