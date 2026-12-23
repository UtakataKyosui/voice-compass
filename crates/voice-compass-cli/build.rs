//! macOS の配布物（CLI archive）では、`libphonon.dylib` を `vc-render` と同じディレクトリに置く。
//! install name が `@rpath/libphonon.dylib` なので、実行ファイル側に rpath を入れて、
//! 環境変数なしで読み込めるようにする（Issue #116）。

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let steam_audio = env::var_os("CARGO_FEATURE_STEAM_AUDIO").is_some();
    let macos = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    // feature なしのビルドは libphonon に link しないので、何も足さない。
    if steam_audio && macos {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path");
    }
}
