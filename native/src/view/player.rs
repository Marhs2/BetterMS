//! 슬라이드 위에서 트는 영상과 소리. 발표 화면과 문서 화면이 함께 쓴다.

use super::show::{clock, tool, BACK, EDGE, PALE};
use super::*;
use crate::clip::Clip;
use crate::page::Film;
use gpui::ObjectFit;

type Area = [f32; 4];
/// 몇 번째 슬라이드의 몇 번째 자리인지
pub type Key = (usize, usize);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do { Play, Stop, Toggle }
/// 틀지 못한 것. 값은 소리인지.
pub struct Fail(pub bool);
impl EventEmitter<Fail> for Player {}

// shortcut: 영상은 늘 슬라이드 맨 위에 놓는다. 영상 위에 얹은 글이나 돌린 영상까지 맞추려면 슬라이드를 그리는 차례에 끼워야 한다.
/// 화면에 놓이는 자리: 재생기 안의 자리, 슬라이드의 자리, 짙기
#[derive(Clone, Copy)]
pub struct Place { pub at: Area, pub page: Area, pub ink: f32 }

struct Reel { key: Key, sound: bool, clip: Clip, image: Option<Arc<gpui::RenderImage>>, place: Option<Place>, /** 지난번에 그린 때와 상태 */ said: (u64, bool), /** 멈춰 있어도 이때까지는 새 장면을 기다린다. */ until: Instant }

pub struct Player {
    reels: Vec<Reel>,
    /// 파일을 읽는 중인 것
    wait: Vec<Key>,
    /// 하나를 틀면 나머지는 멈춘다.
    alone: bool,
    mute: bool,
    /// 재생기의 왼쪽 위와, 화면의 점이 몇 배인지
    origin: [f32; 2],
    scale: f32,
    /// 누를 수 있는지. 펜을 들었으면 아니다.
    hands: bool,
    /// 지난번에 장면을 바꾼 뒤로 화면이 그렸는지. 가려진 탭에서는 장면을 받지 않는다.
    seen: bool,
    over: Option<Key>,
    drag: Option<Key>,
    job: Option<Task<()>>,
}

const TALL: f32 = 40.0;
/// 조작 막대의 자리. 소리는 그림 아래에 놓되 슬라이드 밖으로 나가지 않게 한다.
fn bar(p: &Place, sound: bool) -> Area {
    let ([x, y, w, h], [l, t, pw, ph]) = (p.at, p.page);
    if !sound { return [x, y + h - TALL, w, TALL] }
    let wide = 300f32.min(pw);
    let below = y + h + 6.0 + TALL <= t + ph;
    [(x + w / 2.0 - wide / 2.0).clamp(l, l + pw - wide), if below { y + h + 6.0 } else { (y - TALL - 6.0).max(t) }, wide, TALL]
}
/// 막대 안에서 시간 줄의 왼쪽과 너비. 좁으면 시각을 적지 않는다.
fn track(w: f32) -> [f32; 2] { let left = if w >= 240.0 { 142.0 } else { 46.0 }; [left, (w - left - 46.0).max(0.0)] }

impl Player {
    pub fn new(alone: bool, cx: &mut Context<Self>) -> Player {
        cx.on_release(|s, cx| for r in &mut s.reels { if let Some(i) = r.image.take() { cx.drop_image(i, None) } }).detach();
        Player { reels: vec![], wait: vec![], alone, mute: false, origin: [0.0; 2], scale: 1.0, hands: false, seen: true, over: None, drag: None, job: None }
    }

