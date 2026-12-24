#!/usr/bin/env bash
# Web 版の wasm と画面を作り、本物のブラウザで確かめる（ci.yml の web-render job。手元でも実行できる）。
#
# 使い方: web-render.sh <展開済み SDK のルート>
#   emcc（4.0.10）、cmake、rustup の wasm32-unknown-emscripten、Linux x86_64 が要る。
#   Playwright は環境にあるものを使う。リポジトリの外に入れたときは NODE_PATH で場所を教える。
#
# 長さ、有限値、画面の操作、通信先は合否にし、ネイティブ版との差の最大はログに出すだけにする
# （e08-web-render の D8）。wasm と変換後の WAV には内蔵 HRTF が入るので、作業ディレクトリに作って最後に
# 消す。cargo の target にも wasm が残るので、CI では保存しない（Issue #203）。
set -euo pipefail

sdk_dir=$(cd "${1:?展開済み SDK のルートを指定してください}" && pwd)
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 版の違う Emscripten で作った結果を、固定した版の結果にしない。
if ! emcc --version | grep -qF ' 4.0.10 '; then
  echo "error: Emscripten 4.0.10 が必要です: $(emcc --version | head -n 1)" >&2
  exit 1
fi

tests/wasm-spike/build-deps.sh "$work/deps"
crates/web-render/build-wasm.sh "$work/without-hrtf"
STEAM_AUDIO_SDK_DIR="$sdk_dir" crates/web-render/build-wasm.sh "$work/with-hrtf" "$work/deps"
STEAM_AUDIO_SDK_DIR="$sdk_dir" cargo build --locked --release -p voice-compass-cli --features steam-audio

LD_LIBRARY_PATH="$sdk_dir/lib/linux-x64" vp run check:web-render \
  "$work/with-hrtf" "$work/without-hrtf" "${CARGO_TARGET_DIR:-target}/release/vc-render"
vp run build:web
vp run check:web-ui "$work/with-hrtf"
