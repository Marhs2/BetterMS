//! 한글 5.0 이진 문서(.hwp)를 읽어 `hwp`의 문서 꼴로 옮긴다.
//! 본문은 (종류, 깊이, 길이)가 붙은 레코드의 나열이고, 깊이가 표·글상자의 속을 나타낸다.

use crate::hwp::{self, *};
use crate::hwpdraw::{arc, crop, curve, drawable, filter, group, settle, Fill, Geo, Grad, Pic, Shape, Text};
use crate::ole::Ole;
use crate::hwpx;
use crate::ooxml::Res;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;

mod body;
mod edit;
mod head;
pub use edit::Hwp;

const SIGN: &[u8] = b"HWP Document File";
const MAX_PART: u64 = 1 << 30;
/// 본문을 모두 푼 크기와 구역마다의 레코드 수. 실제 문서는 이 근처에도 가지 않는다.
const MAX_TEXT: u64 = 1 << 28;
const MAX_RECS: usize = 1 << 22;
/// 선 굵기 번호의 mm 값
const WIDTHS: [f64; 16] = [0.1, 0.12, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5, 0.6, 0.7, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0];

// 레코드 종류
const COUNTS: u16 = 17;
const BIN_DATA: u16 = 18;
const FACE: u16 = 19;
const BORDER: u16 = 20;
const CHAR: u16 = 21;
const TABS: u16 = 22;
const NUMBERS: u16 = 23;
const BULLET: u16 = 24;
const PARA_PR: u16 = 25;
const STYLE: u16 = 26;
const LOCK_KEY: u16 = 28;
const COMPAT: u16 = 30;
const PARA: u16 = 66;
const TEXT: u16 = 67;
const RUNS: u16 = 68;
const LINES: u16 = 69;
const RANGES: u16 = 70;
const CTRL: u16 = 71;
const LIST: u16 = 72;
const PAGE: u16 = 73;
const FRAME: u16 = 75;
const SHAPE: u16 = 76;
const TABLE: u16 = 77;
const LINE: u16 = 78;
const RECT: u16 = 79;
const ELLIPSE: u16 = 80;
const ARC: u16 = 81;
const POLYGON: u16 = 82;
const CURVE: u16 = 83;
const OLE: u16 = 84;
const PICTURE: u16 = 85;
const EQUATION: u16 = 88;
const TEXT_ART: u16 = 90;
const FORM: u16 = 91;
const MEMO: u16 = 93;
const VIDEO: u16 = 98;

/// 문서의 흐름과 그림
#[derive(Clone)]
struct Media {
    ole: Arc<Ole>,
    /// 소문자로 쓴 경로 → 압축되었는지
    files: HashMap<String, bool>,
    /// 고친 흐름: 압축하지 않은 내용
    new: HashMap<String, Arc<[u8]>>,
}

impl Media {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        if let Some(b) = self.new.get(path) { return Some(b.to_vec()) }
        let packed = *self.files.get(&path.to_lowercase())?;
        let raw = self.ole.read(path)?;
        Some(if packed { inflate(&raw, MAX_PART).0 } else { raw })
    }
    fn has(&self, path: &str) -> bool { self.new.contains_key(path) || self.ole.has(path) }
}

/// `seats`이면 글자마다 문서의 어디인지 적는다. 꼴은 `hwpx::open`과 같다.
pub fn open(id: u32, ole: Ole, seats: bool) -> Res<(Hwp, Value)> {
    let media = Media { ole: Arc::new(ole), files: HashMap::new(), new: HashMap::new() };
    let (media, v, whole) = show(id, media, seats)?;
    Ok((Hwp::new(id, media, whole), v))
}

/// 화면에 보일 것과, 손상된 데 없이 다 읽었는지
fn show(id: u32, media: Media, seats: bool) -> Res<(Media, Value, bool)> {
    let ole = &media.ole;
    let head = ole.read("FileHeader").filter(|h| h.starts_with(SIGN)).ok_or("한글 문서가 아니거나 파일이 손상되었습니다.")?;
    let flags = Cur(head.get(36..).unwrap_or(&[])).u32();
    if flags & 2 != 0 {
        return Err(hwp::LOCKED.into());
    }
    if flags & (1 << 4 | 1 << 8 | 1 << 10) != 0 {
        return Err("DRM이나 공인 인증서로 보호된 문서라 열 수 없습니다. 문서를 만든 곳에서 보호를 풀어 저장한 파일을 받아 주세요.".into());
    }
    let (packed, locked) = (flags & 1 != 0, flags & 4 != 0);
    let info = media.new.get("DocInfo").map(|b| b.to_vec()).or_else(|| ole.read("DocInfo").map(|b| if packed { inflate(&b, MAX_TEXT).0 } else { b })).ok_or("문서의 글자·문단 모양을 읽을 수 없습니다. 파일이 손상되었을 수 있습니다.")?;
    let mut r = Reader { media, pics: vec![], doc: Doc { id, ..Doc::default() }, sec: Section::default(), packed, seat: None, named: vec![], memos: vec![] };
    let start = r.info(&records(&info).0);

    let folder = if locked { "ViewText" } else { "BodyText" };
    let (mut room, mut whole) = (MAX_TEXT, true);
    for i in 0..1 << 16 {
        let path = format!("{folder}/Section{i}");
        let (body, cut) = if let Some(b) = r.media.new.get(&path) { (b.to_vec(), false) } else {
            let Some(raw) = r.media.ole.read(&path) else { break };
            let raw = if locked { unlock(&raw).ok_or("배포용 문서의 잠금을 풀 수 없습니다. 파일이 손상되었을 수 있습니다.")? } else { raw };
            if packed { inflate(&raw, room) } else { (raw, false) }
        };
        // 배포용 문서는 고칠 수 없으므로 자리도 알리지 않는다.
        r.seat = Some(i << hwpx::SEC).filter(|_| seats && !locked);
        room = room.saturating_sub(body.len() as u64);
        let (list, short) = records(&body);
        r.sec = Section::default();
        let mut paras = r.paras(&list);
        whole &= !(cut || short);
        if cut || short {
            // 남은 데까지는 보여 주되, 뒤가 없다는 것을 숨기지 않는다.
            let lost = Obj { inline: true, w: 36000.0, h: 3600.0, what: What::Lost("파일이 손상되어 이 뒤의 내용은 읽을 수 없음".into()), ..Obj::default() };
            paras.push(Para { runs: vec![(0, Item::Obj(Box::new(lost)))], ..Para::default() });
        }
        let sec = std::mem::take(&mut r.sec);
        r.doc.sections.push(Section { paras, ..sec });
        if room == 0 {
            break;
        }
    }
    if let Some(s) = r.doc.sections.first_mut().filter(|s| s.start.is_none()) {
        s.start = Some(start).filter(|n| *n > 1);
    }
    let mut v = hwp::view(&r.doc)?;
    if seats && !locked { v["styles"] = json!(r.named) }
    // 메모는 보기만 한다.
    for m in v.pointer_mut("/review/memos").and_then(Value::as_array_mut).into_iter().flatten() { m["id"].take(); }
    v["info"] = json!(r.media.ole.read("\u{5}HwpSummaryInformation").map(|b| summary(&b)).unwrap_or_default());
    Ok((r.media, v, whole))
}

