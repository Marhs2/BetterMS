#![allow(dead_code)]
mod new; mod old;
mod recent { pub fn file() -> Option<std::path::PathBuf> { None } }
#[cfg(target_os = "macos")]
#[test]
fn walk() {
    use std::path::Path;
    let out = std::path::PathBuf::from(std::env::var("OUT").unwrap());
    let d = Path::new("/Applications");
    let see = |p: &Path| std::process::Command::new("/usr/bin/plutil").args(["-extract", "CFBundleShortVersionString", "raw"]).arg(p.join("Contents/Info.plist")).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap();
    let names = || { let mut l: Vec<_> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.contains("BetterMS") || n.contains("Papertab")).collect(); l.sort(); l };
    let a = d.join("BetterMS.app");
    println!("LOOK 처음 {:?} {}", names(), see(&a));
    println!("LOOK 옛 코드로 바꾸기 {:?} {:?} {}", old::put(&out.join("BetterMS-native_0.4.6_mac.dmg"), &a), names(), see(&a));
    new::call(&a);
    let b = d.join("Papertab.app");
    println!("LOOK 끌 때 이름 바꾸기 {:?} {}", names(), see(&b));
    println!("LOOK 새 코드로 바꾸기 {:?} {:?} {}", new::put(&out.join("Papertab_0.4.6_mac.dmg"), &b), names(), see(&b));
}
