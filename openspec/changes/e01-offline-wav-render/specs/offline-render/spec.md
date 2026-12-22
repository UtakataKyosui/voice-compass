## ADDED Requirements

### Requirement: render コマンド
システムは `vc-render render --input <path> --output <path>` で、モノラル WAV を指定方向にバイノーラル化した WAV を書かなければならない（SHALL）。方向の既定は方位角 0°、仰角 0°、距離 1m とする。

#### Scenario: README の例
- **WHEN** `generate_fixtures` で入力を作り、`--features steam-audio` のビルドで `cargo run -p voice-compass-cli --bin vc-render -- render --input fixtures/audio/impulse_f32.wav --output out/right.wav --azimuth 90 --elevation 0 --distance 1 --gain-db -6 --tail preserve` を実行する
- **THEN** 終了コード 0 で `out/right.wav` が書かれる

#### Scenario: 方向による左右差
- **WHEN** 同じ入力を方位角 90° と -90° で変換する
- **THEN** 2 つの出力で左右チャネルのエネルギー比が逆転し、すべてのサンプルは有限値である

### Requirement: HRTF エンジンがないビルド
HRTF エンジン（feature `steam-audio`）を含まないビルドは、利用者が `--allow-test-engine` を明示しない限り、出力を書かずに終了コード 4 で失敗しなければならない（SHALL）。明示した場合は HRTF でない試験用の代替で変換し、stderr に HRTF でないことを警告し、`engine` を `test-pan-not-hrtf` として報告しなければならない（SHALL）。HRTF を含むビルドは指定に関係なく HRTF を使う。

#### Scenario: 指定なし
- **WHEN** HRTF のないビルドで `--allow-test-engine` を付けずに変換する
- **THEN** 終了コード 4 を返し、出力ファイルを作らず、有効化の方法を stderr に書く

#### Scenario: 明示の指定
- **WHEN** HRTF のないビルドで `--allow-test-engine` を付けて変換する
- **THEN** 変換し、stderr に警告を書き、`engine` は `test-pan-not-hrtf` である

### Requirement: 距離の扱い
v0.1 は `--distance` を 0 より大きい有限値として検査して processor に渡さなければならない（SHALL）。距離による減衰は加えてはならない（SHALL NOT）。減衰は E-02（#9）で扱う。

#### Scenario: 不正な距離
- **WHEN** `--distance 0` を指定する
- **THEN** 終了コード 2 を返す

### Requirement: 固定ブロック処理
システムは入力を 1024 frames ずつ処理しなければならない（SHALL）。最後のブロックの padding は出力時間に数えず、padding 区間に現れる tail は残さなければならない（SHALL）。

#### Scenario: 端数のフレーム数
- **WHEN** 1、1023、1024、1025 frames の入力を変換する
- **THEN** 入力のどのフレームも欠落せず、出力長はそれぞれ tail モードの長さ契約に一致する

#### Scenario: 遅延の補償
- **WHEN** 純粋遅延 L が 0 より大きい processor で変換する
- **THEN** 出力の先頭 L frames を除き、入力と出力の時間軸が揃う

#### Scenario: flush が必要な長さを出さない
- **WHEN** processor の `flush` が必要な長さに達する前に完了する、1 frame も出さない、または 2 秒を超える
- **THEN** 繰り返し続けず、DSP の失敗にする

### Requirement: tail モード
システムは `--tail preserve|trim` を受け付け、既定を preserve にしなければならない（SHALL）。preserve は入力長に HRTF の tail を足した長さ、trim は入力長と同じ長さを出力する。`tail_frames` は出力で入力長の後ろに足した長さで、trim では 0 とする。長さの定義は #17（`docs/AUDIO_PIPELINE.md`）の契約に従う。

#### Scenario: preserve
- **WHEN** 10 秒の入力を `--tail preserve` で変換する
- **THEN** `output_frames` は `input_frames + tail_frames` に等しい

#### Scenario: trim
- **WHEN** 10 秒の入力を `--tail trim` で変換する
- **THEN** `output_frames` は `input_frames` に等しく、`tail_frames` は 0 である

