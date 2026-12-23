## ADDED Requirements

### Requirement: macOS arm64 の配布物
`package.yml` は matrix に macOS arm64 を明示し、arm64 の .app/.dmg と CLI の arm64 archive を作らなければならない（SHALL）。Linux/Windows の matrix は experimental として残さなければならない（SHALL）。

#### Scenario: Package の実行
- **WHEN** Package workflow を手動で実行する
- **THEN** macOS arm64 の .dmg と CLI archive が artifact に出る

#### Scenario: arm64 でない binary
- **WHEN** 配布する binary に arm64 以外の slice がある
- **THEN** 配布物の作成が失敗する

#### Scenario: experimental の区別
- **WHEN** Linux か Windows の artifact を見る
- **THEN** 名前に experimental が付き、対応済みの配布物と区別できる

### Requirement: libphonon の同梱
macOS の配布物は `libphonon.dylib` を `.app` の `Contents/Frameworks` と CLI archive の `vc-render` の隣に入れ、署名の対象にしなければならない（SHALL）。アプリの実行ファイルと `vc-render` は HRTF を有効にして作り、`libphonon` に link しなければならない（SHALL）。`libphonon` に link する binary は `@rpath` で参照し、環境変数なしで配布物の中の dylib を読まなければならない（SHALL）。

#### Scenario: 展開した CLI archive
- **WHEN** SDK も環境変数もない状態で、展開した archive の `vc-render` を実行する
- **THEN** `steam-audio-4.8.1` で変換できる

#### Scenario: アプリでの変換
- **WHEN** 配布した `.app` でファイルを変換する
- **THEN** `hrtf_unavailable` にならず、`.app` の中の `libphonon.dylib` を使って変換できる

#### Scenario: HRTF のないアプリや CLI
- **WHEN** アプリの実行ファイルか `vc-render` が `libphonon` に link していない
- **THEN** 配布物の作成が失敗する

#### Scenario: 参照が配布物の外を指す
- **WHEN** アプリの実行ファイルか `vc-render` の `libphonon` の参照が `@rpath` でないか、必要な rpath がない
- **THEN** 配布物の作成が失敗する

#### Scenario: 台帳と違う dylib
- **WHEN** 台帳の SHA-256 と違う `libphonon.dylib` を同梱しようとする
- **THEN** 署名の前に配布物の作成が失敗する

### Requirement: 署名と notarization
v1.0 の配布物は Developer ID 署名と notarization に成功しなければならない（SHALL）。資格情報がなければ署名を省いて未署名と明示し、v1.0 gate を保留にする。秘密情報をログに出してはならない（MUST NOT）。

#### Scenario: 資格情報なし
- **WHEN** secrets がない状態で Package を実行する
- **THEN** 未署名の artifact ができ、名前か説明で未署名と分かる

#### Scenario: 一部だけの資格情報
- **WHEN** 署名に要る secret の一部だけがある状態で Package を実行する
- **THEN** 未署名に切り替えず、ない secret の名前を示して失敗する

#### Scenario: 署名か notarization の失敗
- **WHEN** 資格情報があり、署名、notarization、staple、検証のどれかが失敗する
- **THEN** 配布物の作成が失敗する

#### Scenario: CLI archive の notarization
- **WHEN** 資格情報がある状態で CLI archive を作る
- **THEN** `vc-render` と `libphonon.dylib` は署名して notarization に送り、staple はしない（単体の実行ファイルには埋め込めない）

#### Scenario: fork の pull request
- **WHEN** fork から pull request を作る
- **THEN** Package は実行されず、署名の secret は渡らない

### Requirement: 音声 capability の無効化
SDK が使えない OS では音声 capability を無効にし、無音の偽成功を返してはならない（MUST NOT）。

#### Scenario: Linux の experimental ビルド
- **WHEN** SDK のない Linux ビルドで HRTF を使おうとする
- **THEN** 使えないことを示すエラーが返る
