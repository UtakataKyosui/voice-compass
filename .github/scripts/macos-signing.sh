# Developer ID 署名と notarization の関数（Issue #117）。package-macos.sh が source して使う。
#
# 資格情報は次の環境変数（GitHub Secrets）から読む。5 つとも空なら未署名、5 つともあれば署名と
# notarization をする。一部だけの場合は設定の誤りなので失敗する（未署名に黙って落とさない）。
# 署名すると決めた後の失敗は、すべて全体の失敗にする。
#
# 秘密の扱い: 読み込んだら環境変数から外し、子 process に渡さない。certificate の password は
# `security -i` の標準入力で渡し、秘密鍵は権限 600 の一時ファイルに置く。どれも出力しない。
# Key ID と Issuer ID は notarytool の引数になる（notarytool にほかの渡し方がないため）。
# macOS の /bin/bash（3.2）でも動くように書く。`set -x` を使わない。

secret_names="MACOS_CERTIFICATE_P12_BASE64 MACOS_CERTIFICATE_PASSWORD APPLE_API_KEY_P8_BASE64 APPLE_API_KEY_ID APPLE_API_ISSUER_ID"
secret_p12=${MACOS_CERTIFICATE_P12_BASE64:-}
secret_p12_password=${MACOS_CERTIFICATE_PASSWORD:-}
secret_api_key=${APPLE_API_KEY_P8_BASE64:-}
secret_key_id=${APPLE_API_KEY_ID:-}
secret_issuer_id=${APPLE_API_ISSUER_ID:-}
signing_missing=""
signing_present=0
for name in $secret_names; do
  if [[ -n "${!name:-}" ]]; then
    signing_present=$((signing_present + 1))
  else
    signing_missing="$signing_missing $name"
  fi
done
unset $secret_names

signing_identity=-
signing_keychain=""
signing_key_file=""

# 標準出力に signed か unsigned を書く。一部だけの設定は失敗にする。
signing_state() {
  if [[ $signing_present -eq 0 ]]; then
    echo unsigned
  elif [[ -z "$signing_missing" ]]; then
    echo signed
  else
    echo "error: 署名の資格情報が一部だけです。ない secret:$signing_missing" >&2
    return 1
  fi
}

# `security -i` の 1 行で 1 つの引数になるように quote する。
# パターン置換の quote の扱いは bash の版で違う（macOS は 3.2）ので、1 文字ずつ組み立てる。
security_quote() {
  local value=$1 quoted="" i char
  for ((i = 0; i < ${#value}; i++)); do
    char=${value:i:1}
    case $char in
      '"' | \\) quoted="$quoted\\$char" ;;
      *) quoted="$quoted$char" ;;
    esac
  done
  printf '"%s"' "$quoted"
}

# 一時 keychain に certificate を入れ、署名に使う identity を選ぶ。$1 は権限 700 の作業ディレクトリ。
signing_setup() {
  local dir=$1 password identities
  [[ "$secret_p12_password" != *$'\n'* ]] || fail "certificate の password に改行があります"
  (
    umask 077
    printf '%s' "$secret_p12" | base64 --decode >"$dir/certificate.p12" &&
      printf '%s' "$secret_api_key" | base64 --decode >"$dir/api-key.p8"
  ) || fail "資格情報を base64 として読めません"
  signing_key_file="$dir/api-key.p8"
  signing_keychain="$dir/signing.keychain-db"
  password=$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')
  # codesign は検索リストにある keychain から証明書の鎖を組むので、今のリストの先頭に足す。
  local search="" line
  while IFS= read -r line; do
    line=${line#*\"}
    [[ -z "$line" ]] || search="$search $(security_quote "${line%\"*}")"
  done < <(security list-keychains -d user)
  # `security -i` は途中の失敗を終了コードにしないことがあるので、後で identity を確かめる。
  # 出力は捨てる（引数の行が error に混ざっても log に残さない）。
  {
    printf 'create-keychain -p %s %s\n' "$password" "$(security_quote "$signing_keychain")"
    printf 'set-keychain-settings -lut 21600 %s\n' "$(security_quote "$signing_keychain")"
    printf 'unlock-keychain -p %s %s\n' "$password" "$(security_quote "$signing_keychain")"
    printf 'import %s -k %s -P %s -T /usr/bin/codesign\n' "$(security_quote "$dir/certificate.p12")" \
      "$(security_quote "$signing_keychain")" "$(security_quote "$secret_p12_password")"
    printf 'list-keychains -d user -s %s%s\n' "$(security_quote "$signing_keychain")" "$search"
    printf 'set-key-partition-list -S apple-tool:,apple:,codesign: -s -k %s %s\n' "$password" \
      "$(security_quote "$signing_keychain")"
  } | security -i >/dev/null 2>&1 || fail "keychain の準備に失敗しました"
  rm -f "$dir/certificate.p12"
  identities=$(security find-identity -v -p codesigning "$signing_keychain" |
    awk '/"Developer ID Application: / { print $2 }')
  [[ "$identities" =~ ^[0-9A-F]{40}$ ]] ||
    fail "Developer ID Application の identity が 1 つではありません（certificate と password を確かめる）"
  signing_identity=$identities
}

# keychain を消す。失敗しても後始末を続ける。
signing_cleanup() {
  [[ -z "$signing_keychain" ]] || security delete-keychain "$signing_keychain" >/dev/null 2>&1 || true
}

# sign <path> [entitlements]: Developer ID があれば hardened runtime と timestamp を付け、なければ
# ad-hoc 署名する。--force は前の署名の entitlement を引き継がないので、必要なものは毎回渡す。
# macOS の bash 3.2 は空の配列の展開を `set -u` で失敗にするので、位置引数で組み立てる。
sign() {
  local target=$1 entitlements=${2:-}
  set --
  [[ -z "$entitlements" ]] || set -- --entitlements "$entitlements"
  if [[ -n "$signing_keychain" ]]; then
    codesign --force --options runtime --timestamp --keychain "$signing_keychain" \
      --sign "$signing_identity" "$@" "$target"
  else
    codesign --force --sign - "$@" "$target"
  fi
  codesign --verify --strict "$target"
}

# notarize <zip か dmg>: Apple に送って結果を待つ。Accepted 以外は失敗にする。
# notarytool は却下でも終了コード 0 のことがあるので、status を読む。
notarize() {
  local result status id
  local auth=(--key "$signing_key_file" --key-id "$secret_key_id" --issuer "$secret_issuer_id")
  result=$(xcrun notarytool submit "$1" "${auth[@]}" --wait --timeout 30m --output-format json) ||
    fail "notarization の送信に失敗しました: $(basename "$1")"
  status=$(node -p 'JSON.parse(process.argv[1]).status' "$result") || fail "notarytool の出力を読めません"
  if [[ "$status" != Accepted ]]; then
    id=$(node -p 'JSON.parse(process.argv[1]).id' "$result")
    xcrun notarytool log "$id" "${auth[@]}" >&2 || true
    fail "notarization が通りませんでした: $(basename "$1")（$status）"
  fi
  echo "notarization: Accepted $(basename "$1")"
}
