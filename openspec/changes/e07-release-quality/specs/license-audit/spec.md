## ADDED Requirements

### Requirement: license 台帳
SDK 本体、内蔵 HRTF、追加 HRIR、音源、アイコン、ライブラリごとに URL/tag/hash/利用条件/同梱 notice を台帳に記録しなければならない（SHALL）。`THIRD_PARTY_NOTICES` は配布する実ファイルと一致しなければならない（SHALL）。

#### Scenario: 素材の追加
- **WHEN** 配布物に新しい素材を入れる
- **THEN** 台帳と notice に同じ素材が載る

#### Scenario: 台帳にない素材
- **WHEN** 台帳にない素材を `public/`、`src/`、`src-tauri/icons/`、または tauri の resource に足す
- **THEN** 検査が失敗し、足りないファイルを示す

#### Scenario: notice の書き換え
- **WHEN** `THIRD_PARTY_NOTICES` が台帳から生成した内容と違う
- **THEN** 検査が失敗する

#### Scenario: 配布物の中身
- **WHEN** 展開した deb または `.app` に、台帳にないファイルがあるか、notice が欠けている
- **THEN** 検査が失敗する

### Requirement: 依存の notice
依存の notice は `Cargo.lock` と `pnpm-lock.yaml` の依存から配布時に生成しなければならない（SHALL）。license の表示がない依存があれば生成を失敗させ、license 本文がない依存は「未確認」と書かなければならない（SHALL）。

#### Scenario: 依存の追加
- **WHEN** license の表示がある依存を足す
- **THEN** 台帳を手で直さなくても、生成した依存の notice にその依存が載る

### Requirement: 未確認の扱い
条件を確かめられない素材は「未確認」と内容を記録しなければならない（SHALL）。配布する素材に未確認があるとき、リリース判定の検査は失敗しなければならない（SHALL）。

#### Scenario: 未確認の素材がある
- **WHEN** 配布する素材に未確認の項目があり、リリース判定の検査を実行する
- **THEN** 検査が失敗し、その素材を示す
