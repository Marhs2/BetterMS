use super::*;

pub fn convert(_: &Ole, _: Option<&str>) -> Res<(Vec<u8>, bool)> { Err("이 형식은 아직 열 수 없습니다. PowerPoint에서 새 형식으로 저장해 주세요.".into()) }
