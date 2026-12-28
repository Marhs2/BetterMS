//! PDF에 메모와 표시를 더한다. 원래 바이트는 그대로 두고 바뀐 객체만 뒤에 덧붙인다(ISO 32000-2의 7.5.6).

use crate::crypt::{cbc, digest, hexed, seal};
use crate::ooxml::Res;
use md5::Md5;
use serde_json::{json, Value};
use sha2::{Sha256, Sha384, Sha512};
use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::Arc;

/// 되돌릴 수 있는 횟수
const STEPS: usize = 300;
const DAMAGED: &str = "파일 구조가 손상된 PDF라 메모와 표시를 넣을 수 없습니다.";
const SHUT: &str = "만든 사람이 메모와 표시를 넣지 못하게 막아 둔 PDF입니다.";
const LOCK: &str = "암호를 거는 방식을 알 수 없어 메모와 표시를 넣을 수 없습니다.";

/// 객체 하나: 세대, `<<…>>`나 `[…]`, 흐름. 글은 모두 `<16진수>`로 적혀 있다.
type Obj = (u32, String, Option<String>);
type Objs = BTreeMap<u32, Arc<Obj>>;

/// 덧붙일 때 알아야 할 원래 파일의 꼬리
struct Tail { /** 마지막 xref가 적힌 자리 */ prev: usize, /** 파일 앞에 붙은 군더더기의 길이 */ junk: usize, table: bool, size: u32, /** Root, Info, ID, Encrypt를 적힌 그대로 */ keep: Vec<u8>, lock: Option<Lock> }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Way { Bare, Rc4, Aes, Aes256 }
struct Lock { key: Vec<u8>, text: Way, stream: Way }

pub struct Pdf { src: Arc<Vec<u8>>, now: Arc<Vec<u8>>, tail: Res<Tail>, objs: Objs, undo: Vec<Objs>, redo: Vec<Objs>, saved: Option<usize> }

impl Pdf {
    pub fn new(src: Vec<u8>, pass: &str) -> Pdf {
        let (tail, src) = (Tail::read(&src, pass), Arc::new(src));
        Pdf { now: src.clone(), src, tail, objs: Objs::new(), undo: vec![], redo: vec![], saved: Some(0) }
    }
    /// 고친 것까지 담은 파일과 다음에 쓸 객체 번호
    pub fn bytes(&self) -> (Arc<Vec<u8>>, u32) {
        (self.now.clone(), self.objs.keys().last().map_or(0, |n| n + 1).max(self.tail.as_ref().map_or(0, |t| t.size)))
    }
    fn state(&self) -> Value { json!({ "dirty": self.saved != Some(self.undo.len()), "undo": self.undo.len(), "redo": self.redo.len() }) }
    pub fn lose(&mut self) { self.saved = None }
    pub fn saved(&mut self) { self.saved = Some(self.undo.len()) }

    /// `objs`: [번호, 세대, 내용, 흐름]. 내용이 null이면 우리가 넣었던 객체를 뺀다.
    pub fn edit(&mut self, v: &Value) -> Res<Value> {
        let tail = self.tail.as_ref().map_err(Clone::clone)?;
        let mut new = self.objs.clone();
        for o in v["objs"].as_array().into_iter().flatten() {
            let n = |i: usize| o[i].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(DAMAGED);
            let (num, gen) = (n(0)?, n(1)?);
            match o[2].as_str() {
                Some(s) => { new.insert(num, Arc::new((gen, s.into(), o[3].as_str().map(Into::into)))); }
                None if num >= tail.size => { new.remove(&num); }
                None => {}
            }
        }
        let now = tail.join(&self.src, &new)?;
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) { self.saved = None }
        self.undo.push(std::mem::replace(&mut self.objs, new));
        if self.undo.len() > STEPS { self.undo.remove(0); self.saved = self.saved.and_then(|s| s.checked_sub(1)) }
        self.now = Arc::new(now);
        Ok(self.state())
    }
    pub fn turn(&mut self, again: bool) -> Res<Value> {
        let (from, to) = if again { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        if let Some(o) = from.pop() {
            to.push(std::mem::replace(&mut self.objs, o));
            self.now = if self.objs.is_empty() { self.src.clone() } else { Arc::new(self.tail.as_ref().map_err(Clone::clone)?.join(&self.src, &self.objs)?) };
        }
        Ok(self.state())
    }
}