/// 압축을 푼 것과, 끝까지 풀지 못했는지.
fn inflate(b: &[u8], max: u64) -> (Vec<u8>, bool) {
    let mut out = vec![];
    let bad = flate2::read::DeflateDecoder::new(b).take(max).read_to_end(&mut out).is_err();
    let full = out.len() as u64 >= max;
    (out, bad || full)
}

/// 배포용 문서의 본문: 첫 레코드에 감춰진 열쇠로 나머지를 AES-128 ECB로 푼다.
fn unlock(b: &[u8]) -> Option<Vec<u8>> {
    use aes::cipher::{generic_array::GenericArray, BlockDecrypt, KeyInit};
    let (first, rest) = next(b)?;
    let mut data = first.data.get(..256).filter(|_| first.tag == LOCK_KEY)?.to_vec();
    let mut seed = Cur(&data).u32();
    let mut rand = || {
        seed = seed.wrapping_mul(214013).wrapping_add(2531011);
        (seed >> 16) & 0x7fff
    };
    let (mut key, mut left) = (0, 0);
    for (i, v) in data.iter_mut().enumerate() {
        if left == 0 {
            key = rand() as u8;
            left = (rand() & 15) + 1;
        }
        if i >= 4 {
            *v ^= key;
        }
        left -= 1;
    }
    let at = 4 + (data[0] & 15) as usize;
    let aes = aes::Aes128::new(GenericArray::from_slice(&data[at..at + 16]));
    let mut out = rest.to_vec();
    for block in out.chunks_exact_mut(16) {
        aes.decrypt_block(GenericArray::from_mut_slice(block));
    }
    Some(out)
}

/// 문서 요약 정보(OLE 속성 모음)에서 글과 날짜만 꺼낸다.
fn summary(b: &[u8]) -> Vec<(&'static str, String)> {
    let at = |i: usize| Cur(b.get(i..).unwrap_or(&[]));
    let base = at(44).u32() as usize;
    let mut out = vec![];
    for i in 0..at(base + 4).u32().min(100) as usize {
        let mut c = at(base + 8 + i * 8);
        let (id, pos) = (c.u32(), base.saturating_add(c.u32() as usize));
        let name = match id {
            2 => "제목",
            3 => "주제",
            4 => "만든 사람",
            5 => "키워드",
            8 => "마지막으로 저장한 사람",
            12 => "만든 때",
            13 => "고친 때",
            _ => continue,
        };
        let mut c = at(pos);
        let text = match c.u32() {
            31 => {
                let n = c.u32().min(4096) as usize;
                c.text(n)
            }
            64 => date(c.u32() as u64 | (c.u32() as u64) << 32),
            _ => continue,
        };
        let text = text.trim_matches(['\0', ' ']).to_string();
        if !text.is_empty() {
            out.push((name, text));
        }
    }
    out
}

/// 1601년부터 센 100나노초 → 한국 시각의 날짜.
fn date(t: u64) -> String {
    let min = (t / 600_000_000).saturating_add(540);
    if t < 100_000_000_000_000_000 {
        return String::new();
    }
    // 3월에 시작하는 해로 세면 윤일이 해의 끝에 온다.
    let day = (min / 1440) as i64 - 134_774 + 719_468;
    let era = day / 146_097;
    let d = day % 146_097;
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let doy = d - (365 * y + y / 4 - y / 100);
    let m = (5 * doy + 2) / 153;
    let (dd, mm) = (doy - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    format!("{}-{mm:02}-{dd:02} {:02}:{:02}", y + era * 400 + (mm < 3) as i64, min / 60 % 24, min % 60)
}

// ───────────────────────── 레코드 ─────────────────────────

struct Rec<'a> {
    tag: u16,
    level: u16,
    data: &'a [u8],
    /// 문단이면 구역에서 몇 번째인지
    no: u32,
}

fn next(b: &[u8]) -> Option<(Rec<'_>, &[u8])> {
    let mut c = Cur(b);
    if b.len() < 4 {
        return None;
    }
    let h = c.u32();
    let size = if h >> 20 == 0xfff { c.u32() } else { h >> 20 } as usize;
    let data = c.0.get(..size)?;
    Some((Rec { tag: (h & 0x3ff) as u16, level: (h >> 10 & 0x3ff) as u16, data, no: 0 }, &c.0[size..]))
}

/// 레코드의 목록과, 도중에 끊겼는지. 끝의 0은 채움이다.
fn records(mut b: &[u8]) -> (Vec<Rec<'_>>, bool) {
    let (mut v, mut no) = (vec![], 0);
    while let Some((mut r, rest)) = next(b).filter(|_| v.len() < MAX_RECS) {
        if r.tag == PARA { r.no = no; no += 1 }
        v.push(r);
        b = rest;
    }
    while v.last().is_some_and(|r: &Rec| r.tag == 0) {
        v.pop();
    }
    (v, b.iter().any(|x| *x != 0))
}

/// 맨 위 깊이의 레코드마다 그 속에 든 레코드들을 묶는다.
fn split<'a, 'b>(mut v: &'b [Rec<'a>]) -> impl Iterator<Item = (&'b Rec<'a>, &'b [Rec<'a>])> {
    std::iter::from_fn(move || {
        let (first, rest) = v.split_first()?;
        let n = rest.iter().position(|r| r.level <= first.level).unwrap_or(rest.len());
        let (kids, tail) = rest.split_at(n);
        v = tail;
        Some((first, kids))
    })
}

/// 데이터가 모자라면 0으로 읽는다. 판마다 레코드의 뒷부분이 있기도 없기도 하다.
struct Cur<'a>(&'a [u8]);

impl<'a> Cur<'a> {
    fn get<const N: usize>(&mut self) -> [u8; N] {
        let mut v = [0; N];
        let n = N.min(self.0.len());
        v[..n].copy_from_slice(&self.0[..n]);
        self.0 = &self.0[n..];
        v
    }

    fn u8(&mut self) -> u8 {
        self.get::<1>()[0]
    }

