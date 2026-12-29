//! WebView2 없이 엑셀·CSV·Word·한글·PowerPoint·PDF·텍스트·Markdown·이미지를 보여 주는 시제품. 문서는 BetterMS 엔진이 읽고, 화면은 GPUI가 GPU로 그린다.
#![windows_subsystem = "windows"]

mod art;
mod clip;
mod cmd;
mod desk;
mod draft;
mod field;
mod find;
mod folder;
mod grid;
mod home;
mod html;
mod icon;
mod md;
mod os;
mod over;
mod page;
mod pair;
mod paper;
#[cfg_attr(not(windows), allow(dead_code))]
mod pen;
#[cfg_attr(not(windows), allow(dead_code))]
mod print;
mod prefs;
mod recent;
mod seek;
mod sheet;
mod solo;
mod update;
mod view;

use gpui::{div, prelude::*, px, rgba, size, Animation, AnimationExt, App, Bounds, Context, Div, DragMoveEvent, Entity, EntityId, ExternalPaths, FontWeight, MouseButton, MouseDownEvent, PathPromptOptions, ScrollHandle, SharedString, Task, TitlebarOptions, Window, WindowBounds, WindowControlArea, WindowOptions};
use cmd::{Note, MAC};
use desk::{Veil, Watch};
use draft::{Draft, Drafts};
use folder::Folder;
use grid::{Theme, FONT};
use home::{Go, Home};
use prefs::Prefs;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use view::{button, show::{Aside, Show}, Say, View};

/// 창 하나: 제목 줄의 탭과 처음 화면
struct Shell {
    dark: bool,
    tabs: Vec<Entity<View>>,
    /// 보고 있는 탭. 없으면 처음 화면이다.
    at: Option<usize>,
    /// 닫은 탭의 경로와 있던 자리
    closed: Vec<(String, usize)>,
    home: Entity<Home>,
    bar: ScrollHandle,
    /// 고른 탭의 바탕이 미끄러지는 자리(몇 번째 탭인지)
    glide: f32,
    last: Instant,
    /// 파일을 창 위로 끌고 온 동안
    over: bool,
    veil: Veil,
    note: Option<(Note, Task<()>)>,
    /// 찾은 새 버전
    /// 알림이 뜰 때마다 움직임을 새로 한다.
    turn: usize,
    /// 같은 폴더의 파일 목록
    side: Option<Entity<Folder>>,
    watch: HashMap<String, Watch>,
    going: Task<()>,
    play: Option<Play>,
    /// 옆에 놓은 문서와 왼쪽이 차지하는 몫
    pair: Option<pair::Pair>,
    cut: f32,
    /// 두 문서를 같이 스크롤한다.
    together: bool,
    /// 바로 전에 보던 탭
    prior: Option<EntityId>,
}

/// 발표하는 중
struct Play { of: Entity<View>, show: Entity<Show>, aside: Option<Entity<Aside>>, /** 전체 화면을 발표가 켰다. 끝나면 되돌린다. */ full: bool }

/// 끌고 있는 탭
struct Lift(EntityId);

/// 끄는 동안 따라다니거나 가리키면 뜨는 말
struct Tip(SharedString, Theme);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.1;
        div().px(px(10.0)).py(px(5.0)).rounded(px(8.0)).border_1().border_color(rgba(t.line)).bg(rgba(t.surface)).text_color(rgba(t.ink)).font_family(FONT).text_size(px(13.0)).shadow_md().child(self.0.clone())
    }
}