    /// 이 자리의 것을 틀거나 멈춘다.
    pub fn run(&mut self, key: Key, film: &Film, what: Do, cx: &mut Context<Self>) {
        if let Some(i) = self.reels.iter().position(|r| r.key == key) {
            let play = match what { Do::Play => true, Do::Stop => false, Do::Toggle => self.reels[i].clip.still() };
            return self.set(i, play, cx);
        }
        // 읽는 동안 한 번 더 누르면 그만둔다.
        if let Some(i) = self.wait.iter().position(|k| *k == key) { if what != Do::Play { self.wait.remove(i); } return }
        if what == Do::Stop { return }
        if self.alone { self.wait.clear(); self.pause(cx) }
        self.wait.push(key);
        let (src, sound) = (film.src.clone(), film.sound);
        let read = cx.background_spawn(async move { (betterms::handle(&src, b"").body, src) });
        cx.spawn(async move |me, cx| {
            let (body, src) = read.await;
            let _ = me.update(cx, |s, cx| {
                // 그사이 슬라이드를 떠났다.
                let Some(i) = s.wait.iter().position(|k| *k == key) else { return };
                s.wait.remove(i);
                let clip = match Clip::open(&body, src.rsplit('/').next().unwrap_or(""), sound) { Ok(c) => c, Err(e) => { eprintln!("재생기를 만들지 못했습니다: {e:?}"); return cx.emit(Fail(sound)) } };
                clip.mute(s.mute);
                s.reels.push(Reel { key, sound, clip, image: None, place: None, said: (u64::MAX, false), until: Instant::now() });
                s.set(s.reels.len() - 1, true, cx);
            });
        }).detach();
    }
    fn set(&mut self, i: usize, play: bool, cx: &mut Context<Self>) {
        if play && self.alone { self.pause(cx) }
        let r = &mut self.reels[i];
        if play { r.clip.play() } else { r.clip.pause() }
        self.watch(i, cx);
    }
    fn seek(&mut self, key: Key, x: f32, cx: &mut Context<Self>) {
        let Some(i) = self.reels.iter().position(|r| r.key == key) else { return };
        let r = &self.reels[i];
        let Some(b) = r.place.map(|p| bar(&p, r.sound)) else { return };
        let ([left, wide], end) = (track(b[2]), r.clip.time()[1]);
        r.clip.seek((((x - self.origin[0] - b[0] - left) / wide.max(1.0)).clamp(0.0, 1.0)) as f64 * end);
        self.watch(i, cx);
    }
    pub fn pause(&mut self, cx: &mut Context<Self>) { for r in &self.reels { r.clip.pause() } cx.notify() }
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        (self.over, self.drag, self.job) = (None, None, None);
        self.wait.clear();
        for r in self.reels.drain(..) { if let Some(i) = r.image { cx.drop_image(i, None) } }
        cx.notify();
    }

    /// 새 장면과 시각을 지켜본다. 모두 멈추면 그만둔다.
    fn watch(&mut self, i: usize, cx: &mut Context<Self>) {
        self.reels[i].until = Instant::now() + Duration::from_secs(2);
        cx.notify();
        if self.job.is_some() { return }
        self.job = Some(cx.spawn(async move |me, cx| loop {
            cx.background_executor().timer(Duration::from_millis(8)).await;
            if !me.update(cx, |s, cx| { let on = s.tick(cx); if !on { s.job = None } on }).unwrap_or(false) { return }
        }));
    }
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let (mut fresh, mut on, mut fail) = (false, false, None);
        self.reels.retain_mut(|r| {
            if r.clip.failed() { fail = Some(r.sound); if let Some(i) = r.image.take() { cx.drop_image(i, None) } return false }
            if let Some(p) = r.place.filter(|_| !r.sound && self.seen) {
                if let Some(f) = r.clip.frame([p.at[2] * self.scale, p.at[3] * self.scale]) {
                    if let Some(old) = r.image.replace(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(f)]))) { cx.drop_image(old, None) }
                    fresh = true;
                }
            }
            // 시간 줄은 0.2초마다 움직이면 된다.
            let said = ((r.clip.time()[0] * 5.0) as u64, r.clip.still());
            if r.said != said { r.said = said; fresh = true }
            on |= !said.1 || Instant::now() < r.until;
            true
        });
        if let Some(sound) = fail { cx.emit(Fail(sound)); fresh = true }
        if fresh { self.seen = false; cx.notify() }
        on
    }

    /// 그리기 전에 자리를 알려 준다. 보이지 않는 것은 없다.
    pub fn place(&mut self, origin: [f32; 2], scale: f32, hands: bool, at: impl Fn(Key) -> Option<Place>) {
        (self.origin, self.scale, self.hands, self.seen) = (origin, scale, hands, true);
        for r in &mut self.reels { r.place = at(r.key) }
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mute = self.mute;
        let kids: Vec<_> = self.reels.iter().filter_map(|r| {
            let (p, key) = (r.place.filter(|p| p.ink > 0.0)?, r.key);
            let ([x, y, w, h], still) = (p.at, r.clip.still());
            let id = key.0 * 1000 + key.1;
            let box_ = |[x, y, w, h]: Area| div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h));
            let toggle = cx.listener(move |s: &mut Player, _: &gpui::ClickEvent, _, cx| if let Some(i) = s.reels.iter().position(|r| r.key == key) { let on = s.reels[i].clip.still(); s.set(i, on, cx) });
            let film = box_([x, y, w, h]).id(("film", id)).opacity(p.ink)
                .children(r.image.clone().map(|i| div().size_full().bg(rgba(0x000000ff)).child(gpui::img(i).size_full().object_fit(ObjectFit::Contain))))
                .when(self.hands, |d| d.cursor_pointer().aria_label(if still { "이어서 재생" } else { "멈춤" })
                    .on_hover(cx.listener(move |s, on: &bool, _, cx| { if *on { s.over = Some(key) } else if s.over == Some(key) { s.over = None } cx.notify() }))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(toggle));
            let on = self.hands && (r.sound || p.at[2] >= 120.0 && (still || self.over == Some(key) || self.drag == Some(key)));
            let bar = on.then(|| {
                let b = bar(&p, r.sound);
                let ([left, wide], [now, end]) = (track(b[2]), r.clip.time());
                let full = if end > 0.0 { (now / end).clamp(0.0, 1.0) as f32 * wide } else { 0.0 };
                let toggle = cx.listener(move |s: &mut Player, _: &gpui::ClickEvent, _, cx| if let Some(i) = s.reels.iter().position(|r| r.key == key) { let on = s.reels[i].clip.still(); s.set(i, on, cx) });
                box_(b).id(("bar", id)).flex().items_center().px(px(4.0)).bg(rgba(BACK - 0x1a)).when(r.sound, |d| d.rounded(px(10.0)).border_1().border_color(rgba(EDGE))).text_size(px(13.0)).text_color(rgba(PALE))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(tool(if still { "play" } else { "pause" }, match (still, MAC) { (true, true) => "재생 (⌥P)", (true, _) => "재생 (Alt+P)", (_, true) => "멈춤 (⌥P)", _ => "멈춤 (Alt+P)" }, false, "", 32.0).on_click(toggle))
                    .when(left > 100.0, |d| d.child(div().ml(px(6.0)).child(format!("{} / {}", clock(now as u64), clock(end.round() as u64)))))
                    .child(box_([left, 0.0, wide, TALL]).id("track").cursor_pointer().role(gpui::Role::Slider).aria_label("재생 자리")
                        .on_mouse_down(MouseButton::Left, cx.listener(move |s, e: &MouseDownEvent, _, cx| { s.drag = Some(key); s.seek(key, f32::from(e.position.x), cx); cx.stop_propagation() }))
                        .child(box_([0.0, TALL / 2.0 - 2.0, wide, 4.0]).rounded(px(2.0)).bg(rgba(0xffffff40)).child(box_([0.0, 0.0, full, 4.0]).rounded(px(2.0)).bg(rgba(PALE))))
                        .child(box_([full - 6.0, TALL / 2.0 - 6.0, 12.0, 12.0]).rounded_full().bg(rgba(PALE))))
                    .child(div().absolute().right(px(5.0)).child(tool(if mute { "mute" } else { "sound" }, if mute { "소리 켜기" } else { "소리 끄기" }, false, "", 32.0)
                        .on_click(cx.listener(|s, _, _, cx| { s.mute = !s.mute; for r in &s.reels { r.clip.mute(s.mute) } cx.notify() }))))
            });
            Some(div().child(film).children(bar))
        }).collect();
        // 끄는 동안에는 막대를 벗어나도 따라온다.
        let hold = self.drag.map(|key| div().id("hold").absolute().inset_0().occlude().cursor_pointer()
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| if e.pressed_button == Some(MouseButton::Left) { s.seek(key, f32::from(e.position.x), cx) } else { s.drag = None; cx.notify() }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, cx| { s.drag = None; cx.stop_propagation(); cx.notify() })));
        div().absolute().inset_0().size_full().children(kids).children(hold)
    }
}

#[cfg(test)]
impl Player { /** 자리마다 트는 중인지 */ pub fn playing(&self) -> Vec<(Key, bool)> { self.reels.iter().map(|r| (r.key, !r.clip.still())).collect() } }

#[cfg(test)]
#[test]
fn bars_stay_on_the_slide() {
    let page = [0.0, 0.0, 960.0, 540.0];
    let place = |at| Place { at, page, ink: 1.0 };
    assert_eq!(bar(&place([100.0, 100.0, 400.0, 200.0]), false), [100.0, 260.0, 400.0, 40.0]);
    assert_eq!([bar(&place([0.0, 100.0, 50.0, 50.0]), true), bar(&place([900.0, 480.0, 50.0, 50.0]), true)], [[0.0, 156.0, 300.0, 40.0], [660.0, 434.0, 300.0, 40.0]]);
    assert_eq!((track(400.0), track(200.0)), ([142.0, 212.0], [46.0, 108.0]));
}
