//! 새 버전을 GitHub 릴리즈에서 찾아 받고, 서명이 맞을 때만 이 앱과 바꾼다.

use std::path::{Path, PathBuf};
use std::process::Command;

const HOME: &str = "https://github.com/Marhs2/Papertab/releases";
/// 서명은 릴리즈 말고 이 브랜치에 둔다. 받는 사람에게는 쓸 파일만 보인다.
const SIGS: &str = "https://raw.githubusercontent.com/Marhs2/Papertab/updates";
const LIST: &str = "https://api.github.com/repos/Marhs2/Papertab/releases?per_page=20";
/// 받은 파일을 확인할 공개 키. 짝이 되는 비밀 키는 GitHub의 UPDATE_KEY에만 있다. 비어 있으면 알리기만 한다.
const KEY: &str = include_str!("../update.pem");
pub const NOW: &str = env!("CARGO_PKG_VERSION");

type V = [u32; 3];
fn version(s: &str) -> Option<V> { let mut l = s.split('.').map(|n| n.parse().ok()); let v = [l.next()??, l.next()??, l.next()??]; l.next().is_none().then_some(v) }
fn name([a, b, c]: V) -> String { format!("{a}.{b}.{c}") }

/// 이 앱을 바꾸는 방법
#[derive(Clone, PartialEq, Debug)]
enum How { /** Windows 설치 프로그램 */ Setup, /** 이 자리의 맥 앱을 새것으로 */ Swap(PathBuf), /** 받는 곳만 알려 준다. */ Page }
fn how() -> How {
    let Some(exe) = std::env::current_exe().ok().filter(|_| !KEY.trim().is_empty()) else { return How::Page };
    if cfg!(windows) { return if exe.with_file_name("uninstall.exe").exists() { How::Setup } else { How::Page } }
    // 디스크 이미지에서 바로 켰거나 맥이 옮겨 놓고 켠 앱은 바꿀 수 없다.
    let app = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|e| e == "app") && !exe.to_string_lossy().contains("/AppTranslocation/"));
    match app { Some(a) if cfg!(target_os = "macos") && a.parent().is_some_and(writable) => How::Swap(a.into()), _ => How::Page }
}
fn writable(d: &Path) -> bool { let t = d.join(format!(".betterms-{}", std::process::id())); std::fs::write(&t, "").is_ok_and(|_| std::fs::remove_file(&t).is_ok()) }

/// 0.4.5까지는 `BetterMS-native_`로 찾는다. 0.4.6에만 두 이름을 함께 올려, 옛 앱은 그것을 거쳐 온다.
fn file(v: V, how: &How) -> String {
    let tail = match how { How::Setup => "x64-setup.exe", How::Page if cfg!(windows) => "x64-portable.zip", _ => "mac.dmg" };
    format!("Papertab_{}_{tail}", name(v))
}

/// 찾은 새 버전
#[derive(Clone, Debug)]
pub struct New { pub name: String, /** 확인까지 마친 파일. 없으면 웹에서 받아야 한다. */ pub file: Option<PathBuf>, how: How }
impl gpui::Global for New {}
impl New {
    pub fn page(&self) -> String { format!("{HOME}/tag/native-v{}", self.name) }
    #[cfg(test)]
    pub fn some(name: &str, file: Option<PathBuf>) -> New { New { name: name.into(), file, how: How::Page } }
}

/// 목록에서 지금 것보다 새것 가운데 가장 새것. 파일이 아직 올라오지 않은 것은 뺀다.
fn newest(list: &serde_json::Value, now: V, how: &How) -> Option<V> {
    list.as_array()?.iter().filter(|r| r["draft"] != true && r["prerelease"] != true).filter_map(|r| {
        let v = version(r["tag_name"].as_str()?.strip_prefix("native-v")?).filter(|v| *v > now)?;
        let has = |n: &str| r["assets"].as_array().is_some_and(|l| l.iter().any(|a| a["name"] == n && a["state"] == "uploaded"));
        has(&file(v, how)).then_some(v)
    }).max()
}

