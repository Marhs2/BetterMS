//! 텍스트 파일: 글자 판별, 인코딩 알아내기, 큰 파일의 한쪽 끝만 읽기, 뒤에 덧붙은 만큼만 더 읽기.

use crate::ooxml::Res;
use encoding_rs::{Encoding, EUC_KR, UTF_16BE, UTF_16LE, UTF_8};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

mod edit;

pub const BINARY: &str = "글자로 된 파일이 아닙니다. 이 파일을 만든 프로그램으로 열어 주세요.";
/// 이보다 크면 한쪽 끝의 PART만 읽는다. 화면은 잘린 것을 알리고 다른 쪽 끝을 볼 수 있게 한다.
const MAX: u64 = if cfg!(test) { 4000 } else { 200 << 20 };
const PART: u64 = if cfg!(test) { 1000 } else { 64 << 20 };
/// 브라우저는 높이가 약 1,678만 px를 넘으면 줄 간격이 고르지 않고, 3,355만 px를 넘으면 뒤쪽을 보여주지 못한다.
const ROWS: usize = if cfg!(test) { 300 } else { 700_000 };
/// 앞서 읽은 부분이 그대로인지 여기까지는 전부 확인한다.
/// shortcut: 이보다 긴 파일은 마지막 256바이트만 본다. 앞쪽을 같은 길이로 고치면서 뒤에 덧붙이는 큰 파일이 있으면 늘린다.
const JOINT: u64 = 32 << 20;

const CUT: &str = "파일이 커서 한쪽 끝만 보여 주고 있습니다. 이런 파일은 고칠 수 없습니다.";
const PRETTY: &str = "정리한 모양에서는 고칠 수 없습니다. 원문으로 바꾼 뒤에 고쳐 주세요.";
const DEEP: &str = "너무 깊이 겹쳐 있어 정리해서 보여줄 수 없습니다.";

pub struct Text {
    path: PathBuf,
    enc: &'static Encoding,
    seen: Seen,
    /// 읽기 바로 전의 때와 크기
    stamp: Option<(u64, u64)>,
    /// 지금 보이는 모양을 고칠 수 없는 까닭
    view: Option<&'static str>,
    body: Option<edit::Body>,
    /// 저장하지 못한 것을 되살린 것이다.
    lost: bool,
}

/// 여기까지 읽었다: 파일 안의 위치와, 그 앞부분([from, at))의 해시
struct Seen {
    at: u64,
    from: u64,
    sum: u64,
}

/// b는 파일의 start부터 읽은 바이트다.
fn seen(b: &[u8], start: u64, at: u64) -> Seen {
    let from = if at > JOINT { at - 256 } else { start };
    Seen { at, from, sum: hash(&b[(from - start) as usize..(at - start) as usize]) }
}

fn hash(b: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    std::hash::Hasher::write(&mut h, b);
    std::hash::Hasher::finish(&h)
}

