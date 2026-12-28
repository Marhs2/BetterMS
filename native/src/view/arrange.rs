//! 도형 정렬: 줄 맞추고 돌리고 뒤집고 묶고 푸는 일

use super::slide::hull;
use super::*;
use serde_json::{json, Value};

/// 돌리는 손잡이의 번호. 0부터 7은 크기를 바꾼다.
pub(super) const SPIN: usize = 8;
const ALIGNS: [(&str, &str); 8] = [("도형 왼쪽 맞춤", "left"), ("도형 가운데 맞춤", "center"), ("도형 오른쪽 맞춤", "right"), ("도형 위쪽 맞춤", "top"), ("도형 중간 맞춤", "middle"), ("도형 아래쪽 맞춤", "bottom"), ("가로 간격 같게", "across"), ("세로 간격 같게", "down")];

/// 보이는 각도
pub(super) fn angle(t: [f32; 6]) -> f32 { t[1].atan2(t[0]).to_degrees() }
/// `deg`만큼 더 돌린 셈. 옮기는 것은 `slide::turned`가 다시 맞춘다.
pub(super) fn spun(t: [f32; 6], deg: f32) -> [f32; 6] {
    let (s, c) = deg.to_radians().sin_cos();
    [c * t[0] - s * t[1], s * t[0] + c * t[1], c * t[2] - s * t[3], s * t[2] + c * t[3], t[4], t[5]]
}

/// 상자 [왼쪽, 위, 오른쪽, 아래]들을 `way`로 맞출 때 저마다 옮길 만큼. 하나뿐이면 쪽에 맞춘다.
fn lined(l: &[[f32; 4]], page: [f32; 2], way: &str) -> Vec<[f32; 2]> {
    let i = matches!(way, "top" | "middle" | "bottom" | "down") as usize;
    let (a, b) = if l.len() == 1 { (0.0, page[i]) } else { (l.iter().map(|h| h[i]).fold(f32::MAX, f32::min), l.iter().map(|h| h[i + 2]).fold(f32::MIN, f32::max)) };
    let mut by = vec![0.0; l.len()];
    if matches!(way, "across" | "down") {
        // 가운데의 차례대로 놓고 사이를 똑같이 나눈다.
        let mut order: Vec<usize> = (0..l.len()).collect();
        order.sort_by(|x, y| (l[*x][i] + l[*x][i + 2]).total_cmp(&(l[*y][i] + l[*y][i + 2])));
        let gap = (b - a - l.iter().map(|h| h[i + 2] - h[i]).sum::<f32>()) / (l.len().max(2) - 1) as f32;
        let mut at = a;
        for k in order { by[k] = at - l[k][i]; at += l[k][i + 2] - l[k][i] + gap }
    } else {
        for (by, h) in by.iter_mut().zip(l) { *by = match way { "left" | "top" => a - h[i], "right" | "bottom" => b - h[i + 2], _ => (a + b - h[i] - h[i + 2]) / 2.0 } }
    }
    by.into_iter().map(|b| if i == 0 { [b, 0.0] } else { [0.0, b] }).collect()
}

impl View {
    /// 쪽을 다시 놓는 중이면 다 놓은 뒤에 한다. 고른 것의 자리를 아직 모른다.
    pub(super) fn when_laid(&mut self, f: impl FnOnce(&mut View, &mut Context<View>) + 'static, cx: &mut Context<Self>) {
        if self.edit.stale { self.edit.held.push_back(super::word::Held::Do(Box::new(f))) } else { f(self, cx) }
    }
    pub(super) fn align(&mut self, way: &str, cx: &mut Context<Self>) {
        let Some(d) = self.pages.clone() else { return };
        let l = self.picks(&d);
        let Some(page) = d.pages.get(self.edit.picked.slide).filter(|_| !l.is_empty()) else { return };
        let by = lined(&l.iter().map(|f| hull(f.turn, f.at)).collect::<Vec<_>>(), [page.w, page.h], way);
        let to: Vec<_> = l.iter().zip(by).map(|(f, b)| [f.at[0] + b[0], f.at[1] + b[1], f.at[2], f.at[3]]).collect();
        self.shapes(json!({ "do": "move", "boxes": to }), cx);
    }
    /// 돌리고 뒤집고 묶는 일. 레이아웃에서 자리를 물려받은 도형은 엔진이 자리를 모르므로 보이는 것을 함께 알린다.
    pub(super) fn arrange(&mut self, mut ask: Value, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.pages.clone() else { return false };
        let l = self.picks(&d);
        (ask["boxes"], ask["turns"]) = (json!(l.iter().map(|f| f.at).collect::<Vec<_>>()), json!(l.iter().map(|f| angle(f.turn)).collect::<Vec<_>>()));
        self.shapes(ask, cx)
    }

