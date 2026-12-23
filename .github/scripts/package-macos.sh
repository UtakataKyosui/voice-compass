#!/usr/bin/env bash
# macOS arm64 の配布物（.app の zip、.dmg、vc-render の CLI archive）を 1 つのディレクトリに作る。
#
# 使い方: package-macos.sh <.app> <vc-render> <依存の notice> <出力ディレクトリ>
#
# Developer ID 署名と notarization をしていない開発用の配布物として、名前に `unsigned` を付け、
# UNSIGNED.txt を添える。出力ディレクトリは空か未作成であること。どの段階の失敗も全体を失敗にする。
# package.yml の macOS の run が使う。ditto、hdiutil、lipo は macOS のコマンドで、テストは代役を使う。
# macOS の /bin/bash（3.2）でも動くように書く。
set -euo pipefail

if [[ $# -ne 4 ]]; then
  echo "usage: $0 <app> <vc-render> <deps_notices> <out_dir>" >&2
  exit 2
fi
app=$1
cli=$2
deps=$3
out=$4
repo=$(cd "$(dirname "$0")/../.." && pwd)

fail() {
  echo "error: $1" >&2
  exit 1
}

[[ -d "$app" && "$app" == *.app ]] || fail ".app がありません: $app"
main_binary="$app/Contents/MacOS/voice-compass"
[[ -f "$main_binary" && -x "$main_binary" ]] || fail "アプリの実行ファイルがありません: $main_binary"
[[ -f "$cli" && -x "$cli" ]] || fail "CLI の実行ファイルがありません: $cli"
[[ -f "$deps" ]] || fail "依存の notice がありません: $deps"
if [[ -e "$out" && -n "$(ls -A "$out")" ]]; then
  fail "出力ディレクトリが空ではありません: $out"
fi

# Apple Silicon 向けの配布物なので、x86_64 が混ざったものや Rosetta の build は入れない。
for binary in "$main_binary" "$cli"; do
  archs=$(lipo -archs "$binary")
  [[ "$archs" == "arm64" ]] || fail "arm64 だけの binary ではありません: $binary（$archs）"
done

version=$(node -p "require(process.argv[1]).version" "$repo/src-tauri/tauri.conf.json")
[[ -n "$version" && "$version" != undefined ]] || fail "version を読めません"
state=unsigned

mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cli_name="vc-render-$version-macos-arm64"
mkdir "$work/$cli_name"
cp "$cli" "$work/$cli_name/vc-render"
cp "$repo/LICENSE" "$repo/THIRD_PARTY_NOTICES" "$work/$cli_name/"
cp "$deps" "$work/$cli_name/THIRD_PARTY_NOTICES_DEPENDENCIES.txt"
{
  echo "vc-render $version（macOS arm64）"
  echo
  echo "Developer ID 署名と notarization をしていない開発用の配布物です。"
  echo "使い方: ./vc-render --help"
} >"$work/$cli_name/README.txt"
node "$repo/.github/scripts/license-notices.mjs" check-bundle "$work/$cli_name" --deps "$deps"
tar -czf "$out/$cli_name-$state.tar.gz" -C "$work" "$cli_name"

base="voice-compass-$version-macos-arm64-$state"
# upload-artifact は実行権限と symlink を落とすので、.app は zip にしてから渡す。
ditto -c -k --keepParent "$app" "$out/$base.app.zip"
mkdir "$work/dmg"
ditto "$app" "$work/dmg/$(basename "$app")"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -volname voice-compass -srcfolder "$work/dmg" -format UDZO "$out/$base.dmg"

{
  echo "この配布物は Developer ID 署名と notarization をしていない開発用のものです。"
  echo "一般利用者向けの配布物ではありません（v1.0 は署名と notarization の成功が条件です）。"
} >"$out/UNSIGNED.txt"

if command -v sha256sum >/dev/null 2>&1; then
  hasher=(sha256sum)
else
  hasher=(shasum -a 256)
fi
(cd "$out" && "${hasher[@]}" -- *.tar.gz *.zip *.dmg >SHA256SUMS)
echo "ok: $out（$state）"
