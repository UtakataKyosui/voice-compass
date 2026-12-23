fn main() {
    // macOS の配布物は libphonon.dylib を Contents/Frameworks に入れる（Issue #116）。
    // 今のアプリ本体は libphonon に link しない。link したときに .app の中から読めるようにしておく。
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
    }
    tauri_build::build();
}
