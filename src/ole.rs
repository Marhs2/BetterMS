//! OLE 복합 파일(CFB): 한글 5.0 문서를 담는 그릇. 읽기만 한다.
//! 잘리거나 고리가 진 파일도 읽을 수 있는 데까지 읽고 끝난다.

use std::collections::HashMap;

pub const MAGIC: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
/// 이 값부터는 섹터 번호가 아니라 "끝", "빈 자리" 같은 표시다.
const LAST: u32 = 0xffff_fffa;

pub struct Ole {
    bytes: Vec<u8>,
    shift: u32,
    mini_shift: u32,
    cutoff: u64,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    mini: Vec<u8>,
    /// 소문자로 쓴 경로 → (첫 섹터, 크기)
    files: HashMap<String, (u32, u64)>,
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(u32::MAX, |b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn words(b: &[u8]) -> impl Iterator<Item = u32> + '_ {
    b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap()))
}

/// 사슬을 따라 조각을 잇는다. 고리가 있어도 조각의 수를 넘기지 않는다.
fn chain<'a>(fat: &[u32], start: u32, size: u64, piece: impl Fn(u32) -> Option<&'a [u8]>) -> Vec<u8> {
    let (mut out, mut at) = (vec![], start);
    for _ in 0..fat.len() {
        if at >= LAST || out.len() as u64 >= size {
            break;
        }
        let Some(p) = piece(at) else { break };
        out.extend_from_slice(p);
        at = fat.get(at as usize).copied().unwrap_or(LAST);
    }
    out.truncate(size.min(usize::MAX as u64) as usize);
    out
}

impl Ole {
    pub fn open(bytes: Vec<u8>) -> Option<Ole> {
        if !bytes.starts_with(MAGIC) || bytes.len() < 512 {
            return None;
        }
        let (shift, mini_shift) = (bytes[30] as u32, bytes[32] as u32);
        if !matches!(shift, 9 | 12) || !(4..=9).contains(&mini_shift) {
            return None;
        }
        let mut o = Ole { shift, mini_shift, cutoff: u32_at(&bytes, 56) as u64, bytes, fat: vec![], mini_fat: vec![], mini: vec![], files: HashMap::new() };
        let count = o.bytes.len() >> shift;

        // FAT이 놓인 섹터의 목록(DIFAT): 앞의 109개는 머리에, 나머지는 사슬로 이어진다.
        let mut list: Vec<u32> = words(&o.bytes[76..512]).collect();
        let mut next = u32_at(&o.bytes, 68);
        while let Some(s) = o.sector(next).filter(|_| list.len() <= count) {
            let mut w: Vec<u32> = words(s).collect();
            next = w.pop()?;
            list.append(&mut w);
        }
        for s in list.into_iter().filter(|s| *s < LAST).take(count) {
            let part: Vec<u32> = o.sector(s).map(|s| words(s).collect()).unwrap_or_default();
            o.fat.extend(part);
        }
        o.fat.truncate(count);
        o.mini_fat = words(&o.sectors(u32_at(&o.bytes, 60), u64::MAX)).collect();

        let dir = o.sectors(u32_at(&o.bytes, 48), u64::MAX);
        let entry = |i: u32| dir.get((i as usize).checked_mul(128)?..)?.get(..128);
        let place = |e: &[u8]| (u32_at(e, 116), if shift == 9 { u32_at(e, 120) as u64 } else { u64::from_le_bytes(e[120..128].try_into().unwrap()) });
        let root = entry(0)?;
        let (start, size) = place(root);
        o.mini = o.sectors(start, size);

        let mut seen = vec![false; dir.len() / 128];
        let mut todo = vec![(u32_at(root, 76), String::new())];
        while let Some((i, at)) = todo.pop() {
            let Some(e) = entry(i) else { continue };
            if std::mem::replace(&mut seen[i as usize], true) {
                continue;
            }
            let len = (u16::from_le_bytes([e[64], e[65]]) as usize).clamp(2, 64) - 2;
            let name: Vec<u16> = e[..len].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let path = format!("{at}{}", String::from_utf16_lossy(&name).to_lowercase());
            todo.push((u32_at(e, 68), at.clone()));
            todo.push((u32_at(e, 72), at));
            match e[66] {
                1 => todo.push((u32_at(e, 76), path + "/")),
                2 => {
                    o.files.insert(path, place(e));
                }
                _ => {}
            }
        }
        Some(o)
    }

    fn sector(&self, i: u32) -> Option<&[u8]> {
        let at = (i as usize).checked_add(1)?.checked_mul(1 << self.shift)?;
        // 마지막 섹터는 파일이 끝나 짧을 수 있다.
        self.bytes.get(at..(at + (1 << self.shift)).min(self.bytes.len())).filter(|s| !s.is_empty())
    }

