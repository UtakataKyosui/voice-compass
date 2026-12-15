---
name: issue-spec-pipeline
description: GitHub Issue を OpenSpec の change で詳細化し、その仕様を AEL（.ael/）に落として、コードが仕様どおりかを ael check で機械的に検証できる状態にする。Issue の詳細化、Issue からの仕様作成、「Issue を OpenSpec と AEL に通して」などと頼まれたときに使う。
compatibility: openspec CLI、ael CLI、gh CLI が必要。
---

# Issue → OpenSpec → AEL パイプライン

Issue に書かれた意図を、次の 3 段で検証できる形に変える。

1. **OpenSpec**: 人が読む仕様（なにを・なぜ）。要件と WHEN/THEN のシナリオ。
2. **AEL**: 機械が読む仕様（どこが・なにに依存してはいけないか・どのテストが守るか）。
3. **ael check**: コードが AEL の仕様から外れていないかを判定する。

この skill は計画と仕様だけを扱う。プロダクトのコードは書かない。実装は仕様ができたあと、別の依頼で `openspec-apply-change` を使って行う。

## 手順

### 1. Issue を読む

- `gh api repos/{owner}/{repo}/issues/{n}` と `/comments` で本文とコメントを読む。Epic なら子 Issue も読む。
- 「確定仕様」「決定事項」などの節があれば、それを最優先の根拠にする。
- 既存の `openspec/changes/` と `openspec/specs/` を `openspec list` と `openspec list --specs` で確認し、同じ Issue の change があれば新しく作らずに更新する（`openspec-update-change`）。

### 2. OpenSpec で詳細化する

- change 名は Issue を表す kebab-case にする（例: `e00-hrtf-poc`、`15-cargo-workspace`）。
- `openspec new change <name>` で作り、`openspec instructions <artifact> --change <name>` の指示に従って proposal → specs → design → tasks の順に書く。
- proposal の冒頭に元の Issue 番号を書く。
- spec の要件は 1 要件 1 振る舞いにし、Issue の受け入れ条件ごとに最低 1 つのシナリオを付ける。
- Issue に書かれていない数値や方針を作らない。足りない点は design.md の Open Questions に書くか、利用者に聞く。
- `openspec validate <name> --strict` が通るまで直す。

### 3. AEL に落とす

`ael doc onboarding`（既存コード）または `ael doc authoring` を先に読む。種類やフィールドは推測せず `ael doc <Kind>` で確かめる。

OpenSpec の要素を、次の対応で AEL のエンティティにする。

| OpenSpec | AEL | 機械的に検証されること |
|---|---|---|
| Capability（spec のディレクトリ） | `ael.Component` + `impl.Bind.owns` | ファイルがどの component にも属さないと `bind/unowned-file` で失敗する |
| 「〜に依存しない」「UI から直接呼ばない」 | `forbids` + `reason` | 禁止した import が入ると `arch/forbidden-dep` で失敗する |
| 外部に見える振る舞いの要件 | `ael.Requirement` + `satisfies` | 紐づけたシンボルやテストの存在と変更（lock で検知） |
| 常に成り立つべき条件（例: 出力が有限値） | `ael.Invariant` + `preserves` + `verified_by` | 紐づけたテストの存在と変更 |
| 呼び出し契約（prepare/process など） | `ael.Operation` + `pre`/`post`/`errors` + `impl.Bind.code` | 紐づけたシンボルの存在とシグネチャの変更 |
| 数値基準（レイテンシ、RTF など） | `ael.Measure` + `ael.Constraint.bounds` | 基準そのものは記録のみ。測定は benchmark を `verified_by` に紐づける |
| design.md の決定と却下案 | `ael.Decision` + `rejected_alternatives` | 自己整合（`check:`）のみ |
| まだ確かめていない前提 | `ael.Assumption` | なし（レビューで確認） |

守ること:

- AEL に入れるのは、将来の PR が壊しうる約束だけにする。シナリオを 1 対 1 で写さない。
- `forbids` には Issue や ADR にある意図を `reason` で必ず書く。観測した import の向きだけを根拠にしない。
- まだコードがない場合（spec-first）は component と `forbids` と要件を先に書き、`impl.Bind.code` と `verified_by` はコードとテストができた時点で足す。テストがない保証は `Assumption` にするか、`description` にテスト未整備と書く。
- 変更途中で一時的に `forbids` を破る必要があるときは `.ael/changes/<slug>.k` に `Waiver` を書き、change 名と同じ slug にする。
- 各 AEL エンティティの `description` に、元の OpenSpec change と要件名、Issue 番号を書いて追跡できるようにする。

### 4. 検証する

```bash
openspec validate <change> --strict
```

```bash
ael reconcile
```

```bash
ael check --strict --depth
```

- `ael reconcile` の divergence（宣言していない依存）は、意図したものなら `uses` に `purpose` を付けて足し、そうでなければ利用者に確認する。
- 危険なファイルには `ael contract <file>` を実行し、所有者・守るべき条件・禁止依存・守るテストが読み取れるか確かめる。
- `ael lock` とコミットは、利用者に確認してから行う。`ael check --yes` は自分では使わない。

## 完了の条件

- `openspec validate <change> --strict` が通る
- `ael check --strict --depth` がエラー 0・警告 0（lock は利用者の了承後）
- Issue の受け入れ条件それぞれについて、OpenSpec のシナリオと、AEL で検証される項目（または未検証である理由）の対応を利用者に示した