    fn i8(&mut self) -> f64 {
        self.u8() as i8 as f64
    }

    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.get())
    }

    fn i16(&mut self) -> f64 {
        i16::from_le_bytes(self.get()) as f64
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.get())
    }

    fn i32(&mut self) -> f64 {
        i32::from_le_bytes(self.get()) as f64
    }

    fn point(&mut self) -> (f64, f64) {
        (self.i32(), self.i32())
    }

    fn four(&mut self) -> [f64; 4] {
        std::array::from_fn(|_| self.i16())
    }

    fn matrix(&mut self) -> [f64; 6] {
        std::array::from_fn(|_| f64::from_le_bytes(self.get()))
    }

    /// 0xBBGGRR → 0xRRGGBB. 0xFFFFFFFF는 색 없음이다.
    fn color(&mut self) -> Option<u32> {
        let v = self.u32();
        (v != u32::MAX).then(|| rgb(v))
    }

    fn text(&mut self, len: usize) -> String {
        let n = (len * 2).min(self.0.len());
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        String::from_utf16_lossy(&units(a).collect::<Vec<_>>())
    }

    fn string(&mut self) -> String {
        let n = self.u16() as usize;
        self.text(n)
    }

    /// 글자 하나를 담은 칸. 비었으면 빈 글.
    fn letter(&mut self) -> String {
        char::from_u32(self.u16() as u32).filter(|c| *c != '\0').map(String::from).unwrap_or_default()
    }
}

fn rgb(v: u32) -> u32 {
    (v & 0xff) << 16 | v & 0xff00 | v >> 16 & 0xff
}

fn units(b: &[u8]) -> impl Iterator<Item = u16> + '_ {
    b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]))
}

struct Reader {
    media: Media,
    /// 그림 번호(1부터) → (경로, 확장자)
    pics: Vec<(String, String)>,
    doc: Doc,
    sec: Section,
    /// 끝나지 않은 필드들. 메모면 그 번호
    memos: Vec<Option<String>>,
    packed: bool,
    /// 읽고 있는 구역의 첫 문단 번호
    seat: Option<u32>,
    /// 문단 스타일의 이름
    named: Vec<String>,
}

// ───────────────────────── 모양 ─────────────────────────

impl Reader {
    /// 문서 전체의 모양을 읽고 시작 쪽 번호를 준다.
    fn info(&mut self, list: &[Rec]) -> i64 {
        let mut start = 1;
        let mut faces: Vec<String> = vec![];
        let mut counts = [0usize; 7];
        for r in list {
            let mut c = Cur(r.data);
            let next = |n: usize| n as u32;
            match r.tag {
                16 => {
                    c.u16();
                    start = c.u16() as i64;
                }
                COUNTS => {
                    c.u32();
                    counts = std::array::from_fn(|_| c.u32() as usize);
                }
                BIN_DATA => {
                    let attr = c.u16();
                    let one = if attr & 15 == 0 {
                        (String::new(), String::new())
                    } else {
                        let id = c.u16();
                        let ext = if attr & 15 == 2 { "OLE".into() } else { c.string() };
                        (format!("BinData/BIN{id:04X}.{ext}"), ext)
                    };
                    self.media.files.insert(one.0.to_lowercase(), match attr >> 4 & 3 { 0 => self.packed, k => k == 1 });
                    self.pics.push(one);
                }
                FACE => {
                    c.u8();
                    faces.push(c.string());
                }
                BORDER => {
                    let b = self.border(&mut c);
                    self.doc.borders.insert(next(self.doc.borders.len() + 1), b);
                }
                CHAR => {
                    self.doc.chars.insert(next(self.doc.chars.len()), char_pr(&mut c));
                }
                TABS => {
                    let attr = c.u32();
                    let n = c.u32().min(200);
                    let at = (0..n).map(|_| (c.i32() / 2.0, c.u8(), c.u8(), c.u16())).map(|t| (t.0, t.1, t.2)).collect();
                    self.doc.tabs.insert(next(self.doc.tabs.len()), Tabs { at, auto_right: attr & 2 != 0 });
                }
                NUMBERS => {
                    self.doc.nums.insert(next(self.doc.nums.len() + 1), numbering(&mut c));
                }
                BULLET => {
                    let mut l = level(&mut c);
                    l.text = c.letter();
                    // shortcut: 그림 글머리표는 점으로 바꾼다. 그림을 쓰려면 글자 크기에 맞춘 그림을 넣어야 한다.
                    if l.text.is_empty() || c.u32() != 0 {
                        l.text = "•".into();
                    }
                    self.doc.bullets.insert(next(self.doc.bullets.len() + 1), l);
                }
                PARA_PR => {
                    self.doc.paras.insert(next(self.doc.paras.len()), para_pr(&mut c));
                }
                STYLE => {
                    let name = c.string();
                    c.string();
                    if c.u8() & 7 != 1 { self.named.push(name.clone()) }
                    c.get::<5>();
                    self.doc.styles.insert(next(self.doc.styles.len()), (name, c.u16() as u32));
                }
                COMPAT => self.doc.word = c.u32() == 2,
                _ => {}
            }
        }
        let mut faces = faces.into_iter();
        for (lang, n) in counts.into_iter().enumerate() {
            self.doc.fonts[lang] = faces.by_ref().take(n).enumerate().map(|(i, f)| (i as u32, f)).collect();
        }
        start
    }

    fn border(&self, c: &mut Cur) -> Border {
        let attr = c.u16();
        let mut line = || Line { kind: c.u8(), w: WIDTHS[c.u8().min(15) as usize] * 96.0 / 25.4, color: c.color().unwrap_or(0) };
        let side = std::array::from_fn(|_| line());
        let diag = line();
        Border { side, slash: (attr >> 2 & 7 != 0, attr >> 5 & 7 != 0), diag, fill: self.fill(c) }
    }

    fn fill(&self, c: &mut Cur) -> Fill {
        let (kind, mut f) = (c.u32(), Fill::default());
        if kind & 1 != 0 {
            f.bg = c.color();
            let ink = c.color();
            let style = c.u32();
            f.hatch = ink.filter(|_| style < 6).map(|i| (style as u8, i));
        }
        if kind & 4 != 0 {
            let (kind, angle, center) = (c.u8(), c.i32(), c.point());
            c.u32();
            let n = c.u32().min(256) as usize;
            if n > 2 {
                c.0 = c.0.get(n * 4..).unwrap_or(&[]);
            }
            let colors: Vec<u32> = (0..n).filter_map(|_| c.color()).collect();
            f.grad = (!colors.is_empty()).then_some(Grad { kind, angle, center, colors });
        }
        if kind & 2 != 0 {
            let mode = c.u8();
            c.get::<3>();
            f.img = self.pic(c.u16()).ok().map(|(url, _)| (url, mode));
        }
        let extra = c.u32() as usize;
        c.0 = c.0.get(extra..).unwrap_or(&[]);
        if kind & 1 != 0 {
            f.alpha = c.u8() as f64 / 255.0;
        }
        c.0 = c.0.get((kind & 4 != 0) as usize + (kind & 2 != 0) as usize..).unwrap_or(&[]);
        f
    }

    /// 그림 번호 → (주소, 경로). 그릴 수 없으면 까닭을 준다.
    fn pic(&self, n: u16) -> Result<(String, &str), String> {
        let (path, ext) = (n as usize).checked_sub(1).and_then(|i| self.pics.get(i)).filter(|p| self.media.has(&p.0)).ok_or("그림 파일을 찾을 수 없음")?;
        if !drawable(ext) {
            return Err(format!("{} 그림은 표시할 수 없음", ext.to_uppercase()));
        }
        Ok((format!("/m/{}/{path}", self.doc.id), path))
    }

