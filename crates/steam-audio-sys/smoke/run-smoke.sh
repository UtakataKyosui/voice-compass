#!/usr/bin/env bash
# Steam Audio 4.8.1 の smoke（docs/spikes/steam-audio-arm64.md の 6 章）を実行し、ログを残す。
#
# 使い方: run-smoke.sh [--verify-only] <展開済み SDK のルート> <ログの出力先> [SDK の zip]
#
# --verify-only は SHA-256 の照合までで終わり、SDK を読み込まない（sdk-integration.sh が使う）。
#
# 対応: macOS arm64 と Linux x86_64。出力先は空か未作成であること（過去のログを上書きしない）。
# SDK の zip を渡すと、zip の SHA-256 も照合する。失敗はすべて終了コード 0 以外になる。
#
# 出力: environment.txt、slices.txt、smoke.stdout、smoke.stderr、verdict.txt
# 判定は機械検査の合否だけで、Go / No-Go の判断（6.6）ではない。
# macOS の /bin/bash（3.2）でも動くように書く。
set -euo pipefail

SDK_VERSION=4.8.1
ZIP_SHA256=4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449
OSX_LIB_SHA256=7cedf26c7e1fdb378971989236c52af6723246226381f14da855a028f142f92c
LINUX_LIB_SHA256=faf7c4d69e0f104366f6553cda38d3f946f761f7db223baf12663f6fbf2387da

verify_only=0
if [[ "${1:-}" == "--verify-only" ]]; then
  verify_only=1
  shift
fi
if [[ $# -lt 2 || $# -gt 3 ]]; then
  echo "usage: $0 [--verify-only] <sdk_dir> <out_dir> [sdk_zip]" >&2
  exit 2
fi
sdk_dir=$(cd "$1" && pwd)
out_dir=$2
zip=${3:-}
script_dir=$(cd "$(dirname "$0")" && pwd)

if [[ -d "$out_dir" && -n "$(ls -A "$out_dir")" ]]; then
  echo "error: 出力先が空ではありません: $out_dir" >&2
  exit 2
fi
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

# 失敗してもログを続けるコマンドを、コマンド行と終了コードと一緒に書く。
record() {
  local status=0
  echo "\$ $*"
  "$@" 2>&1 || status=$?
  echo "[exit=$status]"
}

verdict() {
  echo "smoke: $1" >"$out_dir/verdict.txt"
  echo "$2" >>"$out_dir/verdict.txt"
  echo "この判定は機械検査の合否であり、Go / No-Go の判断ではない（docs/spikes/steam-audio-arm64.md 6.6）。" \
    >>"$out_dir/verdict.txt"
  cat "$out_dir/verdict.txt"
}

fail() {
  verdict FAIL "理由: $1"
  exit 1
}

os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
  Darwin/arm64)
    lib="$sdk_dir/lib/osx/libphonon.dylib"
    lib_sha=$OSX_LIB_SHA256
    rpath='@executable_path'
    ;;
  Linux/x86_64)
    lib="$sdk_dir/lib/linux-x64/libphonon.so"
    lib_sha=$LINUX_LIB_SHA256
    rpath='$ORIGIN'
    ;;
  *)
    fail "対応していない OS/arch です: ${os}/${arch}（Rosetta の shell の結果は使わない）"
    ;;
esac
[[ -f "$lib" ]] || fail "SDK のライブラリがありません: $lib"

{
  echo "os: $os"
  echo "uname -m: $arch"
  record uname -a
  if [[ "$os" == Darwin ]]; then
    record sw_vers
    record sysctl -n machdep.cpu.brand_string hw.ncpu hw.memsize
    # 1 なら Rosetta 経由。arm64 の shell では 0。
    record sysctl -n sysctl.proc_translated
  else
    record cat /etc/os-release
    record lscpu
  fi
  echo "commit: $(git -C "$script_dir" rev-parse HEAD 2>/dev/null || echo 不明)"
  # pull_request の CI では commit が merge commit になるので、PR の head も残す。
  echo "pr_head: ${PR_HEAD_SHA:-なし}"
  echo "sdk_version: $SDK_VERSION"
  echo "sdk_dir: $sdk_dir"
  record rustc -vV
  record clang --version
  record cmake --version
} >"$out_dir/environment.txt"

