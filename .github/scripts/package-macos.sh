#!/usr/bin/env bash
# macOS arm64 の配布物（.app の zip、.dmg、vc-render の CLI archive）を 1 つのディレクトリに作る。
#
# 使い方: package-macos.sh <.app> <vc-render> <libphonon.dylib> <依存の notice> <出力ディレクトリ>
#
# libphonon.dylib は .app の Contents/Frameworks と CLI archive の vc-render の隣に入れる。入力の
# .app は書き換えない。台帳の SHA-256 と一致することを check-bundle で確かめてから ad-hoc 署名する
# （署名で hash が変わるので、この順にする）。vc-render が @rpath で読めることも確かめる。
#
# Developer ID 署名と notarization をしていない開発用の配布物として、名前に `unsigned` を付け、
# UNSIGNED.txt を添える。出力ディレクトリは空か未作成であること。どの段階の失敗も全体を失敗にする。
# package.yml の macOS の run が使う。ditto、hdiutil、lipo、otool、codesign は macOS のコマンドで、テストは代役を使う。
# macOS の /bin/bash（3.2）でも動くように書く。
set -euo pipefail

if [[ $# -ne 5 ]]; then
  echo "usage: $0 <app> <vc-render> <libphonon.dylib> <deps_notices> <out_dir>" >&2
  exit 2
fi
app=$1
cli=$2
phonon=$3
deps=$4
out=$5
repo=$(cd "$(dirname "$0")/../.." && pwd)

fail() {
  echo "error: $1" >&2
  exit 1
}

[[ -d "$app" && "$app" == *.app ]] || fail ".app がありません: $app"
main_binary="$app/Contents/MacOS/voice-compass"
[[ -f "$main_binary" && -x "$main_binary" ]] || fail "アプリの実行ファイルがありません: $main_binary"
[[ -f "$cli" && -x "$cli" ]] || fail "CLI の実行ファイルがありません: $cli"
[[ -f "$phonon" && "$(basename "$phonon")" == libphonon.dylib ]] || fail "libphonon.dylib がありません: $phonon"
[[ -f "$deps" ]] || fail "依存の notice がありません: $deps"
if [[ -e "$out" && -n "$(ls -A "$out")" ]]; then
  fail "出力ディレクトリが空ではありません: $out"
fi

# Apple Silicon 向けの配布物なので、x86_64 が混ざったものや Rosetta の build は入れない。
for binary in "$main_binary" "$cli"; do
  archs=$(lipo -archs "$binary")
  [[ "$archs" == "arm64" ]] || fail "arm64 だけの binary ではありません: $binary（$archs）"
done
# SDK の dylib は x86_64 と arm64 の universal binary。台帳の hash と照合できるように削らない。
archs=$(lipo -archs "$phonon")
[[ " $archs " == *" arm64 "* ]] || fail "libphonon.dylib に arm64 がありません（$archs）"

# binary が読み込む libphonon の参照を返す（参照がなければ空）。
phonon_reference() {
  otool -L "$1" | awk 'NR > 1 && $1 ~ /(^|\/)libphonon\.dylib$/ { print $1 }'
}
# binary の LC_RPATH に指定の path があるか。
has_rpath() {
  otool -l "$1" | awk -v want="$2" '
    $1 == "cmd" { rpath = ($2 == "LC_RPATH") }
    rpath && $1 == "path" && $2 == want { found = 1 }
    END { exit !found }'
}
# check_links <binary> <必要な rpath> <link が必須なら required>
check_links() {
  local reference
  reference=$(phonon_reference "$1")
  if [[ -z "$reference" ]]; then
    [[ "$3" != required ]] || fail "libphonon に link していません（feature steam-audio のビルドが必要）: $1"
    echo "note: libphonon に link していません: $1"
    return 0
  fi
  [[ "$reference" == "@rpath/libphonon.dylib" ]] || fail "libphonon の参照が @rpath ではありません: $1（$reference）"
  has_rpath "$1" "$2" || fail "rpath $2 がありません: $1"
}
check_links "$cli" @executable_path required
check_links "$main_binary" @executable_path/../Frameworks optional

# Developer ID がない間は ad-hoc 署名にする。変えた binary は署名し直さないと arm64 で起動できない。
identity=-
sign() {
  codesign --force --sign "$identity" "$1"
  codesign --verify --strict "$1"
}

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
cp "$phonon" "$work/$cli_name/libphonon.dylib"
{
  echo "vc-render $version（macOS arm64）"
  echo
  echo "Developer ID 署名と notarization をしていない開発用の配布物です。"
  echo "使い方: ./vc-render --help"
  echo "libphonon.dylib（Steam Audio）は vc-render と同じディレクトリに置いてください。"
} >"$work/$cli_name/README.txt"
node "$repo/.github/scripts/license-notices.mjs" check-bundle "$work/$cli_name" --deps "$deps"
# 中にある library を先に署名する。
sign "$work/$cli_name/libphonon.dylib"
sign "$work/$cli_name/vc-render"
tar -czf "$out/$cli_name-$state.tar.gz" -C "$work" "$cli_name"

base="voice-compass-$version-macos-arm64-$state"
mkdir "$work/dmg"
bundle="$work/dmg/$(basename "$app")"
ditto "$app" "$bundle"
mkdir -p "$bundle/Contents/Frameworks"
cp "$phonon" "$bundle/Contents/Frameworks/libphonon.dylib"
node "$repo/.github/scripts/license-notices.mjs" check-bundle "$work/dmg" --deps "$deps"
sign "$bundle/Contents/Frameworks/libphonon.dylib"
sign "$bundle"
codesign --verify --deep --strict "$bundle"
# upload-artifact は実行権限と symlink を落とすので、.app は zip にしてから渡す。
ditto -c -k --keepParent "$bundle" "$out/$base.app.zip"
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
