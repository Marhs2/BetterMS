//! CSV·TSV 고치기. 줄마다 파일에 적힌 글을 그대로 들고 있다가 고친 칸의 글만 바꾼다. 따옴표와 빈칸, 줄 바꿈까지 남의 것은 건드리지 않는다.

use super::lines::Move;
use super::*;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Table {
    path: PathBuf,
    /// 화면에 보인 파일의 때와 크기
    seen: Option<(u64, u64)>,
    /// 처음 고칠 때 만든다. 보기만 하는 큰 파일은 메모리에 남기지 않는다.
    grid: Option<Grid>,
    /// 저장하지 못한 것을 되살린 것이다.
    lost: bool,
}

struct Grid {
    enc: &'static Encoding,
    bom: bool,
    sep: u8,
    /// `sep=;` 줄
    head: String,
    /// 줄 바꿈까지 담은 줄들
    rows: Vec<Arc<str>>,
    /// 마지막 줄 끝에 줄 바꿈이 없던 파일
    bare: bool,
    eol: &'static str,
    undo: Vec<Swap>,
    redo: Vec<Swap>,
    saved: Option<usize>,
}

/// 되돌릴 때 갈아 끼울 줄들: `from`부터 `n`줄을 `rows`로 바꾼다.
struct Swap {
    at: [u32; 4],
    moved: Value,
    from: usize,
    n: usize,
    rows: Vec<Arc<str>>,
}

/// 줄 하나를 칸마다 적힌 글로 나눈다. 뒤의 것은 줄 바꿈이다.
fn fields(row: &str, sep: u8) -> (Vec<&str>, &str) {
    let (mut l, mut i, mut buf) = (vec![], 0, String::new());
    loop {
        let from = i;
        field(row, &mut i, sep, &mut buf);
        l.push(&row[from..i.min(row.len())]);
        if row.as_bytes().get(i) != Some(&sep) {
            return (l, &row[i.min(row.len())..]);
        }
        i += 1;
    }
}

/// 칸의 글을 파일에 적는 모양
fn written(t: &str, sep: u8) -> String {
    let odd = t.starts_with("sep=") || t.bytes().any(|b| b == sep || matches!(b, b'"' | b'\n' | b'\r'));
    if odd { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.into() }
}

fn encode(enc: &'static Encoding, bom: bool, text: &str) -> Result<Vec<u8>, char> {
    let mark = if bom { "\u{feff}" } else { "" };
    let wide = |f: fn(u16) -> [u8; 2]| mark.encode_utf16().chain(text.encode_utf16()).flat_map(f).collect();
    if enc == encoding_rs::UTF_16LE {
        return Ok(wide(u16::to_le_bytes));
    }
    if enc == encoding_rs::UTF_16BE {
        return Ok(wide(u16::to_be_bytes));
    }
    let (b, _, bad) = enc.encode(text);
    if bad {
        return Err(text.chars().find(|c| enc.encode(c.encode_utf8(&mut [0; 4])).2).unwrap_or('?'));
    }
    Ok([mark.as_bytes(), &b].concat())
}

impl Grid {
    fn read(bytes: &[u8], enc: Option<&str>, sep: Option<u8>) -> Res<Grid> {
        let (text, enc) = csv_text(bytes, enc);
        let enc = Encoding::for_label(enc.as_bytes()).ok_or("고칠 수 없는 인코딩입니다.")?;
        let bom = Encoding::for_bom(bytes).is_some_and(|b| b.0 == enc);
        // 다시 적었을 때 같은 글이 되지 않으면 고치지 않은 곳까지 망가진다.
        let same = encode(enc, bom, &text).is_ok_and(|b| b == bytes || !text.contains('\u{fffd}') && csv_text(&b, Some(enc.name())).0 == text);
        if !same {
            return Err(format!("{}로 읽을 수 없는 글자가 있어 고칠 수 없습니다. 인코딩을 바꿔 보세요.", enc.name()));
        }
        let (told, body) = csv_head(&text);
        let sep = sep.or(told).unwrap_or_else(|| separator(body));
        let (mut rows, mut i, mut from, mut buf, mut open) = (vec![], 0, 0, String::new(), false);
        let b = body.as_bytes();
        while i < b.len() {
            field(body, &mut i, sep, &mut buf);
            // 닫는 따옴표가 없으면 자리가 끝을 넘는다.
            open |= i > b.len();
            if b.get(i) == Some(&sep) {
                i += 1;
                if i < b.len() {
                    continue;
                }
            } else if i < b.len() {
                i += if b[i..].starts_with(b"\r\n") { 2 } else { 1 };
            }
            rows.push(Arc::from(&body[from..i.min(b.len())]));
            from = i;
        }
        if open {
            return Err("닫히지 않은 따옴표가 있어 고칠 수 없습니다. 메모장에서 따옴표를 고친 뒤 열어 주세요.".into());
        }
        let end = |r: &str| ["\r\n", "\n", "\r"].into_iter().find(|e| r.ends_with(e));
        let eol = rows.first().and_then(|r| end(r)).unwrap_or("\r\n");
        let bare = rows.last().is_none_or(|r| end(r).is_none());
        if let Some(r) = rows.last_mut().filter(|_| bare) {
            *r = [r, eol].concat().into();
        }
        Ok(Grid { enc, bom, sep, head: text[..text.len() - body.len()].into(), rows, bare, eol, undo: vec![], redo: vec![], saved: Some(0) })
    }

