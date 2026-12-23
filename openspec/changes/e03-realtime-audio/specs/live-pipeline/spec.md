## ADDED Requirements

### Requirement: callback と DSP の分離
システムは入力 callback → bounded SPSC → 専用 DSP worker → bounded SPSC → 出力 callback の経路で処理しなければならない（SHALL）。HRTF とリサンプリングは DSP worker で行い、callback の中で行ってはならない（MUST NOT）。

#### Scenario: マイクからヘッドホン
- **WHEN** Running でマイクに音声を入れる
- **THEN** DSP worker が HRTF を掛けた 2ch の音がヘッドホンへ連続して出る

#### Scenario: callback は DSP を呼ばない
- **WHEN** 入力 callback だけが続き、DSP worker がまだ動いていない
- **THEN** 入力は ring に溜まるだけで、HRTF もリサンプリングも行われない

#### Scenario: リサンプリング後の超過
- **WHEN** full scale の入力をリサンプリングして 1 を超える値が出る
- **THEN** DSP に渡す前に `[-1, 1]` に丸め、DSP は失敗しない

#### Scenario: processor の準備の失敗
- **WHEN** DSP worker の processor の準備が失敗する
- **THEN** 入力も出力も始めずに、失敗の原因を返す

### Requirement: ring の容量と起動前の蓄積
システムは両 ring の容量を初期値 4096 frames とし、出力 stream の起動前に出力側へ 512 frames を蓄積しなければならない（SHALL）。容量と実際の queue 深さを別の値として扱わなければならない（SHALL）。

#### Scenario: 起動
- **WHEN** 開始を要求する
- **THEN** 出力 ring に 512 frames が溜まってから出力の再生を始め、観測値の queue 深さは容量とは別に報告される

### Requirement: callback サイズの組み直し
システムはデバイスの callback サイズを固定値と仮定せず、DSP block（既定 256 frames、比較用に 128/512）に組み直さなければならない（SHALL）。

#### Scenario: 不揃いな callback
- **WHEN** 入力 callback が 100、300、37 frames の順に届く
- **THEN** DSP worker は 256 frames の block だけを処理し、余りは次の block に持ち越す

#### Scenario: 比較用の block 長
- **WHEN** block 長を 128 か 512 frames にして同じ不揃いな入力を与える
- **THEN** DSP worker は指定した長さの block だけを処理する

### Requirement: クロック差の吸収
システムは出力クロックを基準に、DSP worker 内の非同期リサンプラーで入力クロックとの差を ±1000ppm の範囲で吸収しなければならない（SHALL）。補正比は急変させてはならない（MUST NOT）。

#### Scenario: 合成クロック差の長時間試験
- **WHEN** 入力に ±200ppm の合成クロック差を与えて 60 分の仮想時間を処理する
- **THEN** queue 深さは一方向に発散せず、補正比は ±1000ppm 以内に留まる

#### Scenario: 補正比の変化の上限
- **WHEN** queue 深さが目標から大きく外れる
- **THEN** 補正比の変化は 1 秒あたり 100ppm 以内に留まる

#### Scenario: 吸収できない差
- **WHEN** 入力と出力のクロック差が 1000ppm を超える
- **THEN** 補正比は ±1000ppm で止まり、あふれか不足が overflow か underflow として数えられる

### Requirement: overflow と underflow
システムは ring が満杯のとき新規サンプルを破棄して overflow を数え、空のとき不足分をゼロで埋めて underflow を数えなければならない（SHALL）。どちらでもクラッシュしてはならない（MUST NOT）。

#### Scenario: overflow の注入
- **WHEN** DSP worker を止めて入力 ring を満杯にする
- **THEN** 入力 callback は新規サンプルを捨て、overflow のカウンタが増え、プロセスは落ちない

#### Scenario: underflow の注入
- **WHEN** 出力 ring を空にする
- **THEN** 出力 callback は不足分をゼロで出し、underflow のカウンタが増える

#### Scenario: カウンタの単位
- **WHEN** 1 回の callback で複数の frame が捨てられるか不足する
- **THEN** 回数は 1 増え、frames は捨てた数か不足した数だけ増える