// ── 읽기 ──

fn find(b: &[u8], w: &[u8]) -> Option<usize> { b.windows(w.len()).position(|k| k == w) }
fn plain(c: u8) -> bool { !c.is_ascii_whitespace() && c != 0 && !b"()<>[]{}/%".contains(&c) }
fn blank(b: &[u8], mut i: usize) -> usize {
    while let Some(c) = b.get(i) {
        if *c == b'%' { while b.get(i).is_some_and(|c| !b"\r\n".contains(c)) { i += 1 } } else if c.is_ascii_whitespace() || *c == 0 { i += 1 } else { break }
    }
    i
}
/// `i`에서 시작하는 것 하나의 끝
fn skip(b: &[u8], i: usize, deep: u8) -> Option<usize> {
    let (mut i, two) = (blank(b, i), |i: usize, w: &[u8]| b.get(i..i + 2) == Some(w));
    if deep > 60 { return None }
    if two(i, b"<<") || b.get(i) == Some(&b'[') {
        let dict = b[i] == b'<';
        i += 1 + dict as usize;
        loop {
            i = blank(b, i);
            if if dict { two(i, b">>") } else { b.get(i)? == &b']' } { return Some(i + 1 + dict as usize) }
            i = skip(b, i, deep + 1)?;
        }
    }
    match b.get(i)? {
        b'<' => Some(i + find(&b[i..], b">")? + 1),
        b'(' => {
            let mut n = 0;
            loop {
                match b.get(i)? { b'\\' => i += 1, b'(' => n += 1, b')' => n -= 1, _ => {} }
                i += 1;
                if n == 0 { return Some(i) }
            }
        }
        c => {
            let from = i;
            if *c == b'/' { i += 1 }
            while b.get(i).is_some_and(|c| plain(*c)) { i += 1 }
            (i > from).then_some(i)
        }
    }
}
/// 사전에서 `key`의 값을 적힌 그대로
fn entry<'a>(b: &'a [u8], dict: usize, key: &str) -> Option<&'a [u8]> {
    let mut i = blank(b, dict);
    if b.get(i..i + 2) != Some(b"<<") { return None }
    i += 2;
    loop {
        i = blank(b, i);
        if b.get(i)? != &b'/' { return None }
        let end = skip(b, i, 0)?;
        let (name, from) = (&b[i + 1..end], blank(b, end));
        let mut to = skip(b, from, 0)?;
        // `5 0 R`
        let gen = skip(b, to, 0).filter(|_| b[from].is_ascii_digit());
        if let Some(e) = gen.and_then(|g| Some((g, skip(b, g, 0)?))).filter(|(g, e)| b[blank(b, *g)..*e] == *b"R").map(|e| e.1) { to = e }
        if name == key.as_bytes() { return Some(&b[from..to]) }
        i = to;
    }
}
fn number(b: &[u8]) -> Option<i64> { std::str::from_utf8(b).ok()?.trim().parse().ok() }
fn naming(b: Option<&[u8]>) -> &[u8] { b.and_then(|b| b.strip_prefix(b"/")).unwrap_or(b"") }
/// `(글)`이나 `<16진수>`의 바이트
fn said(b: &[u8]) -> Vec<u8> {
    if b.first() == Some(&b'<') { return hexed(&b[1..b.len() - 1]) }
    let (mut o, mut l) = (vec![], b.get(1..b.len().saturating_sub(1)).unwrap_or(b"").iter().copied().peekable());
    while let Some(c) = l.next() {
        if c == b'\r' { l.next_if_eq(&b'\n'); o.push(b'\n'); continue }
        if c != b'\\' { o.push(c); continue }
        let Some(c) = l.next() else { break };
        match c {
            b'n' => o.push(b'\n'), b'r' => o.push(b'\r'), b't' => o.push(b'\t'), b'b' => o.push(8), b'f' => o.push(12),
            b'\n' => {}
            b'\r' => { l.next_if_eq(&b'\n'); }
            b'0'..=b'7' => { let mut n = (c - b'0') as u32; for _ in 0..2 { if let Some(d) = l.next_if(|d| (b'0'..=b'7').contains(d)) { n = n * 8 + (d - b'0') as u32 } } o.push(n as u8) }
            c => o.push(c),
        }
    }
    o
}

