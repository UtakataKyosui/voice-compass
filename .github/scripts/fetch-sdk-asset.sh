#!/usr/bin/env bash
# 固定した release asset を取得し、SHA-256 を照合する。
#
# 使い方: fetch-sdk-asset.sh <URL> <期待する SHA-256> <保存先>
#   EXPECTED_ARCH を設定すると、`uname -m` がその値と一致しない場合に失敗する。
#
# 不一致、取得失敗、arch 不一致はすべて明示的に失敗する。最新版などへのフォールバックはしない。
# 第三者再配布条件を確認済みの SDK だけをこのスクリプトで取得する。build.rs で暗黙にダウンロードしない。
# SDK は未採用のため、現時点ではどの job からも呼ばない（#19 の native backend 追加 PR で SDK job に使う）。
set -euo pipefail

if [[ $# -ne 3 ]]; then
  echo "usage: $0 <url> <sha256> <dest>" >&2
  exit 2
fi
url=$1
expected=${2,,}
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

actual=$(sha256sum "$tmp" | cut -d' ' -f1)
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
