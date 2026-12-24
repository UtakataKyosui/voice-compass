#!/usr/bin/env bash
# vc-render を Steam Audio 付きの wasm にする（ブラウザと Node の両方で動く ES module）。
# 使い方: STEAM_AUDIO_SDK_DIR=<SDK> build.sh <build-deps.sh の作業ディレクトリ> <出力先>
# 出力には内蔵 HRTF が入る。利用条件を確かめるまで、公開や再配布をしない。
set -euo pipefail

deps="$(cd "${1:?build-deps.sh の作業ディレクトリを指定してください}" && pwd)"
out="${2:?出力先を指定してください}"
: "${STEAM_AUDIO_SDK_DIR:?展開済み SDK のルートを指定してください}"

here="$(cd "$(dirname "$0")" && pwd)"
emcc -O2 -c "$here/linkat.c" -o "$deps/lib/linkat.o"

target="wasm32-unknown-emscripten"
flags=(
  -sALLOW_MEMORY_GROWTH=1 -sSTACK_SIZE=1048576 -sUSE_ZLIB=1
  -sMODULARIZE=1 -sEXPORT_ES6=1 -sENVIRONMENT=web,worker,node
  -sINVOKE_RUN=0 -sEXIT_RUNTIME=0 -sFORCE_FILESYSTEM=1
  -sEXPORTED_RUNTIME_METHODS=FS,callMain
  "$deps/lib/linkat.o" "-L$deps/lib" -lpffft -lmysofa
)
rustflags=()
for flag in "${flags[@]}"; do
  rustflags+=(-C "link-arg=$flag")
done

export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUSTFLAGS="${rustflags[*]}"
cargo build --locked --release -p voice-compass-cli --features steam-audio --target "$target"

mkdir -p "$out"
release="${CARGO_TARGET_DIR:-target}/$target/release"
cp "$release/vc-render.js" "$out/vc-render.mjs"
cp "$release/vc_render.wasm" "$out/"
ls -l "$out"
