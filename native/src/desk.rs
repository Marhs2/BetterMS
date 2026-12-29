//! 창이 하는 일: 명령 목록과 그것을 띄우는 메뉴·검색·단축키 창, 바뀐 파일 다시 읽기, 같은 폴더의 파일.

use crate::view::show::{Aside, End, Show};
use crate::Play;
use crate::cmd::{act, combo, Act, Cmd, Note, MAC};
use crate::folder::{self, Folder, Pick};
use crate::grid::{theme, Theme};
use crate::home::NEW;
use crate::over::{Done, Entry, Held, Kind, Menu, Panel};
use crate::prefs::{self, Prefs};
use crate::view::{button, name_of, View};
use crate::{os, recent, update, Shell};
use gpui::{anchored, deferred, div, prelude::*, px, rgba, Animation, AnimationExt, Context, Div, Entity, KeyDownEvent, Pixels, Point, Window};
use std::rc::Rc;
use std::time::Duration;

/// 문서 위에 뜬 것. 한 번에 하나만 뜬다.
pub enum Veil { None, Menu(Held<Menu>), Panel(Held<Panel>) }

/// 앞의 두 번을 견주어 저장이 끝났는지 본다.
#[derive(Default)]
pub struct Watch { next: Option<(u64, u64)>, bad: Option<((u64, u64), u8)> }

type Stamp = Option<(u64, u64)>;
/// 다시 읽을 때인지. 저장이 끝나 두 번 잇달아 같을 때만 읽고, 못 읽은 것은 다섯 번까지만 다시 해 본다.
fn changed(w: &mut Watch, was: Stamp, now: Stamp) -> bool {
    let Some(n) = now.filter(|n| Some(*n) != was) else { w.next = None; return false };
    if w.next != Some(n) { w.next = Some(n); return false }
    let tries = w.bad.filter(|b| b.0 == n).map_or(0, |b| b.1);
    if tries < 5 { w.bad = Some((n, tries + 1)) }
    tries < 5
}

pub fn size(n: u64) -> String { let k = n as f64 / 1024.0; if n < 1024 { format!("{n}바이트") } else if k < 1024.0 { format!("{k:.0}KB") } else { format!("{:.1}MB", k / 1024.0) } }

impl Shell {
    pub fn theme(&self, cx: &gpui::App) -> Theme { theme(self.at.map_or("", |i| self.tabs[i].read(cx).kind), self.dark) }
    pub fn now(&self) -> Option<&Entity<View>> { self.tabs.get(self.at?) }

    /// 지금 쓸 수 있는 모든 명령
    pub fn commands(&self, cx: &Context<Self>) -> Vec<Cmd> {
        let (me, n, on) = (cx.entity(), self.tabs.len(), self.at.is_some());
        let new = self.now().is_some_and(|v| v.read(cx).fresh());
        let turn = |d: usize| act(&me, move |s: &mut Shell, w, cx| { let n = s.tabs.len(); if n > 0 { let i = match s.at { Some(i) => i + d.min(n + 1), None => if d == 1 { 0 } else { n - 1 } }; s.show(Some(if d == 1 { i % n } else { (i + n - 1) % n }), w, cx) } });
        let mut l = vec![
            Cmd::new("파일 열기", "Ctrl+O", act(&me, |s, w, cx| s.pick(w, cx))).of("파일"),
            Cmd::new("같은 폴더의 파일", "Ctrl+Shift+E", act(&me, |s, w, cx| s.folder(w, cx))).of("파일").off(!on || new).on(self.side.is_some()),
            Cmd::new("같은 폴더의 다음 파일", "Alt+PageDown", act(&me, |s, w, cx| s.neighbor(1, w, cx))).of("파일").off(!on || new),
            Cmd::new("같은 폴더의 이전 파일", "Alt+PageUp", act(&me, |s, w, cx| s.neighbor(-1, w, cx))).of("파일").off(!on || new),
            Cmd::new("다시 불러오기", "Ctrl+R", act(&me, |s, w, cx| if let Some(v) = s.now().cloned() { s.reload(&v, w, cx) })).of("파일").off(!on),
            Cmd::new("문서 정보", "Ctrl+I", act(&me, |s, w, cx| if let Some(i) = s.at { s.info(i, w, cx) })).of("파일").off(!on),
            Cmd::new("탭 닫기", "Ctrl+W Ctrl+F4", act(&me, |s, w, cx| if let Some(i) = s.at { s.close(i, w, cx) })).of("탭").off(!on),
            Cmd::new("닫은 탭 다시 열기", "Ctrl+Shift+T", act(&me, |s, w, cx| s.reopen(w, cx))).of("탭").off(self.closed.is_empty()),
            Cmd::new("새 탭", "Ctrl+T", act(&me, |s, w, cx| s.show(None, w, cx))).of("탭"),
            Cmd::new("다음 탭", "Ctrl+Tab", turn(1)).of("탭").off(n == 0),
            Cmd::new("이전 탭", "Ctrl+Shift+Tab", turn(usize::MAX)).of("탭").off(n == 0),
            Cmd::new("전체 화면", if MAC { "^+Ctrl+F F11" } else { "F11" }, Rc::new(|w, _| w.toggle_fullscreen())).of("보기"),
            Cmd::new("어두운 화면", "", act(&me, |s, _, cx| { let d = !s.dark; prefs::change(cx, |p| p.dark = Some(d)) })).of("보기").on(self.dark),
        ];
        // 새 문서 단축키는 보고 있는 것과 같은 종류를 만든다.
        let same = self.now().map(|v| v.read(cx)).and_then(|v| NEW.iter().find(|n| v.path.to_lowercase().ends_with(&format!(".{}", n.0))).or(NEW.iter().find(|n| n.1 == v.kind))).map_or("docx", |n| n.0);
        l.splice(1..1, NEW.map(|(ext, k, name)| Cmd { kind: k, ..Cmd::new(format!("새 {name} 문서"), if ext == same { "Ctrl+N" } else { "" }, act(&me, move |s: &mut Shell, w, cx| s.make(ext, w, cx))) }.of("파일")));
        l.extend(self.pair_commands(cx));
        if let Some(v) = self.now() {
            l.extend(v.read(cx).commands(v, cx));
            if v.read(cx).is_book() { l.push(Cmd::new("칸으로 이동", "Ctrl+G", act(&me, |s, w, cx| s.ask_page(w, cx))).of("이동")) }
            if let Some((_, unit)) = v.read(cx).jumps() { l.push(Cmd::new(format!("{unit}{} 이동", if unit == "슬라이드" { "로" } else if unit == "줄" { "로" } else { "으로" }), "Ctrl+G", act(&me, |s, w, cx| s.ask_page(w, cx))).of("이동")) }
        }
        l.push(Cmd::new("검색", "Ctrl+K", act(&me, |s, w, cx| s.palette(w, cx))).of("도움"));
        l.push(Cmd::new("단축키 보기", "F1", act(&me, |s, w, cx| s.help(w, cx))).of("도움"));
        l.push(match cx.try_global::<update::New>() {
            Some(n) if n.file.is_some() => Cmd::new(format!("{}로 바꾸고 다시 시작", n.name), "", act(&me, |s, w, cx| s.renew(w, cx))),
            _ => Cmd::new("새 버전 찾기", "", act(&me, |s, _, cx| s.seek_new(true, cx))),
        }.of("도움"));
        l.push(Cmd::new("설정", "Ctrl+,", act(&me, |s, w, cx| s.settings(w, cx))).of("도움"));
        // 칸이 직접 받는 키는 다른 기능에 적지 않는다.
        let own: Vec<_> = l.iter().filter(|c| c.own && !c.off).map(|c| c.key).collect();
        for c in l.iter_mut().filter(|c| !c.own && own.contains(&c.key)) { c.key = "" }
        // 같은 묶음끼리 모은다.
        let order = ["파일", "탭", "보기", "이동", "이 문서", "고치기", "서식", "시트", "발표", "도움"];
        l.sort_by_key(|c| order.iter().position(|g| *g == c.group));
        l
    }