    pub(super) fn arrange_commands(&self, me: &Entity<View>) -> Vec<Cmd> {
        let writing = self.writing();
        let n = if writing { 0 } else { self.edit.picked.l.len() };
        let group = n > 0 && self.pages.as_ref().is_some_and(|d| self.picks(d).iter().any(|f| f.kind == "grpSp"));
        let one = |name: &'static str, key: &'static str, v: Value, off: bool| Cmd::new(name, if writing { "" } else { key }, act(me, move |s, _, cx| { let v = v.clone(); s.when_laid(|s, cx| { s.arrange(v, cx); }, cx) })).of("도형").off(off);
        let mut l: Vec<Cmd> = ALIGNS.iter().map(|&(name, way)| Cmd::new(name, "", act(me, move |s, _, cx| s.when_laid(move |s, cx| s.align(way, cx), cx))).of("도형").off(n == 0 || n < 3 && matches!(way, "across" | "down"))).collect();
        l.extend([
            one("왼쪽으로 90도 돌리기", "", json!({ "do": "turn", "by": -90 }), n == 0), one("오른쪽으로 90도 돌리기", "", json!({ "do": "turn", "by": 90 }), n == 0),
            one("좌우 뒤집기", "", json!({ "do": "flip", "way": "h" }), n == 0), one("상하 뒤집기", "", json!({ "do": "flip", "way": "v" }), n == 0),
            one("도형 묶기", "Ctrl+G", json!({ "do": "group" }), n < 2), one("도형 묶음 풀기", "Ctrl+Shift+G", json!({ "do": "ungroup" }), !group),
        ]);
        l
    }
    /// 도구 줄과 오른쪽 단추 메뉴에서 펼치는 것
    pub(super) fn arrange_list(&self, me: &Entity<View>) -> Vec<Cmd> {
        let mut l: Vec<Cmd> = self.shape_commands(me).into_iter().filter(|c| *c.name != *"도형 삭제").collect();
        for (i, c) in l.iter().position(|c| *c.name == *ALIGNS[0].0).into_iter().chain(l.iter().position(|c| *c.name == *"왼쪽으로 90도 돌리기")).chain(l.iter().position(|c| *c.name == *"도형 묶기")).enumerate().map(|(k, i)| (i + k, Cmd::line())).collect::<Vec<_>>() { l.insert(i, c) }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_up() {
        let l = [[10.0, 0.0, 30.0, 10.0], [90.0, 20.0, 100.0, 60.0], [40.0, 5.0, 50.0, 25.0]];
        assert_eq!(lined(&l, [200.0, 100.0], "right"), [[70.0, 0.0], [0.0, 0.0], [50.0, 0.0]]);
        assert_eq!(lined(&l, [200.0, 100.0], "middle"), [[0.0, 25.0], [0.0, -10.0], [0.0, 15.0]]);
        // 10~30, 55~65, 90~100
        assert_eq!(lined(&l, [200.0, 100.0], "across"), [[0.0, 0.0], [0.0, 0.0], [15.0, 0.0]]);
        assert_eq!(lined(&l[..1], [200.0, 100.0], "center"), [[80.0, 0.0]]);
        assert!((angle(spun(spun([1.0, 0.0, 0.0, 1.0, 5.0, 5.0], 40.0), -70.0)) + 30.0).abs() < 1e-3);
    }
}
