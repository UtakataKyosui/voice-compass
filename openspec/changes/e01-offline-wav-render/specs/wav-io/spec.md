## ADDED Requirements

### Requirement: 対応する入力形式
システムは RIFF/WAVE、48,000Hz、1ch で、PCM signed 16bit または IEEE float32 の WAV だけを入力として受け付けなければならない（SHALL）。PCM16 のサンプルは 32768 で割って f32 にしなければならない（SHALL）。

#### Scenario: PCM16 の入力
- **WHEN** 48kHz 1ch PCM16 の WAV を読む
- **THEN** 各サンプルは整数値を 32768 で割った f32 として渡される

#### Scenario: float32 の入力
- **WHEN** 48kHz 1ch IEEE float32 の WAV を読む
- **THEN** サンプルは値を変えずに渡される

### Requirement: 対応外形式の拒否
システムは 24bit、44.1kHz など 48kHz 以外、2ch 以上、RF64 の入力を、処理を始める前に理由付きのエラーで拒否しなければならない（SHALL）。パニックしてはならない（MUST NOT）。

#### Scenario: ステレオ入力
- **WHEN** 2ch の WAV を入力に指定する
- **THEN** チャネル数が対応外であることを示すエラーで終了コード 2 を返し、出力ファイルを作らない

#### Scenario: 44.1kHz の入力
- **WHEN** 44,100Hz の WAV を入力に指定する
- **THEN** サンプルレートが対応外であることを示すエラーで終了コード 2 を返す

#### Scenario: 24bit の入力
- **WHEN** PCM 24bit の WAV を入力に指定する
- **THEN** サンプル形式が対応外であることを示すエラーで終了コード 2 を返す

#### Scenario: RF64 の入力
- **WHEN** RF64 形式のファイルを入力に指定する
- **THEN** 形式が対応外であることを示すエラーで終了コード 2 を返す

### Requirement: 破損した header の拒否
システムは RIFF/WAVE として解釈できない header を構造化エラーとして扱わなければならない（SHALL）。

#### Scenario: 壊れた header
- **WHEN** 先頭の RIFF/WAVE/fmt チャンクが壊れたファイルを入力に指定する
- **THEN** header が不正であることを示すエラーで終了コード 2 を返し、パニックしない

### Requirement: 途中で終わるデータと IO の区別
data チャンクが header の示す長さより短い場合、システムは最初に読めなかったフレーム位置を含む入力の誤り（終了コード 2）にしなければならない（SHALL）。OS の読み出しの失敗は IO の失敗（終了コード 3）にしなければならない（SHALL）。

#### Scenario: 打ち切られたファイル
- **WHEN** 100 frames を示す header を持ち、98 frames と半分で終わる float32 WAV を読む
- **THEN** フレーム 98 を示す入力の誤りになる

#### Scenario: ディレクトリを入力に指定する
- **WHEN** ディレクトリのパスを入力に指定する
- **THEN** IO の失敗になる

### Requirement: 非有限値と範囲外の値の拒否
float32 の入力に NaN、Inf、または絶対値が 1 を超える値が含まれるとき、システムはそのフレーム位置を含むエラーで処理を中止しなければならない（SHALL）。

#### Scenario: NaN を含む入力
- **WHEN** フレーム 500 に NaN を含む float32 WAV を変換する
- **THEN** フレーム 500 を示すエラーで終了コード 2 を返し、出力先に完成ファイルを残さない

### Requirement: 空入力
システムは 0 frames の入力をエラーにし、1 frame の入力は変換しなければならない（SHALL）。

#### Scenario: 空の WAV
- **WHEN** data チャンクが 0 frames の WAV を入力に指定する
- **THEN** 入力が空であることを示すエラーで終了コード 2 を返す

#### Scenario: 1 frame の WAV
- **WHEN** 1 frame の WAV を変換する
- **THEN** 成功し、tail を含む出力が書かれる

### Requirement: ストリーミング読み書き
システムは入力全体をメモリに保持せず、ブロック単位で読み、変換し、書かなければならない（SHALL）。

#### Scenario: 60 分の入力
- **WHEN** 48kHz で 60 分の入力を変換する
- **THEN** 最大常駐メモリは入力長に比例して増えない（10 秒入力との差がブロックとエンジンの固定分に収まる）。実測は `docs/benchmarks/offline-render-memory.md` に条件と値を記録する

### Requirement: 出力形式
システムは 48,000Hz、2ch、L/R interleaved、IEEE float32 の WAV を書かなければならない（SHALL）。内部処理は planar で扱う。

#### Scenario: 独立 reader での再読込
- **WHEN** 変換した出力を hound 以外の独立した header 検査で読む
- **THEN** sample rate 48000、2ch、fmt の形式が IEEE float（`WAVE_FORMAT_EXTENSIBLE` の SubFormat が IEEE float）、frames が JSON の `output_frames` と一致する

### Requirement: RIFF 上限の扱い
システムは出力が RIFF の 4GiB 上限に達する前に、理由を説明して中止しなければならない（SHALL）。

#### Scenario: 上限を超える長さ
- **WHEN** 出力サイズが RIFF の上限を超える長さの入力を変換する
- **THEN** 上限に達する前に終了コード 3 で中止し、出力先に壊れた WAV を残さない

### Requirement: 安全な出力の置き換え
システムは出力先と同じディレクトリの一時ファイルに書き、finalize が成功してから rename しなければならない（SHALL）。既存の出力は `--overwrite` のときだけ置き換え、失敗や中断のときは既存の出力を変えてはならない（MUST NOT）。

#### Scenario: 既存の出力
- **WHEN** 出力先にファイルがあり `--overwrite` を付けない
- **THEN** 終了コード 2 を返し、既存ファイルの内容は変わらない

#### Scenario: 変換途中の失敗
- **WHEN** `--overwrite` 付きで変換し、途中で DSP エラーが起きる
- **THEN** 既存の出力ファイルは変わらず、一時ファイルは削除される

#### Scenario: 同一パス
- **WHEN** 入力と出力に同じパス、または同じファイルを指す別のパス（`..` を含むパス、symlink、hard link）を指定する
- **THEN** `--overwrite` があっても終了コード 2 を返し、入力ファイルは変わらない

#### Scenario: 親ディレクトリがない
- **WHEN** 出力先の親ディレクトリが存在しない
- **THEN** 親ディレクトリを作って書き出す

#### Scenario: 変換中に出力先が作られる
- **WHEN** `--overwrite` を付けずに変換している間に、出力先にファイルが作られる
- **THEN** そのファイルを置き換えず、終了コード 2 を返す
