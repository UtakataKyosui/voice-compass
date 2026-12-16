## ADDED Requirements

### Requirement: render コマンド
システムは `vc-render render --input <path> --output <path>` で、モノラル WAV を指定方向にバイノーラル化した WAV を書かなければならない（SHALL）。方向の既定は方位角 0°、仰角 0°、距離 1m とする。

#### Scenario: README の例
- **WHEN** `cargo run -p voice-compass-cli --bin vc-render -- render --input fixtures/audio/impulse.wav --output out/right.wav --azimuth 90 --elevation 0 --distance 1 --gain-db -6 --tail preserve` を実行する
- **THEN** 終了コード 0 で `out/right.wav` が書かれる

#### Scenario: 方向による左右差
- **WHEN** 同じ入力を方位角 90° と -90° で変換する
- **THEN** 2 つの出力で左右チャネルのエネルギー比が逆転し、すべてのサンプルは有限値である

### Requirement: 固定ブロック処理
システムは入力を 1024 frames ずつ処理しなければならない（SHALL）。最後のブロックの padding は出力時間に数えず、padding 区間に現れる tail は残さなければならない（SHALL）。

#### Scenario: 端数のフレーム数
- **WHEN** 1、1023、1024、1025 frames の入力を変換する
- **THEN** 入力のどのフレームも欠落せず、出力長はそれぞれ tail モードの長さ契約に一致する

### Requirement: tail モード
システムは `--tail preserve|trim` を受け付け、既定を preserve にしなければならない（SHALL）。preserve は入力長に HRTF の tail を足した長さ、trim は入力長と同じ長さを出力する。長さの定義は #17（`docs/AUDIO_PIPELINE.md`）の契約に従う。

#### Scenario: preserve
- **WHEN** 10 秒の入力を `--tail preserve` で変換する
- **THEN** `output_frames` は `input_frames + tail_frames` に等しい

#### Scenario: trim
- **WHEN** 10 秒の入力を `--tail trim` で変換する
- **THEN** `output_frames` は `input_frames` に等しい

### Requirement: 出力ゲイン
システムは `--gain-db` を受け付け、既定を -6dB、許可範囲を -60〜0dB にしなければならない（SHALL）。

#### Scenario: 範囲外のゲイン
- **WHEN** `--gain-db 3` を指定する
- **THEN** 終了コード 2 を返す

### Requirement: サンプルピーク制限
システムは最終段で各サンプルを ±0.891251（-1dBFS sample peak）に制限し、制限したサンプル数を報告しなければならない（SHALL）。これは true-peak を保証しない。

#### Scenario: 大音量の入力
- **WHEN** 0dBFS に近い正弦波を `--gain-db 0` で変換する
- **THEN** 出力の全サンプルの絶対値は 0.891251 以下で、`limited_samples` は制限した数と一致する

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
