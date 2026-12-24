//! 지난번 창 자리를 지금 있는 모니터에 맞춘다. 어느 OS에서나 시험할 수 있게 숫자만 다룬다.
use serde_json::{json, Value};

/// 화면 픽셀로 적은 [왼쪽, 위, 폭, 높이]
pub type Rect = [i64; 4];

/// 가장 작은 창 크기 (배율 1 기준)
pub const MIN: (f64, f64) = (720., 480.);

/// 모니터에서 작업 표시줄을 뺀 자리와 배율 (1 = 100%)
pub struct Screen {
    pub work: Rect,
    pub scale: f64,
}

#[derive(Debug, PartialEq)]
pub struct Place {
    pub rect: Rect,
    pub scale: f64,
    pub max: bool,
}

impl Place {
    pub fn read(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let n = |i: usize| v["rect"][i].as_i64().filter(|n| n.abs() < 100_000);
        let scale = v["scale"].as_f64().filter(|s| (0.5..=10.).contains(s))?;
        Some(Place { rect: [n(0)?, n(1)?, n(2)?, n(3)?], scale, max: v["max"] == true })
    }

    pub fn write(&self) -> String {
        json!({ "rect": self.rect, "scale": self.scale, "max": self.max }).to_string()
    }

    /// 가장 많이 걸친 모니터 안으로 옮긴다. 그 모니터가 없어졌으면 첫 모니터 가운데로 간다.
    pub fn fit(&self, screens: &[Screen]) -> Option<Rect> {
        let [x, y, w, h] = self.rect;
        let (mut on, mut seen) = (screens.first()?, 0);
        for s in screens {
            let [sx, sy, sw, sh] = s.work;
            let area = ((x + w).min(sx + sw) - x.max(sx)).max(0) * ((y + h).min(sy + sh) - y.max(sy)).max(0);
            if area > seen {
                (on, seen) = (s, area);
            }
        }
        // 창 양옆과 아래에는 보이지 않는 테두리가 있어, 화면 끝에 붙인 창은 그만큼 바깥으로 나간다.
        let edge = (8. * on.scale) as i64;
        let [ax, ay, aw, ah] = [on.work[0] - edge, on.work[1], on.work[2] + 2 * edge, on.work[3] + edge];
        let size = |n: i64, min: f64, room: i64| ((n as f64 * on.scale / self.scale) as i64).max((min * on.scale) as i64).min(room);
        let (w, h) = (size(w, MIN.0, aw), size(h, MIN.1, ah));
        Some(if seen > 0 {
            [x.clamp(ax, ax + aw - w), y.clamp(ay, ay + ah - h), w, h]
        } else {
            [ax + (aw - w) / 2, ay + (ah - h) / 2, w, h]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FHD: Screen = Screen { work: [0, 0, 1920, 1040], scale: 1. };
    const RIGHT: Screen = Screen { work: [1920, 0, 1920, 1040], scale: 1. };

    fn fit(rect: Rect, screens: &[Screen]) -> Rect {
        Place { rect, scale: 1., max: false }.fit(screens).unwrap()
    }

    #[test]
    fn 보이는_창은_그대로_둔다() {
        assert_eq!(fit([200, 100, 1280, 820], &[FHD, RIGHT]), [200, 100, 1280, 820]);
        assert_eq!(fit([2000, 50, 1000, 700], &[FHD, RIGHT]), [2000, 50, 1000, 700]);
        // 왼쪽 절반에 붙인 창
        assert_eq!(fit([-7, 0, 974, 1047], &[FHD]), [-7, 0, 974, 1047]);
        // 두 모니터에 걸친 창은 더 많이 걸친 쪽으로
        assert_eq!(fit([1820, 0, 1000, 700], &[FHD, RIGHT]), [1912, 0, 1000, 700]);
    }

    #[test]
    fn 모니터가_없어지면_첫_모니터_가운데로_온다() {
        assert_eq!(fit([2000, 50, 1000, 700], &[FHD]), [460, 174, 1000, 700]);
        assert_eq!(fit([-1900, -900, 1000, 700], &[FHD]), [460, 174, 1000, 700]);
        assert_eq!(Place { rect: [0, 0, 1, 1], scale: 1., max: false }.fit(&[]), None);
    }

    #[test]
    fn 화면_밖으로_나가거나_더_큰_창은_줄여서_넣는다() {
        assert_eq!(fit([1500, 900, 1280, 820], &[FHD]), [648, 228, 1280, 820]);
        assert_eq!(fit([0, 0, 4000, 3000], &[FHD]), [-8, 0, 1936, 1048]);
        assert_eq!(fit([10, 10, 5, 5], &[FHD]), [10, 10, 720, 480]);
        // 가장 작은 크기보다 좁은 화면
        assert_eq!(fit([0, 0, 900, 700], &[Screen { work: [0, 0, 640, 400], scale: 1. }]), [-8, 0, 656, 408]);
    }

    #[test]
    fn 배율이_바뀌면_보이는_크기를_지킨다() {
        let big = Screen { work: [0, 0, 3840, 2080], scale: 2. };
        assert_eq!(fit([200, 100, 1000, 700], &[big]), [200, 100, 2000, 1400]);
        let back = Place { rect: [200, 100, 2000, 1400], scale: 2., max: true };
        assert_eq!(back.fit(&[FHD]), Some([200, 100, 1000, 700]));
    }

    #[test]
    fn 적은_대로_읽고_망가진_파일은_버린다() {
        let p = Place { rect: [-7, 0, 974, 1047], scale: 1.25, max: true };
        assert_eq!(Place::read(&p.write()), Some(p));
        for bad in ["", "null", "[]", r#"{"rect":[1,2,3],"scale":1}"#, r#"{"rect":[0,0,9,9],"scale":0}"#, r#"{"rect":[0,0,9223372036854775807,9],"scale":1}"#] {
            assert_eq!(Place::read(bad), None, "{bad}");
        }
    }
}