impl Tail {
    fn read(b: &[u8], pass: &str) -> Res<Tail> {
        let junk = find(&b[..b.len().min(1024)], b"%PDF-").ok_or(DAMAGED)?;
        let last = b.windows(9).rposition(|w| w == b"startxref").ok_or(DAMAGED)?;
        let from = blank(b, last + 9);
        let prev = number(&b[from..skip(b, from, 0).ok_or(DAMAGED)?]).and_then(|n| usize::try_from(n).ok()).ok_or(DAMAGED)?;
        // 앞에 군더더기가 붙은 파일은 자리를 `%PDF-`부터 세기도 하고 파일의 처음부터 세기도 한다.
        let (dict, junk, table) = [0, junk].into_iter().find_map(|j| {
            let at = blank(b, prev.checked_add(j).filter(|a| *a < b.len())?);
            if b[at..].starts_with(b"xref") { return Some((at + find(&b[at..], b"trailer")? + 7, j, true)) }
            let obj = (0..3).try_fold(at, |i, _| skip(b, i, 0)).filter(|e| b[..*e].ends_with(b"obj"))?;
            (naming(entry(b, obj, "Type")) == b"XRef").then_some((obj, j, false))
        }).ok_or(DAMAGED)?;
        let size = entry(b, dict, "Size").and_then(number).and_then(|n| u32::try_from(n).ok()).filter(|n| *n < 1 << 30).ok_or(DAMAGED)?;
        entry(b, dict, "Root").ok_or(DAMAGED)?;
        let keep = ["Root", "Info", "ID", "Encrypt"].iter().filter_map(|k| Some([b"/", k.as_bytes(), b" ", entry(b, dict, k)?].concat())).collect::<Vec<_>>().concat();
        let lock = match entry(b, dict, "Encrypt").filter(|e| *e != b"null") {
            Some(e) => {
                let at = if e.starts_with(b"<<") { e.as_ptr() as usize - b.as_ptr() as usize } else {
                    // 암호 사전은 압축한 객체 묶음에 넣을 수 없어 그대로 적혀 있다. 고친 적이 있으면 마지막 것이 맞다.
                    let mark = [e.strip_suffix(b"R").ok_or(LOCK)?, b"obj"].concat();
                    let i = (1..=b.len().saturating_sub(mark.len())).rev().find(|i| b[*i..].starts_with(&mark) && !b[i - 1].is_ascii_digit()).ok_or(LOCK)?;
                    i + mark.len()
                };
                let id = entry(b, dict, "ID").and_then(|d| d.strip_prefix(b"[")).and_then(|d| Some(said(&d[blank(d, 0)..skip(d, 0, 0)?]))).unwrap_or_default();
                Some(Lock::new(b, at, &id, pass)?)
            }
            None => None,
        };
        Ok(Tail { prev, junk, table, size, keep, lock })
    }