/// ask: { encoding, part: "tail", pretty }
pub fn open(p: &Path, known: bool, ask: &Value) -> Res<(Text, Value)> {
    let stamp = crate::stamp(p);
    let mut f = File::open(p).map_err(crate::why)?;
    let size = f.metadata().map_err(crate::why)?.len();
    let mut head = Vec::new();
    (&f).take(64 << 10).read_to_end(&mut head).map_err(crate::why)?;
    if !is_text(&head, known) {
        return Err(BINARY.into());
    }
    let (big, tail) = (size > MAX, ask["part"] == "tail");
    let from = if big && tail { (size - PART) & !1 } else { 0 };
    f.seek(SeekFrom::Start(from)).map_err(crate::why)?;
    let mut bytes = Vec::new();
    f.take(if big { PART } else { size }).read_to_end(&mut bytes).map_err(crate::why)?;
    // 글자로 시작해도 뒤에 다른 것이 붙은 파일이 있다 (스스로 풀리는 설치 파일 등).
    if !known && bytes.contains(&0) && Encoding::for_bom(&head).is_none() && utf16(&head).is_none() {
        return Err(BINARY.into());
    }
    let asked = ask["encoding"].as_str().and_then(|n| Encoding::for_label(n.as_bytes()));
    // 자른 자리는 줄의 경계로 맞춘다. UTF-16에서는 0A가 다른 글자의 반쪽일 수 있어 두 바이트씩 본다.
    let guess = asked.unwrap_or_else(|| detect(&head, b""));
    let nl: &[u8] = if guess == UTF_16LE { b"\n\0" } else if guess == UTF_16BE { b"\0\n" } else { b"\n" };
    let over = if tail { room(bytes.iter().rev()) } else { room(bytes.iter()) };
    let (cut, n) = (big || over.is_some(), nl.len());
    let (mut a, mut b) = (0, bytes.len());
    if cut && tail {
        a = (b - over.unwrap_or(b)).next_multiple_of(n).min(b);
        a += bytes[a..].chunks_exact(n).position(|c| c == nl).map_or(0, |i| (i + 1) * n);
    } else if cut {
        b = over.unwrap_or(b) / n * n;
        b = bytes[..b].chunks_exact(n).rposition(|c| c == nl).map_or(b, |i| (i + 1) * n);
    }
    let part = &bytes[a..b];

    let enc = asked.unwrap_or_else(|| detect(&head, part));
    let part = &part[..whole(part, enc)];
    let at = from + (a + part.len()) as u64;
    let (s, bad) = enc.decode_with_bom_removal(part);
    let (mut s, mut shown) = (tidy(&s), cut.then_some([from + a as u64, at]));
    if ask["pretty"] == true {
        s = pretty(&s).ok_or(DEEP)?;
        // 줄이 크게 늘므로 다시 재고, 넘치면 줄의 경계에서 자른다.
        let all = s.len() as u64;
        if let Some(n) = if tail { room(s.as_bytes().iter().rev()) } else { room(s.as_bytes().iter()) } {
            let at = if tail { all as usize - n } else { n };
            let at = s.as_bytes()[..at].iter().rposition(|c| *c == b'\n').map_or(0, |i| i + 1);
            s = if tail { s[at..].into() } else { s[..at].into() };
            shown = Some(if tail { [at as u64, all] } else { [0, at as u64] });
        }
    }
    let (seen, view) = (seen(&bytes, from, at), if shown.is_some() { Some(CUT) } else { (ask["pretty"] == true).then_some(PRETTY) });
    let v = json!({
        "type": "text", "text": s, "encoding": enc.name(), "bad": bad, "size": size,
        "cut": shown, "info": [["인코딩", enc.name()]],
    });
    Ok((Text { path: p.into(), enc, seen, stamp, view, body: None, lost: false }, v))
}

impl Text {
    /// 뒤에 덧붙은 글. 앞부분이 달라졌거나 너무 많이 늘었으면 None이고, 화면은 처음부터 다시 읽는다.
    pub fn more(&mut self) -> Res<Option<String>> {
        if self.body.is_some() { return Ok(None) }
        let (was, stamp) = (&mut self.seen, crate::stamp(&self.path));
        let mut f = File::open(&self.path).map_err(crate::why)?;
        let mut b = Vec::new();
        f.seek(SeekFrom::Start(was.from)).map_err(crate::why)?;
        let (n, most) = ((was.at - was.from) as usize, JOINT + PART);
        f.take(most).read_to_end(&mut b).map_err(crate::why)?;
        if b.len() < n || b.len() as u64 == most || hash(&b[..n]) != was.sum {
            return Ok(None);
        }
        let new = &b[n..];
        let new = &new[..whole(new, self.enc)];
        let s = tidy(&self.enc.decode_without_bom_handling(new).0);
        // 앞서 \r까지만 읽었으면 그것으로 이미 줄을 바꿨다.
        let s = if n > 0 && b[n - 1] == b'\r' && new.first() == Some(&b'\n') { s[1..].to_string() } else { s };
        *was = seen(&b, was.from, was.at + new.len() as u64);
        self.stamp = stamp;
        Ok(Some(s))
    }

