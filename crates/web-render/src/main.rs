//! Web Worker が 1 回の変換ごとに読み込んで実行する wasm の入口。
//!
//! 引数は変換の指定（JSON）1 つ。入力、出力、進捗、結果は `host.js` の関数で受け渡す。
//! ビルドは `build-wasm.sh`。ほかの target では動かない。

#[cfg(target_os = "emscripten")]
mod host;

#[cfg(target_os = "emscripten")]
fn main() {
    host::run();
}

#[cfg(not(target_os = "emscripten"))]
fn main() -> std::process::ExitCode {
    eprintln!("web-render は wasm32-unknown-emscripten でだけ動きます（build-wasm.sh を参照）");
    std::process::ExitCode::FAILURE
}