impl Shell {
    fn new(paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) -> Shell {
        let dark = cx.global::<Prefs>().night(window.appearance());
        cx.observe_window_appearance(window, |s, w, cx| s.paint(w, cx)).detach();
        cx.observe_global_in::<Prefs>(window, |s, w, cx| s.paint(w, cx)).detach();
        // 닫을 때 창과 문서마다 보던 자리를 적어 둔다.
        let me = cx.weak_entity();
        window.on_window_should_close(cx, move |w, cx| {
            me.update(cx, |s, cx| s.may_leave(w, cx)).unwrap_or(true)
        });
        Shell::watch(window, cx);
        let home = cx.new(|cx| Home::new(dark, cx));
        cx.subscribe_in(&home, window, |s, _, e, w, cx| match e { Go::Open(p) => s.open(p.clone(), w, cx), Go::Pick => s.pick(w, cx), Go::New(ext) => s.make(ext, w, cx) }).detach();
        let mut s = Shell { dark, tabs: vec![], at: None, closed: vec![], home, bar: ScrollHandle::new(), glide: 0.0, last: Instant::now(), over: false, veil: Veil::None, note: None, turn: 0, side: None, watch: HashMap::new(), going: Task::ready(()), play: None, pair: None, cut: 0.5, together: false, prior: None };
        let paths = if paths.is_empty() && (cx.global::<Prefs>().restore || cx.global::<Prefs>().back) { s.home.read(cx).again().to_vec() } else { paths };
        if paths.is_empty() { s.show(None, window, cx) } else { s.open(paths, window, cx) }
        if cx.global::<Prefs>().back { prefs::change(cx, |p| p.back = false) }
        if cx.global::<Prefs>().folder && s.at.is_some() { s.folder(window, cx) }
        s.offer(window, cx);
        s
    }