    // ───────────────────────── 본문 ─────────────────────────

    fn paras(&mut self, list: &[Rec]) -> Vec<Para> {
        split(list).filter(|(r, _)| r.tag == PARA).map(|(r, kids)| self.para(r, kids)).collect()
    }

    /// 목록 머리(LIST_HEADER)마다 그것에 딸린 문단을 모은다.
    fn lists<'a, 'b>(&mut self, list: &'b [Rec<'a>]) -> Vec<(&'b Rec<'a>, Vec<Para>)> {
        let mut out: Vec<(&Rec, Vec<Para>)> = vec![];
        for (r, kids) in split(list) {
            match (r.tag, out.last_mut()) {
                (LIST, _) => out.push((r, self.paras(kids))),
                (PARA, Some(l)) => l.1.push(self.para(r, kids)),
                _ => {}
            }
        }
        out
    }

    fn all(&mut self, list: &[Rec]) -> Vec<Para> {
        self.lists(list).into_iter().flat_map(|l| l.1).collect()
    }

    fn para(&mut self, r: &Rec, kids: &[Rec]) -> Para {
        let mut c = Cur(r.data);
        c.get::<8>();
        let mut p = Para { shape: c.u16() as u32, style: c.u8() as u32, brk: c.u8(), seat: self.seat.map(|s| s | r.no), ..Para::default() };
        let find = |t: u16| kids.iter().find(|k| k.tag == t && k.level == r.level + 1).map_or(&[][..], |k| k.data);
        let text: Vec<u16> = units(find(TEXT)).collect();
        let shapes: Vec<(usize, u32)> = find(RUNS).chunks_exact(8).map(|b| (Cur(b).u32() as usize, Cur(&b[4..]).u32())).collect();
        // 형광펜: (시작, 끝, 색)
        let pens: Vec<(usize, usize, u32)> = find(RANGES).chunks_exact(12).map(|b| (Cur(b).u32() as usize, Cur(&b[4..]).u32() as usize, Cur(&b[8..]).u32())).filter(|t| t.2 >> 24 == 2).map(|t| (t.0, t.1, rgb(t.2))).take(1000).collect();
        p.end = shapes.last().map_or(0, |s| s.1);
        p.lines = find(LINES).chunks_exact(36).map(|b| Cur(&b[4..]).i32() as i32).collect();

        let mut ctrls = split(kids).filter(|k| k.0.tag == CTRL);
        let (mut chr, mut pen) = (shapes.first().map_or(0, |s| s.1), None);
        let mut turns = shapes.iter().skip(1).peekable();
        let mut buf: Vec<u16> = vec![];
        let (mut i, mut off) = (0, 0);
        while i < text.len() {
            let now = pens.iter().find(|p| p.0 <= i && i < p.1).map(|p| p.2);
            if now != pen || turns.peek().is_some_and(|t| t.0 <= i) {
                flush(&mut buf, chr, &mut p, &mut off);
                while let Some(t) = turns.next_if(|t| t.0 <= i) {
                    chr = t.1;
                }
                if now != pen {
                    p.runs.push((chr, Item::Pen(now)));
                    p.at.push([off, 0]);
                    pen = now;
                }
            }
            let u = text[i];
            // 1~23번 가운데 10·13을 뺀 제어 글자는 여덟 칸을 차지한다.
            i += if matches!(u, 1..=9 | 11 | 12 | 14..=23) { 8 } else { 1 };
            match u {
                0 | 13 => continue,
                24 => buf.push(0xad),
                30 => buf.push(0xa0),
                31 => buf.push(0x2002),
                32.. => buf.push(u),
                _ => {
                    flush(&mut buf, chr, &mut p, &mut off);
                    let mut n = matches!(u, 4 | 9 | 10) as u32;
                    match u {
                        9 => p.runs.push((chr, Item::Tab)),
                        10 => p.runs.push((chr, Item::Br)),
                        4 => p.runs.push((chr, self.memos.pop().flatten().map_or(Item::Close, Item::Said))),
                        1..=3 | 11 | 12 | 14..=18 | 21..=23 => {
                            if let Some((c, kids)) = ctrls.next() {
                                self.ctrl(c, kids, chr, &mut p.runs);
                                let mut id = Cur(c.data).get::<4>();
                                id.reverse();
                                n = body::takes(&id) as u32;
                            }
                        }
                        _ => {}
                    }
                    // 여럿으로 보이는 것은 첫째가 자리를 맡는다.
                    if p.at.len() < p.runs.len() { p.at.push([off, n]) }
                    off += n;
                    p.at.resize(p.runs.len(), [off, 0]);
                }
            }
        }
        flush(&mut buf, chr, &mut p, &mut off);
        // 글에 자리가 없는 개체도 잃지 않는다.
        for (c, kids) in ctrls {
            self.ctrl(c, kids, p.end, &mut p.runs);
        }
        // 메모의 내용은 구역 끝에 모여 있다.
        for (i, k) in kids.iter().enumerate().filter(|(_, k)| k.tag == MEMO) {
            let paras = self.lists(&kids[i + 1..]).into_iter().next().map(|l| l.1).unwrap_or_default();
            p.runs.push((p.end, Item::Memo(Box::new(Memo { id: Cur(k.data).u32().to_string(), paras, ..Memo::default() }))));
        }
        p.at.resize(p.runs.len(), [off, 0]);
        p.link();
        p
    }

    fn ctrl(&mut self, r: &Rec, kids: &[Rec], chr: u32, out: &mut Vec<(u32, Item)>) {
        let mut c = Cur(r.data);
        let mut id = c.get::<4>();
        id.reverse();
        let item = match &id {
            b"secd" => return self.section(&mut c, kids),
            b"cold" => {
                let attr = c.u16();
                let n = (attr >> 2 & 255).clamp(1, 32) as u32;
                let gap = if attr & 1 << 12 == 0 && !(n == 1 && r.data.len() == 16) {
                    // 너비가 다른 단은 전체를 32768로 본 비율로 적는다.
                    c.u16();
                    let wide = self.sec.page.w - self.sec.page.left - self.sec.page.right;
                    (0..n).map(|_| (c.i16(), c.i16()).1).fold(0.0, f64::max) / 32768.0 * wide
                } else {
                    let v = c.i16();
                    c.u16();
                    v
                };
                let rule = Line { kind: c.u8(), w: WIDTHS[c.u8().min(15) as usize] * 96.0 / 25.4, color: c.color().unwrap_or(0) };
                Item::Cols(Cols { n, gap, balance: attr & 3 == 1, rule })
            }
            b"head" | b"foot" => {
                let on = (c.u32() & 3).min(2) as u8;
                Item::Band(&id == b"foot", on, self.all(kids))
            }
            b"fn  " | b"en  " => {
                let end = &id == b"en  ";
                let (n, pre, post) = (c.u32() as i64, c.letter(), c.letter());
                Item::Note(Box::new(Note { kind: end as u8, num: Num { kind: 1 + end as u8, n, fmt: c.u32() as u8, pre, post, sup: true }, paras: self.all(kids) }))
            }
            b"atno" => {
                let attr = c.u32();
                let n = c.u16() as i64;
                c.u16();
                Item::Num(Num { kind: (attr & 15) as u8, n, fmt: (attr >> 4) as u8, pre: c.letter(), post: c.letter(), sup: attr & 1 << 12 != 0 })
            }
            b"nwno" if c.u32() & 15 == 0 => Item::Restart(c.u16() as i64),
            b"pgnp" => {
                let attr = c.u32();
                c.get::<6>();
                Item::PageNo(PageNo { pos: (attr >> 8 & 15) as u8, fmt: attr as u8, side: c.letter() })
            }
            b"pghd" => Item::Hide(c.u32()),
            b"bokm" => {
                // 이름은 딸린 레코드의 여섯째 값부터 적혀 있다.
                let Some(d) = kids.iter().find(|k| k.tag == 87) else { return };
                let mut c = Cur(d.data.get(10..).unwrap_or(&[]));
                Item::Mark(c.string())
            }
            b"tcmt" => Item::Memo(Box::new(Memo { paras: self.all(kids), ..Memo::default() })),
            b"tdut" => Item::Ruby(c.string(), c.string()),
            b"tcps" => Item::Over(c.string(), c.u8()),
            b"tbl " | b"gso " | b"eqed" | b"form" => {
                let mut o = place(&mut c);
                match &id {
                    b"tbl " => self.table(&mut o, kids),
                    b"eqed" => {
                        if let Some(e) = kids.iter().find(|k| k.tag == EQUATION) {
                            let mut c = Cur(e.data);
                            c.u32();
                            o.what = What::Eq(c.string(), c.u32() as f64, rgb(c.u32()));
                        }
                    }
                    b"form" => {
                        let Some(f) = kids.iter().find(|k| k.tag == FORM) else { return };
                        return out.push((chr, Item::Text(form(f.data))));
                    }
                    _ => self.drawing(&mut o, kids),
                }
                Item::Obj(Box::new(o))
            }
            [b'%', ..] => {
                c.get::<5>();
                let to = c.string();
                // 명령은 `MEMO/모양/번호/때의 아래/때의 위/쓴 이/…`다.
                let part: Vec<&str> = to.split('/').collect();
                let memo = part.get(2).filter(|_| &id == b"%%me").map(|n| n.to_string());
                self.memos.push(memo.clone());
                if let Some(id) = memo {
                    let n = |i: usize| part.get(i).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) as u64;
                    let when = Some(date(n(3) | n(4) << 32)).filter(|d| !d.is_empty());
                    return out.push((chr, Item::Memo(Box::new(Memo { id, who: part.get(5).unwrap_or(&"").to_string(), when, open: true, paras: vec![] }))));
                }
                Item::Open(if &id == b"%hlk" { hwp::address(&to) } else { None })
            }
            _ => return,
        };
        out.push((chr, item));
    }

    fn section(&mut self, c: &mut Cur, kids: &[Rec]) {
        let flags = c.u32();
        c.get::<6>();
        self.sec.hide = flags & 63;
        self.sec.rest = (flags >> 8 & 3) << 3;
        self.sec.tab = c.u32() as f64 / 2.0;
        self.sec.outline = c.u16() as u32;
        self.sec.start = Some(c.u16() as i64).filter(|n| *n > 0);
        for k in kids.iter().filter(|k| kids.first().is_some_and(|f| f.level == k.level)) {
            let mut c = Cur(k.data);
            match k.tag {
                PAGE => {
                    // 머리말 여백은 음수일 수 있다.
                    let v: [f64; 9] = std::array::from_fn(|_| c.u32() as i32 as f64);
                    let turned = c.u32() & 1 != 0;
                    let (w, h) = if turned { (v[1], v[0]) } else { (v[0], v[1]) };
                    self.sec.page = Page { w, h, left: v[2], right: v[3], top: v[4], bottom: v[5], head: v[6], foot: v[7], gutter: v[8] };
                }
                // 양쪽·짝수·홀수의 차례로 셋이 있다. 짝수와 홀수가 따로인 문서는 드물다.
                FRAME if self.sec.frame.is_none() => {
                    let paper = c.u32() & 1 == 0;
                    let gap = c.four();
                    self.sec.frame = Some((c.u16() as u32, paper, gap));
                }
                _ => {}
            }
        }
        let keep = std::mem::take(&mut self.sec);
        // 바탕쪽은 글 영역의 크기가 있는 목록이다. 메모도 목록으로 들어 있다.
        let list: Vec<Vec<Para>> = self.lists(kids).into_iter().filter(|(r, _)| r.data.get(8..16).is_some_and(|b| b.iter().any(|v| *v != 0))).map(|l| l.1).collect();
        self.sec = keep;
        let named: Vec<u8> = (0..3).filter(|k| flags & 1 << (29 + k) != 0).collect();
        self.sec.masters = list.into_iter().enumerate().filter_map(|(i, l)| Some((if named.is_empty() { i as u8 } else { *named.get(i)? }, l))).take(3).collect();
    }

    // ───────────────────────── 개체 ─────────────────────────

    fn table(&mut self, o: &mut Obj, kids: &[Rec]) {
        let Some(at) = kids.iter().position(|k| k.tag == TABLE) else {
            o.what = What::Lost("표를 읽을 수 없음".into());
            return;
        };
        self.caption(o, &kids[..at]);
        let mut c = Cur(kids[at].data);
        let attr = c.u32();
        let rows = c.u16();
        c.u16();
        let (gap, pad) = (c.i16(), c.four());
        c.0 = c.0.get(rows as usize * 2..).unwrap_or(&[]);
        c.u16();
        let zones = (0..c.u16().min(4096)).map(|_| (c.u16(), c.u16(), c.u16(), c.u16(), c.u16())).map(|(c0, r0, c1, r1, b)| ([r0, c0, r1, c1].map(usize::from), b as u32)).collect();
        let cells = self.lists(&kids[at + 1..]).into_iter().map(|(r, paras)| {
            let mut c = Cur(r.data);
            c.u16();
            let attr = c.u32();
            let flags = c.u16();
            let (col, row, cols, rows) = (c.u16() as usize, c.u16() as usize, c.u16() as usize, c.u16() as usize);
            let (w, h) = (c.u32() as i32 as f64, c.u32() as i32 as f64); // 음수로 저장된 높이가 있다
            let own = c.four();
            Td {
                row, col, rows, cols, w, h, pad: if flags & 1 != 0 { own } else { pad }, border: c.u16() as u32,
                valign: (attr >> 21 & 3) as u8, upright: (attr >> 16 & 7) as u8, head: flags & 4 != 0, paras,
            }
        });
        let cells = cells.collect();
        o.what = What::Table(Table { gap, split: [0, 1, 2, 1][(attr & 3) as usize], repeat: attr & 4 != 0, cells, zones }.tidy());
    }

    fn caption(&mut self, o: &mut Obj, list: &[Rec]) {
        let Some((r, paras)) = self.lists(list).into_iter().next() else { return };
        let mut c = Cur(r.data.get(8..).unwrap_or(&[]));
        let side = (c.u32() & 3) as u8;
        c.u32();
        o.cap = Some((side, c.i16(), paras));
    }

    fn drawing(&mut self, o: &mut Obj, kids: &[Rec]) {
        let at = kids.iter().position(|k| k.tag == SHAPE).unwrap_or(kids.len());
        self.caption(o, &kids[..at]);
        match split(&kids[at..]).next() {
            Some((r, kids)) => self.shape(o, r, kids, true),
            None => o.what = What::Lost("개체를 읽을 수 없음".into()),
        }
    }

    fn shape(&mut self, o: &mut Obj, r: &Rec, kids: &[Rec], top: bool) {
        let mut c = Cur(r.data);
        let id = c.get::<4>();
        if r.data.get(4..8) == Some(&id) {
            c.u32();
        }
        c.get::<12>();
        let (w, h, now) = (c.u32() as f64, c.u32() as f64, (c.u32() as f64, c.u32() as f64));
        let (flip, deg) = (c.u32(), c.i16());
        c.point();
        let n = c.u16().min(64);
        let mut list = vec![c.matrix()];
        for _ in 0..n {
            let scale = c.matrix();
            list.extend([c.matrix(), scale]);
        }
        let flip = (flip & 1 != 0, flip & 2 != 0);
        if !top {
            settle(o, &list, w, h);
        } else if deg != 0.0 || flip != (false, false) {
            o.turn = Some(Turn { w: now.0, h: now.1, deg, flip });
        }

        // 묶음은 속의 개체만 그린다.
        if kids.iter().any(|k| k.tag == SHAPE && k.level == r.level + 1) {
            let mut all = vec![];
            for (k, kids) in split(kids).filter(|k| k.0.tag == SHAPE) {
                let mut child = Obj::default();
                self.shape(&mut child, k, kids, false);
                all.push(child);
            }
            // 속 개체의 행렬에 묶음의 회전이 이미 들어 있다.
            (o.what, o.turn) = (group(all), None);
            return;
        }
        let (mut line, ends) = pen(&mut c);
        let fill = self.fill(&mut c);
        let shadow = (c.u32(), rgb(c.u32()), c.point());
        c.u32();
        if c.u8() == 255 {
            // 투명한 선
            line.kind = 0;
        }
        let text = self.lists(kids).into_iter().next().map(|(r, paras)| {
            let mut c = Cur(r.data);
            c.u16();
            let attr = c.u32();
            c.u16();
            Text { pad: c.four(), valign: (attr >> 21 & 3) as u8, upright: (attr >> 16 & 7) as u8, paras }
        });
        let body = kids.iter().find(|k| k.level == r.level + 1 && matches!(k.tag, LINE..=PICTURE | TEXT_ART | VIDEO));
        let mut c = Cur(body.map_or(&[], |b| b.data));
        let (sw, sh) = (w.max(1.0), h.max(1.0));
        let part = |p: (f64, f64)| (p.0 / sw, p.1 / sh);
        let geo = match body.map_or(0, |b| b.tag) {
            PICTURE => return o.what = self.picture(&mut c),
            OLE => return o.what = What::Lost("다른 프로그램의 개체는 표시할 수 없음".into()),
            VIDEO => return o.what = What::Lost("동영상은 표시할 수 없음".into()),
            LINE => {
                let (a, b) = (part(c.point()), part(c.point()));
                Geo::Path(vec![("M", a.0, a.1), ("L", b.0, b.1)], false)
            }
            RECT => Geo::Rect(c.u8().min(50) as f64 / 100.0),
            ELLIPSE => {
                let a = c.u32();
                let p: [(f64, f64); 5] = std::array::from_fn(|_| part(c.point()));
                if a & 2 == 0 { Geo::Ellipse } else { arc((a >> 8 & 3) as u8, p[0], p[1], p[2], p[3], p[4]) }
            }
            ARC => {
                let kind = c.u8();
                let p: [(f64, f64); 3] = std::array::from_fn(|_| part(c.point()));
                arc(kind, p[0], p[1], p[2], p[1], p[2])
            }
            POLYGON | CURVE => {
                let n = (c.u32() as usize).min(c.0.len() / 8);
                let p: Vec<(f64, f64)> = (0..n).map(|_| part(c.point())).collect();
                if body.is_some_and(|b| b.tag == CURVE) {
                    curve(&p.windows(2).map(|w| (c.u8() == 1, w[0], w[1])).collect::<Vec<_>>())
                } else {
                    Geo::Path(p.iter().enumerate().map(|(i, p)| (if i == 0 { "M" } else { "L" }, p.0, p.1)).collect(), true)
                }
            }
            _ => Geo::None,
        };
        // 글맵시는 휘지 않은 글로 보여 준다.
        let text = text.or_else(|| body.filter(|b| b.tag == TEXT_ART).map(|b| {
            let mut c = Cur(b.data.get(32..).unwrap_or(&[]));
            Text { valign: 1, paras: vec![Para { runs: vec![(u32::MAX, Item::Text(c.string()))], ..Para::default() }], ..Text::default() }
        }));
        o.what = What::Shape(Box::new(Shape { geo, line, ends, fill, shadow: (shadow.0 != 0).then_some((shadow.2 .0, shadow.2 .1, shadow.1)), text }));
    }

    fn picture(&self, c: &mut Cur) -> What {
        let (line, _) = pen(&mut Cur(&c.get::<12>()));
        c.get::<32>();
        let cut = std::array::from_fn(|_| c.i32());
        c.get::<8>();
        // 저장 순서는 대비가 먼저다.
        let (contrast, bright, effect) = (c.i8(), c.i8(), c.u8());
        match self.pic(c.u16()) {
            Ok((url, path)) => What::Pic(Box::new(Pic { crop: crop(cut, None, || self.media.read(path)), url, line, filter: filter(bright, contrast, effect) })),
            Err(why) => What::Lost(why),
        }
    }
}