    /// 문서보다 먼저 받는 키
    pub fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.veil, Veil::None) || self.play.is_some() { return }
        let k = combo(&e.keystroke);
        let fun = |k: &str| k.len() > 1 && k.starts_with('f') && k[1..].parse::<u8>().is_ok();
        if !k.starts_with("Ctrl+") && !k.starts_with("^+") && !k.starts_with("Alt+") && !fun(k.trim_start_matches("Shift+")) { return }
        let (n, digit) = (self.tabs.len(), k.strip_prefix("Ctrl+").and_then(|d| d.parse::<usize>().ok()).filter(|d| (1..10).contains(d)));
        if let Some(d) = digit {
            let i = if d == 9 { n.wrapping_sub(1) } else { d - 1 };
            if i < n { self.show(Some(i), window, cx) }
        } else {
            let Some(c) = self.commands(cx).into_iter().find(|c| !c.own && c.takes(&k)) else { return };
            if let Some(run) = c.run.filter(|_| !c.off) { window.defer(cx, move |w, cx| run(w, cx)) }
        }
        cx.stop_propagation();
    }

    // ── 메뉴와 가운데 창 ──

    pub fn menu(&mut self, items: Vec<Cmd>, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (t, back) = (self.theme(cx), self.back(window, cx));
        let m = cx.new(|cx| Menu::new(items, pos, t, cx));
        cx.subscribe_in(&m, window, |s, _, _: &Done, w, cx| s.drop_veil(w, cx)).detach();
        m.read(cx).focus.clone().focus(window, cx);
        self.veil = Veil::Menu(Held { what: m, back });
        cx.notify();
    }
    pub fn panel(&mut self, kind: Kind, title: &str, hint: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<Panel> {
        let (t, back) = (self.theme(cx), self.back(window, cx));
        let p = cx.new(|cx| Panel::new(kind, title, hint, t, window, cx));
        cx.subscribe_in(&p, window, |s, _, _: &Done, w, cx| s.drop_veil(w, cx)).detach();
        self.veil = Veil::Panel(Held { what: p.clone(), back });
        cx.notify();
        p
    }
    /// 뜬 것을 닫으면 초점이 돌아갈 곳. 다른 것 위에 또 뜨면 맨 처음 것을 이어받는다.
    fn back(&self, window: &Window, cx: &gpui::App) -> Option<gpui::FocusHandle> { match &self.veil { Veil::None => window.focused(cx), Veil::Menu(h) => h.back.clone(), Veil::Panel(h) => h.back.clone() } }
    pub fn drop_veil(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.back(window, cx);
        self.veil = Veil::None;
        if let Some(b) = back { b.focus(window, cx) }
        cx.notify();
    }

    /// 더하기 단추의 메뉴
    pub fn add_menu(&mut self, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut l: Vec<Cmd> = self.commands(cx).into_iter().filter(|c| c.group == "파일").take(1 + NEW.len()).collect();
        l.insert(1, Cmd::line());
        self.menu(l, pos, window, cx);
    }

    pub fn doc_menu(&mut self, mut items: Vec<Cmd>, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        items.push(Cmd::line());
        items.extend(self.commands(cx).into_iter().filter(|c| (["Ctrl+F", "Ctrl+P"].contains(&c.key) || c.name == "문서 정보") && !c.off));
        self.menu(items, pos, window, cx);
    }

    pub fn tab_menu(&mut self, i: usize, pos: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (me, v, n) = (cx.entity(), self.tabs[i].clone(), self.tabs.len());
        let (a, b, c, d, e, f) = (v.clone(), v.clone(), v.clone(), v.clone(), v.clone(), v.clone());
        // 메뉴가 떠 있는 동안 탭의 차례가 바뀔 수 있다.
        let find = |s: &Shell, v: &Entity<View>| s.tabs.iter().position(|x| x == v);
        let ([p, q], new) = ([(); 2].map(|_| v.read(cx).path.clone()), v.read(cx).fresh());
        let items = vec![
            Cmd::new("닫기", "Ctrl+W", act(&me, move |s, w, cx| if let Some(i) = find(s, &a) { s.close(i, w, cx) })),
            Cmd::new("다른 탭 모두 닫기", "", act(&me, move |s, w, cx| { let l = s.tabs.iter().filter(|x| **x != b).cloned().collect(); s.close_all(l, w, cx) })).off(n < 2),
            Cmd::new("오른쪽 탭 닫기", "", act(&me, move |s, w, cx| if let Some(i) = find(s, &c) { s.close_all(s.tabs[i + 1..].to_vec(), w, cx) })).off(i + 1 == n),
            Cmd::line(),
            Cmd::new("옆에 나란히 보기", "", act(&me, move |s, w, cx| s.put(e.clone(), w, cx))).off(n < 2),
            Cmd::new("다시 불러오기", "Ctrl+R", act(&me, move |s, w, cx| s.reload(&f, w, cx))),
            Cmd::line(),
            Cmd::new("폴더에서 보기", "", Rc::new(move |_, cx| os::reveal(&p, cx))).off(new),
            Cmd::new("다른 앱으로 열기", "", Rc::new(move |_, cx| os::launch(&q, cx))).off(new),
            self.copy_path(&v.read(cx).path, cx).off(new),
            Cmd::new("문서 정보", "Ctrl+I", act(&me, move |s, w, cx| if let Some(i) = find(s, &d) { s.info(i, w, cx) })),
        ];
        self.menu(items, pos, window, cx);
    }
    fn copy_path(&self, path: &str, cx: &Context<Self>) -> Cmd {
        let path = path.to_string();
        Cmd::new("경로 복사", "", act(&cx.entity(), move |s, _, cx| { cx.write_to_clipboard(gpui::ClipboardItem::new_string(path.clone())); s.say(Note::new("copy", "경로를 복사했습니다"), cx) }))
    }

    pub fn palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity();
        let go = |path: String, name: &str, kind: &'static str, group: &'static str, plus: i32, more: bool| {
            let sub = std::path::Path::new(&path).parent().map_or(String::new(), |p| p.to_string_lossy().into_owned());
            Entry { cmd: Cmd { kind, ..Cmd::new(name.to_string(), "", act(&me, move |s: &mut Shell, w, cx| s.open(vec![path.clone()], w, cx))).of(group) }, sub, plus, more }
        };
        let open: Vec<String> = self.tabs.iter().map(|v| v.read(cx).path.clone()).collect();
        let ran = cx.global::<Prefs>().ran.clone();
        let mut all: Vec<Entry> = vec![];
        // 처음에는 다른 탭, 최근 문서, 자주 쓰는 기능만 보이고 나머지는 찾을 때 나온다.
        for (i, v) in self.tabs.iter().enumerate() { if Some(i) != self.at { let v = v.read(cx); all.push(go(v.path.clone(), &v.name, v.kind, "열린 문서", 8, false)) } }
        for (i, d) in self.home.read(cx).docs().iter().filter(|d| !open.contains(&d.path)).enumerate() { let (name, kind) = name_of(&d.path); all.push(go(d.path.clone(), &name, kind, "최근 문서", 4, i > 5)) }
        let mut cmds: Vec<Cmd> = self.commands(cx).into_iter().filter(|c| !c.off && c.key != "Ctrl+K").collect();
        let rank = |c: &Cmd| ran.iter().position(|r| *r == *c.name).unwrap_or(99);
        cmds.sort_by_key(rank);
        for (i, c) in cmds.into_iter().enumerate() { let sub = c.group.to_string(); all.push(Entry { plus: if rank(&c) < 99 { 5 } else { 0 }, cmd: c.of("기능"), sub, more: i > 7 }) }
        let jump = self.now().cloned().and_then(|v| { let (n, unit) = v.read(cx).jumps()?; Some((n, unit, Rc::new(move |t: String, _: &mut Window, cx: &mut gpui::App| if let Ok(n) = t.parse::<usize>() { v.update(cx, |v, cx| v.jump(n.saturating_sub(1), cx)) }) as crate::over::Told)) });
        let p = self.panel(Kind::Find(all, jump), "검색", "문서와 기능 찾기", window, cx);
        // 같은 폴더의 파일은 뒤에서 읽어 덧붙인다.
        let Some(path) = self.now().map(|v| v.read(cx).path.clone()) else { return };
        let work = cx.background_spawn(async move { folder::read(&path, false) });
        cx.spawn(async move |me, cx| {
            let Ok(l) = work.await else { return };
            let _ = me.update(cx, |s, cx| {
                let me = cx.entity();
                let known: Vec<String> = s.tabs.iter().map(|v| v.read(cx).path.clone()).chain(s.home.read(cx).docs().iter().map(|d| d.path.clone())).collect();
                let more = l.into_iter().filter(|f| !known.contains(&f.path)).map(|f| { let path = f.path.clone(); Entry { cmd: Cmd { kind: folder::kind(&f.kind), ..Cmd::new(f.name, "", act(&me, move |s: &mut Shell, w, cx| s.open(vec![path.clone()], w, cx))).of("같은 폴더") }, sub: String::new(), plus: 2, more: true } }).collect();
                p.update(cx, |p, cx| p.add(more, cx));
            });
        }).detach();
    }

    pub fn ask_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = self.now().filter(|v| v.read(cx).is_book()).cloned() {
            let go = move |t: String, w: &mut Window, cx: &mut gpui::App| v.update(cx, |v, cx| v.go_text(&t, w, cx));
            self.panel(Kind::Ask(Rc::new(go)), "칸으로 이동", "B12 또는 시트이름!C3", window, cx);
            return;
        }
        let Some((v, (n, unit))) = self.now().and_then(|v| Some((v.clone(), v.read(cx).jumps()?))) else { return };
        let go = move |t: String, _: &mut Window, cx: &mut gpui::App| { let d: String = t.chars().filter(|c| c.is_ascii_digit()).collect(); if let Ok(i) = d.parse::<usize>() { v.update(cx, |v, cx| v.jump(i.saturating_sub(1), cx)) } };
        self.panel(Kind::Ask(Rc::new(go)), match unit { "쪽" => "쪽으로 이동", "줄" => "줄로 이동", _ => "슬라이드로 이동" }, &format!("1~{n}"), window, cx);
    }

    pub fn help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut l: Vec<Entry> = self.commands(cx).into_iter().filter(|c| !c.key.is_empty()).map(|c| Entry { cmd: c, sub: String::new(), plus: 0, more: false }).collect();
        // 목록에는 없지만 알려 줄 만한 것
        for (g, name, key) in [("탭", "1~8번째 탭, 마지막 탭", "Ctrl+1~9"), ("보기", "확대와 축소", "Ctrl+휠"), ("시트", "글이 있는 칸의 끝으로", "Ctrl+화살표"), ("시트", "범위 넓혀 고르기", "Shift+화살표"), ("시트", "모두 고르기", "Ctrl+A"), ("시트", "복사", "Ctrl+C"), ("고치기", "고른 칸에 적기", "글자"), ("고치기", "칸 안에서 줄 바꾸기", "Alt+Enter"), ("고치기", "적던 것 버리기", "Escape"), ("시트", "행을 목록으로 보기", "Space"), ("시트", "열 전체, 행 전체 고르기", "Ctrl+Space Shift+Space"), ("이 문서", "그림: 창에 맞춤과 실제 크기", "두 번 누르기"), ("이 문서", "그림: 폴더의 앞뒤 그림", "←/→"), ("이 문서", "그림: 확대와 축소", "휠"), ("발표", "발표하는 중: 쓸 수 있는 키 모두 보기", "F1")] {
            l.push(Entry { cmd: Cmd { key, ..Cmd::head(name) }.of(g), sub: String::new(), plus: 0, more: false });
        }
        let order = ["파일", "탭", "보기", "이동", "이 문서", "고치기", "서식", "시트", "발표", "도움"];
        l.sort_by_key(|e| order.iter().position(|g| *g == e.cmd.group));
        self.panel(Kind::Keys(l), "단축키", "기능이나 키로 찾기", window, cx);
    }

    pub fn settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.panel(Kind::Settings, "설정", "", window, cx);
        let forget = act(&cx.entity(), |s: &mut Shell, _, cx| { s.closed.clear(); prefs::change(cx, |p| p.finds.clear()); s.home.update(cx, |h, cx| h.forget(cx)) });
        p.update(cx, |p, _| p.forget = Some(forget));
    }

    pub fn info(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.tabs[i].read(cx);
        let ext = std::path::Path::new(&v.path).extension().map(|e| format!(" (.{})", e.to_string_lossy().to_lowercase())).unwrap_or_default();
        let kind = match (v.kind, ext.as_str()) { ("xlsx", " (.csv)" | " (.tsv)") => "표 데이터", ("docx", _) => "Word 문서", ("xlsx", _) => "Excel 통합 문서", ("pptx", _) => "PowerPoint 프레젠테이션", ("hwp", _) => "한글 문서", ("pdf", _) => "PDF 문서", ("image", _) => "이미지", _ => "텍스트" };
        let mut file = vec![("형식".to_string(), format!("{kind}{ext}"))];
        if let Some((t, n)) = v.about.stamp {
            file.push(("크기".into(), size(n)));
            if let Ok(t) = jiff::Timestamp::from_millisecond(t as i64) { file.push(("저장한 때".into(), human(t))) }
        }
        file.push(("위치".into(), if v.fresh() { "아직 저장하지 않음".into() } else { std::path::Path::new(&v.path).parent().map_or(String::new(), |p| p.to_string_lossy().into_owned()) }));
        // 문서에 적힌 시각(2026-12-24T03:00:00Z)은 이 컴퓨터의 시각으로 바꿔 보인다.
        let said = v.about.info.iter().map(|(k, v)| (k.clone(), v.parse::<jiff::Timestamp>().map_or(v.clone(), human))).collect();
        let (name, path, a, b) = (v.name.clone(), v.path.clone(), v.path.clone(), v.path.clone());
        let inside = v.facts();
        let acts = if v.fresh() { vec![] } else { vec![self.copy_path(&path, cx), Cmd::new("폴더에서 보기", "", Rc::new(move |_, cx| os::reveal(&a, cx))), Cmd::new("다른 앱으로 열기", "", Rc::new(move |_, cx| os::launch(&b, cx)))] };
        self.panel(Kind::Info(vec![("파일", file), ("내용", inside), ("문서에 적힌 정보", said)], acts), &name, "", window, cx);
    }

    // ── 알림 ──

    pub fn say(&mut self, note: Note, cx: &mut Context<Self>) {
        let ms = if note.key == "update" && note.act.is_some() { 30000 } else if note.act.is_some() { 5000 } else { 2600 };
        self.turn += 1;
        let job = cx.spawn(async move |me, cx| { cx.background_executor().timer(Duration::from_millis(ms)).await; let _ = me.update(cx, |s, cx| { s.note = None; cx.notify() }); });
        self.note = Some((note, job));
        cx.notify();
    }

    /// 새 버전을 찾아 받아 두고 알린다. 묻지 않은 것(`asked`가 거짓)은 켤 때와 몇 시간마다 하고, 틀려도 말하지 않는다.
    pub fn seek_new(&mut self, asked: bool, cx: &mut Context<Self>) {
        let (p, t) = (cx.global::<Prefs>(), recent::now().timestamp().as_second());
        // 잇달아 껐다 켜도 GitHub의 한도를 넘지 않게 10분은 쉰다. 시계를 뒤로 돌렸으면 다시 찾는다.
        if !asked && (!p.update || (0..600).contains(&(t - p.sought))) { return }
        prefs::change(cx, |p| p.sought = t);
        if asked { self.say(Note::new("update", "새 버전을 찾고 있습니다"), cx) }
        let job = cx.background_spawn(async { update::look() });
        cx.spawn(async move |me, cx| { let l = job.await; let _ = me.update(cx, |s, cx| s.found(l, asked, cx)); }).detach();
    }
    fn found(&mut self, l: Result<Option<update::New>, String>, asked: bool, cx: &mut Context<Self>) {
        let note = |t: String| Note::new("update", t);
        match l {
            // 이미 알린 것을 되풀이하지 않는다.
            Ok(Some(n)) if !asked && cx.try_global::<update::New>().is_some_and(|o| (&o.name, &o.file) == (&n.name, &n.file)) => {}
            Ok(Some(n)) => {
                let (page, own) = (n.page(), if cx.global::<Prefs>().update { ". 앱을 끄면 바뀝니다" } else { "" });
                self.say(if n.file.is_some() { note(format!("새 버전 {}을 받아 두었습니다{own}", n.name)).act("다시 시작해서 바꾸기", act(&cx.entity(), |s, w, cx| s.renew(w, cx))) }
                    else { note(format!("새 버전 {}이 나왔습니다", n.name)).act("받는 곳 열기", Rc::new(move |_, cx| { os::browse(&page, cx); })) }, cx);
                cx.set_global(n);
            }
            Ok(None) if asked => self.say(note(format!("지금 버전({})이 가장 새것입니다", update::NOW)), cx),
            Err(e) if asked => self.say(note(format!("새 버전을 확인하지 못했습니다. {e}")), cx),
            _ => {}
        }
    }
    /// 저장하지 않은 것을 묻고 나서 새 버전으로 바꾸고, 보던 문서를 연 채로 다시 켠다.
    pub fn renew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(new) = cx.try_global::<update::New>().cloned() else { return };
        let l: Vec<_> = self.tabs.iter().filter(|v| v.read(cx).unsaved(cx)).cloned().collect();
        if !l.is_empty() { self.stop(window, cx); return self.sure(l, act(&cx.entity(), |s: &mut Shell, w, cx| s.renew(w, cx)), window, cx) }
        self.say(Note::new("update", "새 버전으로 바꾸고 있습니다"), cx);
        let job = cx.background_spawn(async move { update::apply(&new, true) });
        cx.spawn_in(window, async move |me, cx| {
            let done = job.await;
            let _ = me.update_in(cx, |s, w, cx| match done {
                Ok(()) => { s.leave(w, cx); cx.remove_global::<update::New>(); prefs::change(cx, |p| p.back = true); if cfg!(windows) { cx.quit() } else { cx.restart() } }
                Err(e) => { let page = cx.try_global::<update::New>().map_or(String::new(), |n| n.page()); s.say(Note::new("update", format!("새 버전으로 바꾸지 못했습니다. {e}")).act("받는 곳 열기", Rc::new(move |_, cx| { os::browse(&page, cx); })), cx) }
            });
        }).detach();
    }

    fn toast(&self, t: Theme, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (n, _) = self.note.as_ref()?;
        let ink = if self.dark { [0x15181dff, 0xeceff4ff] } else { [0xffffffff, 0x232a35ff] };
        let act = n.act.clone().map(|(name, run)| button(Theme { ink: ink[0], ..t }, "act", name).h(px(26.0)).bg(rgba(ink[0] & !0xff | 0x24)).text_color(rgba(ink[0])).font_weight(gpui::FontWeight::SEMIBOLD).on_click(cx.listener(move |s, _, w, cx| { s.note = None; let run = run.clone(); w.defer(cx, move |w, cx| run(w, cx)); cx.notify() })));
        Some(div().absolute().left_0().right_0().bottom(px(58.0)).flex().justify_center().child(div().id("toast").occlude().flex().items_center().gap(px(10.0)).max_w(px(620.0)).min_h(px(38.0)).px(px(16.0)).py(px(5.0)).rounded(px(11.0)).bg(rgba(ink[1])).text_color(rgba(ink[0])).text_size(px(13.5)).shadow_lg().role(gpui::Role::Status).child(n.text.clone()).children(act))
            .with_animation(("toast", self.turn), Animation::new(Duration::from_millis(220)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).bottom(px(58.0 - 12.0 * (1.0 - k)))))
    }

    /// 문서 위에 얹는 것들
    pub fn above(&self, t: Theme, cx: &mut Context<Self>) -> Div {
        let veil = match &self.veil {
            Veil::None => None,
            Veil::Menu(m) => { let pos = m.what.read(cx).pos; Some(deferred(anchored().position(pos).snap_to_window_with_margin(px(8.0)).child(m.what.clone())).with_priority(2).into_any_element()) }
            Veil::Panel(p) => Some(deferred(div().absolute().inset_0().child(p.what.clone())).with_priority(1).into_any_element()),
        };
        div().absolute().inset_0().children(self.toast(t, cx)).children(veil)
    }

    // ── 발표 ──

    /// 화면이 둘이면 이 창은 발표자 보기가 되고, 청중에게는 다른 화면에 새 창을 띄운다.
    pub fn play(&mut self, v: &Entity<View>, at: usize, aside: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = v.read(cx).deck().cloned() else { return };
        let name = v.read(cx).name.clone();
        if self.play.is_some() { return }
        self.veil = Veil::None;
        v.read(cx).rest(window);
        v.update(cx, |v, cx| v.hush(cx));
        let here = window.display(cx).map(|d| d.id());
        let wall = cx.displays().into_iter().find(|d| here.is_some_and(|h| h != d.id()));
        let aside = aside || wall.is_some();
        let show = cx.new(|cx| Show::new(doc, at, wall.is_some(), cx));
        cx.subscribe_in(&show, window, |s, _, _: &End, w, cx| s.stop(w, cx)).detach();
        let mut play = Play { of: v.clone(), show: show.clone(), aside: None, full: false };
        if aside {
            let a = cx.new(|cx| Aside::new(show.clone(), window, cx));
            a.read(cx).focus.clone().focus(window, cx);
            play.aside = Some(a);
            let bounds = wall.as_ref().map_or_else(|| gpui::Bounds::centered(None, gpui::size(px(1120.0), px(660.0)), cx), |d| d.bounds());
            let options = gpui::WindowOptions {
                window_bounds: Some(if wall.is_some() { gpui::WindowBounds::Fullscreen(bounds) } else { gpui::WindowBounds::Windowed(bounds) }),
                display_id: wall.map(|d| d.id()), focus: false,
                titlebar: Some(gpui::TitlebarOptions { title: Some(format!("{name} - 발표 화면").into()), ..Default::default() }),
                ..Default::default()
            };
            let root = show.clone();
            let open = cx.open_window(options, move |window, cx| {
                let end = root.downgrade();
                // 창을 닫는 것은 발표를 끝내는 것이다.
                window.on_window_should_close(cx, move |_, cx| { let _ = end.update(cx, |_, cx| cx.emit(End)); false });
                root
            });
            cx.spawn_in(window, async move |me, cx| {
                let got = open.await;
                let _ = me.update_in(cx, |s, w, cx| match got {
                    // 창이 뜨기 전에 끝냈으면 바로 닫는다.
                    Ok(h) => if s.play.as_ref().is_some_and(|p| p.show == show) { show.update(cx, |s, _| s.window = Some(h.into())); w.activate_window() } else { let _ = h.update(cx, |_, w, _| w.remove_window()); },
                    Err(_) => { s.stop(w, cx); s.say(Note::new("show", "발표 화면을 띄우지 못했습니다"), cx) }
                });
            }).detach();
        } else {
            show.read(cx).focus.clone().focus(window, cx);
            play.full = !window.is_fullscreen();
            if play.full { window.toggle_fullscreen() }
        }
        self.play = Some(play);
        cx.notify();
    }

    /// 발표를 끝내고 보던 슬라이드로 돌아온다.
    pub fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.play.take() else { return };
        let (at, other) = { let s = p.show.read(cx); (s.at, s.window) };
        match other { Some(h) => { let _ = h.update(cx, |_, w, _| w.remove_window()); } None => p.show.read(cx).rest(window) }
        if p.full && window.is_fullscreen() { window.toggle_fullscreen() }
        p.of.update(cx, |v, cx| v.jump(at, cx));
        if let Some(v) = self.now() { v.read(cx).focus.clone().focus(window, cx) }
        cx.notify();
    }

    /// 발표하는 문서를 다시 읽었으면 새것으로 바꾼다.
    pub fn replay(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.play else { return };
        let Some(d) = p.of.read(cx).deck().cloned() else { return };
        let show = p.show.clone();
        match show.read(cx).window { Some(h) => { let _ = h.update(cx, |_, w, cx| show.update(cx, |s, cx| s.swap(d, w, cx))); } None => show.update(cx, |s, cx| s.swap(d, window, cx)) }
    }

    // ── 바뀐 파일 ──

    pub fn watch(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |me, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let Ok(paths) = me.read_with(cx, |s, cx| s.tabs.iter().map(|v| v.read(cx)).filter(|v| v.ready() && !v.fresh()).map(|v| v.path.clone()).collect::<std::collections::BTreeSet<_>>()) else { return };
            if paths.is_empty() { continue }
            let paths: Vec<_> = paths.into_iter().collect();
            let ask = paths.clone();
            let now: Vec<Stamp> = cx.background_spawn(async move { crate::sheet::ask("/api/stat", serde_json::json!({ "paths": ask })).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }).await;
            let _ = me.update_in(cx, |s, w, cx| for (p, n) in paths.iter().zip(now) { s.check(p, n, w, cx) });
        }).detach();
    }

    fn check(&mut self, path: &str, now: Stamp, window: &mut Window, cx: &mut Context<Self>) {
        // 나란히 보려고 같은 문서를 두 번 열었을 수 있다.
        let all: Vec<_> = self.tabs.iter().filter(|v| v.read(cx).path == path).cloned().collect();
        let Some(v) = all.first().cloned() else { return };
        for v in &all { if v.read(cx).lost == now.is_none() { continue } v.update(cx, |v, cx| { v.lost = now.is_none(); cx.notify() }); cx.notify() }
        // 띄워 둔 메뉴는 지금 화면에 대고 일하므로 다 쓴 다음에 읽는다.
        if !matches!(self.veil, Veil::None) { return }
        let was = v.read(cx).about.stamp;
        if !changed(self.watch.entry(path.into()).or_default(), was, now) { return }
        // 고치던 것이 있으면 새로 읽지 않는다. 저장할 때 어떻게 할지 묻는다.
        if all.iter().any(|v| v.read(cx).unsaved(cx)) {
            if v.read(cx).edit_clash() != now { v.update(cx, |v, _| v.set_clash(now)); let name = v.read(cx).name.clone(); self.say(Note::new("reload", format!("{name}: 고치는 동안 다른 프로그램이 파일을 바꿨습니다")), cx) }
            return;
        }
        if cx.global::<Prefs>().reload { for v in all { v.update(cx, |v, cx| if v.grow(window, cx) { v.about.stamp = now } else { v.told = true; v.open(window, cx) }) } } else {
            let name = v.read(cx).name.clone();
            for v in &all { v.update(cx, |v, _| v.about.stamp = now) }
            let again = std::rc::Rc::new(move |w: &mut Window, cx: &mut gpui::App| for v in &all { v.update(cx, |v, cx| v.open(w, cx)) });
            self.say(Note::new("reload", format!("{name}: 파일이 바뀌었습니다")).act("다시 불러오기", again), cx);
        }
    }

    // ── 저장하지 않은 것 ──

    /// 저장할지 묻고, 모두 저장했거나 버리기로 했으면 `go`를 한다. `go`는 두 번 불릴 수 있다.
    pub fn sure(&mut self, l: Vec<Entity<View>>, go: Act, window: &mut Window, cx: &mut Context<Self>) {
        let names = l.iter().map(|v| v.read(cx).name.clone()).collect::<Vec<_>>().join(", ");
        let (a, b, end) = (l.clone(), l, go.clone());
        let save: Act = Rc::new(move |w, cx| {
            let (all, go) = (a.clone(), go.clone());
            let then: Act = Rc::new(move |w, cx| if !all.iter().any(|v| v.read(cx).unsaved(cx)) { go(w, cx) });
            for v in &a { v.update(cx, |v, cx| v.save(Some(then.clone()), w, cx)) }
        });
        let drop: Act = Rc::new(move |w, cx| { for v in &b { v.update(cx, |v, cx| v.forsake(cx)) } end(w, cx) });
        self.panel(Kind::Sure(format!("{names}에 저장하지 않은 내용이 있습니다."), vec![Cmd::new("저장", "", save), Cmd::new("저장 안 함", "", drop)]), "바뀐 내용을 저장할까요?", "", window, cx);
    }
    pub fn close_all(&mut self, l: Vec<Entity<View>>, window: &mut Window, cx: &mut Context<Self>) {
        let (ask, free): (Vec<_>, Vec<_>) = l.into_iter().partition(|v| v.read(cx).unsaved(cx));
        for v in free { self.shut(&v, window, cx) }
        if ask.is_empty() { return }
        // 묻는 문서를 보인다.
        if !self.now().is_some_and(|v| ask.contains(v)) { let i = self.tabs.iter().position(|v| *v == ask[0]); self.show(i, window, cx) }
        let gone = ask.clone();
        self.sure(ask, act(&cx.entity(), move |s: &mut Shell, w, cx| for v in &gone { s.shut(v, w, cx) }), window, cx);
    }
    /// 창을 닫아도 되는지. 저장하지 않은 것이 있으면 묻고, 다 되면 닫는다.
    pub fn may_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let l: Vec<_> = self.tabs.iter().filter(|v| v.read(cx).unsaved(cx)).cloned().collect();
        if l.is_empty() { self.leave(window, cx); return true }
        self.stop(window, cx);
        self.sure(l, act(&cx.entity(), |s: &mut Shell, w, cx| { s.leave(w, cx); w.remove_window() }), window, cx);
        false
    }
    fn reload(&mut self, v: &Entity<View>, window: &mut Window, cx: &mut Context<Self>) {
        if !v.read(cx).unsaved(cx) { return v.update(cx, |v, cx| v.open(window, cx)) }
        let again = act(v, |v: &mut View, w, cx| { v.forsake(cx); v.open(w, cx) });
        self.panel(Kind::Sure(format!("{}에 저장하지 않은 내용이 있습니다. 다시 불러오면 사라집니다.", v.read(cx).name), vec![Cmd::new("버리고 다시 불러오기", "", again)]), "다시 불러올까요?", "", window, cx);
    }

    // ── 같은 폴더 ──

    pub fn folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.side.take().is_none() {
            let t = self.theme(cx);
            let f = cx.new(|cx| Folder::new(t, cx));
            cx.subscribe_in(&f, window, |s, _, e: &Pick, w, cx| if e.1 { s.open(vec![e.0.clone()], w, cx) } else { let had = w.focused(cx); s.peek(e.0.clone(), w, cx); if let Some(h) = had { h.focus(w, cx) } }).detach();
            self.side = Some(f);
            self.follow(cx);
        }
        let on = self.side.is_some();
        prefs::change(cx, |p| p.folder = on);
        cx.notify();
    }
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        let (Some(f), Some(v), t) = (&self.side, self.now(), self.theme(cx)) else { return };
        let p = v.read(cx).path.clone();
        f.update(cx, |f, cx| { f.theme = t; f.follow(&p, false, cx) });
    }

    /// 미리 보기 탭 하나를 돌려쓰며 연다. 이미 열린 문서면 그 탭으로 간다.
    pub fn peek(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.tabs.iter().position(|v| v.read(cx).peek);
        if self.tabs.iter().any(|v| v.read(cx).path == path) { return self.open(vec![path], window, cx) }
        let at = old.or(self.at).map_or(self.tabs.len(), |i| i + 1);
        let v = self.add(path, window, cx);
        v.update(cx, |v, _| v.peek = true);
        self.tabs.insert(at, v.clone());
        self.show(Some(at), window, cx);
        if let Some(i) = old { let n = self.closed.len(); self.close(i, window, cx); self.closed.truncate(n) }
        self.keep(cx);
    }

    /// 이 탭에 같은 폴더의 앞뒤 그림을 보인다. 못 여는 그림은 못 연다고 보인다.
    pub fn flip(&mut self, from: &Entity<View>, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        let (from, path) = (from.clone(), from.read(cx).path.clone());
        let p = path.clone();
        let work = cx.background_spawn(async move { folder::read(&p, false) });
        self.going = cx.spawn_in(window, async move |me, cx| {
            let l = work.await;
            let _ = me.update_in(cx, |s, w, cx| {
                let l: Vec<_> = match l { Ok(l) => l.into_iter().filter(|f| f.kind == "image").collect(), Err(e) => return s.say(Note::new("neighbor", e), cx) };
                let Some(to) = l.iter().position(|f| f.path == path).and_then(|i| l.get((i as i64 + by) as usize)) else { return s.say(Note::new("neighbor", if by > 0 { "폴더의 마지막 그림입니다" } else { "폴더의 첫 그림입니다" }), cx) };
                let Some(i) = s.tabs.iter().position(|v| *v == from) else { return };
                if s.tabs.iter().any(|v| v.read(cx).path == to.path) { return s.open(vec![to.path.clone()], w, cx) }
                let peek = from.read(cx).peek;
                from.read(cx).rest(w);
                let v = s.add(to.path.clone(), w, cx);
                v.update(cx, |v, _| v.peek = peek);
                s.tabs[i] = v;
                s.watch.remove(&path);
                s.keep(cx);
                if s.at == Some(i) { s.show(Some(i), w, cx) }
            });
        });
    }

    /// 같은 폴더의 앞뒤 파일로
    pub fn neighbor(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.now().map(|v| v.read(cx).path.clone()) else { return };
        let (p, date) = (path.clone(), cx.global::<Prefs>().by_date);
        let work = cx.background_spawn(async move { folder::read(&p, date) });
        // 키를 누르고 있으면 앞의 것이 끝나기 전에 또 온다. 새 일이 앞의 일을 바꾼다.
        self.going = cx.spawn_in(window, async move |me, cx| {
            let l = work.await;
            let _ = me.update_in(cx, |s, w, cx| match l {
                Err(e) => s.say(Note::new("neighbor", e), cx),
                Ok(l) => match l.iter().position(|f| f.path == path).and_then(|i| l.get((i as i64 + by) as usize)) {
                    Some(f) => s.peek(f.path.clone(), w, cx),
                    None => s.say(Note::new("neighbor", if by > 0 { "폴더의 마지막 파일입니다" } else { "폴더의 첫 파일입니다" }), cx),
                },
            });
        });
    }
}

