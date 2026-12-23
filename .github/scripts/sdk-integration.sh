#!/usr/bin/env bash
# 本物の Steam Audio SDK を使う統合検査（ci.yml の sdk-integration job。手元でも実行できる）。
#
# 使い方: sdk-integration.sh <展開済み SDK のルート> <ログの出力先> <SDK の zip>
#
# smoke、`cargo test -p spatial-dsp --features steam-audio`、ライブ経路の HRTF の試験、音響回帰、デスクトップアプリ
# （src-tauri）の試験、`dsp_bench` を順に実行し、
# 途中で失敗しても残りを実行してから、1 つでも失敗すれば終了コード 1 にする。
# 出力先の summary.md に判定と環境をまとめる（GITHUB_STEP_SUMMARY があれば追記する）。
# runner や手元の機械の結果は、基準実機の合格や主観評価の代わりにならない。
# macOS の /bin/bash（3.2）でも動くように書く。
set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo "usage: $0 <sdk_dir> <out_dir> <sdk_zip>" >&2
  exit 2
fi
sdk_dir=$(cd "$1" && pwd)
mkdir -p "$2"
out_dir=$(cd "$2" && pwd)
zip=$3
repo=$(cd "$(dirname "$0")/../.." && pwd)
cd "$repo"

case "$(uname -s)/$(uname -m)" in
  Darwin/arm64)
    # SIP は保護された実行ファイルを経由すると DYLD_* を落とすので、ここで設定して cargo を直接呼ぶ。
    export DYLD_LIBRARY_PATH="$sdk_dir/lib/osx"
    ;;
  Linux/x86_64)
    export LD_LIBRARY_PATH="$sdk_dir/lib/linux-x64"
    ;;
  *)
    echo "error: 対応していない OS/arch です: $(uname -s)/$(uname -m)" >&2
    exit 1
    ;;
esac
export STEAM_AUDIO_SDK_DIR="$sdk_dir"

overall=PASS
results=()

# step <名前> <コマンド...>: stdout と stderr をログに分けて残し、合否を記録する。
step() {
  local name=$1 status=0
  shift
  echo "== $name: $*"
  "$@" >"$out_dir/$name.stdout" 2>"$out_dir/$name.stderr" || status=$?
  cat "$out_dir/$name.stdout"
  cat "$out_dir/$name.stderr" >&2
  if [[ $status -eq 0 ]]; then
    results+=("| $name | PASS | $status |")
  else
    results+=("| $name | FAIL | $status |")
    overall=FAIL
  fi
}

step smoke crates/steam-audio-sys/smoke/run-smoke.sh "$sdk_dir" "$out_dir/smoke" "$zip"
step test cargo test --locked -p spatial-dsp --features steam-audio -- --nocapture
step live cargo test --locked -p live-audio --features steam-audio --test hrtf --test rt_audit_sdk -- --nocapture
# 音響回帰（tests/fixtures/regression/）。HRTF の baseline は置いていないので波形は比べず、stdout にそう出る。
# 出力の WAV は内蔵 HRTF を含み、公開の条件が未確認なので、artifact に残さない。
step regression cargo test --locked -p voice-compass-cli --features steam-audio --test audio_regression -- --nocapture
# 配布アプリと同じ feature steam-audio で src-tauri を作り、変換ジョブが代替でなく HRTF で成功することを
# 確かめる。Linux では Tauri 用のシステムライブラリ（ci.yml の sdk-integration job を参照）が要る。
# frontendDist（dist/）は要らない。
step app cargo test --locked -p voice-compass --features steam-audio -- --nocapture
# Live を有効にしたアプリ（feature live、v1.1）が HRTF の processor で組めることも確かめる。
step app-live cargo test --locked -p voice-compass --features steam-audio,live -- --nocapture
step bench cargo run --locked --release -p spatial-dsp --features steam-audio --example dsp_bench -- \
  --blocks 128,256,512,1024 --runs 5 --output "$out_dir/benchmark.json" \
  --sdk-zip-sha256 4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449 \
  --load-note "仮想環境を含みうる自動実行。基準実機ではない"

environment="$out_dir/smoke/environment.txt"
slices="$out_dir/smoke/slices.txt"
{
  echo "## SDK 統合検査（$(uname -s)/$(uname -m)）: $overall"
  echo
  echo "基準実機の結果ではない。主観評価、基準実機のベンチ、Go / No-Go の判断は別に要る。"
  echo
  echo "| 検査 | 判定 | 終了コード |"
  echo "|---|---|---|"
  printf '%s\n' "${results[@]}"
  echo
  echo "commit: $(git rev-parse HEAD)"
  # 波形を比べていないことを、PASS の表だけを見て見落とさないようにする。
  grep -h '波形は比べていない' "$out_dir/regression.stdout" 2>/dev/null || true
  for file in "$environment" "$slices" "$out_dir/smoke/smoke.stdout" "$out_dir/smoke/smoke.stderr"; do
    echo
    echo "<details><summary>$(basename "$file")</summary>"
    echo
    echo '```'
    cat "$file" 2>/dev/null || echo "（なし）"
    echo '```'
    echo
    echo "</details>"
  done
} >"$out_dir/summary.md"
if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  cat "$out_dir/summary.md" >>"$GITHUB_STEP_SUMMARY"
fi

echo "overall: $overall"
[[ "$overall" == PASS ]]