/// 개체 공통 속성: 자리와 크기.
fn place(c: &mut Cur) -> Obj {
    let a = c.u32();
    let bits = |at: u32, n: u32| (a >> at & ((1 << n) - 1)) as u8;
    let side = |v: u8| [0, 1, 2, 0, 2][v.min(4) as usize];
    let (y, x, w, h) = (c.i32(), c.i32(), c.u32() as f64, c.u32() as f64);
    let z = c.u32() as i32;
    Obj {
        inline: a & 1 != 0, wrap: bits(21, 3).min(3), rel: (bits(8, 2), bits(3, 2).min(2)), align: (side(bits(10, 3)), side(bits(5, 3))),
        x, y, w, h, z, out: c.four(), ..Obj::default()
    }
}

/// 도형의 선과 양 끝 모양.
fn pen(c: &mut Cur) -> (Line, (u8, u8)) {
    let (color, w, a) = (rgb(c.u32()), c.i32(), c.u32());
    c.u8();
    (Line { kind: (a & 63) as u8, w: px(w).max(0.4), color }, ((a >> 10 & 63) as u8, (a >> 16 & 63) as u8))
}

fn char_pr(c: &mut Cur) -> Char {
    let font = std::array::from_fn(|_| c.u16() as u32);
    let ratio = std::array::from_fn(|_| c.u8() as f64);
    let gap = std::array::from_fn(|_| c.i8());
    let rel = std::array::from_fn(|_| c.u8() as f64);
    let up = std::array::from_fn(|_| c.i8());
    let (size, a) = (c.i32(), c.u32());
    c.u16();
    let (color, under, shade, shadow) = (rgb(c.u32()), rgb(c.u32()), c.color(), rgb(c.u32()));
    let border = c.u16() as u32;
    let strike = rgb(c.u32());
    let place = a >> 2 & 3;
    // 밑줄과 취소선의 선 모양은 0이 실선이다.
    Char {
        size, font, ratio, gap, rel, up, italic: a & 1 != 0, bold: a & 2 != 0, outline: a >> 8 & 7 != 0, sup: a >> 15 & 1 != 0, sub: a >> 16 & 1 != 0,
        shadow: (a >> 11 & 3 != 0).then_some(shadow), under: matches!(place, 1 | 3).then_some((place == 3, (a >> 4 & 15) as u8 + 1, under)),
        strike: (a >> 18 & 7 != 0).then_some(((a >> 26 & 15) as u8 + 1, strike)), dot: (a >> 21 & 15) as u8, color, shade, border, space: a >> 25 & 1 != 0,
    }
}

