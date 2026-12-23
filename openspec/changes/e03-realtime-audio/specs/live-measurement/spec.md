## ADDED Requirements

### Requirement: E2E 遅延の測定
システムは loopback で E2E 遅延を 100 回以上測り、p50、p95、max と、機器、OS、サンプルレート、block 長、実 queue 深さ、補正比を記録しなければならない（SHALL）。DSP 単体の計測（#22）とは別のレポートにしなければならない（SHALL）。

#### Scenario: 測定レポート
- **WHEN** 有線機器で block 256 frames の測定を行う
- **THEN** レポートに 100 回以上の測定の p50/p95/max と記録項目がすべて含まれる

#### Scenario: block 長の比較
- **WHEN** block を 128、256、512 frames に変えて測定する
- **THEN** block 長ごとの p50/p95/max が並べて記録される

#### Scenario: 測定の道具の確認
- **WHEN** 出力を遅らせて入力へ戻す経路で測定の道具を動かす
- **THEN** 遅らせた長さの分だけ測定値が長くなる

#### Scenario: 回数の不足
- **WHEN** 測定が 100 回に満たない
- **THEN** 30ms の達成・未達を判定しない

### Requirement: 30ms 目標の扱い
システムは有線機器での E2E p95 30ms を目標として評価しなければならない（SHALL）。未達のときは計測値と原因を記録し、ADR で目標を変えるか改善するまで Gate C を保留しなければならない（SHALL）。Bluetooth 機器の結果を合否に使ってはならない（MUST NOT）。

#### Scenario: 未達
- **WHEN** p95 が 30ms を超える
- **THEN** 計測値と原因を記録し、Gate C を完了にしない

### Requirement: 長時間の実機試験
システムは同一環境の 60 分実機試験で、クラッシュ 0 回、warm-up 後のドロップアウト 0 回を記録しなければならない（SHALL）。未達のとき #10 を完了にしてはならない（MUST NOT）。

#### Scenario: 60 分試験
- **WHEN** 有線マイクとヘッドホンで 60 分連続して動かす
- **THEN** クラッシュ数と warm-up 後の overflow/underflow 数が記録され、どちらも 0 である

### Requirement: RT 安全性の監査
システムは入力 callback、出力 callback、DSP worker の処理ループで、allocation、lock、IO、ログ、再入呼出しをしてはならない（MUST NOT）。RT 中はカウンタの更新だけを行わなければならない（SHALL）。

#### Scenario: allocation の検出
- **WHEN** allocation を検出する仕組みを有効にしてパイプラインを動かす
- **THEN** callback と DSP worker の処理ループで allocation が 0 回である

#### Scenario: 監視が効くことの確認
- **WHEN** worker の処理でわざと確保する
- **THEN** 監視がその確保を数える

#### Scenario: 監査の記録
- **WHEN** RT 安全性の監査を行う
- **THEN** 使用スレッドの一覧、最悪 block 処理時間とその環境、自動の検査で検出できないものが記録される
