//! feature `steam-audio` が有効なときだけ、Steam Audio SDK の `libphonon` にリンクする。
//!
//! SDK はリポジトリに含めない。環境変数 `STEAM_AUDIO_SDK_DIR` に、展開済み SDK の
//! ルート（`include/` と `lib/` を含むディレクトリ）を指定する。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// この FFI 宣言が前提にする SDK の版。
const EXPECTED_VERSION: &str = "4.8.1";

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=STEAM_AUDIO_SDK_DIR");
    // feature がオフのときは何も検査せず、何もリンクしない。
    if env::var_os("CARGO_FEATURE_STEAM_AUDIO").is_none() {
        return Ok(());
    }

    let sdk_dir = env::var_os("STEAM_AUDIO_SDK_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| {
            "feature `steam-audio` には環境変数 STEAM_AUDIO_SDK_DIR（展開済み SDK のルート）が必要です"
                .to_owned()
        })?;

    check_sdk_version(&sdk_dir)?;

    let target_os = env::var("CARGO_CFG_TARGET_OS").map_err(|e| e.to_string())?;
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").map_err(|e| e.to_string())?;
    let lib_subdir = match (target_os.as_str(), target_arch.as_str()) {
        ("linux", "x86_64") => "linux-x64",
        // 配布物の dylib は x86_64 と arm64 の universal binary。
        ("macos", "x86_64" | "aarch64") => "osx",
        ("windows", "x86_64") => "windows-x64",
        ("emscripten", "wasm32") => "wasm",
        (os, arch) => {
            return Err(format!(
                "Steam Audio SDK の配布物は {os}/{arch} に対応していません"
            ));
        }
    };
    let lib_dir = sdk_dir.join("lib").join(lib_subdir);
    if !lib_dir.is_dir() {
        return Err(format!(
            "SDK のライブラリディレクトリがありません: {}",
            lib_dir.display()
        ));
    }

    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    // wasm の配布物は静的ライブラリだけ。C++ の標準ライブラリは emcc がリンクする。
    let kind = if target_os == "emscripten" {
        "static"
    } else {
        "dylib"
    };
    println!("cargo:rustc-link-lib={kind}=phonon");
    Ok(())
}

/// `include/phonon_version.h` の版が `EXPECTED_VERSION` と一致することを確かめる。
fn check_sdk_version(sdk_dir: &Path) -> Result<(), String> {
    let header = sdk_dir.join("include").join("phonon_version.h");
    println!("cargo:rerun-if-changed={}", header.display());
    let text = fs::read_to_string(&header)
        .map_err(|e| format!("{} を読めません: {e}", header.display()))?;
    let part = |name: &str| -> Result<String, String> {
        let key = format!("#define STEAMAUDIO_VERSION_{name}");
        text.lines()
            .find_map(|line| line.trim().strip_prefix(key.as_str()))
            .map(|rest| rest.trim().to_owned())
            .ok_or_else(|| format!("{} に {key} がありません", header.display()))
    };
    let version = format!("{}.{}.{}", part("MAJOR")?, part("MINOR")?, part("PATCH")?);
    if version == EXPECTED_VERSION {
        Ok(())
    } else {
        Err(format!(
            "Steam Audio SDK の版が {version} です。この FFI 宣言は {EXPECTED_VERSION} を前提にしています"
        ))
    }
}