fn para_pr(c: &mut Cur) -> ParaPr {
    let a = c.u32();
    let [left, right, indent, before, after, old] = std::array::from_fn(|_| c.i32() / 2.0);
    let (tab, num, border) = (c.u16() as u32, c.u16() as u32, c.u16() as u32);
    let inset = c.four();
    c.u32();
    // 줄 간격은 뒤에 새로 적은 값이 있으면 그것을 쓴다. %는 두 배로 적지 않는다.
    let line = if c.0.len() >= 8 { ((c.u32() & 31) as u8, c.i32() / 2.0) } else { ((a & 3) as u8, old) };
    let tail = c.u32() as usize;
    ParaPr {
        align: (a >> 2 & 7) as u8, line: (line.0, if line.0 == 0 { line.1 * 2.0 } else { line.1 }), left, right, indent, before, after, tab, num, border, inset,
        head: (a >> 23 & 3) as u8, level: ((a >> 25 & 7) as usize).max(tail).min(9), by_char: a & 1 << 7 != 0,
        no_orphan: a & 1 << 16 != 0, keep_next: a & 1 << 17 != 0, keep_lines: a & 1 << 18 != 0, page_before: a & 1 << 19 != 0,
    }
}

fn level(c: &mut Cur) -> Level {
    let (a, widen, gap, chr) = (c.u32(), c.i16(), c.i16(), c.u32());
    Level { fmt: (a >> 5 & 31) as u8, start: 1, chr: Some(chr).filter(|c| *c != u32::MAX), gap, gap_fixed: a & 16 != 0, widen, auto: a & 8 != 0, ..Level::default() }
}

