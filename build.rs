fn main() {
    println!("cargo:rerun-if-changed=ui");
    // 엔진과 테스트는 어느 OS에서나 빌드되고, 창은 Windows에서만 만든다.
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        tauri_build::build();
    }
}
