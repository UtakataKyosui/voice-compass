#!/usr/bin/env bash
# web-render をブラウザ用の wasm（ES module）にする。emcc（4.0.10）と rustup の wasm32-unknown-emscripten が要る。
# 使い方:
#   HRTF あり: STEAM_AUDIO_SDK_DIR=<SDK> build-wasm.sh <出力先> <tests/wasm-spike/build-deps.sh の作業ディレクトリ>
#   HRTF なし: build-wasm.sh <出力先>（変換は hrtf_unavailable で失敗する。確認用）
# HRTF ありの出力には内蔵 HRTF が入る。利用条件を確かめるまで、公開や再配布をしない（Issue #203）。
set -euo pipefail

out="${1:?出力先を指定してください}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
target="wasm32-unknown-emscripten"
flags=(
  -sALLOW_MEMORY_GROWTH=1 -sSTACK_SIZE=1048576
  -sMODULARIZE=1 -sEXPORT_ES6=1 -sENVIRONMENT=worker
  -sINVOKE_RUN=0 -sEXIT_RUNTIME=0 -sWASM_BIGINT=1
  -sEXPORTED_RUNTIME_METHODS=callMain,HEAPU8
  "--js-library=$root/crates/web-render/src/host.js"
)
features=()
if [[ $# -ge 2 ]]; then
  : "${STEAM_AUDIO_SDK_DIR:?展開済み SDK のルートを指定してください}"
  flags+=(-sUSE_ZLIB=1 "-L$(cd "$2" && pwd)/lib" -lpffft -lmysofa)
  features=(--features steam-audio)
fi
rustflags=()
for flag in "${flags[@]}"; do
  rustflags+=(-C "link-arg=$flag")
done

export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUSTFLAGS="${rustflags[*]}"
cargo build --manifest-path "$root/Cargo.toml" --locked --release -p web-render "${features[@]}" --target "$target"

mkdir -p "$out"
release="${CARGO_TARGET_DIR:-$root/target}/$target/release"
cp "$release/web-render.js" "$out/web-render.mjs"
cp "$release/web_render.wasm" "$out/"
