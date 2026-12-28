//! 옛 한글 문서(.hwp) 고치기. 본문과 모양을 `hwpx`와 같은 꼴로 옮겨 고치고, 바뀐 흐름만 다시 레코드로 적는다.

use super::body::{self, Kin};
use super::{head, inflate, records, show, Media};
use crate::clip::drawn;
use crate::hwpx::{alone, Hwpx, HEADER, SEC};
use crate::ooxml::{esc, Package, Res};
use crate::raw::ODD;
use serde_json::Value;
use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::io::Write;
use std::sync::Arc;

const LIST: &str = "Contents/content.hpf";
const MAX: u64 = 1 << 28;

pub struct Hwp {
    id: u32,
    media: Media,
    pub inner: Hwpx,
    /// 고칠 수 없는 까닭
    no: Option<&'static str>,
    packed: bool,
    ver: u32,
    info: Vec<u8>,
    /// 원래 있던 그림의 수와 마지막 번호
    pics: (usize, u16),
    /// 파트의 처음 글과 지금 글의 표
    seen: HashMap<String, [u64; 2]>,
    /// 구역 파트마다 메모의 수
    memos: HashMap<String, usize>,
}

fn memos(t: &str) -> usize { t.matches("type=\"MEMO\"").count() }
fn mark(t: &str) -> u64 { BuildHasherDefault::<DefaultHasher>::default().hash_one(t) }
fn deflate(b: &[u8]) -> Res<Vec<u8>> {
    let mut e = flate2::write::DeflateEncoder::new(vec![], Default::default());
    e.write_all(b).and_then(|()| e.finish()).map_err(|e| format!("저장하지 못했습니다: {e}"))
}

/// 새 그림: (이름, 넣어 둔 곳)
fn added(pkg: &Package) -> Res<Vec<(String, String)>> {
    let list = pkg.xml(LIST).ok_or(ODD)?;
    Ok(list.at("manifest").into_iter().flat_map(|m| m.cs("item")).filter(|i| i.a("id").is_some_and(|i| i.starts_with("image"))).filter_map(|i| Some((i.a("id")?.into(), i.a("href")?.into()))).collect())
}

