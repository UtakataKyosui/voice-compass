## ADDED Requirements

### Requirement: baseline との比較
システムは `tests/fixtures/regression/` の固定入力を処理し、同じ engine/data の baseline WAV と frame 長、finite、無音 ≤ 1e-7、peak ≤ 0.891251、左右 ch の向き、差分波形で比較しなければならない（SHALL）。出力 hash の一致だけで合否を決めてはならない（MUST NOT）。

#### Scenario: ch の逆転
- **WHEN** 左右が入れ替わった出力になる
- **THEN** 回帰テストが失敗する

#### Scenario: hash は違うが許容差の内側
- **WHEN** 出力の byte 列が baseline と違い、差分波形の絶対値が 1e-6 以下
- **THEN** 回帰テストは成功する

#### Scenario: baseline のない platform
- **WHEN** その engine と platform の baseline を置いていない
- **THEN** 波形は比べず、比べていないことを出力し、有限性、peak、無音、左右の向きは検査する

#### Scenario: baseline が消えた
- **WHEN** 記録済みの platform の baseline ファイルがない
- **THEN** 回帰テストが失敗する

### Requirement: baseline の更新
baseline は SDK 変更時に差分波形と聴感のレビューを経て PR で更新しなければならない（SHALL）。

#### Scenario: SDK の更新
- **WHEN** SDK を更新して出力が変わる
- **THEN** 差分の記録とレビューを含む PR で baseline を更新する