    /// Markdown이 가리키는 그림의 경로. 문서가 있는 폴더 안의 것만 준다.
    /// 네트워크 경로는 확인하려고 건드리기만 해도 로그인 정보가 나갈 수 있어 먼저 거른다.
    pub fn beside(&self, rel: &str) -> Option<PathBuf> {
        if rel.contains('\\') || !Path::new(rel).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)) {
            return None;
        }
        let dir = self.path.parent()?.canonicalize().ok()?;
        dir.join(rel).canonicalize().ok().filter(|p| p.starts_with(&dir) && p.is_file())
    }
}

/// 파일에 적을 바이트. 적을 수 없는 글자가 있으면 그 글자다.
pub fn encode(enc: &'static Encoding, bom: bool, text: &str) -> Result<Vec<u8>, char> {
    let mark = if bom { "\u{feff}" } else { "" };
    let wide = |f: fn(u16) -> [u8; 2]| mark.encode_utf16().chain(text.encode_utf16()).flat_map(f).collect();
    if enc == UTF_16LE {
        return Ok(wide(u16::to_le_bytes));
    }
    if enc == UTF_16BE {
        return Ok(wide(u16::to_be_bytes));
    }
    let (b, _, bad) = enc.encode(text);
    if bad {
        return Err(text.chars().find(|c| enc.encode(c.encode_utf8(&mut [0; 4])).2).unwrap_or('?'));
    }
    Ok([mark.as_bytes(), &b].concat())
}

/// 화면에 실을 수 있는 줄을 다 채우는 자리. 넘치지 않으면 None. 긴 줄은 100바이트마다 한 줄로 친다.
fn room<'a>(bytes: impl Iterator<Item = &'a u8>) -> Option<usize> {
    let (mut rows, mut run) = (0, 0);
    for (i, c) in bytes.enumerate() {
        run += 1;
        if *c == b'\n' || run == 100 {
            (rows, run) = (rows + 1, 0);
            if rows == ROWS {
                return Some(i);
            }
        }
    }
    None
}

/// 끝에서 쓰다 만 글자를 뺀 길이. 나머지는 파일이 늘어났을 때 이어서 읽는다.
fn whole(b: &[u8], enc: &'static Encoding) -> usize {
    if enc == UTF_8 {
        // 앞쪽에 깨진 글자가 있을 수 있으므로 마지막 글자만 본다.
        let last = b.iter().rposition(|c| c & 0xc0 != 0x80).unwrap_or(0);
        return match std::str::from_utf8(&b[last..]) {
            Err(e) if e.error_len().is_none() => last,
            _ => b.len(),
        };
    }
    if enc == UTF_16LE || enc == UTF_16BE {
        return b.len() & !1;
    }
    // 두 바이트 글자의 앞쪽만 있으면 끝에 이어진 128 이상 바이트가 홀수 개다.
    b.len() - (!enc.is_single_byte() && !b.iter().rev().take_while(|c| **c >= 0x80).count().is_multiple_of(2)) as usize
}

/// BOM → BOM 없는 UTF-16 → UTF-8 → EUC-KR(CP949) 순으로 시도한다. head는 파일의 첫 부분이다.
pub fn detect(head: &[u8], b: &[u8]) -> &'static Encoding {
    let bom = Encoding::for_bom(head).map(|(e, _)| e);
    bom.or_else(|| utf16(&head[..head.len().min(64 << 10)])).unwrap_or_else(|| match std::str::from_utf8(b) {
        // 몇 글자만 깨진 UTF-8을 통째로 CP949로 읽지 않도록, 처음 깨진 곳 둘레를 두 가지로 풀어 덜 깨지는 쪽을 고른다.
        Err(e) if e.error_len().is_some() => {
            let at = e.valid_up_to();
            let from = (at.saturating_sub(64 << 10)..at).find(|i| b[*i] & 0xc0 != 0x80).unwrap_or(at);
            let part = &b[from..b.len().min(at + (1 << 20))];
            let bad = |e: &'static Encoding| e.decode_without_bom_handling(part).0.matches('\u{fffd}').count();
            if bad(UTF_8) < bad(EUC_KR) { UTF_8 } else { EUC_KR }
        }
        _ => UTF_8,
    })
}