    fn body(&self) -> String {
        let mut t = self.rows.concat();
        if self.bare {
            t.truncate(t.len().saturating_sub(if t.ends_with("\r\n") { 2 } else { 1 }));
        }
        t
    }

    fn state(&self, at: [u32; 4]) -> Value {
        json!({ "sheet": 0, "at": at, "dirty": self.saved != Some(self.undo.len()), "undo": self.undo.len(), "redo": self.redo.len() })
    }

    /// 줄들을 바꾸고, 앞뒤로 같은 줄을 뺀 나머지만 되돌릴 것으로 쌓는다.
    fn change(&mut self, at: [u32; 4], moved: Value, rows: Vec<Arc<str>>) -> Value {
        let was = std::mem::replace(&mut self.rows, rows);
        let same = |a: &Arc<str>, b: &Arc<str>| Arc::ptr_eq(a, b);
        let from = was.iter().zip(&self.rows).take_while(|(a, b)| same(a, b)).count();
        let tail = was[from..].iter().rev().zip(self.rows[from..].iter().rev()).take_while(|(a, b)| same(a, b)).count();
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        self.undo.push(Swap { at, moved: moved.clone(), from, n: self.rows.len() - tail - from, rows: was[from..was.len() - tail].to_vec() });
        if self.undo.len() > STEPS {
            self.undo.remove(0);
            self.saved = self.saved.and_then(|s| s.checked_sub(1));
        }
        let mut o = self.state(at);
        if !moved.is_null() { o["moved"] = moved }
        o
    }

    fn turn(&mut self, again: bool) -> Res<Value> {
        let from = if again { &mut self.redo } else { &mut self.undo };
        let Some(s) = from.pop() else { return Err(if again { "다시 할 것이 없습니다." } else { "되돌릴 것이 없습니다." }.into()) };
        let n = s.rows.len();
        let rows = self.rows.splice(s.from..s.from + s.n, s.rows).collect();
        let (at, moved) = (s.at, s.moved.clone());
        if again { &mut self.undo } else { &mut self.redo }.push(Swap { n, rows, ..s });
        let mut o = self.state(at);
        if let [axis, del, runs] = &moved.as_array().map_or(&[][..], |m| m) { o["moved"] = json!([axis, (*del == true) == again, runs]) }
        Ok(o)
    }

    /// 이웃한 줄만큼 칸을 비워 둔 새 줄
    fn blank(&self, by: Option<&Arc<str>>) -> Arc<str> {
        let n = by.map_or(1, |r| fields(r, self.sep).0.len());
        ((self.sep as char).to_string().repeat(n - 1) + self.eol).into()
    }

    /// 칸들에 글을 넣는다.
    fn fill(&mut self, puts: BTreeMap<Pos, String>) -> Value {
        let at = puts.keys().fold([u32::MAX, u32::MAX, 0, 0], |a, k| [a[0].min(k.0), a[1].min(k.1), a[2].max(k.0), a[3].max(k.1)]);
        let mut rows = self.rows.clone();
        let mut it = puts.into_iter().peekable();
        while let Some(&((r, _), _)) = it.peek() {
            let l: Vec<(usize, String)> = std::iter::from_fn(|| it.next_if(|p| p.0.0 == r)).map(|p| (p.0.1 as usize, p.1)).collect();
            let r = r as usize;
            if r >= rows.len() {
                if l.iter().all(|p| p.1.is_empty()) {
                    continue;
                }
                let new = self.blank(rows.last());
                rows.resize(r + 1, new);
            }
            let (f, eol) = fields(&rows[r], self.sep);
            let mut f: Vec<std::borrow::Cow<str>> = f.into_iter().map(Into::into).collect();
            for (c, t) in l {
                if c < f.len() {
                    f[c] = written(&t, self.sep).into();
                } else if !t.is_empty() {
                    f.resize(c, "".into());
                    f.push(written(&t, self.sep).into());
                }
            }
            let new = f.join(std::str::from_utf8(&[self.sep]).unwrap_or(",")) + eol;
            if *new != *rows[r] { rows[r] = new.into() }
        }
        self.change(at, Value::Null, rows)
    }