    /// 원래 파일 뒤에 바뀐 객체와 그 자리표를 붙인다. 자리표는 원래 파일과 같은 꼴로 적는다.
    fn join(&self, src: &[u8], objs: &Objs) -> Res<Vec<u8>> {
        let mut o = src.to_vec();
        if !o.ends_with(b"\n") { o.push(b'\n') }
        let mut at: Vec<(u32, u32, usize)> = vec![];
        for (n, obj) in objs {
            at.push((*n, obj.0, o.len() - self.junk));
            o.extend(format!("{n} {} obj\n", obj.0).bytes());
            let dict = match &self.lock { Some(l) => l.text(&obj.1, *n, obj.0)?, None => obj.1.clone() };
            if let Some(s) = &obj.2 {
                let s = match &self.lock { Some(l) => l.seal(l.stream, s.as_bytes(), *n, obj.0)?, None => s.clone().into_bytes() };
                o.extend(format!("{} /Length {}>>\nstream\n", dict.strip_suffix(">>").ok_or(DAMAGED)?, s.len()).bytes());
                o.extend(s);
                o.extend(b"\nendstream");
            } else { o.extend(dict.bytes()) }
            o.extend(b"\nendobj\n");
        }
        let here = o.len() - self.junk;
        let me = self.size.max(at.last().map_or(0, |a| a.0 + 1));
        if !self.table { at.push((me, 0, here)) }
        let runs = at.chunk_by(|a, b| a.0 + 1 == b.0);
        let size = at.last().map_or(0, |a| a.0 + 1).max(self.size);
        if self.table {
            // 0번부터 적지 않으면 번호를 잘못 짚는 프로그램이 있다.
            o.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
            for r in runs {
                o.extend(format!("{} {}\n", r[0].0, r.len()).bytes());
                for (_, gen, at) in r { o.extend(format!("{at:010} {gen:05} n\r\n").bytes()) }
            }
            o.extend(format!("trailer\n<</Size {size}/Prev {}", self.prev).bytes());
            o.extend(&self.keep);
            o.extend(b">>");
        } else {
            let index: Vec<String> = runs.map(|r| format!("{} {}", r[0].0, r.len())).collect();
            let wide = if here >> 32 == 0 { 4 } else { 8 };
            o.extend(format!("{me} 0 obj\n<</Type/XRef/Size {size}/Prev {}/W[1 {wide} 2]/Index[{}]/Length {}", self.prev, index.join(" "), at.len() * (wide + 3)).bytes());
            o.extend(&self.keep);
            o.extend(b">>\nstream\n");
            for (_, gen, at) in &at { o.push(1); o.extend(&(*at as u64).to_be_bytes()[8 - wide..]); o.extend((*gen as u16).to_be_bytes()) }
            o.extend(b"\nendstream\nendobj");
        }
        o.extend(format!("\nstartxref\n{here}\n%%EOF\n").bytes());
        Ok(o)
    }
}

// ── 암호 ──

/// 모자란 암호를 채우는 바이트
const PAD: [u8; 32] = [0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A];

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: [u8; 256] = std::array::from_fn(|i| i as u8);
    let (mut i, mut j) = (0u8, 0u8);
    for k in 0..256 { j = j.wrapping_add(s[k]).wrapping_add(key[k % key.len()]); s.swap(k, j as usize) }
    j = 0;
    data.iter().map(|c| { i = i.wrapping_add(1); j = j.wrapping_add(s[i as usize]); s.swap(i as usize, j as usize); c ^ s[s[i as usize].wrapping_add(s[j as usize]) as usize] }).collect()
}

/// AES-256에서 암호를 섞는 방법. 5판은 SHA-256 한 번이고 6판은 64번이 넘게 돌린다(2.B).
fn mix(pass: &[u8], salt: &[u8], more: &[u8], rev: i64) -> Res<Vec<u8>> {
    let mut k = digest::<Sha256>(&[pass, salt, more]);
    if rev < 6 { return Ok(k) }
    for i in 0.. {
        let e = seal(&k[..16], &k[16..32], &[pass, &k, more].concat().repeat(64))?;
        k = match e[..16].iter().map(|b| *b as u32).sum::<u32>() % 3 { 0 => digest::<Sha256>(&[&e]), 1 => digest::<Sha384>(&[&e]), _ => digest::<Sha512>(&[&e]) };
        if i >= 63 && *e.last().unwrap() as i32 <= i - 31 { break }
    }
    k.truncate(32);
    Ok(k)
}

