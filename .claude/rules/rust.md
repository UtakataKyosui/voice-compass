---
paths:
  - "**/*.rs"
  - "**/Cargo.toml"
  - "clippy.toml"
---

# Rust のコーディング規則

## 構成
- ルートの `Cargo.toml` が virtual workspace です。メンバーは `src-tauri` と `crates/*` です。`Cargo.lock` と `target/` はルートに 1 つずつだけ置きます。
- 音声処理は `crates/audio-core` に書きます。Tauri、cpal、hound などの I/O に依存させず、純粋なロジックとしてテストできる形にします。Tauri 固有の処理は `src-tauri` に置きます。
- 依存の版はルート `[workspace.dependencies]` でまとめ、メンバー側は `dep.workspace = true` で参照します。lint も `[lints] workspace = true` で受けます。

## lint
- `[workspace.lints]` と `clippy.toml` は BeautifulRust を元にしています。clippy の `-D warnings` で通るように書きます。
- lint を抑えるときは `#[allow]` を使いません。理由を付けた `#[expect(lint, reason = "...")]` を使います。
- 本体コードで `unwrap()` を使いません（テストでは使ってかまいません）。`expect` には、失敗が起きない理由をメッセージに書きます。
- `as` による数値の変換は避け、`From`、`TryFrom`、`f32::from` などを使います。どうしても要るときは `#[expect]` で理由を書きます。
- `bool` の引数は使いません（`max-fn-params-bools = 0`）。2 値の enum か、別々のメソッドにします。
- `unsafe` ブロックには `// SAFETY:` コメントを付け、ブロック 1 つにつき unsafe な操作を 1 つにします。
- `todo!()` と `dbg!()` はコミットしません。

## 書き方
- 公開 API には `///` の doc コメントを日本語で書きます。単位（dB、frames、Hz など）と、範囲外の値を受けたときの挙動を明記します。
- `assert!` などにはメッセージを付けます（`missing_assert_message`）。
- リアルタイム処理の経路（オーディオコールバックや DSP の process）では、メモリ確保、ロック、I/O、panic を起こしうる処理を避けます。バッファは事前に確保します。
- エラーは `Result` で返し、ライブラリ側では panic させません。

## 検証
- 整形は `cargo fmt --all` です。編集後は Hook が自動で rustfmt をかけます。
- 完了前に `cargo clippy --locked --workspace --all-targets -- -D warnings` と `cargo test --locked --workspace` を通します。Tauri のシステムライブラリがない環境では `-p audio-core` で代わりに確認し、確認できなかった範囲を報告します。
