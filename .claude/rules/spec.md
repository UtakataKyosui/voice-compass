---
paths:
  - "openspec/**"
  - ".ael/**"
---

# 仕様（OpenSpec と AEL）の規則

- Issue の仕様化は `issue-spec-pipeline`、Epic の仕様化から Sub Issue と PR までは `epic-spec-pipeline` の skill に従います。
- 仕様の根拠は Issue 本文の確定節です。Issue にない数値や方針は作らず、design.md の Open Questions に書くか利用者に聞きます。
- AEL のフィールドの型は `ael doc <Kind>` で確かめます。既存の component と同じ名前を定義しません。
- 完了の前に `openspec validate <change> --strict`、`ael check --strict`、`ael vet` を実行します。`ael check --strict` は `.ael/` をコミットしてから実行します。
- `ael pin` は利用者に確認してから実行します。`ael check --yes` は使いません。
- `.ael/.gen/` は生成物なので編集もコミットもしません。
