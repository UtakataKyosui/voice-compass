## ADDED Requirements

### Requirement: 録音の収録点と形式
システムは master/limiter の後、monitor mute の前の信号を 48kHz stereo float32、L/R interleaved で録音しなければならない（SHALL）。録音開始時点を 0 frame とし、開始前の音を含めてはならない（MUST NOT）。

#### Scenario: monitor mute 中の録音
- **WHEN** monitor を mute したまま録音する
- **THEN** WAV には処理後の音が入る

#### Scenario: 1 秒録音
- **WHEN** 録音を開始して 1 秒後に停止する
- **THEN** 2ch float32 の WAV が開け、frame 数は 48,000 ± 1 callback 分で、欠落がない

### Requirement: 録音 queue と writer
システムは DSP worker から容量 96,000 stereo frames の bounded SPSC で writer thread へ渡さなければならない（SHALL）。DSP worker は録音のために allocation、lock、IO をしてはならない（MUST NOT）。

#### Scenario: queue overrun
- **WHEN** writer が止まり queue が満杯になる
- **THEN** 録音は失敗として止まり、ライブ処理は続き、UI に overrun が通知される

#### Scenario: 入りきらない block
- **WHEN** queue の空きより大きい block を積む
- **THEN** その block は 1 frame も積まず、以後の block も積まず、保存した内容は途切れのない先頭部分になる

### Requirement: finalize と途中ファイル
システムは書込中のファイルを `.part.wav` とし、停止時に受領済み queue を drain して header を確定してから rename しなければならない（SHALL）。異常で止まった場合、header を確定できたものは `.partial.wav` として残し、保存済み frames と原因を通知しなければならない（SHALL）。

#### Scenario: start/stop の繰り返し
- **WHEN** 録音の開始と停止を 20 回繰り返す
- **THEN** 20 本の WAV がすべて読め、`.part.wav` は残らない

#### Scenario: header を確定できない
- **WHEN** 停止時に header の書き込みか同期が失敗する
- **THEN** `.part.wav` を消さずに残し、確定できていないと通知し、保存済み frames に数えない

#### Scenario: この録音が使う名前が既にある
- **WHEN** 出力先、`.part.wav`、`.partial.wav`、連番の名前のどれかがある状態で開始する
- **THEN** `output_exists` で始まらず、どのファイルも変わらない

#### Scenario: 録音中に出力先ができる
- **WHEN** 録音中に出力先の名前のファイルが作られてから停止する
- **THEN** そのファイルは変わらず、録音は `.partial.wav` に残る

### Requirement: 60 分分割
システムは 60 分（172,800,000 frames）ごとに次のファイルへ切り替えなければならない（SHALL）。1 本目は指定名、2 本目以降は `<name>_002.wav` のように 3 桁の連番を付けなければならない（SHALL）。

#### Scenario: 60 分を跨ぐ録音
- **WHEN** 61 分録音する
- **THEN** 2 ファイルが作られ、つなげた frame 数に欠落がない

### Requirement: ライブ経路の異常で止める
システムはライブ経路の異常で録音を止めるとき、受領済み queue を drain して header を確定し、`.partial.wav` として残して、中断を原因として通知しなければならない（SHALL）。止める指示は writer の IO を待ってはならない（MUST NOT）。

#### Scenario: 中断
- **WHEN** 録音中にライブ経路の異常で止める
- **THEN** 積まれた frame は `.partial.wav` に残り、原因は中断になる

#### Scenario: writer が止まっている間の中断
- **WHEN** writer が書き込みで止まっている間にライブ経路が Faulted になる
- **THEN** ライブ経路は待たずに Faulted になり、録音は writer が戻った後に確定する

### Requirement: 録音の操作と結果の通知
システムは Live の画面から録音の開始と停止を操作でき、録音ごとの結果（残ったファイル、frames、状態、失敗の原因）を 1 回だけ画面へ通知しなければならない（SHALL）。停止の指示は writer の IO を待ってはならない（MUST NOT）。feature `live` のないビルドは、録音の command と event を持ってはならない（MUST NOT）。

#### Scenario: 開始と停止
- **WHEN** Running で録音を開始し、停止する
- **THEN** 開始の通知の後に、ファイルと frames が一致する結果が 1 回だけ届く

#### Scenario: Live の停止と再開始
- **WHEN** 録音中に Live を停止し、writer が終わる前に Live を始め直す
- **THEN** 前の録音の結果が 1 回だけ届き、届くまで次の録音は `recording_busy` になる

#### Scenario: アプリの終了
- **WHEN** 録音中にアプリを終了する
- **THEN** 録音は確定してから終了し、通知は送らない
