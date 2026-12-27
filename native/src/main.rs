//! WebView2 없이 엑셀·CSV·Word·한글·PowerPoint·PDF를 보여 주는 시제품. 문서는 BetterMS 엔진이 읽고, 화면은 GPUI가 GPU로 그린다.
#![windows_subsystem = "windows"]

mod art;
mod field;
mod grid;
mod home;
mod html;
mod icon;
mod page;
mod paper;
#[cfg_attr(not(windows), allow(dead_code))]
mod pen;
#[cfg_attr(not(windows), allow(dead_code))]
mod print;
mod recent;
mod sheet;
mod view;

use gpui::{div, prelude::*, px, rgba, size, Animation, AnimationExt, App, Bounds, Context, Div, DragMoveEvent, Entity, EntityId, ExternalPaths, FontWeight, KeyDownEvent, MouseButton, PathPromptOptions, ScrollHandle, SharedString, TitlebarOptions, Window, WindowAppearance, WindowBounds, WindowControlArea, WindowOptions};
use grid::{theme, Theme, FONT};
use home::{Go, Home};
use std::time::{Duration, Instant};
use view::{button, Ready, View};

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
}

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
        let dark = |w: &Window| matches!(w.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        cx.observe_window_appearance(window, move |s, w, cx| {
            s.dark = dark(w);
            for v in &s.tabs { v.update(cx, |v, _| v.dark = s.dark) }
            s.home.update(cx, |h, _| h.dark = s.dark);
            cx.notify();
        }).detach();
        let home = cx.new(|cx| Home::new(dark(window), cx));
        cx.subscribe_in(&home, window, |s, _, e, w, cx| match e { Go::Open(p) => s.open(p.clone(), w, cx), Go::Pick => s.pick(w, cx) }).detach();
        let mut s = Shell { dark: dark(window), tabs: vec![], at: None, closed: vec![], home, bar: ScrollHandle::new(), glide: 0.0, last: Instant::now(), over: false };
        if paths.is_empty() { s.show(None, window, cx) } else { s.open(paths, window, cx) }
        s
    }

    /// 새 탭으로 연다. 이미 열려 있으면 그 탭을 보인다.
    fn open(&mut self, paths: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = self.at;
        for p in paths {
            let p = std::path::absolute(&p).map_or(p, |a| a.to_string_lossy().into_owned());
            at = Some(self.tabs.iter().position(|v| v.read(cx).path == p).unwrap_or_else(|| {
                let v = cx.new(|cx| View::new(p, self.dark, window, cx));
                cx.subscribe_in(&v, window, |s, v, _: &Ready, _, cx| { let p = v.read(cx).path.clone(); s.home.update(cx, |h, _| h.remember(&p)); cx.notify() }).detach();
                self.tabs.push(v);
                self.tabs.len() - 1
            }));
        }
        self.keep(cx);
        self.show(at, window, cx);
    }

    fn keep(&self, cx: &mut Context<Self>) {
        let open = self.tabs.iter().map(|v| v.read(cx).path.clone()).collect();
        self.home.update(cx, |h, _| h.keep(open));
    }

    fn show(&mut self, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let at = at.filter(|i| *i < self.tabs.len());
        // 처음 화면에서 올 때는 바탕이 멀리서 미끄러져 오지 않는다.
        if let (None, Some(i)) = (self.at, at) { self.glide = i as f32 }
        self.at = at;
        for (i, v) in self.tabs.iter().enumerate() { if Some(i) != at { v.read(cx).rest(window) } }
        match at {
            Some(i) => {
                self.bar.scroll_to_item(i + 1);
                let v = self.tabs[i].read(cx);
                window.set_window_title(&format!("{} - BetterMS", v.name));
                v.focus.clone().focus(window, cx);
            }
            None => {
                window.set_window_title("BetterMS");
                self.home.update(cx, |h, cx| h.show(window, cx));
            }
        }
        cx.notify();
    }

    fn close(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i >= self.tabs.len() { return }
        let v = self.tabs.remove(i);
        v.read(cx).rest(window);
        self.closed.push((v.read(cx).path.clone(), i));
        self.keep(cx);
        match self.at {
            // 닫은 탭의 오른쪽 탭을, 없으면 왼쪽 탭을 본다.
            Some(a) if a == i => { let next = self.tabs.len().checked_sub(1).map(|n| i.min(n)); if next.is_none() { self.at = None } self.show(next, window, cx) }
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

    /// 문서보다 먼저 받는 키
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (k, m, n) = (e.keystroke.key.as_str(), e.keystroke.modifiers, self.tabs.len());
        if !m.control || m.alt { return }
        match k {
            "o" => self.pick(window, cx),
            "t" if m.shift => self.reopen(window, cx),
            "t" => self.show(None, window, cx),
            "w" | "f4" => if let Some(i) = self.at { self.close(i, window, cx) },
            "tab" if n > 0 => { let i = match self.at { Some(i) => i + if m.shift { n - 1 } else { 1 }, None => if m.shift { n - 1 } else { 0 } }; self.show(Some(i % n), window, cx) }
            "9" if n > 0 => self.show(Some(n - 1), window, cx),
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" => { let i = k.parse::<usize>().unwrap() - 1; if i < n { self.show(Some(i), window, cx) } }
            _ => return,
        }
        cx.stop_propagation();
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
        let line = i > 0 && !on && self.at != Some(i - 1);
        div().id(("tab", id)).group("tab").relative().flex().flex_none().items_center().gap(px(8.0)).w(px(w)).h(px(38.0)).pl(px(13.0)).pr(px(8.0)).pb(px(6.0)).text_color(rgba(if on { t.ink } else { t.ink2 })).when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).when(!on, |d| d.hover(|s| s.text_color(rgba(t.ink)))).role(gpui::Role::Tab).aria_label(name.clone())
            .children((!on).then(|| div().absolute().left(px(3.0)).right(px(3.0)).top_0().bottom(px(5.0)).rounded(px(7.0)).group_hover("tab", |s| s.bg(rgba(t.ink & !0xff | 0x17)))))
            .children(line.then(|| div().absolute().left_0().top(px(9.0)).w(px(1.0)).h(px(15.0)).bg(rgba(t.ink & !0xff | 0x38))))
            .child(icon::file(v.kind, 15.0))
            .child(div().flex_1().min_w_0().when(on, |d| d.mr(px(22.0))).group_hover("tab", |s| s.mr(px(22.0))).whitespace_nowrap().overflow_hidden().text_ellipsis_middle().child(name.clone()))
            .child(div().id("x").absolute().right(px(7.0)).top(px(5.0)).flex().items_center().justify_center().size(px(22.0)).rounded(px(6.0)).when(!on, |s| s.opacity(0.0)).group_hover("tab", |s| s.opacity(0.8)).hover(|s| s.bg(rgba(t.ink & !0xff | 0x24))).role(gpui::Role::Button).aria_label("탭 닫기").child(icon::line("x", t.ink, 12.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |s, _, w, cx| { cx.stop_propagation(); s.close(i, w, cx) })))
            .tooltip(move |_, cx| cx.new(|_| Tip(path.clone(), t)).into())
            .on_mouse_down(MouseButton::Left, cx.listener(move |s, _, w, cx| if s.at != Some(i) { s.show(Some(i), w, cx) }))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |s, _, w, cx| s.close(i, w, cx)))
            .on_drag(Lift(id), move |_, _, _, cx| cx.new(|_| Tip(name.clone(), t)))
            .on_drag_move(cx.listener(move |s, e: &DragMoveEvent<Lift>, _, cx| if e.bounds.contains(&e.event.position) { let id = e.drag(cx).0; s.shift(id, i, cx) }))
            .with_animation(("tab-in", id), Animation::new(Duration::from_millis(320)).with_easing(gpui::ease_out_quint()), |d, k| d.opacity(k).top(px(14.0 * (1.0 - k))))
    }

    fn title(&mut self, t: Theme, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let icon = |id: &'static str, glyph: &'static str, area| {
            div().id(id).flex().flex_none().items_center().justify_center().w(px(46.0)).h_full().font_family("Segoe MDL2 Assets").text_size(px(10.0)).hover(|s| if area == WindowControlArea::Close { s.bg(rgba(0xc42b1cff)).text_color(rgba(0xffffffff)) } else { s.bg(rgba(t.ink & !0xff | 0x17)) }).window_control_area(area).child(glyph)
        };
        // 이름(86)과 더하기 단추(40), 창 단추(138), 끌 자리(60)를 뺀 폭을 나눠 가진다. 더 좁아지면 밀어서 본다.
        let n = self.tabs.len();
        let w = ((f32::from(window.viewport_size().width) - if cfg!(windows) { 324.0 } else { 186.0 }) / n.max(1) as f32).clamp(118.0, 196.0);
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
            .child(button(t, "home", "BetterMS").mb(px(8.0)).ml(px(6.0)).mr(px(4.0)).font_weight(FontWeight::BOLD).text_color(rgba(t.ink)).on_click(cx.listener(|s, _, w, cx| s.show(None, w, cx))))
            .child(div().id("tabs").relative().flex().min_w_0().h(px(38.0)).overflow_x_scroll().track_scroll(&self.bar).child(under).children(tabs))
            .child(button(t, "add", "").aria_label("파일 열기").mb(px(8.0)).mx(px(4.0)).child(icon::line("plus", t.ink, 16.0)).on_click(cx.listener(|s, _, w, cx| s.pick(w, cx))))
            .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
            .children(cfg!(windows).then(|| div().flex().flex_none().h_full().child(icon("min", "\u{e921}", WindowControlArea::Min)).child(icon("max", if window.is_maximized() { "\u{e923}" } else { "\u{e922}" }, WindowControlArea::Max)).child(icon("close", "\u{e8bb}", WindowControlArea::Close))))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 파일을 끌고 창 밖으로 나가면 끌고 있는 것이 없어진다.
        if !cx.has_active_drag() { self.over = false }
        let t = theme(self.at.map_or("", |i| self.tabs[i].read(cx).kind), self.dark);
        let over = self.over;
        self.home.update(cx, |h, _| h.over = over && self.at.is_none());
        let cover = (over && self.at.is_some()).then(|| div().absolute().left_0().right_0().bottom_0().top(px(44.0)).flex().items_center().justify_center().bg(rgba(t.desk & !0xff | 0xee)).text_size(px(21.0)).font_weight(FontWeight::BOLD)
            .child(div().absolute().inset(px(14.0)).rounded(px(16.0)).border_2().border_dashed().border_color(rgba(t.mark))).child("놓으면 새 탭으로 엽니다"));
        div().id("root").relative().size_full().flex().flex_col().bg(rgba(t.desk)).font_family(FONT).text_size(px(14.0)).text_color(rgba(t.ink))
            .capture_key_down(cx.listener(Self::key))
            .on_drag_move(cx.listener(|s, _: &DragMoveEvent<ExternalPaths>, _, cx| if !s.over { s.over = true; cx.notify() }))
            .on_drop(cx.listener(|s, p: &ExternalPaths, w, cx| { s.over = false; s.open(p.paths().iter().map(|p| p.to_string_lossy().into_owned()).collect(), w, cx) }))
            .child(self.title(t, window, cx))
            .child(div().flex_1().min_h_0().child(match self.at { Some(i) => self.tabs[i].clone().into_any_element(), None => self.home.clone().into_any_element() }))
            .children(cover)
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let [flag, to, path] = &args[..] {
            if flag == "--print" {
                let r = print::command(to, path, cx);
                if let Err(e) = &r { eprintln!("{e}") }
                std::process::exit(r.is_err() as i32);
            }
        }
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { cx.quit() }).detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.0), px(820.0)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("BetterMS".into()), appears_transparent: true, traffic_light_position: None }),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| cx.new(|cx| Shell::new(args, window, cx))).detach();
        cx.activate(true);
    });
}