lib_actual=$(sha256_of "$lib")
echo "sdk_lib_sha256: $lib_actual" >>"$out_dir/environment.txt"
[[ "$lib_actual" == "$lib_sha" ]] || fail "ライブラリの SHA-256 が一致しません: $lib_actual"
if [[ -n "$zip" ]]; then
  [[ -f "$zip" ]] || fail "zip がありません: $zip"
  zip_actual=$(sha256_of "$zip")
  echo "sdk_zip_sha256: $zip_actual" >>"$out_dir/environment.txt"
  [[ "$zip_actual" == "$ZIP_SHA256" ]] || fail "zip の SHA-256 が一致しません: $zip_actual"
else
  echo "sdk_zip_sha256: 未照合（zip を渡していない）" >>"$out_dir/environment.txt"
fi
if [[ $verify_only -eq 1 ]]; then
  echo "SDK の SHA-256 の照合が通った"
  exit 0
fi

{
  if [[ "$os" == Darwin ]]; then
    record file "$lib"
    record lipo -info "$lib"
    record otool -L "$lib"
    echo "\$ otool -arch arm64 -l (LC_BUILD_VERSION)"
    otool -arch arm64 -l "$lib" | grep -A4 LC_BUILD_VERSION || echo "[該当なし]"
    echo "\$ nm -arch arm64 -gU | grep iplBinauralEffect"
    nm -arch arm64 -gU "$lib" | grep iplBinauralEffect || echo "[該当なし]"
    # IPP と Embree の実体が arm64 slice にあるかを symbol 数で記録する（判定には使わない）。
    echo "arm64_ipp_symbols: $(nm -arch arm64 "$lib" | grep -c ' _ipps' || true)"
    echo "arm64_embree_rtc_symbols: $(nm -arch arm64 "$lib" | grep -c ' _rtc[A-Z]' || true)"
    # 署名と Gatekeeper の状態は記録だけする。notarization の有無をここから断定しない。
    record codesign -dv --verbose=4 "$lib"
    record spctl --assess --type execute --verbose=4 "$lib"
    record xattr -l "$lib"
  else
    record file "$lib"
    record ldd "$lib"
  fi
} >"$out_dir/slices.txt"

build_dir=$(mktemp -d)
trap 'rm -rf "$build_dir"' EXIT
compile=(clang -std=c11 -Wall -Wextra -Werror "$script_dir/smoke.c"
  -I "$sdk_dir/include" -L "$(dirname "$lib")" -lphonon -lm
  "-Wl,-rpath,$rpath" -o "$build_dir/smoke")
[[ "$os" == Darwin ]] && compile+=(-arch arm64)
echo "compile: ${compile[*]}" >>"$out_dir/environment.txt"
"${compile[@]}" 2>"$out_dir/smoke.stderr" || fail "smoke のビルドに失敗しました（smoke.stderr）"
cp "$lib" "$build_dir/"

{
  record file "$build_dir/smoke"
  if [[ "$os" == Darwin ]]; then
    record lipo -info "$build_dir/smoke"
    record otool -L "$build_dir/smoke"
    record codesign -dv --verbose=4 "$build_dir/smoke"
  fi
} >>"$out_dir/slices.txt"

status=0
"$build_dir/smoke" >"$out_dir/smoke.stdout" 2>>"$out_dir/smoke.stderr" || status=$?
echo "exit: $status" >>"$out_dir/environment.txt"
cat "$out_dir/smoke.stdout"
cat "$out_dir/smoke.stderr" >&2
[[ $status -eq 0 ]] || fail "smoke の終了コードが $status です"

if [[ "$os" == Darwin ]]; then
  grep -q '^binary_arch: arm64$' "$out_dir/smoke.stdout" || fail "arm64 のプロセスではありません"
fi
verdict PASS "初期化、無音、インパルス、tail、解放が通った（${os}/${arch}）"
