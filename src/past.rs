//! 고친 일을 되돌리고 다시 하기. 파트마다 바뀐 곳만 적어 둔다.

use crate::ooxml::{Package, Res};
use crate::raw::ODD;
use serde_json::{json, Value};
use std::collections::HashMap;

/// 되돌릴 수 있는 횟수
const STEPS: usize = 300;

/// 파트 하나에서 바뀐 곳
struct Swap {
    part: String,
    at: usize,
    old: String,
    new: String,
}

struct Step {
    swaps: Vec<Swap>,
    before: Value,
    after: Value,
}

pub struct Past {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// 파일과 같을 때의 `undo` 길이
    saved: Option<usize>,
}

impl Past {
    pub fn new() -> Past {
        Past { undo: vec![], redo: vec![], saved: Some(0) }
    }

    /// `was`에서 지금까지 바뀐 것을 한 걸음으로 적는다. `before`와 `after`는 되돌리거나 다시 했을 때 돌려줄 자리다.
    pub fn keep(&mut self, was: &HashMap<String, String>, pkg: &Package, before: Value, after: Value, join: bool) {
        let mut swaps = vec![];
        for (part, new) in &pkg.parts {
            // 처음 고치는 파트의 원문은 파일에 있다.
            swaps.extend(match was.get(part) {
                Some(old) => swap(part, old, new),
                None => swap(part, &pkg.original(part).unwrap_or_default(), new),
            });
        }
        if swaps.is_empty() {
            return;
        }
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None;
        }
        // 이어서 치는 글은 한 번에 되돌린다. 저장한 자리는 넘지 않는다.
        if join && self.saved != Some(self.undo.len()) {
            if let Some(s) = self.undo.last_mut() {
                s.swaps.extend(swaps);
                s.after = after;
                return;
            }
        }
        self.undo.push(Step { swaps, before, after });
        if self.undo.len() > STEPS {
            self.undo.remove(0);
            self.saved = self.saved.and_then(|s| s.checked_sub(1));
        }
    }

    /// 되돌리거나(`again`이면 다시 하고) 그때의 자리를 돌려준다. 할 것이 없으면 None
    pub fn turn(&mut self, pkg: &mut Package, again: bool) -> Res<Option<Value>> {
        let Some(mut s) = (if again { self.redo.pop() } else { self.undo.pop() }) else { return Ok(None) };
        for w in &mut s.swaps {
            std::mem::swap(&mut w.old, &mut w.new);
        }
        s.swaps.reverse();
        for w in &s.swaps {
            let t = pkg.parts.get_mut(&w.part).filter(|t| t.get(w.at..w.at + w.old.len()) == Some(&w.old)).ok_or(ODD)?;
            t.replace_range(w.at..w.at + w.old.len(), &w.new);
        }
        let at = if again { s.after.clone() } else { s.before.clone() };
        if again { self.undo.push(s) } else { self.redo.push(s) }
        Ok(Some(at))
    }

    pub fn dirty(&self) -> bool {
        self.saved != Some(self.undo.len())
    }
    /// 다 되돌려도 파일과 같지 않다.
    pub fn lose(&mut self) {
        self.saved = None;
    }
    pub fn saved(&mut self) {
        self.saved = Some(self.undo.len());
    }
    /// 화면에 알릴 것. `at`이 Null이면 뺀다.
    pub fn state(&self, at: Value) -> Value {
        let mut o = json!({ "dirty": self.dirty(), "undo": self.undo.len(), "redo": self.redo.len() });
        if !at.is_null() {
            o["at"] = at;
        }
        o
    }
}

/// 처음과 끝의 같은 글을 뺀, 바뀐 곳
fn swap(part: &str, old: &str, new: &str) -> Option<Swap> {
    if old == new {
        return None;
    }
    let (o, n) = (old.as_bytes(), new.as_bytes());
    let mut a = o.iter().zip(n).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(a) || !new.is_char_boundary(a) { a -= 1 }
    let mut z = o[a..].iter().rev().zip(n[a..].iter().rev()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(o.len() - z) || !new.is_char_boundary(n.len() - z) { z -= 1 }
    Some(Swap { part: part.into(), at: a, old: old[a..old.len() - z].into(), new: new[a..new.len() - z].into() })
}
