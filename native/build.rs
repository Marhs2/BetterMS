//! 실행 파일에 아이콘과 버전을 넣는다. GPUI는 1번 아이콘을 창과 작업 표시줄에 쓴다.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../icons/icon.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() { return }
    let icon = std::path::absolute("../icons/icon.ico").unwrap().display().to_string().replace('\\', "/");
    let v = env!("CARGO_PKG_VERSION");
    let rc = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.rc");
    // FileDescription은 "연결 프로그램" 목록에 보이는 이름이다.
    std::fs::write(&rc, format!(r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {n},0
PRODUCTVERSION {n},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "BetterMS Native"
      VALUE "ProductName", "BetterMS Native"
      VALUE "FileVersion", "{v}"
      VALUE "ProductVersion", "{v}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#, n = v.replace('.', ","))).unwrap();
    embed_resource::compile(&rc, embed_resource::NONE).manifest_required().unwrap();
}
