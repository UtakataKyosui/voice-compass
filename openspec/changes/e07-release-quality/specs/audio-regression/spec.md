## ADDED Requirements

### Requirement: baseline との比較
システムは `tests/fixtures/regression/` の固定入力を処理し、同じ engine/data の baseline WAV と frame 長、finite、無音 ≤ 1e-7、peak ≤ 0.891251、左右 ch の向き、差分波形で比較しなければならない（SHALL）。出力 hash の一致だけで合否を決めてはならない（MUST NOT）。

#### Scenario: ch の逆転
- **WHEN** 左右が入れ替わった出力になる
- **THEN** 回帰テストが失敗する

### Requirement: baseline の更新
baseline は SDK 変更時に差分波形と聴感のレビューを経て PR で更新しなければならない（SHALL）。

#### Scenario: SDK の更新
- **WHEN** SDK を更新して出力が変わる
- **THEN** 差分の記録とレビューを含む PR で baseline を更新する
