fn main() {
    // macOS の配布物は libphonon.dylib を Contents/Frameworks に入れる（Issue #105、#116）。
    // feature steam-audio のアプリは libphonon に link するので、実行ファイルに rpath を入れて .app の
    // 中から読めるようにする。cdylib と staticlib には付けない。
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
    }
    tauri_build::build();
}
