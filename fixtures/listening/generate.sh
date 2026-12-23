#!/bin/sh
# 聴感テスト（Issue #59）の固定出力を作る。
#
# 使い方: fixtures/listening/generate.sh <空か存在しない出力先> [--allow-test-engine]
#
# HRTF（Steam Audio）で作るには、展開した SDK を STEAM_AUDIO_SDK_DIR に指定する。
# --allow-test-engine は手順の確認用で、出力は HRTF ではないので試聴の評価に使わない。
# 盲検の正解はこの script に書いてある。試聴する人は、答え終わるまで script を読まない。
set -eu

fail() {
    printf 'エラー: %s\n' "$*" >&2
    exit 1
}

[ $# -ge 1 ] || fail '出力先を指定してください'
out=$1
mode=${2:-}
if [ -e "$out" ] && [ -n "$(ls -A "$out" 2>/dev/null)" ]; then
    fail "出力先が空ではありません: $out"
fi
mkdir -p "$out"
out=$(cd "$out" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."

case "$mode" in
    '')
        [ -n "${STEAM_AUDIO_SDK_DIR:-}" ] || fail 'STEAM_AUDIO_SDK_DIR を指定してください'
        case "$(uname -s)" in
            Linux) export LD_LIBRARY_PATH="$STEAM_AUDIO_SDK_DIR/lib/linux-x64" ;;
            Darwin) export DYLD_LIBRARY_PATH="$STEAM_AUDIO_SDK_DIR/lib/osx" ;;
            *) fail '対応していない OS です' ;;
        esac
        features=steam-audio
        engine_flag=
        ;;
    --allow-test-engine)
        features=
        engine_flag=--allow-test-engine
        ;;
    *) fail "未知の引数です: $mode" ;;
esac

cargo run --locked --release -p audio-core --example generate_listening_inputs -- "$out/input"

# render <入力> <軌跡> <出力の WAV>
render() {
    # engine_flag は空なら引数にしない。
    cargo run --locked --release --quiet -p voice-compass-cli --features "$features" --bin vc-render -- \
        render --input "$out/input/$1.wav" --trajectory "$here/$2.json" --output "$3" \
        ${engine_flag:+"$engine_flag"} >"${3%.wav}.report.json"
}

for name in front back left right up down pass-left-front-right cross-back recede; do
    render noise_4s "$name" "$out/$name.wav"
done
render noise_8s orbit-8s "$out/orbit-8s.wav"
render silence_4s pass-left-front-right "$out/silence.wav"

# 盲検の試行。位置ログと軌跡の写しは答えになるので key/ に残し、WAV だけを blind/ に移す。
mkdir -p "$out/blind" "$out/key"
# blind <組の名前> <正解の列>
blind() {
    set_name=$1
    trial=0
    for answer in $2; do
        trial=$((trial + 1))
        render noise_4s "$answer" "$out/key/$set_name-$trial.wav"
        mv "$out/key/$set_name-$trial.wav" "$out/blind/$set_name-$trial.wav"
    done
}
blind left-right 'left right right left right left left right'
blind front-back 'back front front back front back back front'
blind up-down 'down up down down up up down up'

printf '生成しました: %s\n' "$out"