    fn value(&self, r: u32, c: u32) -> String {
        let Some(row) = self.rows.get(r as usize) else { return String::new() };
        let (mut i, mut buf) = (0, String::new());
        for _ in 0..c {
            field(row, &mut i, self.sep, &mut buf);
            if row.as_bytes().get(i) != Some(&self.sep) {
                return String::new();
            }
            i += 1;
        }
        field(row, &mut i, self.sep, &mut buf).into()
    }

    fn lines(&mut self, ask: &Value) -> Res<Value> {
        let axis = (ask["axis"].as_u64() == Some(1)) as usize;
        let runs = serde_json::from_value(ask["runs"].clone()).unwrap_or_default();
        let mv = Move::new(axis, ask["del"] == true, runs).ok_or("한 번에 넣거나 뺄 수 없는 크기입니다.")?;
        let (at, said) = (mv.area(), mv.said());
        let mut rows = self.rows.clone();
        if axis == 0 {
            if mv.del {
                let mut r = 0..;
                rows.retain(|_| mv.one(r.next().unwrap_or(0)).is_some());
            } else if (mv.at as usize) < rows.len() {
                let new = self.blank(rows.get((mv.at as usize).saturating_sub(1)));
                rows.splice(mv.at as usize..mv.at as usize, std::iter::repeat_n(new, mv.n as usize));
            }
        } else {
            let sep = (self.sep as char).to_string();
            for row in rows.iter_mut() {
                let (f, eol) = fields(row, self.sep);
                let mut f = f;
                if mv.del {
                    let (had, mut c) = (f.len(), 0..);
                    f.retain(|_| mv.one(c.next().unwrap_or(0)).is_some());
                    if f.len() == had { continue }
                } else {
                    // 빈 줄과, 그 열까지 오지 않는 줄은 그대로 둔다.
                    if (mv.at as usize) > f.len() || f == [""] { continue }
                    f.splice(mv.at as usize..mv.at as usize, std::iter::repeat_n("", mv.n as usize));
                }
                *row = (f.join(&sep) + eol).into();
            }
        }
        Ok(self.change(at, said, rows))
    }

    fn sort(&mut self, ask: &Value) -> Res<Value> {
        let a = area(&ask["at"])?;
        let from: Vec<u32> = serde_json::from_value(ask["rows"].clone()).unwrap_or_default();
        let mut to = from.clone();
        to.sort_unstable();
        if to.windows(2).any(|w| w[0] == w[1]) || to.last().is_none_or(|r| *r as usize >= self.rows.len()) {
            return Err("정렬할 행이 잘못되었습니다.".into());
        }
        if self.rows.len() > MAX_ROW as usize {
            return Err("한 시트에 다 담지 못한 파일이라 정렬한 차례를 저장할 수 없습니다.".into());
        }
        let mut rows = self.rows.clone();
        for (f, t) in from.into_iter().zip(to) { rows[t as usize] = self.rows[f as usize].clone() }
        Ok(self.change(a, Value::Null, rows))
    }

    fn edit(&mut self, ask: &Value) -> Res<Value> {
        if ask["lines"].is_object() {
            return self.lines(&ask["lines"]);
        }
        if ask["sort"].is_object() {
            return self.sort(&ask["sort"]);
        }
        let mut puts = BTreeMap::new();
        if let Some(l) = ask["cells"].as_array() {
            for c in l {
                let (Some(r), Some(k), Some(t)) = (c[0].as_u64(), c[1].as_u64(), c[2].as_str()) else { return Err("고칠 칸이 잘못되었습니다.".into()) };
                if r >= MAX_ROW as u64 || k >= MAX_COL as u64 {
                    return Err("시트의 끝을 넘어 넣을 수 없습니다.".into());
                }
                puts.insert((r as u32, k as u32), t.into());
            }
        } else if ask["copy"].is_object() {
            let (a, to) = tiles(&ask["copy"], ask["cut"] == true)?;
            if ask["cut"] == true { puts.extend(grid(&a).map(|k| (k, String::new()))) }
            puts.extend(grid(&to).map(|k| (k, self.value(a[0] + (k.0 - to[0]) % (a[2] - a[0] + 1), a[1] + (k.1 - to[1]) % (a[3] - a[1] + 1)))));
        } else if ask["clear"].is_array() {
            let a = area(&ask["clear"])?;
            let end = (a[2] + 1).min(self.rows.len() as u32);
            for r in a[0]..end {
                let n = fields(&self.rows[r as usize], self.sep).0.len() as u32;
                puts.extend((a[1]..(a[3] + 1).min(n)).map(|c| ((r, c), String::new())));
            }
        } else {
            return Err("CSV에는 글만 담을 수 있습니다. 서식은 저장되지 않습니다.".into());
        }
        if puts.len() > MOST {
            return Err("한 번에 고치기에는 칸이 너무 많습니다.".into());
        }
        Ok(self.fill(puts))
    }
}