/// 2026년 12월 24일 오후 3:05
fn human(t: jiff::Timestamp) -> String {
    let z = t.to_zoned(jiff::tz::TimeZone::system());
    format!("{}년 {}월 {}일 {} {}:{:02}", z.year(), z.month(), z.day(), if z.hour() < 12 { "오전" } else { "오후" }, (z.hour() + 11) % 12 + 1, z.minute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_again_only_when_saving_is_done() {
        let (mut w, a, b, c) = (Watch::default(), Some((1, 1)), Some((2, 5)), Some((3, 9)));
        assert_eq!([a, b, c, c, None].map(|n| changed(&mut w, a, n)), [false, false, false, true, false]);
        // 읽지 못해 도장이 그대로면 다섯 번까지만
        assert_eq!((0..9).filter(|_| changed(&mut w, a, c)).count(), 4);
    }

    /// 새 버전을 찾으면 알리고 할 일을 내놓는다. 찾지 못한 것은 물었을 때만 말한다.
    #[gpui::test]
    fn tells_about_a_new_version(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.set_global(Prefs::default()));
        let (s, cx) = cx.add_window_view(|w, cx| Shell::new(vec![], w, cx));
        let said = |s: &Shell| s.note.as_ref().map(|n| (n.0.text.clone(), n.0.act.is_some()));
        s.update_in(cx, |s, _, cx| {
            s.found(Err("x".into()), false, cx);
            s.found(Ok(None), false, cx);
            assert!(said(s).is_none());
            s.found(Ok(None), true, cx);
            assert_eq!(said(s).unwrap(), (format!("지금 버전({})이 가장 새것입니다", update::NOW), false));
            s.found(Ok(Some(update::New::some("9.9.9", None))), false, cx);
            assert_eq!(said(s).unwrap(), ("새 버전 9.9.9이 나왔습니다".into(), true));
            assert!(s.commands(cx).iter().any(|c| c.name == "새 버전 찾기"));
            // 파일이 없어진 채로 바꾸면 쓰던 것을 두고 알린다.
            s.found(Ok(Some(update::New::some("9.9.9", Some("/없음/a.dmg".into())))), false, cx);
            assert!(s.commands(cx).iter().any(|c| c.name == "9.9.9로 바꾸고 다시 시작"));
            assert_eq!(said(s).unwrap(), ("새 버전 9.9.9을 받아 두었습니다. 앱을 끄면 바뀝니다".into(), true));
            // 몇 시간 뒤에 다시 찾아도 같은 것은 또 알리지 않고, 물으면 알린다.
            s.note = None;
            s.found(Ok(Some(update::New::some("9.9.9", Some("/없음/a.dmg".into())))), false, cx);
            assert!(said(s).is_none());
            s.found(Ok(Some(update::New::some("9.9.9", Some("/없음/a.dmg".into())))), true, cx);
            assert!(said(s).is_some());
        });
        s.update_in(cx, |s, w, cx| s.renew(w, cx));
        cx.run_until_parked();
        s.update(cx, |s, cx| { assert!(said(s).unwrap().0.starts_with("새 버전으로 바꾸지 못했습니다") && !cx.global::<Prefs>().back) });
    }
}
