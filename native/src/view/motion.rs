//! 화면 전환과 애니메이션 고르기

use super::*;
use serde_json::json;

const TRANS: [(&str, &str, &str); 5] = [("전환 없음", "", ""), ("전환: 밝기 변화", "fade", "fade"), ("전환: 밀어내기", "push", "push"), ("전환: 닦아내기", "wipe", "wipe"), ("전환: 덮기", "cover", "over")];
const MOVES: [(&str, &str); 10] = [
    ("나타내기: 바로", "in-appear"), ("나타내기: 밝기 변화", "in-fade"), ("나타내기: 날아오기", "in-fly"), ("나타내기: 닦아내기", "in-wipe"),
    ("강조: 도드라지기", "em-pulse"), ("강조: 크게", "em-grow"),
    ("사라지기: 바로", "out-appear"), ("사라지기: 밝기 변화", "out-fade"), ("사라지기: 날아가기", "out-fly"), ("사라지기: 닦아내기", "out-wipe"),
];
const WHENS: [(&str, &str); 3] = [("클릭할 때 시작", "click"), ("앞 애니메이션과 함께 시작", "with"), ("앞 애니메이션이 끝나면 시작", "after")];

impl View {
    pub(super) fn trans_commands(&self, me: &Entity<View>, at: usize) -> Vec<Cmd> {
        let Some(d) = self.pages.as_ref().filter(|_| self.is_deck()) else { return vec![] };
        let now = d.talk.get(at).map_or("", |t| t.trans.as_str());
        let one = |name: String, way: &'static str, at: usize, all: bool| Cmd::new(name, "", act(me, move |s, _, cx| s.slides(json!({ "do": "trans", "at": at, "way": way, "all": all }), cx))).of("화면 전환");
        let mut l: Vec<Cmd> = TRANS.iter().map(|&(name, way, kind)| one(name.into(), way, at, false).on(now.split('-').next() == Some(kind))).collect();
        // 이 슬라이드의 것을 나머지에도 입힌다. 우리가 넣지 않는 전환은 옮길 줄 모른다.
        let same = TRANS.iter().find(|t| now.split('-').next() == Some(t.2));
        l.push(one("이 전환을 모든 슬라이드에".into(), same.map_or("", |t| t.1), at, true).off(same.is_none() || d.pages.len() < 2));
        l
    }
    /// 고른 도형에 걸린 애니메이션이 몇 번째 클릭에 움직이는지. 0은 저절로 시작하는 것이다.
    pub(super) fn turns_of(&self, d: &Doc, f: &crate::page::Frame) -> Vec<usize> {
        let Some(t) = d.talk.get(f.page).filter(|_| !f.who.is_empty()) else { return vec![] };
        t.steps.iter().enumerate().filter(|s| s.1.iter().any(|x| x.s == f.who && matches!(x.act.as_str(), "in" | "out" | "em" | "mv"))).map(|s| s.0 + !t.auto as usize).collect()
    }
    pub(super) fn move_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let picks = self.pages.as_ref().filter(|_| !self.writing()).map(|d| (d, self.picks(d)));
        let none = picks.as_ref().is_none_or(|p| p.1.is_empty());
        let still = picks.is_none_or(|(d, l)| l.iter().all(|f| self.turns_of(d, f).is_empty()));
        let mut l: Vec<Cmd> = MOVES.iter().map(|&(name, fx)| Cmd::new(name, "", act(me, move |s, w, cx| s.ask_when(fx, w, cx))).of("애니메이션").off(none)).collect();
        l.push(Cmd::new("애니메이션 없애기", "", act(me, |s, _, cx| s.when_laid(|s, cx| { s.shapes(json!({ "do": "still" }), cx); }, cx))).of("애니메이션").off(none || still));
        l
    }
    /// 효과를 골랐으면 언제 시작할지 묻는다.
    fn ask_when(&mut self, fx: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        let first = self.pages.as_ref().and_then(|d| d.talk.get(self.edit.picked.slide)).is_none_or(|t| t.steps.is_empty());
        let l = WHENS.iter().filter(|w| !first || w.1 != "after").map(|&(name, when)| Cmd::new(if first && when == "with" { "슬라이드가 나오면 바로 시작" } else { name }, "", act(&me, move |s, _, cx| s.when_laid(move |s, cx| s.animate(fx, when, cx), cx)))).collect();
        self.drop_list(window.mouse_position(), l, cx);
    }
    pub(super) fn animate(&mut self, fx: &str, when: &str, cx: &mut Context<Self>) { self.shapes(json!({ "do": "anim", "fx": fx, "when": when }), cx); }

    pub(super) fn motion_list(&self, me: &Entity<View>) -> Vec<Cmd> {
        let mut l = self.pages.as_ref().map_or(vec![], |d| self.trans_commands(me, self.here_slide(d)));
        l.push(Cmd::line());
        l.extend(self.move_commands(me));
        l
    }
}