/// Windows 10과 맥에 들어 있는 curl을 쓴다. 인증서는 운영체제의 것으로 확인한다.
fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let at = if cfg!(windows) { format!(r"{}\System32\curl.exe", std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into())) } else { "/usr/bin/curl".into() };
    let mut c = Command::new(at);
    // 사용자의 curl 설정이 끼어들지 않게 한다.
    c.args(["-q", "-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15", "--speed-time", "60", "--speed-limit", "1", "-A", "Papertab"]).args(args);
    run(c)
}
fn run(mut c: Command) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // 검은 창을 띄우지 않는다.
    let o = c.stdin(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(o.stdout) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
}

/// 서명은 `해시  이름`에 한다. 이름에 버전이 있어 옛 파일을 새것인 척 내밀지 못한다.
fn genuine(key: &str, name: &str, body: &[u8], sig: &[u8]) -> bool {
    use p256::{ecdsa::{signature::Verifier, Signature, VerifyingKey}, pkcs8::DecodePublicKey};
    use sha2::Digest;
    let hash: String = sha2::Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect();
    let (Ok(k), Ok(s)) = (VerifyingKey::from_public_key_pem(key), Signature::from_der(sig)) else { return false };
    k.verify(format!("{hash}  {name}\n").as_bytes(), &s).is_ok()
}

/// 새 버전을 찾고, 스스로 바꿀 수 있으면 받아서 확인해 둔다. 오래 걸리니 뒤에서 부른다.
pub fn look() -> Result<Option<New>, String> {
    let list = serde_json::from_slice(&curl(&["--max-filesize", "8000000", LIST])?).map_err(|e| e.to_string())?;
    let how = how();
    let dir = crate::recent::file().ok_or("폴더가 없습니다")?.with_file_name("update");
    let Some(v) = newest(&list, version(NOW).ok_or("버전")?, &how) else { let _ = std::fs::remove_dir_all(&dir); return Ok(None) };
    let file = if how == How::Page { None } else { fetch(&dir, v, &how)? };
    Ok(Some(New { name: name(v), how: if file.is_some() { how } else { How::Page }, file }))
}
/// 받아서 확인한 파일. 서명을 받지 못하면 없다.
fn fetch(dir: &Path, v: V, how: &How) -> Result<Option<PathBuf>, String> {
    let f = file(v, how);
    let (to, mark) = (dir.join(&f), dir.join(format!("{f}.sig")));
    let ok = || std::fs::read(&to).ok().zip(std::fs::read(&mark).ok()).is_some_and(|(b, s)| genuine(KEY, &f, &b, &s));
    if !ok() {
        // 전에 받은 옛 버전도 함께 치운다.
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let get = |p: &Path, from: String| curl(&["--max-filesize", "400000000", "-o", &p.to_string_lossy(), &from]);
        if get(&mark, format!("{SIGS}/{f}.sig")).is_err() { return Ok(None) }
        get(&to, format!("{HOME}/download/native-v{}/{f}", name(v)))?;
        if !ok() { let _ = std::fs::remove_dir_all(dir); return Err("받은 파일의 서명이 맞지 않아 지웠습니다".into()) }
    }
    Ok(Some(to))
}

/// 새것으로 바꾼다. 맥은 바꾸고 나서, Windows는 설치 프로그램을 띄우고 나서 돌아온다. 그다음에 이 앱을 끝내야 한다.
/// `back`: Windows에서 바꾼 뒤 다시 켠다.
pub fn apply(new: &New, back: bool) -> Result<(), String> {
    let f = new.file.as_ref().ok_or("파일이 없습니다")?;
    // 받아 둔 사이에 바뀌었을 수 있다.
    let read = |p: &Path| std::fs::read(p).map_err(|e| e.to_string());
    if !genuine(KEY, &f.file_name().unwrap_or_default().to_string_lossy(), &read(f)?, &read(&PathBuf::from(format!("{}.sig", f.display())))?) { return Err("받은 파일의 서명이 맞지 않습니다".into()) }
    match &new.how {
        // 둘 다 이 앱이 끝나기를 기다렸다가 설치하고, `/RUN`은 다시 켜기까지 한다.
        How::Setup => Command::new(f).args(["/S", if back { "/RUN" } else { "/WAIT" }]).spawn().map(drop).map_err(|e| e.to_string()),
        How::Swap(app) => swap(f, app),
        How::Page => Err("웹에서 받아야 합니다".into()),
    }
}