/// 줄과 쪽을 나누거나 색을 넣는 것(ESC) 말고는 글에 나올 일이 없는 문자
fn ctrl(c: u32) -> bool {
    c < 32 && !matches!(c, 9 | 10 | 12 | 13 | 27)
}

/// BOM이 없는 UTF-16. 두 방향으로 풀어 보고 글로 읽히는 쪽을 고른다.
fn utf16(head: &[u8]) -> Option<&'static Encoding> {
    // 한글 글이라도 띄어쓰기나 줄바꿈의 한쪽 바이트는 0이다.
    if !head.contains(&0) {
        return None;
    }
    let score = |enc: &'static Encoding| {
        let s = enc.decode_without_bom_handling(&head[..head.len() & !1]).0;
        let (mut good, mut all) = (0, 0);
        for c in s.trim_end_matches('\u{fffd}').chars() {
            if ctrl(c as u32) || c == '\u{fffd}' {
                return 0;
            }
            all += 1;
            good += matches!(c, '\t'..='~' | '가'..='힣' | '\u{3000}'..='\u{318f}' | '\u{4e00}'..='\u{9fff}') as usize;
        }
        if good * 10 >= all * 7 { good } else { 0 }
    };
    let (le, be) = (score(UTF_16LE), score(UTF_16BE));
    (le.max(be) > 0).then_some(if le >= be { UTF_16LE } else { UTF_16BE })
}

/// 글자로 된 파일인가. 텍스트 확장자면 전원이 나가 0으로 채워진 로그 같은 것도 열고, 모르는 확장자면 엄하게 본다.
fn is_text(head: &[u8], known: bool) -> bool {
    if head.is_empty() || Encoding::for_bom(head).is_some() || utf16(head).is_some() {
        return known || !head.is_empty();
    }
    let nul = head.iter().filter(|c| **c == 0).count();
    let odd = head.iter().filter(|c| ctrl(**c as u32)).count() - nul;
    if known { nul * 3 <= head.len() && odd * 50 <= head.len() + 400 } else { nul + odd == 0 }
}

/// 줄바꿈을 \n으로 맞추고, 화면에서 사라지는 NUL은 보이는 기호로 바꾼다.
fn tidy(s: &str) -> String {
    if !s.contains(['\r', '\0']) {
        return s.to_string();
    }
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        o.push(match c {
            '\r' => {
                it.next_if_eq(&'\n');
                '\n'
            }
            '\0' => '␀',
            c => c,
        });
    }
    o
}

