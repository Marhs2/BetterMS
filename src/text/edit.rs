//! 텍스트 파일 고치기: 고치지 않은 곳은 줄 바꿈의 종류와 깨진 바이트까지 그대로 적는다.

use super::{detect, encode, seen, tidy, Text};
use crate::ooxml::Res;
use encoding_rs::{DecoderResult, Encoding, UTF_8};
use serde_json::{json, Value};

/// 되돌릴 수 있는 횟수
const STEPS: usize = 300;
/// 줄 바꿈이 없던 글에 줄을 만들 때 쓰는 것
const EOL: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// 화면의 글자와 파일의 바이트가 다른 곳
#[derive(Clone, PartialEq, Debug)]
enum Odd { /** 다른 줄 바꿈이나 NUL */ Text(&'static str), /** 읽지 못한 바이트 */ Bytes(Box<[u8]>) }
/// 글의 한 조각. `odd`의 자리는 조각의 처음부터 센다.
#[derive(Clone, Default)]
struct Bit { text: String, odd: Vec<(usize, Odd)> }
/// `at`에 있던 `cut`을 `put`으로 바꿨다. 한 걸음 안의 자리는 모두 그 걸음 전의 글에서 센다.
struct Swap { at: usize, cut: Bit, put: Bit }

pub(super) struct Body {
    all: Bit,
    enc: &'static Encoding,
    /// 읽을 때의 인코딩. 읽지 못한 바이트는 이 인코딩으로 적을 때만 그대로 둔다.
    first: &'static Encoding,
    bom: bool,
    eol: &'static str,
    /// 끝에서 쓰다 만 글자
    rest: Vec<u8>,
    undo: Vec<Vec<Swap>>,
    redo: Vec<Vec<Swap>>,
    /// 파일과 같은 때의 `undo` 길이
    saved: Option<usize>,
    /// 지금 저장하고 있는 때의 `undo` 길이와 저장한 뒤의 파일
    sent: Option<(usize, super::Seen)>,
}

impl Body {
    fn read(bytes: &[u8], rest: &[u8], enc: &'static Encoding) -> Res<Body> {
        let bom = Encoding::for_bom(bytes).is_some_and(|b| b.0 == enc);
        let (mut raw, mut bad, mut at) = (String::new(), vec![], 0);
        let mut d = enc.new_decoder_with_bom_removal();
        loop {
            raw.reserve(d.max_utf8_buffer_length_without_replacement(bytes.len() - at).unwrap_or(64).max(64));
            let (r, n) = d.decode_to_string_without_replacement(&bytes[at..], &mut raw, true);
            at += n;
            match r {
                DecoderResult::InputEmpty => break,
                DecoderResult::OutputFull => {}
                DecoderResult::Malformed(n, over) => {
                    let end = at - over as usize;
                    bad.push((raw.len(), Odd::Bytes(bytes[end - n as usize..end].into())));
                    raw.push('\u{fffd}');
                }
            }
        }
        let count = |s: &str| raw.matches(s).count();
        let (both, cr, lf) = (count("\r\n"), count("\r"), count("\n"));
        let eol = [("\r\n", both), ("\n", lf - both), ("\r", cr - both)].into_iter().rev().max_by_key(|e| e.1).filter(|e| e.1 > 0).map_or(EOL, |e| e.0);
        let all = if cr == 0 && !raw.contains('\0') { Bit { text: raw, odd: bad } } else {
            let (mut o, mut odd, mut bad, mut from) = (String::with_capacity(raw.len()), vec![], bad.into_iter().peekable(), 0);
            let b = raw.as_bytes();
            loop {
                let to = b[from..].iter().position(|c| matches!(c, b'\r' | b'\n' | 0)).map_or(b.len(), |i| from + i);
                while let Some((i, x)) = bad.next_if(|x| x.0 < to) { odd.push((o.len() + i - from, x)) }
                o.push_str(&raw[from..to]);
                let (is, shown) = match b.get(to) { None => break, Some(0) => ("\0", "␀"), Some(b'\n') => ("\n", "\n"), _ if b.get(to + 1) == Some(&b'\n') => ("\r\n", "\n"), _ => ("\r", "\n") };
                if is != eol { odd.push((o.len(), Odd::Text(is))) }
                o.push_str(shown);
                from = to + is.len();
            }
            Bit { text: o, odd }
        };
        let o = Body { all, enc, first: enc, bom, eol, rest: rest.into(), undo: vec![], redo: vec![], saved: Some(0), sent: None };
        // 다시 적었을 때 같지 않으면 고치지 않은 곳까지 망가진다.
        // shortcut: 같은 글자를 여러 가지로 적는 인코딩(일본어·중국어 일부)은 그런 글자가 하나라도 있으면 고치지 못한다. 필요하면 그 글자도 odd에 담는다.
        if o.out().is_ok_and(|b| b.strip_suffix(rest) == Some(bytes)) { Ok(o) } else { Err(format!("{} 인코딩으로 그대로 저장할 수 없는 글자가 있어 고칠 수 없습니다.", enc.name())) }
    }

    /// 파일에 적을 바이트. 적을 수 없는 글자가 있으면 그 글자다.
    fn out(&self) -> Result<Vec<u8>, char> {
        let (t, odd) = (&self.all.text, &self.all.odd);
        if odd.is_empty() && self.eol == "\n" { return encode(self.enc, self.bom, t).map(|b| [b, self.rest.clone()].concat()) }
        let (mut o, mut s, mut from, mut bom, mut odd) = (vec![], String::with_capacity(t.len() + t.len() / 20), 0, self.bom, odd.iter().peekable());
        loop {
            let nl = t.as_bytes()[from..].iter().position(|c| *c == b'\n').map(|i| from + i);
            let other = odd.next_if(|x| nl.is_none_or(|n| x.0 <= n));
            let Some(to) = other.map(|x| x.0).or(nl) else { break };
            s.push_str(&t[from..to]);
            match other {
                Some((_, Odd::Bytes(_))) if self.enc != self.first => s.push('\u{fffd}'),
                Some((_, Odd::Bytes(b))) => {
                    o.extend(encode(self.enc, std::mem::take(&mut bom), &s)?);
                    o.extend_from_slice(b);
                    s.clear();
                }
                e => {
                    let e = if let Some((_, Odd::Text(e))) = e { e } else { self.eol };
                    // 사이의 글을 지워 만난 \r과 \n이 한 줄 바꿈으로 읽히지 않게 한다.
                    if e.starts_with('\n') && s.ends_with('\r') { s.push('\n') }
                    s.push_str(e);
                }
            }
            from = to + t[to..].chars().next().map_or(1, char::len_utf8);
        }
        s.push_str(&t[from..]);
        o.extend(encode(self.enc, bom, &s)?);
        o.extend_from_slice(&self.rest);
        Ok(o)
    }

    /// 앞에서부터 차례로 놓인 [처음, 끝)을 바꾸고 있던 것을 준다.
    fn swap(&mut self, l: &[(usize, usize, &Bit)]) -> Vec<Bit> {
        let Bit { text, odd } = &mut self.all;
        let was = l.iter().map(|(a, b, _)| {
            let r = odd.partition_point(|x| x.0 < *a)..odd.partition_point(|x| x.0 < *b);
            Bit { text: text[*a..*b].into(), odd: odd[r].iter().map(|x| (x.0 - a, x.1.clone())).collect() }
        }).collect();
        if !odd.is_empty() || l.iter().any(|x| !x.2.odd.is_empty()) {
            let (mut new, mut old, mut by) = (Vec::with_capacity(odd.len()), std::mem::take(odd).into_iter().peekable(), 0isize);
            for (a, b, put) in l {
                while let Some(x) = old.next_if(|x| x.0 < *a) { new.push((x.0.wrapping_add_signed(by), x.1)) }
                while old.next_if(|x| x.0 < *b).is_some() {}
                new.extend(put.odd.iter().map(|x| (a.wrapping_add_signed(by) + x.0, x.1.clone())));
                by += put.text.len() as isize - (b - a) as isize;
            }
            new.extend(old.map(|x| (x.0.wrapping_add_signed(by), x.1)));
            *odd = new;
        }
        if let [(a, b, put)] = l { text.replace_range(*a..*b, &put.text) } else {
            let (mut o, mut from) = (String::with_capacity(text.len()), 0);
            for (a, b, put) in l { o.push_str(&text[from..*a]); o.push_str(&put.text); from = *b }
            o.push_str(&text[from..]);
            *text = o;
        }
        was
    }

    fn state(&self) -> Value { json!({ "dirty": self.saved != Some(self.undo.len()), "undo": self.undo.len(), "redo": self.redo.len() }) }

    /// `edits`: [처음, 끝, 새 글]들, `len`: 화면에 있는 글의 길이, `join`: 앞의 것과 한 걸음으로 되돌린다.
    fn edit(&mut self, ask: &Value) -> Res<Value> {
        let t = &self.all.text;
        let (mut l, mut end) = (vec![], 0);
        for e in ask["edits"].as_array().into_iter().flatten() {
            let (Some(a), Some(b), Some(s)) = (e[0].as_u64(), e[1].as_u64(), e[2].as_str()) else { return Err("고칠 곳이 잘못되었습니다.".into()) };
            let (a, b) = (a as usize, b as usize);
            if a < end || a > b || !t.is_char_boundary(a) || !t.is_char_boundary(b) { return Err("고칠 곳이 잘못되었습니다.".into()) }
            l.push((a, b, Bit { text: tidy(s), odd: vec![] }));
            end = b;
        }
        if l.is_empty() || ask["len"].as_u64() != Some(t.len() as u64) { return Err("화면의 글이 파일과 다릅니다. 다시 읽은 뒤에 고쳐 주세요.".into()) }
        if t.len() + l.iter().map(|x| x.2.text.len()).sum::<usize>() > u32::MAX as usize / 4 { return Err("글이 너무 길어집니다.".into()) }
        let was = self.swap(&l.iter().map(|(a, b, s)| (*a, *b, s)).collect::<Vec<_>>());
        self.redo.clear();
        let n = self.undo.len();
        self.saved = self.saved.filter(|s| *s <= n);
        self.sent = self.sent.take().filter(|s| s.0 <= n);
        let new: Vec<Swap> = l.into_iter().zip(was).map(|((at, _, put), cut)| Swap { at, cut, put }).collect();
        // 저장한 때를 지나 이어 붙이면 저장한 뒤에 고친 것을 모른다.
        let fresh = self.saved == Some(n) || self.sent.as_ref().is_some_and(|s| s.0 == n);
        if let (true, [s], Some([p])) = (ask["join"] == true && !fresh, &new[..], self.undo.last_mut().map(|l| &mut l[..])) {
            if p.join(s) { return Ok(self.state()) }
        }
        self.undo.push(new);
        if self.undo.len() > STEPS {
            self.undo.remove(0);
            self.saved = self.saved.and_then(|s| s.checked_sub(1));
            self.sent = self.sent.take().and_then(|s| Some((s.0.checked_sub(1)?, s.1)));
        }
        Ok(self.state())
    }

    /// 화면은 `edits`대로 제 글을 바꾼다.
    fn turn(&mut self, again: bool) -> Res<Value> {
        let l = if again { self.redo.pop() } else { self.undo.pop() }.ok_or(if again { "다시 할 것이 없습니다." } else { "되돌릴 것이 없습니다." })?;
        let mut by = 0isize;
        let new: Vec<(usize, usize, &Bit)> = l.iter().map(|s| {
            let (a, old, put) = if again { (s.at, &s.cut, &s.put) } else { (s.at.wrapping_add_signed(by), &s.put, &s.cut) };
            by += s.put.text.len() as isize - s.cut.text.len() as isize;
            (a, a + old.text.len(), put)
        }).collect();
        self.swap(&new);
        let edits = new.iter().map(|(a, b, s)| json!([a, b, s.text])).collect::<Vec<_>>();
        if again { self.undo.push(l) } else { self.redo.push(l) }
        let mut o = self.state();
        o["edits"] = json!(edits);
        Ok(o)
    }
}

impl Swap {
    /// 바로 뒤에 고친 `s`가 이 자리와 닿아 있으면 하나로 만든다.
    fn join(&mut self, s: &Swap) -> bool {
        let (end, cut) = (self.at + self.put.text.len(), s.at + s.cut.text.len());
        if s.at > end || cut < self.at { return false }
        let (a, b) = (self.at.saturating_sub(s.at), s.cut.text.len() - cut.saturating_sub(end));
        self.cut = [&s.cut.part(0, a), &self.cut, &s.cut.part(b, s.cut.text.len())].into_iter().fold(Bit::default(), Bit::add);
        let from = s.at.saturating_sub(self.at);
        self.put = [&self.put.part(0, from), &s.put, &self.put.part((cut.max(self.at) - self.at).min(self.put.text.len()), self.put.text.len())].into_iter().fold(Bit::default(), Bit::add);
        self.at = self.at.min(s.at);
        true
    }
}

impl Bit {
    fn part(&self, a: usize, b: usize) -> Bit { Bit { text: self.text[a..b].into(), odd: self.odd.iter().filter(|x| (a..b).contains(&x.0)).map(|x| (x.0 - a, x.1.clone())).collect() } }
    fn add(mut self, b: &Bit) -> Bit {
        self.odd.extend(b.odd.iter().map(|x| (self.text.len() + x.0, x.1.clone())));
        self.text.push_str(&b.text);
        self
    }
}

impl Text {
    /// 아직 파일이 없는 새 글
    pub fn blank(path: &std::path::Path) -> Text {
        let mut t = Text { path: path.into(), enc: UTF_8, seen: seen(b"", 0, 0), stamp: None, view: None, body: None, lost: false };
        t.body = Body::read(b"", b"", UTF_8).ok();
        t
    }
    /// 처음 고칠 때 만든다. 보기만 하는 큰 파일은 메모리에 남기지 않는다.
    fn body(&mut self) -> Res<&mut Body> {
        if self.body.is_none() {
            let b = std::fs::read(&self.path).map_err(crate::why)?;
            let at = self.seen.at as usize;
            if self.stamp != crate::stamp(&self.path) || b.len() < at || seen(&b[..at], 0, self.seen.at).sum != self.seen.sum {
                return Err("파일이 그사이에 바뀌었습니다. 다시 읽은 뒤에 고쳐 주세요.".into());
            }
            let mut o = Body::read(&b[..at], &b[at..], self.enc)?;
            if self.lost { o.saved = None }
            self.body = Some(o);
        }
        Ok(self.body.as_mut().expect("방금 만들었다"))
    }
    pub fn edit(&mut self, ask: &Value) -> Res<Value> {
        if let Some(why) = self.view { return Err(why.into()) }
        self.body()?.edit(ask)
    }
    pub fn turn(&mut self, again: bool) -> Res<Value> { self.body.as_mut().ok_or("되돌릴 것이 없습니다.")?.turn(again) }
    /// 지금 글. `open`이 주는 것과 같은 모양이다.
    pub fn now(&mut self, ask: &Value) -> Res<Value> {
        if self.view == Some(super::CUT) { return Err(super::CUT.into()) }
        let b = self.body()?;
        let s = if ask["pretty"] == true { super::pretty(&b.all.text).ok_or(super::DEEP)? } else { b.all.text.clone() };
        let bad = b.all.odd.iter().any(|x| matches!(x.1, Odd::Bytes(_)));
        let mut o = json!({ "type": "text", "text": s, "encoding": b.enc.name(), "bad": bad, "size": s.len(), "cut": null, "info": [["인코딩", b.enc.name()]] });
        o["edit"] = b.state();
        self.view = (ask["pretty"] == true).then_some(super::PRETTY);
        Ok(o)
    }
    /// 파일에 적을 바이트. 지금 인코딩에 없는 글자가 있으면 그 글자와 인코딩을 돌려준다.
    pub fn bytes(&mut self, utf8: bool) -> Res<Result<Vec<u8>, (char, &'static str)>> {
        let Some(b) = &mut self.body else { return std::fs::read(&self.path).map(Ok).map_err(crate::why) };
        let was = (b.enc, b.bom);
        if utf8 && b.enc != UTF_8 { (b.enc, b.bom) = (UTF_8, false) }
        let o = match b.out() { Ok(o) => o, Err(c) => return Ok(Err((c, was.0.name()))) };
        self.enc = b.enc;
        b.sent = Some((b.undo.len(), seen(&o, 0, (o.len() - b.rest.len()) as u64)));
        Ok(Ok(o))
    }
    /// 따로 적어 둘 바이트. 다시 읽을 때 다른 인코딩으로 읽히면 UTF-8로 적는다.
    pub fn copy(&mut self) -> Res<Result<Vec<u8>, (char, &'static str)>> {
        let Some(b) = &mut self.body else { return self.bytes(false) };
        if let Some(o) = b.out().ok().filter(|o| detect(o, o) == b.enc) { return Ok(Ok(o)) }
        let was = std::mem::replace(&mut b.enc, UTF_8);
        let bom = std::mem::replace(&mut b.bom, false);
        let o = b.out().map_err(|c| (c, UTF_8.name()));
        (b.enc, b.bom) = (was, bom);
        Ok(o)
    }
    pub fn saved(&mut self, path: &std::path::Path) {
        (self.path, self.stamp, self.lost) = (path.into(), crate::stamp(path), false);
        if let Some((n, s)) = self.body.as_mut().and_then(|b| b.sent.take()) {
            self.seen = s;
            if let Some(b) = &mut self.body { b.saved = Some(n) }
        }
    }
    /// `path`의 저장하지 못한 내용이다. 다 되돌려도 파일과 같지 않다.
    pub fn lose(&mut self, path: &std::path::Path) -> Res<()> {
        self.lost = true;
        if self.view.is_none() { self.body()?; }
        self.path = path.into();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::{EUC_KR, SHIFT_JIS, UTF_16BE, UTF_16LE};

    fn read(b: &[u8], enc: &'static Encoding) -> Body { Body::read(b, b"", enc).unwrap() }
    fn put(b: &mut Body, a: usize, z: usize, t: &str, join: bool) -> Value { b.edit(&json!({ "edits": [[a, z, t]], "len": b.all.text.len(), "join": join })).unwrap() }

    #[test]
    fn untouched_bytes_stay() {
        for t in ["", "가", "가\n", "가\r\n나\r\n", "가\r\n나\n다\r\n", "a\rb\rc", "\r\n\r\r\n\n\r", "\0가\0\r\n나\n"] {
            for (enc, bom) in [(UTF_8, true), (UTF_8, false), (EUC_KR, false), (UTF_16LE, true), (UTF_16LE, false), (UTF_16BE, true)] {
                let was = encode(enc, bom, t).unwrap();
                let mut b = read(&was, enc);
                assert_eq!((b.out().unwrap(), &b.all.text), (was.clone(), &tidy(t)), "{t:?}");
                // 맨 앞과 맨 끝을 고쳤다가 되돌려도 같다.
                let n = b.all.text.len();
                put(&mut b, n, n, "끝\n", false);
                put(&mut b, 0, 0, "앞", false);
                assert_eq!(b.out().unwrap(), encode(enc, bom, &format!("앞{t}끝{}", b.eol)).unwrap(), "{t:?}");
                put(&mut b, 0, n + 7, "", false);
                for _ in 0..3 { b.turn(false).unwrap(); }
                assert_eq!((b.out().unwrap(), b.state()["dirty"].as_bool()), (was, Some(false)));
            }
        }
        // 읽지 못한 바이트와 반쪽 글자
        let kr = |s: &str| EUC_KR.encode(s).0.into_owned();
        for (was, enc) in [([&kr("가\r\n")[..], b"\xff", &kr("나\n")].concat(), EUC_KR), ([b"a\xff\xe3\x80b".as_slice(), "가".as_bytes()].concat(), UTF_8), (b"a\0\0\xd8b\0\0\xdc".to_vec(), UTF_16LE)] {
            let mut b = Body::read(&was, b"\xb0", enc).unwrap();
            assert_eq!(b.all.text, tidy(&enc.decode_with_bom_removal(&was).0));
            put(&mut b, 0, 0, "x", false);
            let x = if enc == UTF_16LE { b"x\0".as_slice() } else { b"x" };
            assert_eq!(b.out().unwrap(), [x, &was, b"\xb0"].concat());
            let n = b.all.text.len();
            put(&mut b, 0, n, "", false);
            b.turn(false).unwrap();
            assert_eq!(b.out().unwrap(), [x, &was, b"\xb0"].concat());
        }
        // 사이를 지워 만난 \r과 \n은 두 줄이다.
        let mut b = read(b"a\rb\nc\n", UTF_8);
        put(&mut b, 2, 3, "", false);
        assert_eq!(b.out().unwrap(), b"a\r\n\nc\n");
        // 같은 글자의 다른 표기가 있으면 고치지 않는다.
        assert!(Body::read(b"\xfa\x54", b"", SHIFT_JIS).is_err());
    }

    #[test]
    fn typing_is_one_step() {
        let mut b = read("가나다".as_bytes(), UTF_8);
        for (i, c) in ["ㅎ", "하", "한"].iter().enumerate() { put(&mut b, 3, 3 + if i > 0 { 3 } else { 0 }, c, i > 0); }
        put(&mut b, 6, 6, "글", true);
        assert_eq!((b.all.text.as_str(), b.undo.len()), ("가한글나다", 1));
        // 지운 것도 앞뒤로 이어진다.
        put(&mut b, 12, 15, "", false);
        put(&mut b, 9, 12, "", true);
        put(&mut b, 6, 9, "", true);
        assert_eq!((b.all.text.as_str(), b.undo.len()), ("가한", 2));
        b.turn(false).unwrap();
        assert_eq!(b.turn(false).unwrap()["edits"], json!([[3, 9, ""]]));
        assert_eq!(b.all.text, "가나다");
        b.turn(true).unwrap();
        b.turn(true).unwrap();
        assert_eq!(b.all.text, "가한");
        // 여러 곳을 한 번에 바꾼다.
        let mut b = read(b"a\r\nb a\na", UTF_8);
        b.edit(&json!({ "edits": [[0, 1, "xy"], [4, 5, ""], [6, 7, "z"]], "len": 7 })).unwrap();
        assert_eq!(b.out().unwrap(), b"xy\r\nb \nz");
        assert_eq!(b.turn(false).unwrap()["edits"], json!([[0, 2, "a"], [5, 5, "a"], [6, 7, "a"]]));
        assert_eq!(b.out().unwrap(), b"a\r\nb a\na");
        for bad in [json!([[0, 9, ""]]), json!([[3, 2, ""]]), json!([[2, 3, ""], [1, 2, ""]]), json!([])] { assert!(b.edit(&json!({ "edits": bad, "len": 7 })).is_err()) }
        assert!(b.edit(&json!({ "edits": [[0, 0, "a"]], "len": 6 })).is_err());
    }

    #[test]
    fn saves_in_the_same_encoding_or_asks() {
        let p = std::env::temp_dir().join(format!("bms-pad-{}.txt", std::process::id()));
        let ask = |path: &str, v: Value| -> Value { serde_json::from_slice(&crate::handle(path, v.to_string().as_bytes()).body).unwrap() };
        let kr = |s: &str| EUC_KR.encode(s).0.into_owned();
        std::fs::write(&p, kr("가나\r\n다")).unwrap();
        let o = ask("/api/open", json!({ "path": p }));
        let (id, edit) = (o["id"].clone(), |a: usize, t: &str, len: usize| ask("/api/edit", json!({ "id": o["id"], "edits": [[a, a, t]], "len": len, "join": true })));
        assert_eq!(edit(10, "라", 10), json!({ "dirty": true, "undo": 1, "redo": 0 }));
        let o = ask("/api/save", json!({ "id": id, "path": p, "stamp": o["stamp"] }));
        assert_eq!(std::fs::read(&p).unwrap(), kr("가나\r\n다라"));
        // 저장한 뒤에 이어 친 것은 따로 되돌린다.
        assert_eq!(edit(13, "😀", 13), json!({ "dirty": true, "undo": 2, "redo": 0 }));
        assert_eq!(ask("/api/save", json!({ "id": id, "path": p, "stamp": o["stamp"] })), json!({ "bad": "😀", "enc": "EUC-KR" }));
        assert_eq!(std::fs::read(&p).unwrap(), kr("가나\r\n다라"));
        // 따로 적어 두는 것은 묻지 않고, 저장한 것으로 치지 않는다.
        let side = p.with_extension("draft");
        ask("/api/save", json!({ "id": id, "path": side, "copy": true, "force": true }));
        assert_eq!(std::fs::read_to_string(&side).unwrap(), "가나\r\n다라😀");
        let d = ask("/api/open", json!({ "path": p, "from": side }));
        assert_eq!((d["text"].as_str(), d["encoding"].as_str()), (Some("가나\n다라😀"), Some("UTF-8")));
        assert_eq!(ask("/api/pages", json!({ "id": d["id"] }))["edit"]["dirty"], true);
        let o = ask("/api/save", json!({ "id": id, "path": p, "stamp": o["stamp"], "utf8": true }));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "가나\r\n다라😀");
        assert_eq!(ask("/api/undo", json!({ "id": id }))["edits"], json!([[13, 17, ""]]));
        assert_eq!(ask("/api/pages", json!({ "id": id }))["text"], "가나\n다라");
        // 밖에서 고친 파일은 덮어쓰지 않는다.
        std::fs::write(&p, "다른 글이다").unwrap();
        assert_eq!(ask("/api/save", json!({ "id": id, "path": p, "stamp": o["stamp"] })), json!({ "changed": true }));
        // 보인 뒤에 바뀐 파일은 다시 읽어야 고친다.
        let o = ask("/api/open", json!({ "path": p }));
        std::fs::write(&p, "또 다른 글").unwrap();
        assert!(ask("/api/edit", json!({ "id": o["id"], "edits": [[0, 0, "a"]], "len": 16 }))["error"].is_string());
        let o = ask("/api/open", json!({ "path": p, "pretty": true }));
        assert!(ask("/api/edit", json!({ "id": o["id"], "edits": [[0, 0, "a"]], "len": o["text"].as_str().unwrap().len() }))["error"].is_string());
        std::fs::remove_file(&p).unwrap();
        std::fs::remove_file(&side).unwrap();
        // 새 글
        let o = ask("/api/open", json!({ "path": "새 문서.md", "blank": true }));
        assert_eq!((o["text"].as_str(), o["kind"].as_str()), (Some(""), Some("text")));
        assert_eq!(ask("/api/edit", json!({ "id": o["id"], "edits": [[0, 0, "a"]], "len": 0 }))["dirty"], true);
        assert_eq!(ask("/api/undo", json!({ "id": o["id"] }))["dirty"], false);
    }
}