/// 앱이 꺼질 때 새것으로 바꾼다. 맥은 바꾸는 데 몇 초가 걸려, 창 없는 자신을 따로 띄워 맡긴다. 틀리면 쓰던 앱이 남고 다음에 다시 알린다.
pub fn later(new: &New) {
    let (Some(f), How::Swap(_)) = (&new.file, &new.how) else { if new.file.is_some() { let _ = apply(new, false); } return };
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = Command::new(exe);
    c.arg("--renew").arg(f).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // 앱이 끝날 때 함께 끝나지 않게 한다.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut c, 0);
    let _ = c.spawn();
}
/// `--renew 파일`로 켜졌을 때
pub fn renew(f: PathBuf) -> Result<(), String> { apply(&New { name: String::new(), file: Some(f), how: how() }, false) }

/// 옛 이름으로 설치한 맥 앱의 파일 이름을 앱이 꺼질 때 바꾼다. 같은 이름의 앱이 이미 있으면 그대로 둔다.
pub fn rename() { if let How::Swap(app) = how() { called(&app); } }
fn called(app: &Path) {
    let to = app.with_file_name("Papertab.app");
    if app.file_name().is_some_and(|n| n == "BetterMS.app") && !to.exists() { let _ = std::fs::rename(app, to); }
}

