---
name: epic-spec-pipeline
description: Epic の Issue を OpenSpec と AEL で仕様化し、作業を Sub Issue として登録して、仕様ファイルをドラフト PR にする。「Epic E-xx を OpenSpec と AEL で詰めて Sub Issue と PR にして」などと頼まれたときに使う。1 つの Issue の仕様化だけなら issue-spec-pipeline を使う。
compatibility: openspec CLI、ael CLI（0.3 以降）、gh CLI（REST の gh api）が必要。
---

# Epic → 仕様 → Sub Issue → PR

Epic 1 つを、実装に着手できる状態まで持っていく。仕様の書き方そのものは `issue-spec-pipeline` に従い、この skill はその前後（Epic の読み込み、Sub Issue の登録、PR）を扱う。プロダクトのコードは書かない。

手本は E-01（Epic #8、`openspec/changes/e01-offline-wav-render/`、Sub Issue #41〜#47、PR #48）。

## 手順

### 1. Epic を探して読む

- `gh api -X GET search/issues -f q='repo:{owner}/{repo} is:issue E-02'` で探す。`is:issue` か `is:pr` がないと 422 になる。
- `gh api repos/{owner}/{repo}/issues/{n}` で本文を、`.../issues/{n}/sub_issues` で既存の Sub Issue を読む。
- 「実装仕様・決定事項」などの確定節を最優先の根拠にする。
- 本文のタスクのうち main で実装済みのものは、コードを確かめて除外する（例: E-01 の 01-02 は E-00 で実装済みだった）。

### 2. 仕様を書く

`issue-spec-pipeline` の手順 2〜4 に従う。加えて次を守る。

- `.ael/system.k` の既存 component と同じ名前を定義しない。必要なら既存の定義を編集する（`ael inspect --kind Component` で一覧を見る）。
- フィールドの型は推測せず `ael doc <Kind>` で確かめる。`Operation.errors` と `Decision.rejected_alternatives` はリストではなく `{str: str}` のマップ。
- 検証は `openspec validate <change> --strict`、`ael check --strict`、`ael vet`。`ael check --strict` は `.ael/` の未コミット変更を `spec/readonly` として報告するので、コミットしてから実行する。
- `ael pin` は利用者に確認してから行う。

### 3. Sub Issue を登録する

- tasks.md のタスクを、1 Issue 1 PR で終わる大きさに分ける。既存の Sub Issue と重複するものは作らない。
- Issue のタイトルは `[<Epic 番号>-<連番>] <やること>`（例: `[01-03] WAV デコーダ（audio-io）を実装する`）。本文には根拠の OpenSpec の要件と受け入れ条件を書く。
- 作成は `gh api repos/{owner}/{repo}/issues -f title=... -F body=@file`。Epic への登録は `gh api -X POST repos/{owner}/{repo}/issues/{epic}/sub_issues -F sub_issue_id=<id>`。`sub_issue_id` は Issue の number ではなく id。
- 作った Issue 番号を tasks.md の各タスクに書き戻す。

### 4. PR にする

- 最新の main から新しいブランチを作る。マージ済みのブランチを作り直して強制 push しない。
- コミットするのは `openspec/changes/<change>/` と `.ael/system.k` だけ。`.ael/.gen/` は生成物なので含めない。
- PR はドラフトで作る（`gh api repos/{owner}/{repo}/pulls ... -F draft=true`）。見出しは「概要・変更内容・Sub Issue・検証」。検証には、実行できなかったコマンドを理由と一緒に書く。
- CI の `ael` ジョブが `ael check --strict` と `ael vet` を実行する。

### 5. 範囲外に気づいたとき

ツールの不具合、既存の仕様エラー、手順書の古い記述などは、この PR に入れずに別の Issue と PR にする（例: #49 / #50）。

## 環境の注意

- ael は `curl -fsSL https://ael.sh | AEL_VERSION=v0.3.0 sh` で入る。GitHub Releases に届かない環境では、`https://github.com/0xff-ai/ael` を clone して `cargo install --locked --path crates/ael-cli` でビルドする。
- openspec CLI がなければ `npm install @fission-ai/openspec` で一時ディレクトリに入れて使う。
- ael 0.3 で `check --depth` と `reconcile` は `vet` に、`lock` は `pin` になった。古い手順書の記述は読み替える。