impl Hwp {
    pub(super) fn new(id: u32, media: Media, whole: bool) -> Hwp {
        let file = media.ole.read("FileHeader").unwrap_or_default();
        let word = |at: usize| file.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
        let (ver, flags) = (word(32), word(36));
        let packed = flags & 1 != 0;
        let info = media.ole.read("DocInfo").map(|b| if packed { inflate(&b, MAX).0 } else { b }).unwrap_or_default();
        let ids: Vec<u16> = records(&info).0.iter().filter(|r| r.tag == super::BIN_DATA).map(|r| if r.data.first().is_some_and(|a| a & 15 != 0) { r.data.get(2..4).map_or(0, |b| u16::from_le_bytes([b[0], b[1]])) } else { 0 }).collect();
        // 목록에 없는 그림도 이름이 겹치면 안 된다.
        let used = media.ole.list().filter_map(|p| u16::from_str_radix(p.strip_prefix("bindata/bin")?.get(..4)?, 16).ok()).chain(ids.iter().copied()).max().unwrap_or(0);
        let no = if flags & 4 != 0 { Some("배포용 문서는 고칠 수 없습니다. 문서를 만든 곳에서 배포용이 아닌 파일을 받아 주세요.") }
            else if flags & (1 << 7 | 1 << 9) != 0 { Some("전자 서명이 있는 문서라 고칠 수 없습니다. 고치면 서명이 깨집니다.") }
            else if !whole { Some("손상된 데가 있는 파일이라 고칠 수 없습니다.") } else { None };
        let mut pkg = Package::empty(id);
        let secs: Vec<usize> = (0..1 << 16).take_while(|i| media.ole.has(&format!("BodyText/Section{i}"))).collect();
        let item = |id: &str, href: &str| format!("<item id=\"{id}\" href=\"{}\"/>", esc(href));
        let spine: String = secs.iter().map(|i| format!("<itemref idref=\"section{i}\"/>")).collect();
        let items: String = secs.iter().map(|i| item(&format!("section{i}"), &format!("Contents/section{i}.xml"))).collect();
        pkg.parts.insert(LIST.into(), format!("<package><manifest>{items}</manifest><spine>{spine}</spine></package>"));
        // 옛 판이라고 적으면 여백 값을 두 배로 다룬다. HWP 5.0의 값이 그렇다.
        pkg.parts.insert("version.xml".into(), "<HCFVersion xmlVersion=\"1.0\"/>".into());
        if no.is_none() { pkg.parts.insert(HEADER.into(), head::xml(&info)); }
        let seen = pkg.parts.iter().map(|(k, t)| (k.clone(), [mark(t); 2])).collect();
        let mut inner = Hwpx::new(pkg);
        inner.kind = "hwp";
        Hwp { id, media, inner, no, packed, ver, info, pics: (ids.len(), used), seen, memos: HashMap::new() }
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> { self.media.read(path) }

    /// 고친 뒤의 쪽들. 그리는 동안에도 고칠 수 있게 지금 모습을 떠서 준다.
    pub fn view(&self) -> impl FnOnce() -> Res<Value> {
        let (id, media) = (self.id, self.media.clone());
        move || show(id, media, true).map(|s| s.1)
    }

    pub fn edit(&mut self, ask: &Value) -> Res<Value> {
        if let Some(no) = self.no { return Err(no.into()) }
        // 메모의 내용과 첫 쪽 설정은 XML로 풀어 두지 않았다.
        if ask["memo"].is_object() || ask["first"].is_boolean() { return Err(body::NEWER.into()) }
        let id = |v: &Value| v[0].as_u64().map(|i| (i >> SEC) as usize);
        let mut secs: Vec<usize> = match (id(&ask["at"][0]), id(&ask["at"][1])) { (Some(a), Some(b)) => (a.min(b)..=a.max(b)).take(1 << 12).collect(), _ => vec![] };
        secs.extend(ask["swap"].as_array().into_iter().flatten().filter_map(id));
        // 머리말과 쪽 번호는 구역을 모두 살펴본다.
        if ask["band"].is_object() || ask["number"].is_string() { secs.extend(0..self.inner.sections()) }
        for s in secs { self.unfold(s).map_err(|e| e.replace("Office", "한글"))? }
        let mut inner = std::mem::replace(&mut self.inner, Hwpx::new(Package::empty(0)));
        let mut new = None;
        let done = inner.check(ask, &mut |pkg| { new = Some(self.fold(pkg)?); Ok(()) });
        self.inner = inner;
        let v = done.map_err(|e| e.replace("Office", "한글"))?;
        if let Some((seen, files)) = new { self.seen.extend(seen); self.take(files) }
        Ok(v)
    }

    /// 고른 것을 떠 둔다.
    pub fn copy(&mut self, ask: &Value) -> Res<Value> {
        if let Some(no) = self.no { return Err(no.into()) }
        let sec = |i: usize| ask["at"][i][0].as_u64().map_or(0, |n| (n >> SEC) as usize);
        for s in sec(0).min(sec(1))..=sec(0).max(sec(1)).min(self.inner.sections()) { self.unfold(s)? }
        let mut c = self.inner.clip(ask)?;
        // 모습은 이 조각만 든 문서를 그려서 읽는다.
        let mut only = self.media.clone();
        let kin = self.kin(&added(&self.inner.pkg)?);
        for i in 0..self.inner.sections() { only.new.insert(format!("BodyText/Section{i}"), body::bytes(&alone(&c, i == 0), &kin)?.into()); }
        if let Ok((m, v, _)) = show(self.id, only, true) {
            c.blocks = v["sections"].as_array().into_iter().flatten().flat_map(|s| drawn(s["html"].as_str().unwrap_or(""), &|f| m.read(f))).collect();
        }
        Ok(c.keep())
    }

    pub fn turn(&mut self, again: bool) -> Res<Value> {
        let v = self.inner.turn(again)?;
        let (seen, files) = self.fold(&self.inner.pkg)?;
        self.seen.extend(seen);
        self.take(files);
        Ok(v)
    }

    pub fn saved(&mut self) { self.inner.saved() }

    pub fn bytes(&self) -> Res<Vec<u8>> {
        if self.media.new.is_empty() { return Ok(self.media.ole.bytes.clone()) }
        let mut new = vec![];
        for (path, b) in &self.media.new { new.push((path.clone(), if self.packed { deflate(b)? } else { b.to_vec() })) }
        if self.media.ole.has("PrvText") { new.push(("PrvText".into(), self.preview())) }
        new.sort();
        Ok(self.media.ole.write(&new))
    }

    fn plain(&self, path: &str) -> Vec<u8> {
        if let Some(b) = self.media.new.get(path) { return b.to_vec() }
        self.media.ole.read(path).map(|b| if self.packed { inflate(&b, MAX).0 } else { b }).unwrap_or_default()
    }

    /// 구역을 고칠 수 있게 풀어 둔다. 되돌려 적었을 때 원문과 다르면 고치지 않는다.
    fn unfold(&mut self, sec: usize) -> Res<()> {
        let (part, path) = (format!("Contents/section{sec}.xml"), format!("BodyText/Section{sec}"));
        if self.inner.pkg.parts.contains_key(&part) || !self.media.ole.has(&path) { return Ok(()) }
        let b = self.plain(&path);
        let t = body::xml(&records(&b).0);
        let head = head::bytes(&self.info, &head::xml(&self.info), &[], self.ver)?;
        // 끝의 0은 채움이다.
        let same = |new: Vec<u8>, old: &[u8]| old.strip_prefix(&new[..]).is_some_and(|r| r.iter().all(|b| *b == 0));
        if !same(body::bytes(&t, &self.kin(&[]))?, &b) || !same(head, &self.info) { return Err(ODD.into()) }
        self.seen.insert(part.clone(), [mark(&t); 2]);
        self.memos.insert(part.clone(), memos(&t));
        self.inner.pkg.parts.insert(part, t);
        Ok(())
    }

    fn kin(&self, new: &[(String, String)]) -> Kin {
        Kin { ver: self.ver, pics: new.iter().enumerate().map(|(i, n)| (n.0.clone(), (self.pics.0 + i + 1) as u16)).collect() }
    }

    /// 바뀐 파트를 레코드로 적는다. 내용이 None이면 처음과 같아졌다는 뜻이다.
    #[allow(clippy::type_complexity)]
    fn fold(&self, pkg: &Package) -> Res<(Vec<(String, [u64; 2])>, Vec<(String, Option<Arc<[u8]>>)>)> {
        let (mut seen, mut files) = (vec![], vec![]);
        let new = added(pkg)?;
        if new.len() > (0xffff - self.pics.1) as usize { return Err("그림이 너무 많습니다.".into()) }
        let pics: Vec<(u16, String)> = new.iter().enumerate().map(|(i, n)| (self.pics.1 + i as u16 + 1, n.1.rsplit('.').next().unwrap_or("").into())).collect();
        let kin = self.kin(&new);
        for (part, was) in &self.seen {
            let Some(t) = pkg.parts.get(part) else { continue };
            let now = mark(t);
            if now == was[1] { continue }
            // 메모의 내용은 구역 끝에 따로 있어, 표시만 없애거나 늘리면 짝이 맞지 않는다.
            if self.memos.get(part).is_some_and(|n| *n != memos(t)) { return Err("메모가 달린 글은 지우거나 나누거나 복사해 넣을 수 없습니다.".into()) }
            seen.push((part.clone(), [was[0], now]));
            let Some(n) = part.strip_prefix("Contents/section").and_then(|p| p.strip_suffix(".xml")) else { continue };
            files.push((format!("BodyText/Section{n}"), if now == was[0] { None } else { Some(body::bytes(t, &kin)?.into()) }));
        }
        if seen.iter().any(|s| s.0 == HEADER || s.0 == LIST) {
            let same = [HEADER, LIST].iter().all(|p| pkg.parts.get(*p).is_some_and(|t| mark(t) == self.seen[*p][0]));
            files.push(("DocInfo".into(), if same { None } else { Some(head::bytes(&self.info, &pkg.text(HEADER).ok_or(ODD)?, &pics, self.ver)?.into()) }));
            for ((_, href), (id, ext)) in new.iter().zip(&pics) { files.push((format!("BinData/BIN{id:04X}.{ext}"), Some(pkg.blobs.get(href).ok_or(ODD)?.clone()))) }
            // 되돌려서 없어진 그림
            let gone = self.media.new.keys().filter(|k| k.starts_with("BinData/") && !files.iter().any(|f| f.0 == **k)).cloned().collect::<Vec<_>>();
            files.extend(gone.into_iter().map(|k| (k, None)));
        }
        Ok((seen, files))
    }

    fn take(&mut self, files: Vec<(String, Option<Arc<[u8]>>)>) {
        for (path, b) in files { match b { Some(b) => { self.media.new.insert(path, b); } None => { self.media.new.remove(&path); } } }
    }

    /// 파일 탐색기가 보여 주는 앞부분의 글
    fn preview(&self) -> Vec<u8> {
        let mut o: Vec<u16> = vec![];
        for i in 0..1 << 16 {
            if o.len() > 1022 || !self.media.ole.has(&format!("BodyText/Section{i}")) { break }
            body::text(&records(&self.plain(&format!("BodyText/Section{i}"))).0, &mut o);
        }
        o.truncate(1023);
        if o.last().is_some_and(|u| (0xd800..0xdc00).contains(u)) { o.pop(); }
        o.into_iter().flat_map(u16::to_le_bytes).collect()
    }
}

#[cfg(test)]
mod tests;