/// 디스크 이미지의 앱을 옆에 다 옮겨 놓은 다음 이름만 바꾼다. 어디서 틀려도 쓰던 앱은 남는다.
fn swap(dmg: &Path, app: &Path) -> Result<(), String> {
    let near = |s: &str| app.with_file_name(format!(".Papertab-{s}.app"));
    let (next, old, at) = (near("new"), near("old"), dmg.with_file_name("disk"));
    // 꺼지면서 바꾸는 것과 버튼으로 바꾸는 것이 겹치지 않게 한다.
    let lock = std::fs::File::create(dmg.with_file_name("lock")).map_err(|e| e.to_string())?;
    lock.lock().map_err(|e| e.to_string())?;
    for p in [&next, &old] { let _ = std::fs::remove_dir_all(p); }
    let tool = |cmd: &str, args: &[&std::ffi::OsStr]| { let mut c = Command::new(cmd); c.args(args); run(c) };
    std::fs::create_dir_all(&at).map_err(|e| e.to_string())?;
    // 지난번에 하다 만 것이 붙어 있을 수 있다.
    let free = || drop(tool("/usr/bin/hdiutil", &["detach".as_ref(), "-quiet".as_ref(), "-force".as_ref(), at.as_ref()]));
    free();
    tool("/usr/bin/hdiutil", &["attach".as_ref(), "-nobrowse".as_ref(), "-readonly".as_ref(), "-mountpoint".as_ref(), at.as_ref(), dmg.as_ref()])?;
    let from = std::fs::read_dir(&at).ok().and_then(|l| l.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "app"))).ok_or("디스크 이미지에 앱이 없습니다".to_string());
    let moved = from.and_then(|from| tool("/usr/bin/ditto", &[from.as_ref(), next.as_ref()])).and_then(|_| tool("/usr/bin/codesign", &["--verify".as_ref(), "--strict".as_ref(), next.as_ref()]));
    free();
    if let Err(e) = moved { let _ = std::fs::remove_dir_all(&next); return Err(e) }
    std::fs::rename(app, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&next, app) { let _ = std::fs::rename(&old, app); return Err(e.to_string()) }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_the_newest_finished_release() {
        let r = |tag: &str, files: &[&str], pre: bool| json!({ "tag_name": tag, "draft": false, "prerelease": pre, "assets": files.iter().map(|f| json!({ "name": f, "state": "uploaded" })).collect::<Vec<_>>() });
        let l = json!([
            r("v9.0.0", &["Papertab_9.0.0_x64-setup.exe"], false), r("native-v0.6.0", &["Papertab_0.6.0_mac.dmg"], false), r("native-v0.7.0", &["Papertab_0.7.0_x64-setup.exe"], true),
            r("native-v0.5.0", &["Papertab_0.5.0_x64-setup.exe"], false), r("native-v0.10.0", &["Papertab_0.10.0_x64-setup.exe"], false), r("native-v../x", &[], false),
        ]);
        assert_eq!(newest(&l, [0, 4, 1], &How::Setup), Some([0, 10, 0]));
        assert_eq!(newest(&json!([l[3]]), [0, 4, 1], &How::Setup), Some([0, 5, 0]));
        assert_eq!(newest(&l, [0, 4, 1], &How::Swap("/a".into())), Some([0, 6, 0]));
        assert_eq!(newest(&l, [0, 10, 0], &How::Setup), None);
        assert_eq!(newest(&json!({ "message": "rate limit" }), [0, 4, 1], &How::Setup), None);
        assert!(version(NOW).is_some() && version("1.2").is_none() && version("1.2.3.4").is_none());
    }

    #[test]
    fn an_old_name_becomes_the_new_one() {
        let d = std::env::temp_dir().join(format!("betterms-called-{}", std::process::id()));
        let (old, new, mine) = (d.join("BetterMS.app"), d.join("Papertab.app"), d.join("내 것.app"));
        let names = || { let mut l: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().path()).collect(); l.sort(); l };
        for p in [&old, &mine] { std::fs::create_dir_all(p).unwrap(); }
        for p in [&old, &mine] { called(p); }
        assert_eq!(names(), [new.clone(), mine.clone()]);
        std::fs::create_dir_all(&old).unwrap();
        called(&old);
        assert_eq!(names(), [old, new, mine]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// openssl로 만든 서명을 읽고, 글이나 이름이나 키가 다르면 받지 않는다.
    #[test]
    fn only_our_files_pass() {
        let key = "-----BEGIN PUBLIC KEY-----\nMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEOeegz8Syhprj2Qdda45mV5ltrzP6\na23o7bFjfbcjK+EZGPyNVHm19X/cwdqbarpkw9Juk0U4sN8yVVWlqbyqig==\n-----END PUBLIC KEY-----\n";
        let s = "3044022009fa91b8cf35fcd5f58303a9a183e6aa21448b546b1f15c83f801318e9ef937402204a37cd341005624df171ade3766596eaeb7bb9043b7858af50bb8e4d73740a4d";
        let sig: Vec<u8> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect();
        let n = "BetterMS-native_9.9.9_mac.dmg";
        assert!(genuine(key, n, b"hello", &sig));
        assert!(!genuine(key, n, b"hellp", &sig) && !genuine(key, "BetterMS-native_9.9.8_mac.dmg", b"hello", &sig) && !genuine(key, n, b"hello", b"") && !genuine("", n, b"hello", &sig));
        // 넣어 둔 키는 비었거나 읽을 수 있어야 한다.
        assert!(KEY.trim().is_empty() || <p256::ecdsa::VerifyingKey as p256::pkcs8::DecodePublicKey>::from_public_key_pem(KEY).is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn swaps_the_app_from_a_disk_image() {
        let d = std::env::temp_dir().join(format!("betterms-update-{}", std::process::id()));
        let make = |app: &Path, say: &str| {
            std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            std::fs::write(app.join("Contents/Info.plist"), "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>a.b</string><key>CFBundleExecutable</key><string>x</string></dict></plist>").unwrap();
            std::fs::write(app.join("Contents/MacOS/x"), say).unwrap();
            assert!(Command::new("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(app).status().unwrap().success());
        };
        let (app, dmg) = (d.join("설치/BetterMS.app"), d.join("받은 것/a.dmg"));
        make(&app, "old");
        make(&d.join("새것/Papertab.app"), "new");
        std::fs::create_dir_all(dmg.parent().unwrap()).unwrap();
        assert!(Command::new("/usr/bin/hdiutil").args(["create", "-quiet", "-volname", "Papertab", "-srcfolder"]).arg(d.join("새것")).arg(&dmg).status().unwrap().success());
        let said = || std::fs::read_to_string(app.join("Contents/MacOS/x")).unwrap();
        // 틀린 파일이면 쓰던 앱이 남는다.
        let bad = dmg.with_file_name("b.dmg");
        std::fs::write(&bad, "x").unwrap();
        assert!(swap(&bad, &app).is_err() && said() == "old");
        swap(&dmg, &app).unwrap();
        assert_eq!((said().as_str(), std::fs::read_dir(app.parent().unwrap()).unwrap().count()), ("new", 1));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