### Requirement: 出力ゲイン
システムは `--gain-db` を受け付け、既定を -6dB、許可範囲を -60〜0dB にしなければならない（SHALL）。

#### Scenario: 範囲外のゲイン
- **WHEN** `--gain-db 3` を指定する
- **THEN** 終了コード 2 を返す

### Requirement: サンプルピーク制限
システムは最終段で各サンプルを ±0.891251（-1dBFS sample peak）に制限し、制限したサンプル数を報告しなければならない（SHALL）。これは true-peak を保証しない。制限は `audio-core` の 1 つの実装に置き、CLI とライブ経路（#10）で共有しなければならない（SHALL）。この実装は確保、ロック、IO をしてはならない（MUST NOT）。非有限値は 0 に置き換えて、制限した数に含める。

#### Scenario: 境界値
- **WHEN** 絶対値が 0.891251 ちょうどのサンプルと、それを超えるサンプルを制限する
- **THEN** ちょうどの値は変わらず数えない。超える値は符号を保って 0.891251 になり、数える

#### Scenario: 非有限値
- **WHEN** NaN や Inf を含むサンプル列を制限する
- **THEN** その値は 0 になり、数える

#### Scenario: 大音量の入力
- **WHEN** 0dBFS に近い正弦波を `--gain-db 0` で変換する
- **THEN** 出力の全サンプルの絶対値は 0.891251 以下で、`limited_samples` は制限した数と一致する。数は左右のサンプルを別々に数え、`peak` はゲインと制限の後の絶対値の最大とする

### Requirement: 終了コード
システムは成功で 0、引数と入力仕様の誤りで 2、IO の失敗で 3、DSP の失敗で 4 を返さなければならない（SHALL）。エラーは stderr に書く。

#### Scenario: 存在しない入力
- **WHEN** 存在しないパスを `--input` に指定する
- **THEN** 終了コード 3 を返し、stderr に理由を書く

### Requirement: 実行レポート
システムは成功時に stdout へ `input_frames`、`output_frames`、`tail_frames`、`peak`、`limited_samples`、`engine`、`version` を含む JSON を 1 つ書かなければならない（SHALL）。

#### Scenario: JSON の検査
- **WHEN** 変換に成功する
- **THEN** stdout は JSON として解釈でき、7 つのキーをすべて含む

### Requirement: DSP コアの分離
レンダリングに使う DSP（`audio-core`、`spatial-dsp`）は、ファイル IO（`audio-io`）、CLI、Tauri に依存してはならない（MUST NOT）。

#### Scenario: 依存の検査
- **WHEN** `cargo tree -p spatial-dsp` を実行する
- **THEN** `hound`、`audio-io`、`tauri` が現れない

### Requirement: 再現性
システムは同じ入力、同じ引数、同じ環境で同じ出力を生成しなければならない（SHALL）。HRTF エンジンやプラットフォームの違いによる bit 単位の一致は求めない。

#### Scenario: 同じ環境で 2 回変換
- **WHEN** 同じ入力と引数で 2 回変換する
- **THEN** 2 つの出力の SHA-256 が一致する

### Requirement: 音声 buffer の型
システムは `audio-core` に、sample rate、チャンネル数、並び方（planar と interleaved）を型で区別し、sample を所有する buffer を持たなければならない（SHALL）。長さが frames×channels にならない列と sample rate 0 は、生成時に拒否しなければならない（SHALL）。frame 数 0 は許す。`audio-core` は hound と Tauri に依存してはならない（MUST NOT）。

#### Scenario: 境界長の往復
- **WHEN** 0、1、1023、1024、1025 frames の stereo buffer を interleaved に変換して planar に戻す
- **THEN** 元と同じ内容になり、interleaved は frame ごとに L、R の順に並ぶ

#### Scenario: チャネル数の不一致
- **WHEN** 2 で割り切れない長さの sample 列から stereo buffer を作る
- **THEN** panic せず、長さの不一致を示すエラーを返す
