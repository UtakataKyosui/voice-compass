## ADDED Requirements

### Requirement: 状態機械
システムは Stopped→Starting→Running→Stopping→Stopped の状態を持ち、異常時は Faulted に遷移しなければならない（SHALL）。現在の状態と、Faulted の原因を観測できなければならない（SHALL）。

#### Scenario: Faulted からの復帰
- **WHEN** Faulted で停止か開始を要求する
- **THEN** 状態は Faulted のまま変わらず、原因を確認する明示的な reset でだけ Stopped に戻る

#### Scenario: 開始の失敗
- **WHEN** stream を開けないか、worker の準備に失敗するか、出力を始める前に DSP かリサンプラーが失敗する
- **THEN** Running にならず Stopped に戻り、原因を観測できる

#### Scenario: 停止と開始の繰り返し
- **WHEN** 開始と停止を 20 回繰り返す
- **THEN** 毎回 Stopped→Starting→Running→Stopping→Stopped と遷移し、クラッシュしない

### Requirement: 連続異常での Faulted
システムは 1 秒内に連続 10 callback で不足または超過が起きたとき、または 100ms 進捗がないとき、出力をミュートして Faulted に遷移しなければならない（SHALL）。

#### Scenario: 連続 underflow
- **WHEN** 1 秒内に 10 callback 連続で underflow を注入する
- **THEN** 出力はミュートされ、状態は Faulted になり、原因に underflow が記録される

#### Scenario: 無進捗
- **WHEN** DSP worker を 100ms 止める
- **THEN** 出力はミュートされ、状態は Faulted になる

#### Scenario: 途切れた不足
- **WHEN** 9 callback 続けて不足した後、1 回足りる
- **THEN** 数え直し、Faulted にしない

### Requirement: デバイス異常での安全停止
システムは権限拒否、デバイス切断、サンプルレート変更を検知したら出力をミュートして停止しなければならない（SHALL）。デバイスが再接続されても自動で再生を再開してはならない（MUST NOT）。

#### Scenario: 切断と再接続
- **WHEN** Running 中にヘッドホンを抜き、再び挿す
- **THEN** 切断時にミュートして停止し原因を報告する。再接続後も利用者が開始するまで再生しない

#### Scenario: サンプルレートや経路の変更
- **WHEN** 実行中の stream の backend が構成の変更か経路の切り替えを報告する
- **THEN** ミュートして停止し、どちらの stream の何の異常かを観測できる

#### Scenario: 停止の要らない異常
- **WHEN** backend が xrun、リアルタイム優先度の拒否、分類できない異常を報告する
- **THEN** 停止せず、xrun は ring のカウンタ、停止は無進捗の監視で扱う

#### Scenario: マイクの権限拒否
- **WHEN** OS がマイクの権限を拒否した状態で開始する
- **THEN** 権限拒否の原因を報告し、Running にならない

### Requirement: 開始時ミュートと Unmute の ramp
システムは Running に入った直後の出力をミュートにしなければならない（SHALL）。明示的な Unmute のあと、ゲインを -12dB から 20ms で目標値へ上げなければならない（SHALL）。

#### Scenario: 開始直後
- **WHEN** 開始して Running になる
- **THEN** Unmute するまで出力は無音

#### Scenario: Unmute
- **WHEN** Unmute する
- **THEN** 出力ゲインは目標値の -12dB から 960 frames かけて目標値に達し、急な段差を作らない

### Requirement: 出力 sample peak 制限
システムは出力の最終段で、#8 と同じ ±0.891251 の sample peak 制限を掛けなければならない（SHALL）。

#### Scenario: 過大入力
- **WHEN** 高レベルの入力で DSP 出力が 1.0 を超える
- **THEN** ヘッドホンへ出るサンプルの絶対値は 0.891251 以下になる