    fn sectors(&self, start: u32, size: u64) -> Vec<u8> {
        chain(&self.fat, start, size, |i| self.sector(i))
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let &(start, size) = self.files.get(&path.to_lowercase())?;
        if size >= self.cutoff {
            return Some(self.sectors(start, size));
        }
        let len = 1usize << self.mini_shift;
        Some(chain(&self.mini_fat, start, size, |i| {
            let at = (i as usize).checked_mul(len)?;
            self.mini.get(at..(at + len).min(self.mini.len()))
        }))
    }

    pub fn has(&self, path: &str) -> bool {
        self.files.contains_key(&path.to_lowercase())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 시험용 복합 파일. `folder/name` 꼴의 경로는 한 단계까지만 쓴다.
    pub fn build(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        const FREE: u32 = u32::MAX;
        const END: u32 = 0xffff_fffe;
        let (mut body, mut fat): (Vec<u8>, Vec<u32>) = (vec![], vec![]);
        let mut put = |data: &[u8]| {
            let n = data.len().div_ceil(512).max(1);
            let at = fat.len() as u32;
            fat.extend((1..=n as u32).map(|i| if i == n as u32 { END } else { at + i }));
            body.extend_from_slice(data);
            body.resize(fat.len() * 512, 0);
            at
        };
        // 이름, 종류, 다음 형제, 첫 자식, 첫 섹터, 크기
        let mut dir: Vec<(String, u8, u32, u32, u32, u32)> = vec![("Root Entry".into(), 5, FREE, FREE, END, 0)];
        let link = |dir: &mut Vec<(String, u8, u32, u32, u32, u32)>, up: usize, name: &str, kind: u8, at: u32, size: u32| {
            let next = dir[up].3;
            dir.push((name.into(), kind, next, FREE, at, size));
            dir[up].3 = dir.len() as u32 - 1;
            dir.len() - 1
        };
        for (path, data) in files {
            let (up, name) = match path.split_once('/') {
                Some((f, n)) => (dir.iter().position(|d| d.0 == f).unwrap_or_else(|| link(&mut dir, 0, f, 1, 0, 0)), n),
                None => (0, *path),
            };
            let at = put(data);
            link(&mut dir, up, name, 2, at, data.len() as u32);
        }
        let mut list = vec![];
        for (name, kind, next, child, at, size) in &dir {
            let mut e = vec![0u8; 128];
            let n: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            e[..n.len()].copy_from_slice(&n);
            e[64] = n.len() as u8 + 2;
            e[66] = *kind;
            for (i, v) in [(68, FREE), (72, *next), (76, *child), (116, *at), (120, *size)] {
                e[i..i + 4].copy_from_slice(&v.to_le_bytes());
            }
            list.extend(e);
        }
        let dir_at = put(&list);
        let fat_at = fat.len();
        let fat_len = (fat_at + 1).div_ceil(127);
        fat.extend(vec![0xffff_fffd; fat_len]);
        fat.resize(fat.len().next_multiple_of(128), FREE);
        let mut out = vec![0u8; 512];
        out[..8].copy_from_slice(MAGIC);
        (out[30], out[32]) = (9, 6);
        // 짧은 흐름도 큰 섹터에 두어 작은 섹터 표가 필요 없게 한다.
        for (i, v) in [(44, fat_len as u32), (48, dir_at), (56, 0), (60, END), (68, END)] {
            out[i..i + 4].copy_from_slice(&v.to_le_bytes());
        }
        out[76..512].fill(0xff);
        for i in 0..fat_len {
            out[76 + i * 4..80 + i * 4].copy_from_slice(&((fat_at + i) as u32).to_le_bytes());
        }
        out.extend(body);
        out.extend(fat.iter().flat_map(|f| f.to_le_bytes()));
        out
    }

    #[test]
    fn reads_streams_and_survives_damage() {
        let long: Vec<u8> = (0..70_000u32).map(|i| i as u8).collect();
        let file = build(&[("FileHeader", b"head".to_vec()), ("BodyText/Section0", long.clone()), ("BodyText/Section1", vec![7; 3])]);
        let o = Ole::open(file.clone()).unwrap();
        assert_eq!(o.read("bodytext/section0"), Some(long));
        assert_eq!((o.read("FileHeader"), o.read("BodyText/Section1")), (Some(b"head".to_vec()), Some(vec![7; 3])));
        assert!(!o.has("BodyText/Section2"));
        // 사슬이 자기 자신을 가리켜도 끝난다.
        let mut ring = file.clone();
        let fat = file.len() - 1024;
        ring[fat..].chunks_exact_mut(4).for_each(|c| c.copy_from_slice(&0u32.to_le_bytes()));
        for cut in (0..file.len()).step_by(997) {
            let _ = Ole::open(file[..cut].to_vec()).map(|o| o.read("BodyText/Section0"));
        }
        let _ = Ole::open(ring).map(|o| o.read("BodyText/Section0"));
    }
}