fn numbering(c: &mut Cur) -> Vec<Level> {
    let one = |c: &mut Cur| {
        let l = level(c);
        Level { text: c.string(), ..l }
    };
    let mut v: Vec<Level> = (0..7).map(|_| one(c)).collect();
    let first = c.u16() as i64;
    v.iter_mut().for_each(|l| l.start = first);
    if c.0.len() >= 28 {
        v.iter_mut().for_each(|l| l.start = c.u32() as i64);
    }
    while v.len() < 10 && c.0.len() >= 14 {
        v.push(one(c));
    }
    v
}

/// 양식 개체의 지금 값. 속성은 `이름:종류:값`이 빈칸으로 이어지고, 글은 앞에 길이가 붙는다.
fn form(b: &[u8]) -> String {
    let kind = b.get(..4).unwrap_or(&[]);
    let mut c = Cur(b.get(12..).unwrap_or(&[]));
    let text = c.string();
    let string = |name: &str| {
        let at = text.find(&format!("{name}:wstring:"))? + name.len() + 9;
        let (n, rest) = text[at..].split_once(':')?;
        Some(rest.chars().take(n.parse().ok()?).collect::<String>())
    };
    let on = text.contains("Value:int:1");
    let label = string("Caption").unwrap_or_default();
    match kind {
        b"tbc+" => format!("{} {label}", if on { '☑' } else { '☐' }),
        b"tbr+" => format!("{} {label}", if on { '◉' } else { '○' }),
        b"tde+" | b"boc+" => string("Text").unwrap_or_default(),
        _ => label,
    }
}

