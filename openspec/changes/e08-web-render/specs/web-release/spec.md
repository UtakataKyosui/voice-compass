## ADDED Requirements

### Requirement: 配布条件を確認するまで公開しない
システムは内蔵 HRTF を Web で配布できる条件が確認され、記録されるまで、wasm を公開の場所に置いてはならない（MUST NOT）。CI は wasm と変換後の WAV を artifact として保存してはならない（MUST NOT）。

#### Scenario: CI のビルド
- **WHEN** CI で wasm をビルドして比較する
- **THEN** 比較の数値だけがログに残り、wasm と WAV は artifact に残らない

### Requirement: 対応ブラウザの証拠
システムは動作の確認の記録があるブラウザだけを「対応」と表示しなければならない（SHALL）。確認していないブラウザを対応済みにしてはならない（MUST NOT）。

#### Scenario: 記録のないブラウザ
- **WHEN** Safari での変換、試聴、保存の記録がない
- **THEN** 対応表の Safari は「未確認」になる

### Requirement: 配信元での通信の制限
システムは配信元が返す全部のファイルに、通信先を配信元だけにする Content Security Policy を HTTP ヘッダで付けなければならない（SHALL）。内容は HTML の指定と一致しなければならない（SHALL）。

#### Scenario: Worker からの通信
- **WHEN** 変換に使う Worker から配信元のほかへ通信を試みる
- **THEN** ブラウザが通信を止める

### Requirement: 著作権表示
システムは公開する Web 版に、wasm に含まれるライブラリとデータの著作権表示を同梱し、画面から読めるようにしなければならない（SHALL）。

#### Scenario: 追加のライブラリ
- **WHEN** 公開用のビルドの著作権表示を開く
- **THEN** Steam Audio、内蔵 HRTF、Google Spherical Harmonics Library、FlatBuffers、PFFFT、libmysofa、zlib、Emscripten と標準ライブラリ、Rust の crate と標準ライブラリ、画面のライブラリの表示がある

#### Scenario: 変換中に開く
- **WHEN** 変換中に著作権表示を開く
- **THEN** 別のタブに開き、変換は続く
