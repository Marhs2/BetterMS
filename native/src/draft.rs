//! 저장하지 않은 문서를 따로 적어 두었다가, 프로그램이 갑자기 꺼지면 다음에 켤 때 되살린다.

use crate::recent;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::Arc;

/// 적어 두는 폴더. 없으면(시험할 때) 적지 않는다. 자물쇠는 이 폴더를 쓰는 프로그램이 살아 있다는 표시다.
pub struct Drafts { dir: PathBuf, lock: Option<File> }
impl gpui::Global for Drafts {}

/// 원래 문서와, 그 문서를 열었을 때의 도장
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Draft { #[serde(skip)] pub file: PathBuf, pub path: String, pub stamp: Option<(u64, u64)>, pub t: i64 }

/// 문서 하나가 쓰는 자리
#[derive(Clone)]
pub struct Slot { file: PathBuf, live: Arc<AtomicBool> }

fn note(file: &Path) -> PathBuf { let mut s = file.as_os_str().to_owned(); s.push(".json"); s.into() }
pub fn remove(file: &Path) { let _ = std::fs::remove_file(note(file)); let _ = std::fs::remove_file(file); }

impl Drafts {
    pub fn at(dir: PathBuf) -> Option<Drafts> {
        std::fs::create_dir_all(&dir).ok()?;
        let lock = File::create(dir.join("lock")).ok().filter(|f| f.try_lock().is_ok());
        Some(Drafts { dir, lock })
    }
    /// 지난번에 저장하지 못한 것들. 다른 창이 쓰고 있는 폴더면 묻지 않는다.
    pub fn left(&self) -> Vec<Draft> {
        if self.lock.is_none() { return vec![] }
        let files: Vec<PathBuf> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n != "lock")).collect();
        let mut l: Vec<Draft> = files.iter().filter_map(|p| Some(Draft { file: p.clone(), ..serde_json::from_slice(&std::fs::read(note(p)).ok()?).ok()? })).collect();
        // 적다가 꺼져 짝이 없는 것은 읽을 수 없다.
        for p in &files { if !l.iter().any(|d| d.file == *p || note(&d.file) == *p) { let _ = std::fs::remove_file(p); } }
        l.sort_by_key(|d| d.t);
        l
    }
    pub fn slot(&self, path: &str) -> Slot {
        static N: AtomicU32 = AtomicU32::new(0);
        let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        Slot::of(self.dir.join(format!("{}-{}-{}.{ext}", recent::now().timestamp().as_millisecond(), std::process::id(), N.fetch_add(1, SeqCst))))
    }
}

impl Slot {
    pub fn of(file: PathBuf) -> Slot { Slot { file, live: Arc::new(AtomicBool::new(true)) } }
    /// 엔진이 쥔 문서를 적는다.
    pub fn write(&self, id: u64, path: &str, stamp: Option<(u64, u64)>) {
        let d = Draft { file: PathBuf::new(), path: path.into(), stamp, t: recent::now().timestamp().as_millisecond() };
        let r = crate::sheet::ask("/api/save", json!({ "id": id, "path": self.file, "force": true, "copy": true }));
        // 못 적어도 고치는 데는 지장이 없다. 다음에 다시 적는다.
        if r.is_ok() { if let Ok(b) = serde_json::to_vec(&d) { let _ = std::fs::write(note(&self.file), b); } }
        // 적는 사이에 저장했거나 버렸다.
        if !self.live.load(SeqCst) { remove(&self.file) }
    }
    pub fn end(self) { self.live.store(false, SeqCst); remove(&self.file) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_drafts_come_back() {
        let dir = std::env::temp_dir().join(format!("betterms-draft-{}", std::process::id()));
        let a = Drafts::at(dir.clone()).unwrap();
        let s = a.slot("/문서/보고서.DOCX");
        assert_eq!(s.file.extension().unwrap(), "docx");
        let d = Draft { file: s.file.clone(), path: "/문서/보고서.DOCX".into(), stamp: Some((1, 2)), t: 5 };
        std::fs::write(&s.file, "글").unwrap();
        std::fs::write(note(&s.file), serde_json::to_vec(&d).unwrap()).unwrap();
        std::fs::write(dir.join("~1-짝 없음.docx"), "글").unwrap();
        // 다른 창이 쓰는 동안에는 남의 것을 건드리지 않는다.
        assert!(Drafts::at(dir.clone()).unwrap().left().is_empty());
        assert_eq!((a.left(), std::fs::read_dir(&dir).unwrap().count()), (vec![d], 3));
        s.end();
        assert!(a.left().is_empty());
        drop(a);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