fn flush(buf: &mut Vec<u16>, chr: u32, p: &mut Para, off: &mut u32) {
    if !buf.is_empty() {
        let t = String::from_utf16_lossy(buf);
        let n = t.chars().count() as u32;
        p.at.push([*off, n]);
        *off += n;
        p.runs.push((chr, Item::Text(t)));
        buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// (종류, 깊이, 내용) → 레코드
    fn rec(tag: u16, level: u16, data: &[u8]) -> Vec<u8> {
        let mut v = (tag as u32 | (level as u32) << 10 | (data.len() as u32) << 20).to_le_bytes().to_vec();
        v.extend(data);
        v
    }

    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// 앞에서부터 채우고 나머지는 0인 자료
    fn fields(size: usize, at: &[(usize, &[u8])]) -> Vec<u8> {
        let mut v = vec![0; size];
        at.iter().for_each(|(i, b)| v[*i..*i + b.len()].copy_from_slice(b));
        v
    }

    fn para(level: u16, shape: u8, text: &[u8]) -> Vec<u8> {
        [rec(PARA, level, &fields(22, &[(8, &[shape])])), rec(TEXT, level + 1, text), rec(RUNS, level + 1, &[0; 8])].concat()
    }

    /// 글 한 문단과 두 칸짜리 표가 있는 문서의 본문
    fn body() -> Vec<u8> {
        let cell = |col: u8, h: i32, s: &str| {
            let head = fields(46, &[(0, &[1]), (8, &[col]), (12, &[1]), (14, &[1]), (16, &7500u32.to_le_bytes()), (20, &h.to_le_bytes())]);
            [rec(LIST, 2, &head), para(2, 0, &wide(s))].concat()
        };
        let slot = [11u16, 0x6c20, 0x7462, 0, 0, 0, 0, 11].iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>();
        let gso = fields(46, &[(0, b" lbt"), (4, &1u32.to_le_bytes()), (16, &15000u32.to_le_bytes()), (20, &1000u32.to_le_bytes())]);
        let table = fields(22, &[(4, &[1]), (6, &[2]), (18, &[1])]);
        [para(0, 0, &wide("첫 문단 <꺾쇠>")), para(0, 0, &[wide("앞"), slot, wide("뒤")].concat()), rec(CTRL, 1, &gso), rec(TABLE, 2, &table), cell(0, 1000, "가"), cell(1, -5, "나")].concat()
    }

    fn info() -> Vec<u8> {
        let count = fields(72, &[(4, &[1]), (8, &[1])]);
        let face = |s: &str| [vec![0, s.encode_utf16().count() as u8, 0], wide(s)].concat();
        let chr = fields(72, &[(14, &[100; 7]), (28, &[100; 7]), (42, &1200u32.to_le_bytes()), (46, &2u32.to_le_bytes()), (60, &[0xff; 4])]);
        [rec(COUNTS, 0, &count), rec(FACE, 1, &face("궁서")), rec(FACE, 1, &face("궁서")), rec(CHAR, 1, &chr), rec(PARA_PR, 1, &fields(54, &[(50, &[160])]))].concat()
    }

    fn deflate(b: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::DeflateEncoder::new(vec![], Default::default());
        e.write_all(b).unwrap();
        e.finish().unwrap()
    }

    fn load(flags: u32, part: &str, body: Vec<u8>) -> Res<String> { whole(flags, part, body).map(|v| v["sections"][0]["html"].as_str().unwrap().to_string()) }

    fn whole(flags: u32, part: &str, body: Vec<u8>) -> Res<Value> {
        let mut head = fields(256, &[(0, SIGN)]);
        head[36..40].copy_from_slice(&flags.to_le_bytes());
        let info = if flags & 1 != 0 { deflate(&info()) } else { info() };
        let file = crate::ole::tests::build(&[("FileHeader", head), ("DocInfo", info), (part, body)]);
        open(5, Ole::open(file).unwrap(), false).map(|v| v.1)
    }

    #[test]
    fn reads_text_and_tables() {
        let html = load(1, "BodyText/Section0", deflate(&body())).unwrap();
        let at = |s: &str| html.find(s).unwrap_or_else(|| panic!("{s}: {html}"));
        assert!(at("&lt;꺾쇠&gt;") < at(">앞<") && at(">앞<") < at("<table") && at("<table") < at(">가<") && at(">가<") < at(">나<") && at("</table>") < at(">뒤<"));
        // 12pt, 굵게, 줄 간격 160%. 음수 높이는 없는 것으로 친다.
        assert!(html.contains("font-size:16.00px;font-weight:700") && html.contains("'궁서'") && html.contains("line-height:1.6") && !html.contains("20000"), "{html}");
        assert_eq!(load(0, "BodyText/Section0", body()).unwrap(), html);
    }

    #[test]
    fn memos_are_shown() {
        let slot = |n: u16| [n, 0, 0, 0, 0, 0, 0, n].iter().flat_map(|u| u.to_le_bytes()).collect::<Vec<_>>();
        // 한국 시간으로 2024-01-02 12:04
        let (t, to) = (133_486_382_400_000_000u64, "MEMO/65535/7/");
        let to = format!("{to}{}/{}/김검토/\\;;", t as u32, t >> 32);
        let field = [b"em%%".to_vec(), vec![0; 5], (to.encode_utf16().count() as u16).to_le_bytes().to_vec(), wide(&to)].concat();
        let body = [
            para(0, 0, &[wide("앞"), slot(3), wide("붙은 글"), slot(4), wide("뒤")].concat()), rec(CTRL, 1, &field),
            para(0, 0, &wide("끝")), rec(MEMO, 1, &7u32.to_le_bytes()), rec(LIST, 1, &fields(8, &[(0, &[1])])), para(1, 0, &wide("고쳐 주세요")),
        ].concat();
        let v = whole(0, "BodyText/Section0", body).unwrap();
        let m = &v["review"]["memos"];
        assert_eq!((m.as_array().map(Vec::len), &v["review"]["people"][0], &m[0]["text"], &m[0]["id"]), (Some(1), &json!("김검토"), &json!("고쳐 주세요"), &Value::Null), "{v}");
        assert!(m[0]["at"].as_str().is_some_and(|d| d.starts_with("2024-01-02 12:04")), "{v}");
        let html = v["sections"][0]["html"].as_str().unwrap();
        assert!(html.contains("붙은 글") && !html.contains("고쳐 주세요"), "{html}");
    }

    #[test]
    fn distribution_documents_open() {
        use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
        // 열쇠 상자는 xor이라 같은 과정을 거꾸로 하면 만들어진다. 씨앗 7에서 자리는 4 + 7이다.
        let mut seed = 7u32;
        let mut rand = || {
            seed = seed.wrapping_mul(214013).wrapping_add(2531011);
            (seed >> 16) & 0x7fff
        };
        let mut box_ = fields(256, &[(0, &[7]), (11, b"0123456789abcdef")]);
        let mut i = 0;
        while i < 256 {
            let (key, n) = (rand() as u8, (rand() & 15) + 1);
            for _ in 0..n {
                if (4..256).contains(&i) {
                    box_[i] ^= key;
                }
                i += 1;
            }
        }
        let mut data = deflate(&body());
        data.resize(data.len().next_multiple_of(16), 0);
        let aes = aes::Aes128::new(GenericArray::from_slice(b"0123456789abcdef"));
        data.chunks_exact_mut(16).for_each(|b| aes.encrypt_block(GenericArray::from_mut_slice(b)));
        let html = load(5, "ViewText/Section0", [rec(LOCK_KEY, 0, &box_), data].concat()).unwrap();
        assert!(html.contains("첫 문단") && html.contains(">나<"));
    }

    #[test]
    fn says_why_a_file_does_not_open() {
        assert_eq!(load(3, "BodyText/Section0", vec![]).unwrap_err(), hwp::LOCKED);
        assert!(load(1 << 4, "BodyText/Section0", vec![]).unwrap_err().contains("DRM"));
        assert!(load(5, "ViewText/Section0", vec![1; 40]).unwrap_err().contains("배포용"));
        // 끊긴 본문은 남은 데까지 보여 주고 끊겼다고 말한다.
        let cut = body();
        let html = load(0, "BodyText/Section0", cut[..cut.len() - 3].to_vec()).unwrap();
        assert!(html.contains("첫 문단") && html.contains("이 뒤의 내용은 읽을 수 없음"));
    }

    #[test]
    fn dates_are_korean_time() {
        // 2024-02-29 15:30 UTC
        assert_eq!(date((1_709_220_600 + 11_644_473_600) * 10_000_000), "2024-03-01 00:30");
        assert_eq!((date(0), date(u64::MAX).is_empty()), (String::new(), false));
    }
}