    /// 지난번에 저장하지 못하고 꺼졌으면 되살릴지 묻는다. 고르지 않고 닫으면 다음에 다시 묻는다.
    fn offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let l = cx.try_global::<Drafts>().map_or(vec![], |d| d.left());
        if l.is_empty() { return }
        let names: Vec<_> = l.iter().map(|d| format!("{} ({})", view::name_of(&d.path).0, recent::when(d.t, &recent::now()).1)).collect();
        let (a, b) = (l.clone(), l);
        let back = cmd::act(&cx.entity(), move |s: &mut Shell, w, cx| s.revive(&a, w, cx));
        let drop: cmd::Act = std::rc::Rc::new(move |_, _| for d in &b { draft::remove(&d.file) });
        self.panel(over::Kind::Sure(format!("프로그램이 갑자기 꺼지기 전에 고치던 문서입니다: {}. 되살린 뒤 확인하고 저장해 주세요.", names.join(", ")), vec![cmd::Cmd::new("되살리기", "", back), cmd::Cmd::new("버리기", "", drop)]), "저장하지 못한 내용이 있습니다", "", window, cx);
    }
    fn revive(&mut self, l: &[Draft], window: &mut Window, cx: &mut Context<Self>) {
        for d in l {
            // 저장된 모습으로 열려 있던 탭은 되살린 것으로 바꾼다.
            let old = self.tabs.iter().position(|v| { let v = v.read(cx); v.path == d.path && !v.unsaved(cx) });
            let v = self.add_as(d.path.clone(), Some(d.clone()), self.home.read(cx).place(&d.path), window, cx);
            match old { Some(i) => { self.tabs[i].read(cx).rest(window); self.tabs[i] = v } None => self.tabs.push(v) }
        }
        let last = l.last().and_then(|d| self.tabs.iter().rposition(|v| v.read(cx).path == d.path));
        self.keep(cx);
        self.show(last, window, cx);
    }

    /// 닫히기 전에 적어 둘 것을 적는다.
    fn leave(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = w.bounds();
        let (max, full, at) = (w.is_maximized(), w.is_fullscreen(), [b.origin.x, b.origin.y, b.size.width, b.size.height].map(f32::from));
        prefs::change(cx, |p| { p.max = max; if !max && !full { p.place = Some(at) } });
        self.mark(cx);
        self.stop(w, cx);
    }

    /// 밝고 어두움이 바뀌었다.
    fn paint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dark = cx.global::<Prefs>().night(window.appearance());
        for v in &self.tabs { v.update(cx, |v, cx| v.look(self.dark, window, cx)) }
        self.home.update(cx, |h, _| h.dark = self.dark);
        let t = self.theme(cx);
        if let Veil::Panel(p) = &self.veil { p.what.update(cx, |p, cx| { p.theme = t; cx.notify() }) }
        if let Some(f) = &self.side { f.update(cx, |f, cx| { f.theme = t; cx.notify() }) }
        cx.notify();
    }

    fn mark(&self, cx: &mut Context<Self>) {
        let at = self.tabs.iter().filter_map(|v| { let v = v.read(cx); Some((v.path.clone(), v.place()?)) }).collect();
        self.home.update(cx, |h, _| h.mark(at));
    }

    fn add(&self, path: String, window: &mut Window, cx: &mut Context<Self>) -> Entity<View> {
        let back = self.home.read(cx).place(&path);
        self.add_as(path, None, back, window, cx)
    }
    fn add_as(&self, path: String, from: Option<Draft>, back: Option<recent::Place>, window: &mut Window, cx: &mut Context<Self>) -> Entity<View> {
        let v = cx.new(|cx| View::with(path, from, back, self.dark, window, cx));
        cx.subscribe_in(&v, window, |s, v, e: &Say, w, cx| match e {
            Say::Ready => { let v = v.read(cx); let (p, pass) = (v.path.clone(), v.peek || v.fresh()); if !pass { s.home.update(cx, |h, _| h.remember(&p)); s.keep(cx) } s.replay(w, cx); cx.notify() }
            Say::Menu(at, l) => s.doc_menu(l.clone(), *at, w, cx),
            Say::List(at, l) => s.menu(l.clone(), *at, w, cx),
            Say::Near(by) => s.flip(v, *by, w, cx),
            Say::Note(n) => s.say(Note { key: n.key.clone(), text: n.text.clone(), act: n.act.clone() }, cx),
            Say::Where => s.ask_page(w, cx),
            Say::Ask(name, hint, old, go) => s.panel(over::Kind::Ask(go.clone()), name, hint, w, cx).update(cx, |p, cx| p.fill(old.clone(), cx)),
            Say::Facts(name, l) => { s.panel(over::Kind::Info(l.clone(), vec![]), name, "", w, cx); }
            Say::Sure(name, why, l) => { s.panel(over::Kind::Sure(why.clone(), l.clone()), name, "", w, cx); }
            Say::Show(at, aside) => s.play(v, *at, *aside, w, cx),
            Say::Close => if let Some(i) = s.tabs.iter().position(|x| x == v) { s.close(i, w, cx) },
        }).detach();
        cx.observe(&v, |s, v, cx| s.moved(&v, cx)).detach();
        if self.two() { v.update(cx, |v, _| v.share = 0.5) }
        v
    }

    /// 새 탭으로 연다. 이미 열려 있으면 그 탭을 보인다.
    fn open(&mut self, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = self.at;
        for p in paths {
            // 새 문서는 경로가 없어 이름으로 찾는다.
            let p = if self.tabs.iter().any(|v| v.read(cx).path == p) { p } else { std::path::absolute(&p).map_or(p, |a| a.to_string_lossy().into_owned()) };
            at = Some(match self.tabs.iter().position(|v| v.read(cx).path == p) {
                // 미리 보던 것을 다시 열면 보통 탭이 된다.
                Some(i) => { if self.tabs[i].read(cx).peek { self.tabs[i].update(cx, |v, _| v.peek = false); self.home.update(cx, |h, _| h.remember(&p)) } i }
                None => { let v = self.add(p, window, cx); self.tabs.push(v); self.tabs.len() - 1 }
            });
        }
        self.keep(cx);
        self.show(at, window, cx);
    }

    /// 빈 문서를 새 탭에 연다. 저장할 때 어디에 둘지 묻는다.
    fn make(&mut self, ext: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = (1..).map(|n| if n == 1 { format!("새 문서.{ext}") } else { format!("새 문서 {n}.{ext}") }).find(|p| self.tabs.iter().all(|v| v.read(cx).path != *p)).unwrap();
        let v = self.add(name, window, cx);
        self.tabs.push(v);
        self.show(Some(self.tabs.len() - 1), window, cx);
    }

    fn keep(&self, cx: &mut Context<Self>) {
        let open = self.tabs.iter().map(|v| v.read(cx)).filter(|v| !v.peek && !v.fresh()).map(|v| v.path.clone()).collect();
        self.home.update(cx, |h, _| h.keep(open));
    }

    fn show(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let at = at.filter(|i| *i < self.tabs.len());
        // 처음 화면에서 올 때는 바탕이 멀리서 미끄러져 오지 않는다.
        if let (None, Some(i)) = (self.at, at) { self.glide = i as f32 }
        self.turn(at);
        self.at = at;
        for (i, v) in self.tabs.iter().enumerate() { if Some(i) != at && self.pair.as_ref().is_none_or(|p| p.other != *v) { v.read(cx).rest(window) } }
        match at {
            Some(i) => {
                self.bar.scroll_to_item(i + 1);
                let v = self.tabs[i].read(cx);
                window.set_window_title(&format!("{} - Papertab", v.name));
                // 발표하는 동안 열린 문서가 키를 가져가지 않게 한다.
                if self.play.is_none() { v.focus.clone().focus(window, cx) }
            }
            None => {
                window.set_window_title("Papertab");
                self.home.update(cx, |h, cx| h.show(window, cx));
            }
        }
        self.follow(cx);
        cx.notify();
    }

    fn close(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) { if let Some(v) = self.tabs.get(i).cloned() { self.close_all(vec![v], window, cx) } }
    /// 묻지 않고 닫는다.
    fn shut(&mut self, v: &Entity<View>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.tabs.iter().position(|x| x == v) else { return };
        // 나란히 보던 것을 닫으면 남은 쪽이 창을 다 쓴다.
        let mate = self.pair.take_if(|p| self.at == Some(i) || p.other == self.tabs[i]).map(|p| p.other);
        let v = self.tabs.remove(i);
        v.read(cx).rest(window);
        if let Some(at) = v.read(cx).place() { let p = v.read(cx).path.clone(); self.watch.remove(&p); self.home.update(cx, |h, _| h.mark(vec![(p, at)])) }
        if !v.read(cx).fresh() { self.closed.push((v.read(cx).path.clone(), i)) }
        self.keep(cx);
        match self.at {
            // 닫은 탭의 오른쪽 탭을, 없으면 왼쪽 탭을 본다.
            Some(a) if a == i => { let next = mate.and_then(|m| self.tabs.iter().position(|v| *v == m)).or(self.tabs.len().checked_sub(1).map(|n| i.min(n))); if next.is_none() { self.at = None } self.show(next, window, cx) }
            Some(a) if a > i => { self.at = Some(a - 1); self.glide -= 1.0 }
            _ => {}
        }
        cx.notify();
    }

    fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((p, at)) = self.closed.pop() else { return };
        let n = self.tabs.len();
        self.open(vec![p], window, cx);
        // 있던 자리로 되돌린다.
        if self.tabs.len() > n && at < n {
            let v = self.tabs.pop().unwrap();
            self.tabs.insert(at, v);
            self.keep(cx);
            self.show(Some(at), window, cx);
        }
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ask = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("열기".into()) });
        cx.spawn_in(window, async move |me, cx| {
            if let Ok(Ok(Some(p))) = ask.await {
                let _ = me.update_in(cx, |s, window, cx| s.open(p.iter().map(|p| p.to_string_lossy().into_owned()).collect(), window, cx));
            }
        }).detach();
    }

    /// 끌고 있는 탭을 가리킨 자리로 옮긴다.
    fn shift(&mut self, id: EntityId, to: usize, cx: &mut Context<Self>) {
        let Some(from) = self.tabs.iter().position(|v| v.entity_id() == id).filter(|f| *f != to) else { return };
        let on = self.at.map(|i| self.tabs[i].entity_id());
        let v = self.tabs.remove(from);
        self.tabs.insert(to, v);
        self.at = self.tabs.iter().position(|v| Some(v.entity_id()) == on);
        self.keep(cx);
        cx.notify();
    }

    fn tab(&self, i: usize, w: f32, t: Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let v = self.tabs[i].read(cx);
        let (on, id, name, path) = (self.at == Some(i), self.tabs[i].entity_id(), SharedString::from(v.name.clone()), SharedString::from(v.path.clone()));
        let (peek, lost, new) = (v.peek, v.lost, v.unsaved(cx));
        let said = if new { SharedString::from(format!("{name}, 저장 안 됨")) } else { name.clone() };
        let line = i > 0 && !on && self.at != Some(i - 1);
        div().id(("tab", id)).group("tab").relative().flex().flex_none().items_center().gap(px(8.0)).w(px(w)).h(px(38.0)).pl(px(13.0)).pr(px(8.0)).pb(px(6.0)).text_color(rgba(if on { t.ink } else { t.ink2 })).when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).when(!on, |d| d.hover(|s| s.text_color(rgba(t.ink)))).role(gpui::Role::Tab).aria_label(said)
            .children((!on).then(|| div().absolute().left(px(3.0)).right(px(3.0)).top_0().bottom(px(5.0)).rounded(px(7.0)).group_hover("tab", |s| s.bg(rgba(t.ink & !0xff | 0x17)))))
            .children(line.then(|| div().absolute().left_0().top(px(9.0)).w(px(1.0)).h(px(15.0)).bg(rgba(t.ink & !0xff | 0x38))))
            .children(self.pair.as_ref().is_some_and(|p| p.other == self.tabs[i]).then(|| div().absolute().left(px(10.0)).right(px(10.0)).top_0().h(px(2.0)).rounded_b(px(2.0)).bg(rgba(t.mark & !0xff | 0x80))))
            .when(lost, |d| d.opacity(0.55)).child(icon::file(v.kind, 15.0))
            .child(div().flex_1().min_w_0().when(on || new, |d| d.mr(px(22.0))).group_hover("tab", |s| s.mr(px(22.0))).whitespace_nowrap().overflow_hidden().text_ellipsis_middle().when(peek, |d| d.italic()).when(lost, |d| d.line_through()).child(name.clone()))
            // 저장하지 않은 문서는 닫기 자리에 점을 찍는다.
            .children(new.then(|| div().absolute().right(px(14.0)).top(px(12.0)).size(px(8.0)).rounded_full().bg(rgba(t.mark)).group_hover("tab", |s| s.opacity(0.0))))
            .child(div().id("x").absolute().right(px(7.0)).top(px(5.0)).flex().items_center().justify_center().size(px(22.0)).rounded(px(6.0)).when(!on || new, |s| s.opacity(0.0)).group_hover("tab", |s| s.opacity(0.8)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x24))).role(gpui::Role::Button).aria_label("탭 닫기").child(icon::line("x", t.ink, 12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |s, _, w, cx| { cx.stop_propagation(); s.close(i, w, cx) })))
            .when(matches!(self.veil, Veil::None), |d| d.tooltip(move |_, cx| cx.new(|_| Tip(path.clone(), t)).into()))
            .on_mouse_down(MouseButton::Left, cx.listener(move |s, _, w, cx| if s.at != Some(i) { s.show(Some(i), w, cx) }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |s, e: &MouseDownEvent, w, cx| s.tab_menu(i, e.position, w, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |s, _, w, cx| s.close(i, w, cx)))
            .on_drag(Lift(id), move |_, _, _, cx| cx.new(|_| Tip(name.clone(), t)))
            .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<Lift>, _, cx| if e.bounds.contains(&e.event.position) { let id = e.drag(cx).0; s.shift(id, i, cx) }))
            .with_animation(("tab-in", id), Animation::new(Duration::from_millis(320)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).top(px(14.0 * (1.0 - k))))
    }

    fn title(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let icon = |id: &'static str, glyph: &'static str, area| {
            div().id(id).flex().flex_none().items_center().justify_center().w(px(46.0)).h_full().font_family("Segoe MDL2 Assets").text_size(px(10.0)).hover(|s| if area == WindowControlArea::Close { s.bg(rgba(0xc42b1cff)).text_color(rgba(0xffffffff)) } else { s.bg(rgba(t.ink & !0xff | 0x17)) }).window_control_area(area).child(glyph)
        };
        // 이름(86)과 더하기 단추(40), 창 단추(138), 나란히 보기와 검색, 끌 자리(90)를 뺀 폭을 나눠 가진다. 더 좁아지면 밀어서 본다.
        let n = self.tabs.len();
        // 맥의 창 단추는 왼쪽에 있고, 전체 화면에서는 숨는다.
        let lead = if MAC && !window.is_fullscreen() { 76.0 } else { 0.0 };
        let w = ((f32::from(window.viewport_size().width) - lead - if cfg!(windows) { 394.0 } else { 256.0 }) / n.max(1) as f32).clamp(118.0, 196.0);
        if let Some(to) = self.at.map(|i| i as f32) {
            let dt = self.last.elapsed().as_secs_f32().min(0.034);
            self.glide = to + (self.glide - to) * (-20.0 * dt).exp();
            if (self.glide - to).abs() * w < 0.4 { self.glide = to } else { window.request_animation_frame() }
        }
        self.last = Instant::now();
        // 탭과 함께 밀리도록 탭들 앞에 첫 조각으로 넣는다.
        let under = div().children(self.at.map(|_| div().absolute().left(px(self.glide * w)).top_0().w(px(w)).h(px(38.0)).rounded_t(px(9.0)).bg(rgba(t.desk)).child(div().absolute().top_0().left(px(10.0)).right(px(10.0)).h(px(2.0)).rounded_b(px(2.0)).bg(rgba(t.mark)))));
        let tabs: Vec<_> = (0..n).map(|i| self.tab(i, w, t, cx).into_any_element()).collect();
        div().flex().flex_none().items_end().h(px(44.0)).bg(rgba(t.bar))
            .child(button(t, "home", "Papertab").mb(px(8.0)).ml(px(6.0 + lead)).mr(px(4.0)).font_weight(FontWeight::BOLD).text_color(rgba(t.ink)).on_click(cx.listener(|s, _, w, cx| s.show(None, w, cx))))
            .child(div().id("tabs").relative().flex().min_w_0().h(px(38.0)).overflow_x_scroll().track_scroll(&self.bar).child(under).children(tabs))
            .child(button(t, "add", "").aria_label("열기와 새 문서").mb(px(8.0)).mx(px(4.0)).child(icon::line("plus", t.ink, 16.0)).on_click(cx.listener(|s, e: &gpui::ClickEvent, w, cx| s.add_menu(e.position(), w, cx))))
            .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag).when(MAC, |d| d.on_mouse_down(MouseButton::Left, |e, w, _| if e.click_count == 2 { w.titlebar_double_click() } else { w.start_window_move() })))
            .children(self.at.map(|_| button(t, "split", "").aria_label("나란히 보기").mb(px(8.0)).when(self.two(), |d| d.bg(rgba(t.ink & !0xff | 0x17))).child(icon::line("split", t.ink, 16.0)).on_click(cx.listener(|s, _, w, cx| s.split(w, cx))).on_mouse_down(MouseButton::Right, cx.listener(|s, e, w, cx| s.pair_menu(e, w, cx)))))
            .child(button(t, "seek", "").aria_label("검색").mb(px(8.0)).mx(px(4.0)).child(icon::line("find", t.ink, 16.0)).on_click(cx.listener(|s, _, w, cx| s.palette(w, cx))))
            .children(cfg!(windows).then(|| div().flex().flex_none().h_full().child(icon("min", "\u{e921}", WindowControlArea::Min)).child(icon("max", if window.is_maximized() { "\u{e923}" } else { "\u{e922}" }, WindowControlArea::Max)).child(icon("close", "\u{e8bb}", WindowControlArea::Close))))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 파일을 끌고 창 밖으로 나가면 끌고 있는 것이 없어진다.
        if !cx.has_active_drag() { self.over = false }
        let t = self.theme(cx);
        if let Some(p) = &self.play { return div().id("root").relative().size_full().child(match &p.aside { Some(a) => a.clone().into_any_element(), None => p.show.clone().into_any_element() }) }
        let over = self.over;
        self.home.update(cx, |h, _| h.over = over && self.at.is_none());
        let cover = (over && self.at.is_some()).then(|| div().absolute().left_0().right_0().bottom_0().top(px(44.0)).flex().items_center().justify_center().bg(rgba(t.desk & !0xff | 0xee)).text_size(px(21.0)).font_weight(FontWeight::BOLD)
            .child(div().absolute().inset(px(14.0)).rounded(px(16.0)).border_2().border_dashed().border_color(rgba(t.mark))).child("놓으면 새 탭으로 엽니다"));
        div().id("root").relative().size_full().flex().flex_col().bg(rgba(t.desk)).font_family(FONT).text_size(px(14.0)).text_color(rgba(t.ink))
            .capture_key_down(cx.listener(Self::key))
            .on_drag_move(cx.listener(|s, _: &DragMoveEvent<ExternalPaths>, _, cx| if !s.over { s.over = true; cx.notify() }))
            .on_drop(cx.listener(|s, p: &ExternalPaths, w, cx| { s.over = false; s.open(p.paths().iter().map(|p| p.to_string_lossy().into_owned()).collect(), w, cx) }))
            .child(self.title(t, window, cx))
            .child(div().flex().flex_1().min_h_0().children(self.side.clone().filter(|_| self.at.is_some())).child(self.panes(t, cx)))
            .children(cover).child(self.above(t, cx))
    }
}