impl Lock {
    fn new(b: &[u8], at: usize, id: &[u8], pass: &str) -> Res<Lock> {
        let num = |k: &str| entry(b, at, k).and_then(number);
        let text = |k: &str| entry(b, at, k).map(said).unwrap_or_default();
        let (v, rev, p) = (num("V").unwrap_or(0), num("R").ok_or(LOCK)?, num("P").ok_or(LOCK)? as u32);
        if naming(entry(b, at, "Filter")) != b"Standard" { return Err(LOCK.into()) }
        let way = |k: &str| {
            if v < 4 { return Ok(Way::Rc4) }
            let name = naming(entry(b, at, k));
            if name.is_empty() || name == b"Identity" { return Ok(Way::Bare) }
            let cf = entry(b, at, "CF").and_then(|c| entry(c, 0, std::str::from_utf8(name).ok()?)).ok_or(LOCK)?;
            Ok(match naming(entry(cf, 0, "CFM")) { b"V2" => Way::Rc4, b"AESV2" => Way::Aes, b"AESV3" => Way::Aes256, b"None" => Way::Bare, _ => return Err(LOCK) })
        };
        let n = match v { 1 => 5, 2 | 3 => (num("Length").unwrap_or(40) / 8).clamp(5, 16) as usize, 4 => 16, 5 => 32, _ => return Err(LOCK.into()) };
        let (o, u, bare) = (text("O"), text("U"), entry(b, at, "EncryptMetadata") == Some(b"false"));
        if o.len() < 32 || u.len() < 32 || v == 5 && (o.len() < 48 || u.len() < 48) { return Err(LOCK.into()) }
        // 읽을 때 틀린 암호로도 빈 암호가 맞으면 열리므로 빈 암호도 맞춰 본다.
        let mut found = None;
        for pass in [pass, ""] {
            found = if v == 5 {
                let pass = &pass.as_bytes()[..pass.len().min(127)];
                let open = |k: &str, salt: &[u8], more: &[u8]| -> Res<Vec<u8>> { cbc(&mix(pass, salt, more, rev)?, &[0; 16], text(k).get(..32).ok_or(LOCK)?) };
                if mix(pass, &o[32..40], &u[..48], rev)? == o[..32] { Some((open("OE", &o[40..48], &u[..48])?, true)) }
                else if mix(pass, &u[32..40], b"", rev)? == u[..32] { Some((open("UE", &u[40..48], b"")?, false)) } else { None }
            } else if let Some(pass) = pass.chars().map(|c| u8::try_from(c as u32).ok()).collect::<Option<Vec<_>>>() {
                let full = |p: &[u8]| [p, &PAD].concat()[..32].to_vec();
                let spin = |k: Vec<u8>| (0..if rev > 2 { 50 } else { 0 }).fold(k, |k, _| digest::<Md5>(&[&k[..n]]));
                let user = |pass: &[u8]| {
                    let key = spin(digest::<Md5>(&[pass, &o[..32], &p.to_le_bytes(), id, if rev > 3 && bare { &[0xff; 4] } else { &[] }]))[..n].to_vec();
                    let turn = |d: Vec<u8>| (0..20u8).fold(d, |d, i| rc4(&key.iter().map(|k| k ^ i).collect::<Vec<_>>(), &d));
                    (if rev > 2 { turn(digest::<Md5>(&[&PAD, id])) == u[..16] } else { rc4(&key, &PAD) == u[..32] }).then_some(key)
                };
                let boss = &spin(digest::<Md5>(&[&full(&pass)]))[..n];
                let back = (0..if rev > 2 { 20u8 } else { 1 }).rev().fold(o[..32].to_vec(), |d, i| rc4(&boss.iter().map(|k| k ^ i).collect::<Vec<_>>(), &d));
                user(&back).map(|k| (k, true)).or_else(|| user(&full(&pass)).map(|k| (k, false)))
            } else { None };
            if found.is_some() { break }
        }
        let (key, owner) = found.ok_or(LOCK)?;
        if !owner && p & 32 == 0 { return Err(SHUT.into()) }
        Ok(Lock { key, text: way("StrF")?, stream: way("StmF")? })
    }

