## ADDED Requirements

### Requirement: ブラウザの中だけでの変換
システムは mono WAV から stereo WAV への変換を利用者のブラウザの中で完結させなければならない（SHALL）。入力、出力、ファイル名、変換の設定を外部に送ってはならない（MUST NOT）。

#### Scenario: 変換中の通信
- **WHEN** ページと wasm の読み込みが終わった後に WAV を選んで変換し、保存する
- **THEN** ページと Worker から外部への通信が 1 件も発生しない

### Requirement: デスクトップ版と同じ変換
システムは変換に `crates/offline-render` の変換ループと同じ DSP chain を使わなければならない（SHALL）。同じ入力、位置、音の設定、出力ゲイン、tail の指定に対し、出力の長さはネイティブ版と一致し、全サンプルが有限値でなければならない（SHALL）。

#### Scenario: 固定位置と移動の比較
- **WHEN** `tests/fixtures/regression/` の入力を、正面、左右、仰角つき、移動の条件で wasm 版とネイティブ版で変換する
- **THEN** 出力の長さが一致し、NaN と無限大がなく、差分波形の絶対値の最大が記録される

### Requirement: HRTF の代替の禁止
システムは HRTF エンジンを使えないとき、代替の処理で変換してはならない（MUST NOT）。`hrtf_unavailable` で失敗しなければならない（SHALL）。

#### Scenario: HRTF のない wasm
- **WHEN** Steam Audio を含まない wasm で変換を始める
- **THEN** code が `hrtf_unavailable` の失敗になり、出力は作られない

### Requirement: 画面を止めない変換
システムは変換を Web Worker で動かし、進捗を画面に伝えなければならない（SHALL）。同時に走る変換は 1 件でなければならない（SHALL）。進捗の通知は最大 10Hz で、完了と失敗は即時に伝えなければならない（SHALL）。

#### Scenario: 変換中の操作
- **WHEN** 長い WAV を変換している
- **THEN** 画面を操作でき、進捗が進み、取消を押せる

#### Scenario: 変換中の開始
- **WHEN** 変換の実行中に別の変換を始めようとする
- **THEN** code が `render_busy` の失敗になり、実行中の変換は続く

### Requirement: 取消
システムは変換を途中で取り消せなければならない（SHALL）。取り消した変換の出力を、試聴も保存もできる状態にしてはならない（MUST NOT）。取消の後に、ページを読み込み直さず次の変換を始められなければならない（SHALL）。

#### Scenario: 取消の後の変換
- **WHEN** 変換を取り消し、同じ画面で別の変換を始める
- **THEN** 状態は Cancelled になり、途中の出力は残らず、次の変換は完了する

### Requirement: 入力の検証と失敗
システムは入力の WAV、位置、軌跡をデスクトップ版と同じ規則で検証しなければならない（SHALL）。失敗は code と理由で伝え、途中までの出力を完成した WAV として渡してはならない（MUST NOT）。

#### Scenario: 対応しない WAV
- **WHEN** 48kHz の mono ではない WAV を選んで変換する
- **THEN** 理由を含む失敗になり、出力は作られない

#### Scenario: メモリの不足
- **WHEN** 変換の途中で必要なメモリを確保できない
- **THEN** 状態は Failed になり、途中の出力は渡されず、次の変換を始められる

### Requirement: 長い入力
システムは入力と出力の全体を wasm のメモリに載せてはならない（MUST NOT）。一定の大きさに区切って読み、書き出さなければならない（SHALL）。

#### Scenario: 長さと wasm のメモリ
- **WHEN** 長さの違う 2 つの WAV を変換する
- **THEN** wasm のメモリの最大量は、入力の長さに比例して増えない