/// JSON을 들여 써서 읽기 좋게 한다. 값은 해석하지 않고 그대로 옮기므로 큰 수나 겹친 이름도 달라지지 않는다.
fn pretty(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut o = String::with_capacity(s.len() * 2);
    let (mut i, mut deep) = (0, 0usize);
    let line = |o: &mut String, deep: usize| {
        o.push('\n');
        (0..deep).for_each(|_| o.push_str("  "));
    };
    while i < b.len() {
        // 깊이 겹친 파일이 들여쓰기만으로 메모리를 다 쓰지 못하게 한다.
        if o.len() > s.len() * 8 + (1 << 20) {
            return None;
        }
        let from = i;
        i += 1;
        match b[from] {
            b' ' | b'\t' | b'\n' => {}
            b'{' | b'[' => {
                o.push(b[from] as char);
                let next = b[i..].iter().position(|c| !c.is_ascii_whitespace()).map(|n| i + n);
                if let Some(n) = next.filter(|n| matches!(b[*n], b'}' | b']')) {
                    o.push(b[n] as char);
                    i = n + 1;
                } else {
                    deep += 1;
                    line(&mut o, deep);
                }
            }
            b'}' | b']' => {
                deep = deep.saturating_sub(1);
                line(&mut o, deep);
                o.push(b[from] as char);
            }
            b',' => {
                o.push(',');
                line(&mut o, deep);
            }
            b':' => o.push_str(": "),
            b'"' => {
                while i < b.len() && b[i] != b'"' {
                    i += 1 + (b[i] == b'\\') as usize;
                }
                i = (i + 1).min(b.len());
                // 깨진 파일에서 \ 뒤가 여러 바이트 글자면 그 중간을 가리킬 수 있다.
                while !s.is_char_boundary(i) {
                    i += 1;
                }
                o.push_str(&s[from..i]);
            }
            _ => {
                while i < b.len() && !matches!(b[i], b' ' | b'\t' | b'\n' | b'{' | b'}' | b'[' | b']' | b',' | b':' | b'"') {
                    i += 1;
                }
                o.push_str(&s[from..i]);
            }
        }
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn encodings() {
        let s = "가나다 대한민국 글\n관리 번호 12\n";
        let be: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(detect(&le(s), &le(s)), UTF_16LE);
        assert_eq!(detect(&be, &be), UTF_16BE);
        assert_eq!(detect(s.as_bytes(), s.as_bytes()), UTF_8);
        let kr = EUC_KR.encode(s).0;
        assert_eq!(detect(&kr, &kr), EUC_KR);
        // 쓰는 중이라 마지막 글자가 잘린 파일도 UTF-8이다.
        let half = &"로그 한 줄".as_bytes()[..13];
        assert_eq!((detect(half, half), whole(half, UTF_8)), (UTF_8, 11));
        assert_eq!(whole(&EUC_KR.encode("한글").0[..3], EUC_KR), 2);
        // 한 글자가 깨져도 나머지는 읽힌다. 깨진 곳이 뒤쪽이거나 끝 글자가 또 잘려도 같다.
        let line = "2026-12-24 정상 로그 한글 메시지\n";
        for lines in [3, 5000] {
            let torn = [line.repeat(lines).as_bytes(), &[0xed, 0x95, b'\n'], line.as_bytes(), &"끝".as_bytes()[..2]].concat();
            assert_eq!((detect(&torn[..99], &torn), whole(&torn, UTF_8)), (UTF_8, torn.len() - 2));
            let text = line.repeat(lines);
            let torn = [&EUC_KR.encode(&text).0[..], b"\xff\n", &EUC_KR.encode(&text).0[..]].concat();
            assert_eq!(detect(&torn[..99], &torn), EUC_KR);
        }
    }

    #[test]
    fn binary_is_not_text() {
        assert!(!is_text(b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xff\xff\0\0", true));
        assert!(!is_text(b"abc\x01def", false));
        assert!(!is_text(&(0..=255).cycle().take(4096).collect::<Vec<u8>>(), true));
        assert!(is_text(b"\x1b[31mERROR\x1b[0m\tx\r\n", false));
        // 전원이 나가 0으로 채워진 로그
        assert!(is_text(&[b"line one\nline two\n".as_slice(), &[0; 8]].concat(), true));
        assert!(is_text(&le("plain text, no BOM"), false));
    }

    #[test]
    fn long_files_show_one_end_and_grow() {
        let dir = std::env::temp_dir().join(format!("bms-text-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (p, line) = (dir.join("긴 로그.log"), |i: u32| format!("{i}번째 줄\n"));
        let add = |s: &[u8]| std::io::Write::write_all(&mut File::options().append(true).open(&p).unwrap(), s).unwrap();
        for enc in ["utf-8", "utf-16le"] {
            let bytes = |s: &str| if enc == "utf-8" { s.as_bytes().to_vec() } else { le(s) };
            std::fs::write(&p, bytes(&(0..600).map(line).collect::<String>())).unwrap();
            let (_, v) = open(&p, true, &json!({ "encoding": enc })).unwrap();
            let s = v["text"].as_str().unwrap();
            assert!(v["cut"][0] == 0 && s.starts_with("0번째 줄\n1번째") && s.ends_with("줄\n"), "{s}");
            let (mut t, v) = open(&p, true, &json!({ "encoding": enc, "part": "tail" })).unwrap();
            let s = v["text"].as_str().unwrap();
            assert!(v["cut"][0].as_u64() > Some(0) && s.ends_with("\n599번째 줄\n") && s.lines().all(|l| l.ends_with("번째 줄")), "{s}");
            // 쓰다 만 글자는 다 쓰인 뒤에 읽는다.
            let new = bytes("새 줄");
            add(&new[..new.len() - 1]);
            assert_eq!(t.more().unwrap().unwrap(), "새 ");
            add(&new[new.len() - 1..]);
            assert_eq!(t.more().unwrap().unwrap(), "줄");
            assert_eq!(t.more().unwrap().unwrap(), "");
            // 앞쪽을 같은 길이로 고치고 뒤에 덧붙이면 이어지는 글이 아니다.
            let mut all = std::fs::read(&p).unwrap();
            let k = all.len() - 600;
            all[k] ^= 1;
            all.extend(bytes("끝"));
            std::fs::write(&p, &all).unwrap();
            assert!(t.more().unwrap().is_none());
            std::fs::write(&p, "다른 글").unwrap();
            assert!(t.more().unwrap().is_none());
            // 크기는 작아도 줄이 너무 많은 파일
            std::fs::write(&p, bytes(&(0..500).map(|i| format!("{}上\n", i % 10)).collect::<String>())).unwrap();
            for ask in [json!({ "encoding": enc }), json!({ "encoding": enc, "part": "tail" })] {
                let (_, v) = open(&p, true, &ask).unwrap();
                let s = v["text"].as_str().unwrap();
                assert!(!v["cut"].is_null() && (140..=300).contains(&s.lines().count()) && s.lines().all(|l| l.ends_with('上') && l.chars().count() == 2), "{ask} {s}");
            }
        }
        // Markdown의 그림은 문서가 있는 폴더 안의 파일만 준다.
        std::fs::create_dir_all(dir.join("안")).unwrap();
        std::fs::write(dir.join("안/a.png"), "").unwrap();
        let (t, _) = open(&p, true, &Value::Null).unwrap();
        assert!(t.beside("안/a.png").is_some() && t.beside("./안/a.png").is_some());
        for bad in ["../a.png", "안/../../a.png", "/etc/passwd", "안\\a.png", "안", "없음.png", "\\\\server\\x.png"] {
            assert!(t.beside(bad).is_none(), "{bad}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn long_pretty_json_is_cut_on_lines() {
        let p = std::env::temp_dir().join(format!("bms-pretty-{}.json", std::process::id()));
        std::fs::write(&p, format!("[{}0]", "{\"가\":1},".repeat(200))).unwrap();
        for (part, first) in [("head", "["), ("tail", "  ")] {
            let (_, v) = open(&p, true, &json!({ "pretty": true, "part": part })).unwrap();
            let s = v["text"].as_str().unwrap();
            assert!(s.starts_with(first) && (290..=300).contains(&s.lines().count()), "{part} {}", s.lines().count());
            assert_eq!((v["cut"][0] == 0, s.ends_with("\n]")), (part == "head", part == "tail"));
        }
        std::fs::remove_file(p).unwrap();
    }

    #[test]
    fn tidy_lines() {
        assert_eq!(tidy("a\r\nb\rc\n\r\nd\0"), "a\nb\nc\n\nd␀");
    }

    #[test]
    fn pretty_keeps_values() {
        let s = r#"{"a":12345678901234567890,"a":1.0,"b":[],"c":[1,{"d":"x,\"{y}"}],"e":{ }}"#;
        assert_eq!(pretty(s).unwrap(), "{\n  \"a\": 12345678901234567890,\n  \"a\": 1.0,\n  \"b\": [],\n  \"c\": [\n    1,\n    {\n      \"d\": \"x,\\\"{y}\"\n    }\n  ],\n  \"e\": {}\n}");
        assert!(pretty(&"[".repeat(1 << 20)).is_none());
        for broken in ["\"\\", "\"\\한", "\"abc", "]]}", "{\"a\":", "한글 \"\\가\" x"] {
            pretty(broken);
        }
    }
}
