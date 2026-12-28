//! 발표에 쓰는 것: 노트와 전환, 누를 때마다 일어나는 일, 그때 조각마다의 모습

use super::Goal;
use serde::Deserialize;

/// 움직임이 도형의 일부만 가리킬 때: 바탕(`"bg"`)이거나 문단의 처음과 끝
#[derive(Clone, Deserialize, PartialEq, Debug)]
#[serde(untagged)]
pub enum Bit { Back(String), Paras([f32; 2]) }

/// 움직임 하나. 뜻은 엔진의 `pptx::Fx`에 적혀 있다.
#[derive(Clone, Deserialize, PartialEq, Debug)]
pub struct Fx { pub s: String, #[serde(default)] pub p: Option<Bit>, #[serde(rename = "do")] pub act: String, #[serde(default)] pub fx: String, #[serde(default)] pub from: u32, #[serde(default)] pub at: f32, #[serde(default)] pub ms: f32, #[serde(default)] pub to: [f32; 2] }

/// 슬라이드에 남긴 메모
#[derive(Clone, Deserialize)]
pub struct Word { pub who: String, #[serde(default)] pub when: Option<String>, pub text: String, #[serde(default)] pub re: bool }

/// 따로 움직이는 조각이 어디에 속하는지: 바깥부터의 도형들, 몇 번째 문단인지, 도형의 바탕인지
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Piece { pub boxes: Vec<String>, pub para: Option<u32>, pub back: bool }

/// 슬라이드 한 장에서 그림과 글 말고 발표에 쓰는 것
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Talk {
    pub title: String,
    /// 문서 안에서의 이름. 링크가 이것으로 가리킨다.
    pub part: String,
    pub hidden: bool,
    pub notes: String,
    pub steps: Vec<Vec<Fx>>,
    /// 첫 단계가 누르지 않아도 시작한다.
    pub auto: bool,
    /// `cut`, `fade`, `push-방향`, `over-방향`, `wipe-방향`. 비었으면 문서에 없는 것이다.
    pub trans: String,
    pub comments: Vec<Word>,
    /// `Slice::who`가 1부터 센다.
    #[serde(skip)]
    pub pieces: Vec<Piece>,
    /// 도형에 걸린 링크: 속한 조각, 자리, 갈 곳
    #[serde(skip)]
    pub hot: Vec<(u32, [f32; 4], Goal)>,
}

/// 조각이 지금 보이는 모습. `at`은 슬라이드 크기에 대한 비율이고 `cut`은 위, 오른쪽, 아래, 왼쪽에서 가린 비율이다.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose { pub ink: f32, pub at: [f32; 2], pub cut: [f32; 4], pub big: f32, /** 가리거나 키울 때 기준이 되는 껍질 */ pub of: usize }
pub const HERE: Pose = Pose { ink: 1.0, at: [0.0; 2], cut: [0.0; 4], big: 1.0, of: 0 };

/// 보통 끝으로 갈수록 느려지는 움직임. CSS의 cubic-bezier(.2,.8,.2,1)과 같다.
pub fn ease(x: f32) -> f32 {
    let bez = |a: f32, b: f32, t: f32| { let u = 1.0 - t; 3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..20 { let t = (lo + hi) / 2.0; if bez(0.2, 0.2, t) < x { lo = t } else { hi = t } }
    if x <= 0.0 { 0.0 } else if x >= 1.0 { 1.0 } else { bez(0.8, 1.0, lo) }
}

impl Fx {
    fn long(&self) -> f32 { if self.fx == "appear" { 1.0 } else { self.ms.clamp(150.0, 1000.0) } }
    pub fn end(&self) -> f32 { self.at + self.long() }
}

impl Piece {
    /// 움직임이 이 조각을 움직이면, 조각의 어느 껍질인지. 껍질마다 보이고 말고가 따로다.
    fn shell(&self, f: &Fx) -> Option<usize> {
        let i = self.boxes.iter().position(|b| *b == f.s)?;
        let last = i + 1 == self.boxes.len();
        match &f.p {
            None => Some(i),
            Some(Bit::Back(_)) => (last && self.back).then_some(self.boxes.len()),
            Some(Bit::Paras([a, b])) => (last && self.para.is_some_and(|p| (*a..=*b).contains(&(p as f32)))).then_some(self.boxes.len()),
        }
    }
}

impl Talk {
    /// 들어올 때 이미 지난 단계 수
    pub fn floor(&self) -> usize { (self.auto && !self.steps.is_empty()) as usize }

    /// `n`번째 단계까지 지난 뒤의 모습. 늘 처음부터 다시 셈한다. `ms`가 있으면 마지막 단계가 그만큼 흘렀을 때이다.
    pub fn pose(&self, who: u32, n: usize, ms: Option<f32>) -> Pose {
        let Some(p) = self.pieces.get((who as usize).wrapping_sub(1)) else { return HERE };
        let shells = p.boxes.len() + 1;
        let (mut on, mut to, mut o) = (vec![None; shells], vec![[0.0; 2]; shells], HERE);
        for (i, step) in self.steps.iter().enumerate() {
            for f in step {
                let Some(k) = p.shell(f) else { continue };
                let run = ms.filter(|_| i + 1 == n).map(|ms| (ms - f.at) / f.long()).filter(|x| *x < 1.0);
                // 0은 아직 움직이기 전, 1은 다 움직인 뒤
                let x = run.map(ease);
                match f.act.as_str() {
                    "in" | "out" => {
                        let show = f.act == "in";
                        let now = on[k].get_or_insert(!show);
                        if i >= n { continue }
                        *now = show || x.is_some();
                        let Some(x) = x.map(|x| if show { 1.0 - x } else { x }) else { continue };
                        let side = |a: u32, b: u32| (f.from & a != 0) as i32 as f32 - (f.from & b != 0) as i32 as f32;
                        let dx = side(2, 8);
                        let dy = match side(4, 1) { 0.0 if dx == 0.0 => 1.0, y => y };
                        match f.fx.as_str() {
                            "fly" => o.at = [o.at[0] + dx * x, o.at[1] + dy * x],
                            // 나갈 때는 그쪽부터 지워진다.
                            "wipe" => { let (dx, dy) = if show { (dx, dy) } else { (-dx, -dy) }; o.of = k; for (c, hide) in o.cut.iter_mut().zip([dy > 0.0, dx < 0.0, dy < 0.0, dx > 0.0]) { if hide { *c = c.max(x) } } }
                            _ => o.ink *= 1.0 - x,
                        }
                    }
                    "mv" if i < n => { let (a, x) = (to[k], x.unwrap_or(1.0)); to[k] = [0, 1].map(|i| a[i] + (f.to[i] - a[i]) * x) }
                    "em" if i < n && f.fx == "grow" => { o.of = k; o.big *= 1.0 + (f.to[0].max(f.to[1]) - 1.0) * x.unwrap_or(1.0) }
                    // shortcut: 다른 강조는 색이나 모양을 그대로 따르지 않고 한 번 도드라지기만 한다. 강조가 뜻을 담는 문서가 많으면 종류별로 나눈다.
                    "em" if i < n => if let Some(r) = run.filter(|r| *r > 0.0) { o.of = k; o.big *= 1.0 + 0.07 * if r < 0.5 { ease(r * 2.0) } else { 1.0 - ease(r * 2.0 - 1.0) } },
                    _ => {}
                }
            }
        }
        if on.contains(&Some(false)) { o.ink = 0.0 }
        for t in to { o.at = [o.at[0] + t[0], o.at[1] + t[1]] }
        o
    }
    /// `who`의 `of`번째 껍질 안에 `other`도 드는지
    pub fn mates(&self, who: u32, of: usize, other: u32) -> bool {
        let get = |w: u32| self.pieces.get((w as usize).wrapping_sub(1));
        let (Some(a), Some(b)) = (get(who), get(other)) else { return false };
        if of == a.boxes.len() { a == b } else { b.boxes.starts_with(&a.boxes[..=of]) }
    }
    /// 한 단계의 움직임이 모두 끝나는 때
    pub fn long(&self, step: usize) -> f32 { self.steps.get(step).into_iter().flatten().map(Fx::end).fold(0.0, f32::max) }
}

/// 숨기지 않은 앞이나 뒤의 슬라이드
pub fn beyond(l: &[Talk], at: usize, by: i32) -> Option<usize> {
    if by > 0 { (at + 1..l.len()).find(|i| !l[*i].hidden) } else { (0..at.min(l.len())).rev().find(|i| !l[*i].hidden) }
}

/// 링크가 가리키는 슬라이드. `None`은 발표를 끝내는 링크, `Some(None)`은 없는 슬라이드다.
pub fn aim(l: &[Talk], go: &str, at: usize, was: usize) -> Option<Option<usize>> {
    Some(Some(match go {
        "next" => beyond(l, at, 1).unwrap_or(at),
        "prev" => beyond(l, at, -1).unwrap_or(at),
        "first" => l.iter().position(|s| !s.hidden).unwrap_or(0),
        "last" => l.iter().rposition(|s| !s.hidden).unwrap_or(l.len().saturating_sub(1)),
        "back" => was,
        "end" => return None,
        part => match l.iter().position(|s| s.part == part) { Some(i) => i, None => return Some(None) },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk(steps: serde_json::Value, pieces: Vec<Piece>) -> Talk { Talk { pieces, ..serde_json::from_value(serde_json::json!({ "steps": steps })).unwrap() } }
    fn piece(b: &[&str], para: Option<u32>, back: bool) -> Piece { Piece { boxes: b.iter().map(|b| b.to_string()).collect(), para, back } }

    #[test]
    fn steps_show_hide_and_move() {
        let t = talk(serde_json::json!([
            [{ "s": "2", "p": null, "do": "in", "fx": "fly", "from": 8, "at": 100.0, "ms": 500.0, "to": [0.0, 0.0] }],
            [{ "s": "2", "p": [1.0, 2.0], "do": "in", "fx": "fade", "ms": 500.0 }, { "s": "9", "p": null, "do": "mv", "ms": 500.0, "to": [0.5, 0.0] }],
            [{ "s": "2", "p": "bg", "do": "out", "fx": "wipe", "from": 1, "ms": 500.0 }, { "s": "9", "p": null, "do": "em", "ms": 500.0 }],
        ]), vec![piece(&["2"], None, true), piece(&["2"], Some(0), false), piece(&["2"], Some(1), false), piece(&["9", "3"], None, false)]);
        let ink = |n| [1, 2, 3, 4].map(|w| t.pose(w, n, None).ink);
        assert_eq!([ink(0), ink(1), ink(2), ink(3)], [[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0], [0.0, 1.0, 1.0, 1.0]]);
        assert_eq!((t.pose(0, 0, None), t.pose(4, 2, None).at, t.pose(4, 1, None).at), (HERE, [0.5, 0.0], [0.0, 0.0]));
        // 기다리는 동안은 밖에 있고, 끝나면 제자리다.
        assert_eq!((t.pose(1, 1, Some(50.0)).at, t.pose(1, 1, Some(600.0)), t.long(0)), ([-1.0, 0.0], HERE, 600.0));
        let mid = t.pose(1, 3, Some(250.0));
        assert!(mid.ink == 1.0 && mid.cut[0] > 0.5 && mid.cut[0] < 1.0 && mid.cut[2] == 0.0, "{mid:?}");
        assert_eq!([t.mates(1, 0, 2), t.mates(1, 1, 2), t.mates(4, 0, 1), t.mates(0, 0, 0)], [true, false, false, false]);
        assert!(t.pose(4, 3, Some(250.0)).big > 1.06 && t.pose(4, 3, Some(500.0)).big == 1.0);
        // 커지는 강조는 커진 채로 남는다.
        let t = talk(serde_json::json!([[{ "s": "2", "do": "em", "fx": "grow", "ms": 500.0, "to": [1.5, 1.5] }], []]), vec![piece(&["2"], None, false)]);
        assert!(t.pose(1, 0, None).big == 1.0 && t.pose(1, 1, Some(100.0)).big < 1.5 && t.pose(1, 2, None).big == 1.5);
        assert!(ease(0.0) == 0.0 && ease(1.0) == 1.0 && ease(0.3) > 0.7);
    }

    #[test]
    fn links_and_steps_skip_hidden_slides() {
        let l: Vec<Talk> = [("a", true), ("b", false), ("c", true), ("d", false)].map(|(p, hidden)| Talk { part: p.into(), hidden, ..Talk::default() }).into();
        assert_eq!((beyond(&l, 1, 1), beyond(&l, 3, 1), beyond(&l, 1, -1), beyond(&l, 3, -1)), (Some(3), None, None, Some(1)));
        assert_eq!(["next", "prev", "first", "last", "back", "end", "c", "없음"].map(|g| aim(&l, g, 1, 2)), [Some(Some(3)), Some(Some(1)), Some(Some(1)), Some(Some(3)), Some(Some(2)), None, Some(Some(2)), Some(None)]);
    }
}
