## ADDED Requirements

### Requirement: DSP の数値テスト
DSP の各段（audio buffer、位置、補間、無音、不正値）に固定 fixture の数値テストがなければならず（SHALL）、既存の CI の `cargo test` で実行されなければならない（SHALL）。

#### Scenario: 不正値
- **WHEN** NaN を含む位置を与える
- **THEN** テストは拒否されることを確かめ、CI で通る

#### Scenario: 無音
- **WHEN** 無音を入力する
- **THEN** 出力の全サンプルの絶対値は 1e-7 以下
