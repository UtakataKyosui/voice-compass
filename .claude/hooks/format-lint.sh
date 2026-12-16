#!/usr/bin/env bash
# Claude Code の PostToolUse フック。Edit・Write・MultiEdit で変えたファイルを整形し、lint する。
#
# - Rust（*.rs）: rustfmt で整形する。clippy は重いので Stop 時と CI に任せる。
# - フロント（src/ 配下の ts・tsx・css と vite.config.ts）: vp fmt で整形し、vp lint と Biome で lint する。
# - それ以外のファイルは触らない。既存の Markdown や JSON には整形違反が残っており、
#   編集のたびに全体を整形し直して差分を膨らませないため。
#
# lint の指摘があれば終了コード 2 で stderr に出し、Claude に直させる。
# 道具が入っていない環境では何もせずに終える。
set -u

input=$(cat)
file=$(printf '%s' "$input" | node -e '
let s = "";
process.stdin.on("data", (c) => (s += c));
process.stdin.on("end", () => {
  try {
    const j = JSON.parse(s);
    process.stdout.write((j.tool_input && j.tool_input.file_path) || "");
  } catch {}
});
' 2>/dev/null) || exit 0

[ -n "$file" ] && [ -f "$file" ] || exit 0

root=${CLAUDE_PROJECT_DIR:-$(git rev-parse --show-toplevel 2>/dev/null || pwd)}
cd "$root" || exit 0
case "$file" in
  "$root"/*) rel=${file#"$root"/} ;;
  /*) exit 0 ;;
  *) rel=$file ;;
esac

problems=""
add_problem() {
  problems="${problems}$1"$'\n'
}

find_bin() {
  if [ -x "node_modules/.bin/$1" ]; then
    printf '%s' "node_modules/.bin/$1"
  elif command -v "$1" >/dev/null 2>&1; then
    command -v "$1"
  fi
}

case "$rel" in
  *.rs)
    if command -v rustfmt >/dev/null 2>&1; then
      edition=$(sed -n 's/^edition *= *"\([0-9]*\)".*/\1/p' Cargo.toml 2>/dev/null | head -n 1)
      if ! out=$(rustfmt --edition "${edition:-2024}" "$rel" 2>&1); then
        add_problem "rustfmt が $rel を整形できませんでした（構文エラーの可能性）:"$'\n'"$out"
      fi
    fi
    ;;

  src/*.ts | src/*.tsx | src/*.css | vite.config.ts)
    vp=$(find_bin vp)
    if [ -n "$vp" ]; then
      "$vp" fmt "$rel" >/dev/null 2>&1 || true
      case "$rel" in
        *.css) ;;
        *)
          if ! out=$("$vp" lint "$rel" 2>&1); then
            add_problem "vp lint（Oxlint）の指摘 $rel:"$'\n'"$out"
          fi
          ;;
      esac
    fi
    case "$rel" in
      *.ts | *.tsx)
        biome=$(find_bin biome)
        if [ -n "$biome" ]; then
          if ! out=$("$biome" lint "$rel" 2>&1); then
            add_problem "Biome lint の指摘 $rel:"$'\n'"$out"
          fi
        fi
        ;;
    esac
    ;;
esac

if [ -n "$problems" ]; then
  printf '%s' "$problems" >&2
  exit 2
fi
exit 0
