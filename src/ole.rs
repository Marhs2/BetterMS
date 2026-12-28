//! OLE 복합 파일(CFB): 한글 5.0 문서를 담는 그릇.
//! 잘리거나 고리가 진 파일도 읽을 수 있는 데까지 읽고 끝난다.

use std::collections::HashMap;

pub const MAGIC: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
/// 이 값부터는 섹터 번호가 아니라 "끝", "빈 자리" 같은 표시다.
const LAST: u32 = 0xffff_fffa;

pub struct Ole {
    pub bytes: Vec<u8>,
    shift: u32,
    mini_shift: u32,
    cutoff: u64,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    mini: Vec<u8>,
    /// 소문자로 쓴 경로 → (첫 섹터, 크기)
    files: HashMap<String, (u32, u64)>,
    /// 다시 적을 때 쓰는 목록: (든 곳, 128바이트 원문). 첫째가 뿌리다.
    dir: Vec<(usize, [u8; 128])>,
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
        let mut o = Ole { shift, mini_shift, cutoff: u32_at(&bytes, 56) as u64, bytes, fat: vec![], mini_fat: vec![], mini: vec![], files: HashMap::new(), dir: vec![] };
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
        o.dir.push((0, root.try_into().unwrap()));
        let mut todo = vec![(u32_at(root, 76), String::new(), 0)];
        while let Some((i, at, up)) = todo.pop() {
            let Some(e) = entry(i) else { continue };
            if std::mem::replace(&mut seen[i as usize], true) {
                continue;
            }
            let path = format!("{at}{}", String::from_utf16_lossy(&name(e)).to_lowercase());
            todo.push((u32_at(e, 68), at.clone(), up));
            todo.push((u32_at(e, 72), at, up));
            if matches!(e[66], 1 | 2) { o.dir.push((up, e.try_into().unwrap())) }
            match e[66] {
                1 => todo.push((u32_at(e, 76), path + "/", o.dir.len() - 1)),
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

    pub fn list(&self) -> impl Iterator<Item = &String> { self.files.keys() }

    /// `new`(경로, 내용)만 바꾸거나 더해 다시 적는다. 나머지 흐름과 저장소는 이름, 종류, 때까지 그대로다.
    pub fn write(&self, new: &[(String, Vec<u8>)]) -> Vec<u8> {
        const FREE: u32 = u32::MAX;
        const END: u32 = 0xffff_fffe;
        const FAT: u32 = 0xffff_fffd;
        const DIFAT: u32 = 0xffff_fffc;
        // 작은 조각은 언제나 64바이트, 4096바이트 미만의 흐름에만 쓴다.
        let (sector, small) = (1usize << self.shift, 64);
        let mut dir = self.dir.clone();
        let make = |up: usize, text: &str, kind: u8, dir: &mut Vec<(usize, [u8; 128])>| {
            let mut e = [0u8; 128];
            let n: Vec<u8> = text.encode_utf16().take(31).flat_map(u16::to_le_bytes).collect();
            e[..n.len()].copy_from_slice(&n);
            (e[64], e[66]) = (n.len() as u8 + 2, kind);
            dir.push((up, e));
            dir.len() - 1
        };
        let find = |up: usize, text: &str, dir: &[(usize, [u8; 128])]| (1..dir.len()).find(|i| dir[*i].0 == up && String::from_utf16_lossy(&name(&dir[*i].1)).to_lowercase() == text.to_lowercase());
        for (path, _) in new.iter().filter(|n| !self.has(&n.0)) {
            let (home, text) = path.rsplit_once('/').unwrap_or(("", path));
            let up = home.split('/').filter(|h| !h.is_empty()).fold(0, |up, h| find(up, h, &dir).unwrap_or_else(|| make(up, h, 1, &mut dir)));
            make(up, text, 2, &mut dir);
        }
        let path = |mut i: usize| {
            let mut o = String::new();
            while i > 0 { o = format!("{}{}{o}", String::from_utf16_lossy(&name(&dir[i].1)).to_lowercase(), if o.is_empty() { "" } else { "/" }); i = dir[i].0 }
            o
        };

        let (mut body, mut fat, mut mini, mut mini_fat): (Vec<u8>, Vec<u32>, Vec<u8>, Vec<u32>) = Default::default();
        let link = |fat: &mut Vec<u32>, body: &mut Vec<u8>, data: &[u8], unit: usize| {
            if data.is_empty() { return END }
            let (at, n) = (fat.len() as u32, data.len().div_ceil(unit) as u32);
            fat.extend((1..=n).map(|i| if i == n { END } else { at + i }));
            body.extend_from_slice(data);
            body.resize(fat.len() * unit, 0);
            at
        };
        let mut place = vec![(END, 0u64); dir.len()];
        for i in (1..dir.len()).filter(|i| dir[*i].1[66] == 2) {
            let p = path(i);
            let data = new.iter().find(|n| n.0.to_lowercase() == p).map(|n| std::borrow::Cow::Borrowed(&n.1)).or(self.read(&p).map(std::borrow::Cow::Owned)).unwrap_or_default();
            let at = if data.len() >= 4096 { link(&mut fat, &mut body, &data, sector) } else { link(&mut mini_fat, &mut mini, &data, small) };
            place[i] = (at, data.len() as u64);
        }
        place[0] = (link(&mut fat, &mut body, &mini, sector), mini.len() as u64);
        let mini_len = (mini_fat.len() * 4).div_ceil(sector);
        mini_fat.resize(mini_len * sector / 4, FREE);
        let mini_at = link(&mut fat, &mut body, &mini_fat.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>(), sector);

        // 형제는 이름의 길이와 대문자 순서로 선 나무여야 Windows가 찾는다.
        for up in 0..dir.len() {
            let mut l: Vec<usize> = (1..dir.len()).filter(|i| dir[*i].0 == up).collect();
            let key = |i: usize| { let n = name(&dir[i].1); (n.len(), String::from_utf16_lossy(&n).to_uppercase().encode_utf16().collect::<Vec<_>>()) };
            l.sort_by_cached_key(|i| key(*i));
            let top = plant(&l, 0, l.len().max(1).ilog2(), &mut dir);
            if up == 0 || dir[up].1[66] == 1 { dir[up].1[76..80].copy_from_slice(&top.to_le_bytes()) }
        }
        // 뿌리는 검다.
        dir[0].1[67] = 1;
        let mut list = vec![];
        for (i, (_, e)) in dir.iter_mut().enumerate() {
            if i == 0 { e[68..76].fill(0xff) }
            if e[66] != 1 {
                e[116..120].copy_from_slice(&place[i].0.to_le_bytes());
                e[120..128].copy_from_slice(&place[i].1.to_le_bytes());
            }
            list.extend_from_slice(e);
        }
        while list.len() % sector != 0 {
            let mut e = [0u8; 128];
            e[68..80].fill(0xff);
            list.extend_from_slice(&e);
        }
        let dir_len = list.len() / sector;
        let dir_at = link(&mut fat, &mut body, &list, sector);

        // FAT은 자기가 놓인 섹터까지 적어야 한다.
        let per = sector / 4;
        let (mut f, mut d) = (0, 0);
        while (fat.len() + f + d).div_ceil(per) > f || f.saturating_sub(109).div_ceil(per - 1) > d {
            f = (fat.len() + f + d).div_ceil(per);
            d = f.saturating_sub(109).div_ceil(per - 1);
        }
        let fat_at = fat.len() as u32;
        fat.extend(std::iter::repeat_n(FAT, f).chain(std::iter::repeat_n(DIFAT, d)));
        fat.resize(f * per, FREE);
        let mut where_: Vec<u32> = (0..f as u32).map(|i| fat_at + i).collect();
        let more = where_.split_off(f.min(109));

        let mut out = self.bytes[..512].to_vec();
        out[76..512].fill(0xff);
        let major = if self.shift == 12 { 4 } else { 3 };
        out[24..34].copy_from_slice(&[0x3e, 0, major, 0, 0xfe, 0xff, self.shift as u8, 0, 6, 0]);
        out[56..60].copy_from_slice(&4096u32.to_le_bytes());
        let head = [(40, if self.shift == 12 { dir_len as u32 } else { 0 }), (44, f as u32), (48, dir_at), (60, if mini_len > 0 { mini_at } else { END }), (64, mini_len as u32), (68, if d > 0 { fat_at + f as u32 } else { END }), (72, d as u32)];
        for (i, v) in head.into_iter().chain(where_.iter().enumerate().map(|(i, v)| (76 + i * 4, *v))) { out[i..i + 4].copy_from_slice(&v.to_le_bytes()) }
        out.resize(sector, 0);
        out.extend(body);
        out.extend(fat.iter().flat_map(|f| f.to_le_bytes()));
        for (i, l) in more.chunks(per - 1).enumerate() {
            let next = if i + 1 < d { fat_at + (f + i) as u32 + 1 } else { END };
            out.extend(l.iter().copied().chain(std::iter::repeat(FREE)).take(per - 1).chain([next]).flat_map(u32::to_le_bytes));
        }
        out
    }
}

fn name(e: &[u8]) -> Vec<u16> {
    let len = (u16::from_le_bytes([e[64], e[65]]) as usize).clamp(2, 64) - 2;
    e[..len].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

/// 차례로 선 것들을 한가운데부터 나무로 엮고 꼭대기를 돌려준다. 맨 아래 줄만 붉으면 규칙에 맞는다.
fn plant(l: &[usize], deep: u32, last: u32, dir: &mut [(usize, [u8; 128])]) -> u32 {
    let mid = l.len() / 2;
    let Some(i) = l.get(mid).copied() else { return u32::MAX };
    let (a, b) = (plant(&l[..mid], deep + 1, last, dir), plant(&l[mid + 1..], deep + 1, last, dir));
    let e = &mut dir[i].1;
    e[67] = (deep == 0 || deep < last) as u8;
    e[68..72].copy_from_slice(&a.to_le_bytes());
    e[72..76].copy_from_slice(&b.to_le_bytes());
    i as u32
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
    fn writes_back_everything_and_what_changed() {
        let long = |n: u32| (0..n).map(|i| (i * 7) as u8).collect::<Vec<u8>>();
        let mut files = vec![("FileHeader".to_string(), long(256)), ("DocInfo".into(), long(5000)), ("빈 것".into(), vec![])];
        files.extend((0..40).map(|i| (format!("BinData/BIN{i:04X}.png"), long(i * 300))));
        let from = build(&files.iter().map(|f| (f.0.as_str(), f.1.clone())).collect::<Vec<_>>());
        let mut o = Ole::open(from).unwrap();
        // `build`는 짧은 흐름도 큰 섹터에 둔다.
        o.cutoff = 4096;
        o.bytes[56..60].copy_from_slice(&4096u32.to_le_bytes());
        let o = Ole::open(o.write(&files)).unwrap();
        let check = |o: &Ole, files: &[(String, Vec<u8>)]| {
            assert_eq!(o.files.len(), files.len());
            for (p, d) in files { assert_eq!(o.read(p).as_ref(), Some(d), "{p}") }
        };
        check(&o, &files);
        // 7MB를 넘으면 FAT의 목록이 머리에 다 들어가지 않는다.
        files[1].1 = long(9_000_000);
        files.push(("BinData/BIN00FF.jpg".into(), long(10)));
        files.push(("새 폴더/것".into(), long(4096)));
        let new: Vec<_> = [1, files.len() - 2, files.len() - 1].iter().map(|i| files[*i].clone()).collect();
        let again = Ole::open(o.write(&new)).unwrap();
        check(&again, &files);
        // 형제 나무: 왼쪽은 앞서고 오른쪽은 뒤선다. 붉은 것이 잇따르지 않고, 끝까지 검은 것의 수가 같다.
        fn walk(o: &Ole, dir: &[u8], i: u32, red: bool) -> (Vec<(usize, String)>, usize) {
            let Some(e) = dir.get(i as usize * 128..).filter(|_| i != u32::MAX) else { return (vec![], 1) };
            assert!(!(red && e[67] == 0));
            let ((mut a, x), (b, y)) = (walk(o, dir, u32_at(e, 68), e[67] == 0), walk(o, dir, u32_at(e, 72), e[67] == 0));
            assert_eq!(x, y);
            let n = name(e);
            a.push((n.len(), String::from_utf16_lossy(&n).to_uppercase()));
            a.extend(b);
            (a, x + e[67] as usize)
        }
        let dir = again.sectors(u32_at(&again.bytes, 48), u64::MAX);
        for i in (0..again.dir.len()).filter(|i| dir[i * 128 + 66] != 2) {
            let l = walk(&again, &dir, u32_at(&dir, i * 128 + 76), false).0;
            assert!(l.windows(2).all(|w| w[0] < w[1]) && !l.is_empty());
        }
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
