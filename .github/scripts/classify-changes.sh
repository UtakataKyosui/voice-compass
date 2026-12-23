#!/usr/bin/env bash
# 変更ファイル一覧（NUL 区切り、stdin）から、起動する検査を判定して "rust=" と "frontend=" を出力する。
#
# 分類:
#   Rust 検査     : src-tauri/**, crates/**, Cargo.toml, Cargo.lock, clippy.toml, rust-toolchain.toml, fixtures/**
#   フロント検査  : src/**, public/**
#   検査なし      : README.md, LICENSE, docs/**（監査ジョブは判定に関係なく動く）
#   両方          : src-tauri/tests/fixtures/ipc/**（IPC の契約 fixture）、src-tauri/tauri*.json と
#                   src-tauri/*.plist（配布物の設定で、.github/scripts のテストが読む）、
#                   上記以外（共通 workflow、package.json、設定ファイルなど）
set -euo pipefail

frontend=false
rust=false
while IFS= read -r -d '' file; do
  case "$file" in
    # IPC の契約 fixture と配布物の設定は、Rust の側と vp test の両方が読む。
    src-tauri/tests/fixtures/ipc/* | src-tauri/tauri*.json | src-tauri/*.plist)
      frontend=true
      rust=true
      ;;
    src-tauri/* | crates/* | Cargo.toml | Cargo.lock | clippy.toml | rust-toolchain.toml | fixtures/*) rust=true ;;
    src/* | public/*) frontend=true ;;
    README.md | LICENSE | docs/*) ;;
    *)
      frontend=true
      rust=true
      ;;
  esac
done

echo "frontend=$frontend"
echo "rust=$rust"
