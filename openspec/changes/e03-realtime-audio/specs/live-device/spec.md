## ADDED Requirements

### Requirement: デバイスの列挙
システムは cpal の host ごとに入力デバイスと出力デバイスを列挙し、各デバイスの対応 sample 型、サンプルレート、チャネル数、既定デバイスかどうかを返さなければならない（SHALL）。

#### Scenario: 一覧の取得
- **WHEN** 有線マイクとヘッドホンが接続された環境で列挙する
- **THEN** 入力と出力の一覧に両方のデバイスが含まれ、それぞれの対応形式・レート・ch が分かる

#### Scenario: 既定デバイスの変化
- **WHEN** OS の既定出力デバイスが変わった後に再度列挙する
- **THEN** 新しい既定デバイスに既定の印が付く

#### Scenario: 対応形式の問い合わせに失敗するデバイス
- **WHEN** 1 台のデバイスが対応形式の問い合わせに失敗する（権限拒否など）
- **THEN** 一覧はそのデバイスを失敗の理由付きで含み、他のデバイスの列挙を続ける

### Requirement: 48kHz 非対応機器の拒否
システムは入力または出力が 48kHz に対応しないデバイスを、stream の開始前に理由付きで拒否しなければならない（SHALL）。48kHz 以外へのレート変換をしてはならない（MUST NOT）。

#### Scenario: 44.1kHz 専用の出力
- **WHEN** 44.1kHz だけに対応する出力デバイスで開始する
- **THEN** stream を開かずに対応外レートのエラーを返す

### Requirement: 入力チャネルの選択
システムは入力デバイスのチャネルから 1 つを選んで使わなければならない（SHALL）。既定は ch1 とし、複数チャネルを平均化してはならない（MUST NOT）。

#### Scenario: 2ch マイクの既定
- **WHEN** 2ch の入力デバイスでチャネルを指定せずに開始する
- **THEN** ch1 のサンプルだけが DSP に渡る

#### Scenario: 存在しないチャネル
- **WHEN** 1ch のデバイスで ch2 を指定する
- **THEN** 開始前に理由付きのエラーを返す

### Requirement: 入力レベルの観測と空の入力
システムは選んだチャネルの入力レベル（sample peak、実効値、受け取った frames）を callback の外から観測できるようにしなければならない（SHALL）。空の callback や、チャネル数に満たないバッファで失敗してはならない（MUST NOT）。

#### Scenario: 空の入力
- **WHEN** 長さ 0 のバッファが届く
- **THEN** 処理は続き、受け取った frames は増えない

### Requirement: stream の異常の通知
システムは実行中の stream の異常（切断、構成の変更、権限拒否、xrun など）を、種類を区別して呼び出し側に伝えなければならない（SHALL）。

#### Scenario: 切断の通知
- **WHEN** 実行中の stream の backend が切断を報告する
- **THEN** 呼び出し側は切断の種類を読み取れる

### Requirement: sample 型の変換
システムは f32、i16、u16 のデバイス sample を `[-1, 1]` の f32 に変換しなければならない（SHALL）。それ以外の sample 型のデバイスは開始前に拒否しなければならない（SHALL）。出力は 2ch でなければならない（SHALL）。

#### Scenario: i16 の入力
- **WHEN** i16 の入力デバイスで i16 の最大値を受け取る
- **THEN** DSP に渡る値は 1 以下の有限値になる

#### Scenario: 範囲外や非有限の f32 入力
- **WHEN** f32 の入力デバイスが 1 を超える値や NaN を返す
- **THEN** 超過は `[-1, 1]` に丸め、NaN は 0 にして DSP に渡す

#### Scenario: 対応外の型
- **WHEN** i32 だけに対応する入力デバイスで開始する
- **THEN** stream を開かずに対応外形式のエラーを返す

#### Scenario: 2ch にできない出力
- **WHEN** 48kHz の構成が 1ch と 8ch だけの出力デバイスで開始する
- **THEN** stream を開かずに対応外チャネル数のエラーを返す

### Requirement: 出力 stream の制御と試験信号
システムは 2ch の出力 stream の開始と停止を呼び出し側から制御できるようにし、無音と試験信号を再生できるようにしなければならない（SHALL）。開いただけの stream は再生してはならない（MUST NOT）。試験信号の sample peak は ±0.891251 を超えてはならない（MUST NOT）。

#### Scenario: 開始と停止
- **WHEN** 出力 stream を開いて開始し、その後に停止する
- **THEN** 開始の前と停止の後は出力の callback が呼ばれず、開始している間だけ信号が出る

#### Scenario: 試験信号
- **WHEN** 正弦波の試験信号を複数の callback にわたって再生する
- **THEN** 左右に同じ値が出て、callback の境界で位相が途切れない

#### Scenario: 出力 stream の異常
- **WHEN** 再生中の stream の backend が異常を報告する
- **THEN** 呼び出し側は異常の種類を読み取れる