impl Table {
    pub fn new(path: PathBuf) -> Table {
        Table { path, seen: None, grid: None, lost: false }
    }
    pub fn sheet(&mut self, enc: Option<&str>, sep: Option<u8>) -> Res<String> {
        if let Some(g) = &self.grid {
            return Ok(csv_json(&g.body(), g.enc.name(), g.sep));
        }
        self.seen = crate::stamp(&self.path);
        Ok(csv(&std::fs::read(&self.path).map_err(crate::why)?, enc, sep))
    }
    /// `csv`: [인코딩, 구분자]. 화면에 보인 것과 같게 읽는다.
    pub fn edit(&mut self, ask: &Value) -> Res<Value> {
        if self.grid.is_none() {
            let bytes = std::fs::read(&self.path).map_err(crate::why)?;
            if self.seen.is_some() && self.seen != crate::stamp(&self.path) {
                return Err("파일이 그사이에 바뀌었습니다. 다시 읽은 뒤에 고쳐 주세요.".into());
            }
            let mut g = Grid::read(&bytes, ask["csv"][0].as_str(), ask["csv"][1].as_str().and_then(|s| s.bytes().next()))?;
            if self.lost { g.saved = None }
            self.grid = Some(g);
        }
        self.grid.as_mut().expect("방금 만들었다").edit(ask)
    }
    pub fn turn(&mut self, again: bool) -> Res<Value> {
        self.grid.as_mut().ok_or("되돌릴 것이 없습니다.")?.turn(again)
    }
    /// 파일에 적을 바이트. 지금 인코딩에 없는 글자가 있으면 그 글자와 인코딩을 돌려준다.
    pub fn bytes(&mut self, utf8: bool) -> Res<Result<Vec<u8>, (char, &'static str)>> {
        let Some(g) = &mut self.grid else { return std::fs::read(&self.path).map(Ok).map_err(crate::why) };
        let text = [&g.head[..], &g.body()].concat();
        if utf8 {
            // 엑셀은 BOM이 없는 UTF-8을 CP949로 읽는다.
            (g.enc, g.bom) = (encoding_rs::UTF_8, true);
        }
        Ok(encode(g.enc, g.bom, &text).map_err(|c| (c, g.enc.name())))
    }
    /// 다 되돌려도 파일과 같지 않다.
    pub fn lose(&mut self) {
        self.lost = true;
    }
    /// 따로 적어 둘 바이트. 적을 수 없는 글자가 있어도 인코딩은 바꾸지 않는다.
    pub fn copy(&mut self) -> Res<Result<Vec<u8>, (char, &'static str)>> {
        let was = self.grid.as_ref().map(|g| (g.enc, g.bom));
        let Ok(b) = self.bytes(false)? else {
            let b = self.bytes(true);
            if let (Some(g), Some(w)) = (&mut self.grid, was) { (g.enc, g.bom) = w }
            return b;
        };
        Ok(Ok(b))
    }
    pub fn saved(&mut self, path: &std::path::Path) {
        self.lost = false;
        (self.path, self.seen) = (path.into(), crate::stamp(path));
        if let Some(g) = &mut self.grid { g.saved = Some(g.undo.len()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(b: &[u8]) -> Grid {
        Grid::read(b, None, None).unwrap()
    }
    fn out(g: &Grid) -> Vec<u8> {
        encode(g.enc, g.bom, &[&g.head[..], &g.body()].concat()).unwrap()
    }
    fn cell(g: &mut Grid, r: u32, c: u32, t: &str) {
        g.edit(&json!({ "cells": [[r, c, t]] })).unwrap();
    }

    #[test]
    fn csv_keeps_what_was_not_touched() {
        for t in ["", "a", "a,b", "a,b\r\n", "a,\n", "a,", ",,\n\n\"x\"\"y\" z ,1\n\n", "\"a\r\nb\",2\rc", "sep=;\r\na;b,c\n", "\n", "\r\n\r\n", "a;b\nc;\"d;e\"\n"] {
            let mut g = read(t.as_bytes());
            assert_eq!(String::from_utf8(out(&g)).unwrap(), t);
            // 화면에 보이는 줄과 칸이 원래 읽던 것과 같다.
            assert_eq!(csv_json(&g.body(), g.enc.name(), g.sep), csv(t.as_bytes(), None, None), "{t:?}");
            cell(&mut g, 2, 3, "끝");
            g.edit(&json!({ "lines": { "axis": 1, "runs": [[1, 2]] } })).unwrap();
            g.edit(&json!({ "lines": { "axis": 0, "runs": [[0, 1]], "del": true } })).unwrap();
            for _ in 0..3 { g.turn(false).unwrap(); }
            assert_eq!(String::from_utf8(out(&g)).unwrap(), t);
        }
        let mut g = read(b" a , \"b\" ,\"c\"\r\n1,\"2\",3\r\n");
        cell(&mut g, 1, 0, "x,\"y\"");
        assert_eq!(out(&g), b" a , \"b\" ,\"c\"\r\n\"x,\"\"y\"\"\",\"2\",3\r\n");
        assert!(Grid::read(b"a,\"b\nc,d\n", None, None).is_err());
    }

    #[test]
    fn csv_rows_columns_copies_and_sorts() {
        let mut g = read("이름,수\n가,2\n나,1\n".as_bytes());
        let text = |g: &Grid| String::from_utf8(out(g)).unwrap();
        g.edit(&json!({ "sort": { "at": [1, 0, 2, 1], "rows": [2, 1] } })).unwrap();
        g.edit(&json!({ "lines": { "axis": 0, "runs": [[1, 1]] } })).unwrap();
        let o = g.edit(&json!({ "lines": { "axis": 1, "runs": [[2, 1]] } })).unwrap();
        assert_eq!((text(&g).as_str(), &o["moved"]), ("이름,수,\n,,\n나,1,\n가,2,\n", &json!([1, false, [[2, 1, 0]]])));
        g.edit(&json!({ "copy": { "at": [2, 0, 2, 1], "to": [4, 0, 5, 1] } })).unwrap();
        g.edit(&json!({ "copy": { "at": [0, 1, 0, 1], "to": [1, 0, 1, 0] }, "cut": true })).unwrap();
        g.edit(&json!({ "clear": [3, 0, 1048575, 0] })).unwrap();
        assert_eq!(text(&g), "이름,,\n수,,\n나,1,\n,2,\n,1,\n,1,\n");
        assert!(g.edit(&json!({ "look": { "bold": true } })).is_err());
        while g.turn(false).is_ok() {}
        assert_eq!((text(&g).as_str(), g.state([0; 4])["dirty"].as_bool()), ("이름,수\n가,2\n나,1\n", Some(false)));
        while g.turn(true).is_ok() {}
        assert_eq!(text(&g), "이름,,\n수,,\n나,1,\n,2,\n,1,\n,1,\n");
    }

    #[test]
    fn csv_keeps_its_encoding() {
        let t = "이름,수\r\n가,2\r\n";
        for (enc, bom) in [("UTF-8", true), ("UTF-8", false), ("EUC-KR", false), ("UTF-16LE", true), ("UTF-16LE", false), ("UTF-16BE", true), ("shift_jis", false)] {
            let t = if enc == "shift_jis" { "名前,数\r\nア,2\r\n" } else { t };
            let e = Encoding::for_label(enc.as_bytes()).unwrap();
            let was = encode(e, bom, t).unwrap();
            let mut g = Grid::read(&was, if enc == "shift_jis" { Some(enc) } else { None }, None).unwrap();
            assert_eq!((g.enc, g.bom), (e, bom));
            cell(&mut g, 1, 1, "3");
            assert_eq!(out(&g), encode(e, bom, &t.replace('2', "3")).unwrap());
        }
        let mut g = read(&encode(encoding_rs::EUC_KR, false, t).unwrap());
        cell(&mut g, 1, 1, "좋아 😀");
        assert_eq!(encode(g.enc, g.bom, &g.body()), Err('😀'));
        // 잘못 고른 인코딩으로 읽은 것은 고치지 못하게 한다.
        assert!(Grid::read(&encode(encoding_rs::EUC_KR, false, t).unwrap(), Some("utf-8"), None).is_err());
    }
}
