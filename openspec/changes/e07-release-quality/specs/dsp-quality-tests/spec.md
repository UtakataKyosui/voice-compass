## ADDED Requirements

### Requirement: DSP の数値テスト
DSP の各段（audio buffer、位置、補間、無音、不正値）に固定 fixture の数値テストがなければならず（SHALL）、既存の CI の `cargo test` で実行されなければならない（SHALL）。

#### Scenario: 不正値
- **WHEN** NaN を含む位置を与える
- **THEN** テストは拒否されることを確かめ、CI で通る

#### Scenario: 無音
- **WHEN** 無音を入力する
- **THEN** 出力の全サンプルの絶対値は 1e-7 以下

#### Scenario: 効果を有効にした chain の無音
- **WHEN** EQ と reverb を最大にした chain に無音を入力する（信号を流して reset した後を含む）
- **THEN** 出力の全サンプルの絶対値は 1e-7 以下

#### Scenario: chain への不正な音声入力
- **WHEN** chain に NaN、±Inf、絶対値が 1 を超える入力を与える
- **THEN** 段の処理に入る前に frame の位置付きで拒否し、当該 block の出力を無音にして `Faulted` にする

#### Scenario: chain への不正な位置
- **WHEN** chain に非有限の位置を与える
- **THEN** 段の処理に入る前に拒否し、chain は `Faulted` にならない
