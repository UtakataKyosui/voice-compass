# vc-render: モノラル WAV のバイノーラル変換（v0.1）

`vc-render` は、48kHz mono の WAV を指定方向に定位した 2ch float32 WAV にします（Issue #8）。

## 必要なもの

- Rust（`rust-version` は `Cargo.toml` を参照）
- 実際の HRTF で変換する場合は、展開した [Steam Audio SDK 4.8.1](https://github.com/ValveSoftware/steam-audio/releases/tag/v4.8.1)。
  SDK はリポジトリに含めません。

## 変換する

リポジトリのルートで実行します。最初に試験用の音声を生成します（生成物は git 管理外です）。

```sh
cargo run -p audio-core --example generate_fixtures -- fixtures/audio
```

HRTF（Steam Audio）で右 90° に定位します。`STEAM_AUDIO_SDK_DIR` は展開した SDK のルートです。

```sh
export STEAM_AUDIO_SDK_DIR=/path/to/steamaudio
# Linux x64。macOS では DYLD_LIBRARY_PATH に "$STEAM_AUDIO_SDK_DIR/lib/osx" を指定する（実機では未確認）。
export LD_LIBRARY_PATH="$STEAM_AUDIO_SDK_DIR/lib/linux-x64"
cargo run -p voice-compass-cli --features steam-audio --bin vc-render -- \
  render --input fixtures/audio/impulse_f32.wav --output out/right.wav \
  --azimuth 90 --elevation 0 --distance 1 --gain-db -6 --tail preserve
```

SDK がない環境では、入出力の確認だけができます。`--allow-test-engine` は**HRTF ではない**試験用の代替
（左右の音量差と 32 frames の遅れ）を使います。定位の確認には使えません。この指定がなければ、
HRTF のないビルドは終了コード 4 で失敗します。

```sh
cargo run -p voice-compass-cli --bin vc-render -- \
  render --input fixtures/audio/impulse_f32.wav --output out/test.wav --azimuth 90 --allow-test-engine
```

## 引数

| 引数 | 内容 | 既定 |
| --- | --- | --- |
| `--input <path>` | 入力の WAV（必須） | |
| `--output <path>` | 出力の WAV（必須）。親ディレクトリがなければ作る | |
| `--azimuth <deg>` | 方位角。正面 0、右 +90、左 -90 | 0 |
| `--elevation <deg>` | 仰角。-90〜90 | 0 |
| `--distance <m>` | 距離（m）。0.1〜10。範囲外は拒否。左右の振幅に `min(1, 1/distance)` を掛ける（近接 HRTF ではない） | 1 |
| `--trajectory <json>` | 軌跡に従って位置を変える（下の節）。`--azimuth`、`--elevation`、`--distance` と同時に指定するとエラー | 使わない |
| `--position-log <path>` | block ごとの位置ログの出力先。`--trajectory` のときだけ指定できる | 出力の拡張子を `positions.jsonl` にしたパス |
| `--gain-db <db>` | 出力ゲイン。-60〜0 | -6 |
| `--tail preserve\|trim` | `preserve` は残響を足し、`trim` は入力と同じ長さにする | `preserve` |
| `--overwrite` | 既存の出力を置き換える | 拒否する |
| `--allow-test-engine` | HRTF のないビルドで代替を使う | 使わない |

## 軌跡付きの変換

```sh
cargo run -p voice-compass-cli --features steam-audio --bin vc-render -- \
  render --input in.wav --output out/pass.wav --trajectory pass.json
```

`pass.json` は schema v1 の JSON です。`time_s` は入力の先頭からの秒で、0 から厳密昇順にします。
最後のキーの `time_s` は入力の長さ以下でなければなりません。

```json
{"schema_version":1,"keyframes":[
  {"time_s":0,"azimuth_deg":-90,"elevation_deg":0,"distance_m":1},
  {"time_s":4,"azimuth_deg":90,"elevation_deg":0,"distance_m":1}
]}
```

- 方位は最短の向きで補間します（差が 180° のときは正方向）。仰角と距離は線形です。最後のキー以降は保持します。
  1 周させるには 0、90、180、270、360° のように 180° 未満の区間に分けます。
- 位置は block（1024 frames、約 21ms）の先頭の入力フレーム番号 / 48000 秒で評価し、block 全体に使います。
- 未知の field、順不同、重複、範囲外は、JSON の中の位置と理由を stderr に書いて終了コード 2 にします。
- 出力の WAV のほかに、次の 2 つを書きます。どちらも、あれば `--overwrite` がない限り拒否します。
  失敗した場合は作らず、置き換える前の内容も残します。
  - 位置ログ（`out/pass.positions.jsonl`）: block ごとに 1 行。`block_index`、`start_frame`、`time_s`、
    `azimuth_deg`、`elevation_deg`、`distance_m`、`gain`（距離ゲイン。`--gain-db` は含まない）
  - 軌跡の写し（`out/pass.trajectory.json`）: 読み込んだ内容そのまま。同じ入力と引数で再現できます。

定位の強みと限界は [spatial-localization.md](spatial-localization.md) を参照してください。

## 入力と出力

- 入力: RIFF/WAVE、48,000Hz、1ch、PCM 16bit か IEEE float32。24bit、44.1kHz、2ch、RF64 は拒否します。
  float32 の NaN、Inf、絶対値が 1 を超える値は、frame 位置付きのエラーです。
- 出力: 48,000Hz、2ch（L/R）、IEEE float32。ゲインの後に ±0.891251（-1dBFS の sample peak）で制限します。
  **true-peak は保証せず、聴覚の保護にもなりません。** 再生は小さい音量から始めてください。
- RIFF の上限（4GiB）を超える長さは、処理の前に中止します。
- 失敗した場合、既存の出力は変わりません。process を強制終了すると、出力先に `.vc-render-*.wav.tmp` が
  残ることがあります。

## 終了コードとレポート

| コード | 意味 |
| --- | --- |
| 0 | 成功 |
| 2 | 引数と入力の誤り（既存の出力、同じファイルへの出力を含む） |
| 3 | ファイルの読み書きの失敗、WAV の上限 |
| 4 | DSP の失敗、HRTF がないビルド |

エラーは stderr に書きます。成功すると stdout に JSON を 1 つ書きます。

| キー | 内容 |
| --- | --- |
| `input_frames` / `output_frames` | 入力と出力の長さ |
| `tail_frames` | 入力長の後ろに足した長さ（`trim` では 0） |
| `peak` | 出力の絶対値の最大（ゲインと制限の後） |
| `limited_samples` | 制限した sample の数（左右を別々に数える） |
| `engine` | `steam-audio-4.8.1` か `test-pan-not-hrtf` |
| `version` | `vc-render` の版 |

## 音声例の測定値

音声ファイルはリポジトリに置かず、次の入力（`generate_fixtures` の版 1）から再現します。

| 入力 | SHA-256 |
| --- | --- |
| `impulse_f32.wav` | `a4f2c37bf4bca03b79f71c6ee4726cb3c887c594f923b545dcd4b66e765c5e61` |
| `noise_f32.wav` | `3877e9ca309ee064d622d92abf7a319f2126df83edb3efcad137db5551e708b0` |
| `sine_1khz_f32.wav` | `d140f6369138729acd9f83fc1944f31e787a24810dc05ac373f11c34afeea47b` |

Linux x86_64（Ubuntu 24.04）、Steam Audio 4.8.1（`lib/linux-x64/libphonon.so` の SHA-256 は
`faf7c4d69e0f104366f6553cda38d3f946f761f7db223baf12663f6fbf2387da`）、release ビルド、HRTF の補間 NEAREST で、仰角 0°、距離 1m、-6dB、`preserve` の
出力を測った値です。いずれも `engine` は `steam-audio-4.8.1`、`tail_frames` は 768、`limited_samples` は 0 でした。
macOS arm64 の実機と、人の試聴による定位の確認は**未実施**です。
出力の bit 単位の一致は、環境をまたいでは求めません。

| 入力 | 方位（deg） | 出力 frames | L peak | L RMS | R peak | R RMS |
| --- | --- | --- | --- | --- | --- | --- |
| `impulse_f32.wav` | 90 | 48768 | 0.028502 | 0.000284 | 0.218337 | 0.001913 |
| `impulse_f32.wav` | -90 | 48768 | 0.204419 | 0.001924 | 0.027186 | 0.000301 |
| `noise_f32.wav` | 90 | 48768 | 0.077894 | 0.017972 | 0.497835 | 0.120476 |
| `sine_1khz_f32.wav` | 0 | 48768 | 0.145468 | 0.099907 | 0.115706 | 0.079189 |