    fn seal(&self, way: Way, data: &[u8], num: u32, gen: u32) -> Res<Vec<u8>> {
        let own = |more: &[u8]| digest::<Md5>(&[&self.key, &num.to_le_bytes()[..3], &gen.to_le_bytes()[..2], more])[..(self.key.len() + 5).min(16)].to_vec();
        let key = match way { Way::Bare => return Ok(data.into()), Way::Rc4 => return Ok(rc4(&own(b""), data)), Way::Aes => own(b"sAlT"), Way::Aes256 => self.key.clone() };
        let roll = || RandomState::new().build_hasher().finish().to_le_bytes();
        let (iv, pad) = ([roll(), roll()].concat(), 16 - data.len() % 16);
        Ok([&iv[..], &seal(&key, &iv, &[data, &vec![pad as u8; pad]].concat())?].concat())
    }
    /// 객체에 든 `<16진수>`를 하나씩 잠근다.
    fn text(&self, s: &str, num: u32, gen: u32) -> Res<String> {
        let (mut o, mut s) = (String::new(), s);
        while let Some(i) = s.find('<') {
            if s[i..].starts_with("<<") { o += &s[..i + 2]; s = &s[i + 2..]; continue }
            let end = i + s[i..].find('>').ok_or(DAMAGED)?;
            o += &s[..=i];
            for b in self.seal(self.text, &hexed(&s.as_bytes()[i + 1..end]), num, gen)? { o += &format!("{b:02X}") }
            s = &s[end..];
        }
        Ok(o + s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "cfe029632b0cf469895f0c307905489e";
    /// 암호는 user1, 만든 사람의 암호는 boss1
    const LOCKS: [(&str, Way); 5] = [
        ("/V 1/R 2/O<21b22a8b5fc588696657442ae333f054cffea56fd56a0b9c95e226099c29a6e6>/U<42fdb37ee8f206b2c8843425b9225ec8ef7ede64b27799368cbfe9657b93e2eb>", Way::Rc4),
        ("/V 2/R 3/Length 128/O<6ea58d1328cd6eeb670641c9da8066e073fa047cb5290a413f5f7eb4a9eccf03>/U<472359f8ceb9abac4c5ced282b67266f28bf4e5e4e758a4164004e56fffa0108>", Way::Rc4),
        ("/V 4/R 4/Length 128/CF<</StdCF<</CFM/AESV2>>>>/StmF/StdCF/StrF/StdCF/O<6ea58d1328cd6eeb670641c9da8066e073fa047cb5290a413f5f7eb4a9eccf03>/U<472359f8ceb9abac4c5ced282b67266f28bf4e5e4e758a4164004e56fffa0108>", Way::Aes),
        ("/V 5/R 5/CF<</StdCF<</CFM/AESV3>>>>/StmF/StdCF/StrF/StdCF/O<fa0beeeb13ffe6a4ff1392590ef54ac3bc5e39e05e665b425df9ad955377808f6c1a3fa13e2fd5b006edc86b0c926575>/U<5e23da952e0e9c32506d431d14733785cdd26ad4662ee69fd9e11f2a7fb02607955bc2ee6fd38dee5476351fbc3fbd39>/OE<d4efe9d9bb8f1f7974ec0461d91eea8a0735586c8b24f19808b6af426487214c>/UE<9e8a904dda6f61a49f6a4cd2d26329ec7dc4d2a60181e7810998fe978e22f32e>", Way::Aes256),
        ("/V 5/R 6/CF<</StdCF<</CFM/AESV3>>>>/StmF/StdCF/StrF/StdCF/O<9264d626ce2ff13d419346b4caa6f49b51c4a541c88e534d99b0070013375ac770a0f1d23a6ff27e4a857a59767641e5>/U<20fd12d2e7da65b18153509e60fba608a3ebfb50af067e08a5341ed8bd7b97b7c0107413eced940e344aa61baf7b40b9>/OE<7a73bc55fa2d927d99779eafbe0001b0e07038a22cf83e1747422ad498affeb9>/UE<90e2248c4cc874946c2a8bb35d681b63db03ccc4e15d64a2daa102181bef039c>", Way::Aes256),
    ];

    fn sheet(more: &str, table: bool) -> Vec<u8> {
        let objs = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]>>"];
        let (mut f, mut at) = (String::from("%PDF-1.7\n"), vec![]);
        for (i, o) in objs.iter().enumerate() { at.push(f.len()); f += &format!("{} 0 obj\n{o}\nendobj\n", i + 1) }
        let x = f.len();
        if table { return (f + &format!("xref\n0 4\n0000000000 65535 f \n{}trailer\n<</Size 4 % (꼬리)\n/Root 1 0 R{more}>>\nstartxref\n{x}\n%%EOF", at.iter().map(|n| format!("{n:010} 00000 n \n")).collect::<String>())).into_bytes() }
        let rows: String = at.iter().chain([&x]).map(|n| format!("01{n:04x}00")).collect();
        (f + &format!("4 0 obj\n<</Type/XRef/Size 5/Root 1 0 R{more}/W[1 2 1]/Index[1 4]/Filter/ASCIIHexDecode/Length {}>>\nstream\n{rows}>\nendstream\nendobj\nstartxref\n{x}\n%%EOF\n", rows.len() + 1)).into_bytes()
    }

    #[test]
    fn changes_are_added_after_the_untouched_file() {
        for table in [true, false] {
            let src = sheet("", table);
            let mut p = Pdf::new(src.clone(), "");
            let free = p.bytes().1;
            assert_eq!(free, if table { 4 } else { 5 });
            let (a, b) = (free, free + 1);
            let v = p.edit(&json!({ "objs": [[3, 0, "<</Type/Page/Annots[9 0 R]>>"], [a, 0, "<</Contents<FEFFAC00>>>"], [b, 0, "<</Type/XObject>>", "0 0 1 1 re f"]] })).unwrap();
            assert_eq!((v["dirty"].as_bool(), v["undo"].as_u64()), (Some(true), Some(1)));
            let (now, next) = p.bytes();
            assert!(now.starts_with(&src) && next == b + 1);
            let t = Tail::read(&now, "").unwrap();
            assert_eq!((t.table, t.size), (table, if table { 6 } else { 8 }));
            // 자리표가 가리키는 곳에 그 객체가 있다.
            let text = String::from_utf8_lossy(&now[src.len()..]).into_owned();
            assert!(text.contains(&format!("{b} 0 obj\n<</Type/XObject /Length 12>>\nstream\n0 0 1 1 re f\nendstream")));
            assert!(text.contains(&format!("/Prev {}", Tail::read(&src, "").unwrap().prev)));
            if table {
                let at: usize = text.split(" f\r\n3 3\n").nth(1).unwrap()[..10].parse().unwrap();
                assert!(now[at..].starts_with(b"3 0 obj"));
            }
            // 넣은 것만 빼면 파일에도 남지 않는다.
            p.edit(&json!({ "objs": [[3, 0, null], [a, 0, null]] })).unwrap();
            assert!(!String::from_utf8_lossy(&p.bytes().0).contains("FEFFAC00"));
            p.saved();
            assert_eq!(p.turn(false).unwrap()["dirty"], true);
            assert_eq!(p.turn(false).unwrap()["undo"], 0);
            assert_eq!(*p.bytes().0, src);
            assert_eq!((p.turn(true).unwrap()["redo"].as_u64(), p.turn(true).unwrap()["dirty"].as_bool()), (Some(1), Some(false)));
        }
        let mut p = Pdf::new(b"%PDF-1.7 nothing".to_vec(), "");
        assert_eq!(p.edit(&json!({ "objs": [] })).unwrap_err(), DAMAGED);
    }

    #[test]
    fn added_text_is_locked_like_the_rest() {
        for (d, way) in LOCKS {
            let with = |p: i32, pass: &str| Tail::read(&sheet(&format!("/ID[<{ID}><{ID}>]/Encrypt<</Filter/Standard/P {p}{d}>>"), true), pass);
            let (user, boss) = (with(-4, "user1").unwrap().lock.unwrap(), with(-4, "boss1").unwrap().lock.unwrap());
            assert_eq!((&user.key, user.text, user.stream), (&boss.key, way, way));
            assert_eq!([with(-4, "").err(), with(-4, "틀림").err()], [Some(LOCK.into()), Some(LOCK.into())]);
            let s = user.text("<</Contents<FEFFAC00>/T<>>>", 7, 0).unwrap();
            let got = hexed(s.split("/Contents<").nth(1).unwrap().split('>').next().unwrap().as_bytes());
            let own = |more: &[u8]| digest::<Md5>(&[&user.key, &[7, 0, 0, 0, 0], more])[..(user.key.len() + 5).min(16)].to_vec();
            let plain = match way { Way::Rc4 => rc4(&own(b""), &got), w => cbc(if w == Way::Aes { own(b"sAlT") } else { user.key.clone() }.as_slice(), &got[..16], &got[16..]).unwrap() };
            assert!(plain.starts_with(&[0xfe, 0xff, 0xac, 0]) && (way == Way::Rc4 || plain.len() == 16 && plain[4..] == [12; 12]));
        }
        // 메모를 넣지 못하게 한 문서는 만든 사람의 암호로 열어야 고친다.
        let p = i32::from_le_bytes([0xdc, 0xff, 0xff, 0xff]);
        let boss = "/V 5/R 6/CF<</S<</CFM/AESV3>>>>/StmF/S/StrF/S".to_string() + LOCKS[4].0.split("/StrF/StdCF").nth(1).unwrap();
        let with = |pass: &str| Tail::read(&sheet(&format!("/ID[<{ID}><{ID}>]/Encrypt<</Filter/Standard/P {p}{boss}>>"), true), pass).err();
        assert_eq!((with("user1"), with("boss1")), (Some(SHUT.into()), None));
    }
}
