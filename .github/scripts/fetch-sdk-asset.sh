#!/usr/bin/env bash
# 固定した release asset を取得し、SHA-256 を照合する。
#
# 使い方: fetch-sdk-asset.sh <URL> <期待する SHA-256> <保存先>
#   EXPECTED_ARCH を設定すると、`uname -m` がその値と一致しない場合に失敗する。
#
# 不一致、取得失敗、arch 不一致はすべて明示的に失敗する。最新版などへのフォールバックはしない。
# 利用条件を docs/licenses/ledger.json に記録した SDK だけをこのスクリプトで取得する。build.rs で暗黙に
# ダウンロードしない。ci.yml の sdk-integration job（検査）と package.yml（macOS の配布物への同梱）が使う。
set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo "usage: $0 <url> <sha256> <dest>" >&2
  exit 2
fi
url=$1
# macOS の /bin/bash（3.2）には ${2,,} がないので tr で小文字にする。
expected=$(printf '%s' "$2" | tr 'A-F' 'a-f')
dest=$3

if [[ ! "$expected" =~ ^[0-9a-f]{64}$ ]]; then
  echo "error: 期待する SHA-256 が 64 桁の 16 進数ではありません: $2" >&2
  exit 2
fi

if [[ -n "${EXPECTED_ARCH:-}" && "$(uname -m)" != "$EXPECTED_ARCH" ]]; then
  echo "error: runner の arch が $(uname -m) です。$EXPECTED_ARCH が必要です。" >&2
  exit 1
fi

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
curl --fail --silent --show-error --location --output "$tmp" "$url"

# macOS には sha256sum がないことがあるので shasum に切り替える。
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp" | cut -d' ' -f1)
else
  actual=$(shasum -a 256 "$tmp" | cut -d' ' -f1)
fi
if [[ "$actual" != "$expected" ]]; then
  echo "error: SHA-256 が一致しません。別バージョンへはフォールバックしません。" >&2
  echo "  url:      $url" >&2
  echo "  expected: $expected" >&2
  echo "  actual:   $actual" >&2
  exit 1
fi

mv "$tmp" "$dest"
trap - EXIT
echo "ok: $dest ($actual)"