#[cfg(target_os = "macos")]
gpui::actions!(betterms, [Hide, HideOthers, ShowAll, Quit, Minimize, Zoom]);

/// 맥의 메뉴 막대. 문서의 기능은 다른 운영체제와 같이 검색(⌘K)과 오른쪽 클릭 메뉴에 있다.
#[cfg(target_os = "macos")]
fn menus(cx: &mut App) {
    use gpui::{KeyBinding, Menu, MenuItem};
    fn on(cx: &mut App, f: fn(&mut Window)) { if let Some(w) = cx.active_window() { let _ = w.update(cx, |_, w, _| f(w)); } }
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    // 저장하지 않은 것이 있으면 창이 먼저 묻는다.
    cx.on_action(|_: &Quit, cx| cx.defer(|cx| {
        for w in cx.windows().into_iter().filter_map(|w| w.downcast::<Shell>()) {
            if !w.update(cx, |s, w, cx| s.may_leave(w, cx) || { w.activate_window(); false }).unwrap_or(true) { return }
        }
        cx.quit();
    }));
    cx.on_action(|_: &Minimize, cx| on(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| on(cx, |w| w.zoom_window()));
    cx.bind_keys([KeyBinding::new("cmd-h", Hide, None), KeyBinding::new("alt-cmd-h", HideOthers, None), KeyBinding::new("cmd-q", Quit, None), KeyBinding::new("cmd-m", Minimize, None)]);
    cx.set_menus([
        Menu::new("Papertab").items([MenuItem::action("Papertab 가리기", Hide), MenuItem::action("기타 가리기", HideOthers), MenuItem::action("모두 보기", ShowAll), MenuItem::separator(), MenuItem::action("Papertab 종료", Quit)]),
        Menu::new("윈도우").items([MenuItem::action("최소화", Minimize), MenuItem::action("확대/축소", Zoom)]),
    ]);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, file] = &args[..] {
        if flag == "--renew" {
            let r = update::renew(file.into());
            if let Err(e) = &r { eprintln!("{e}") }
            std::process::exit(r.is_err() as i32);
        }
    }
    if let [flag, to, path] = &args[..] {
        if flag == "--print" {
            let (to, path) = (to.clone(), path.clone());
            return gpui_platform::application().run(move |cx| {
                let r = print::command(&to, &path, cx);
                if let Err(e) = &r { eprintln!("{e}") }
                std::process::exit(r.is_err() as i32);
            });
        }
    }
    // 경로는 이 프로그램이 켜진 폴더에서 풀어 보낸다.
    let args: Vec<String> = args.into_iter().map(|p| std::path::absolute(&p).map_or(p, |a| a.to_string_lossy().into_owned())).collect();
    // 이미 떠 있는 창이 있으면 그 창의 탭으로 넘기고 끝난다.
    let Some((to, later)) = solo::claim(&args) else { return };
    let app = gpui_platform::application();
    // 맥은 Finder에서 연 문서를 인자가 아니라 이쪽으로 보낸다.
    #[cfg(target_os = "macos")]
    app.on_open_urls(move |urls| { let _ = to.send(urls.iter().filter_map(|u| os::from_url(u)).collect()); });
    #[cfg(not(target_os = "macos"))]
    drop(to);
    app.run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { cx.quit() }).detach();
        let p = Prefs::load();
        // 모니터가 바뀌어 보이지 않는 자리면 가운데에 새로 연다.
        let at = p.place.map(|[x, y, w, h]| Bounds { origin: gpui::point(px(x), px(y)), size: size(px(w.max(720.0)), px(h.max(480.0))) }).filter(|b| cx.displays().iter().any(|d| { let i = d.bounds().intersect(b); i.size.width > px(120.0) && i.size.height > px(120.0) })).unwrap_or_else(|| Bounds::centered(None, size(px(1280.0), px(820.0)), cx));
        let options = WindowOptions {
            window_bounds: Some(if p.max { WindowBounds::Maximized(at) } else { WindowBounds::Windowed(at) }),
            window_min_size: Some(size(px(720.0), px(480.0))),
            titlebar: Some(TitlebarOptions { title: Some("Papertab".into()), appears_transparent: true, traffic_light_position: Some(gpui::point(px(15.0), px(15.0))) }),
            // 제목 줄에서 탭을 끌면 창이 아니라 탭이 움직이게 한다.
            app_owns_titlebar_drag: true,
            ..Default::default()
        };
        cx.set_global(p);
        if let Some(d) = recent::file().and_then(|f| Drafts::at(f.with_file_name("drafts"))) { cx.set_global(d) }
        #[cfg(target_os = "macos")]
        menus(cx);
        let window = cx.open_window(options, |window, cx| cx.new(|cx| Shell::new(args, window, cx)));
        cx.activate(true);
        cx.spawn(async move |cx| {
            let Ok(window) = window.await else { return };
            // 창을 닫지 않고 끝내는 길도 있다: 맥의 ⌘Q와 Dock의 종료.
            cx.update(|cx| cx.on_app_quit(move |cx| { let _ = window.update(cx, |s, w, cx| {
                s.leave(w, cx);
                // 묻지 못하고 끝나는 길이라 저장하지 않은 것을 적어 둔다.
                for v in &s.tabs { if let Some(work) = v.update(cx, |v, cx| v.keep_draft(cx)) { work() } }
            });
                // 창이 이미 닫혔어도 받아 둔 새 버전으로 바꾼다.
                let p = cx.global::<Prefs>();
                match cx.try_global::<update::New>() {
                    Some(n) if p.update => update::later(n),
                    // 새 버전으로 다시 켜지는 중에는 켤 자리가 바뀌면 안 된다.
                    _ => if !p.back { update::rename() }
                }
                async {} }).detach());
            // 고치는 중인 프로그램은 스스로 찾지 않는다. 켜 둔 채 며칠을 써도 찾게 가끔 다시 본다.
            if !cfg!(debug_assertions) {
                cx.spawn(async move |cx| loop {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    if window.update(cx, |s: &mut Shell, _, cx| s.seek_new(false, cx)).is_err() { return }
                    cx.background_executor().timer(Duration::from_secs(6 * 3600)).await;
                }).detach();
            }
            // 다른 스레드가 받은 문서를 이쪽으로 옮긴다.
            let later = std::sync::Arc::new(std::sync::Mutex::new(later));
            loop {
                let l = later.clone();
                let Some(paths) = cx.background_spawn(async move { l.lock().ok()?.recv().ok() }).await else { return };
                let done = window.update(cx, |s: &mut Shell, w, cx| { s.drop_veil(w, cx); if !paths.is_empty() { s.open(paths, w, cx) } w.activate_window() });
                if done.is_err() { return }
            }
        }).detach();
    });
}
