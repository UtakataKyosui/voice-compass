# 音声 fixture

バイノーラル変換（Epic #7）の検査に使う、再現可能な 48 kHz mono のテスト信号。外部音源は含めない。

## 生成方法

```sh
cargo run --locked -p audio-core --example generate_fixtures -- fixtures/audio
```

- ネットワークは使わない。依存クレートも追加していない（WAV 書き出しと SHA-256 は `crates/audio-core/src/fixtures.rs` の自前実装）。
- 生成物 `fixtures/audio/*.wav` は `.gitignore` で除外する。git には generator、`fixtures/manifest.json`、docs だけを commit する。
- `fixtures/manifest.json` を更新するときは、第 2 引数で書き出し先を渡す。
  `cargo run --locked -p audio-core --example generate_fixtures -- fixtures/audio fixtures/manifest.json`
- 生成器の出力が変わる変更をしたら `GENERATOR_VERSION` を上げ、manifest を更新する。

## 基準仕様

| 項目 | 値 |
|---|---|
| サンプルレート | 48,000 Hz |
| チャンネル | 1（mono） |
| 形式 | float32（IEEE float）と PCM16（#8 のデコード試験用） |
| PCM16 の変換 | 書き込み `round(x * 32767)`、読み戻し `/ 32768`。manifest の peak/RMS は読み戻した値で計算 |

`docs/AUDIO_PIPELINE.md`（#17）の PCM 規約と一致させている。

## fixture 一覧と期待値

1 秒 = 48,000 frames。peak と RMS の許容差は 1e-6（PCM16 は量子化誤差 1/32768 を許す）。

| id（`_f32` / `_pcm16`） | 内容 | peak | RMS |
|---|---|---|---|
| `silence` | すべて 0 | 0 | 0 |
| `impulse` | 先頭 frame だけ 0.5 | 0.5 | 0.5 / sqrt(48000) |
| `sine_1khz` | 1 kHz、振幅 0.25、`n = 0` から位相 0 | 0.25 | 約 0.25 / sqrt(2) |
| `noise` | xorshift32、seed `0x56434F4D`、値域 [-0.25, 0.25] | 0.25 以下 | 約 0.144（一様分布の理論値 0.25 / sqrt(3)） |
| `boundary_tail_impulse_{0,1,1023,1024,1025}` | 末尾 frame だけ 0.5（0 frames は空） | 0 または 0.5 | 0.5 / sqrt(frames) |

- xorshift32: `x ^= x << 13; x ^= x >> 17; x ^= x << 5`（u32）。seed 0 は禁止（`FixtureError::ZeroSeed`）。f64 で `[-0.25, 0.25]` に正規化してから f32 に丸める。
- RMS は f64 で累積する。
- 境界の 1023/1024/1025 frames はブロック長 1024 の前後。末尾 impulse が tail に漏れずに出力されるかを調べる。

## manifest

`fixtures/manifest.json` は 1 fixture 1 行の JSON。項目は `id`、`generator_version`、`seed`、`rate`、`channels`、`format`、`frames`、`peak`、`rms`、`source`、`license`。加えて `file`、`purpose`、`bytes`、`sha256` を持つ。

- 同じ toolchain と環境なら `sha256` は再現する。別 OS では `sin` の実装差で `sine_1khz` の hash がずれうるため、そのときは SHA の完全一致ではなく peak/RMS を許容差 1e-6 で比べる。
- 単体テスト（`cargo test -p audio-core`）が、期待値、WAV ヘッダ、2 回生成の hash 一致、manifest の整合を検査する。

## 評価の分離

| 種別 | 目的 | 判定 | fixture |
|---|---|---|---|
| 数値回帰 | finite、長さ、無音、peak、tail の検査 | 自動（CI） | `purpose = numeric-regression` のもの |
| 聴感評価 | 方向感、違和感の確認 | 人が聴いて記録（自動判定しない） | `purpose = listening` のもの |

数値テストの通過は、定位の主観品質を保証しない。聴感の結果を数値回帰の合否に混ぜない。

### headphone 聴感票

`listening_noise_f32.wav`（広帯域ノイズ）を、変換の前後でヘッドホンで聴いて記録する。

| 項目 | 記録 |
|---|---|
| 日付、評価者、ヘッドホン | |
| 方向（左右/前後/上下）が設定どおりに聞こえるか（5 段階） | |
| 定位のふらつき、頭内定位 | |
| 違和感（音色変化、ノイズ、クリック、tail の切れ） | |
| 周波数帯ごとの印象（低域/中域/高域） | |
| 備考 | |

周波数は 1 kHz 正弦波とノイズ、方向は左右判定用のノイズ、定位は変換後の聞こえ方で見る。結果は PR または ADR に記録し、自動テストの期待値にしない。

## E-02 の聴感テストの固定出力

移動と 6 方向の聴感テスト（Issue #59）は、`fixtures/listening/` の軌跡と `generate.sh` で出力を作る。入力は
上の `noise` と同じ seed の雑音と無音を、4 秒と 8 秒に長くしたもの（`generate_listening_inputs`）。
記録先は [`docs/listening/e02-evaluation.md`](../docs/listening/e02-evaluation.md)。

## 出自とライセンス

すべて自作の生成信号で、外部音源は含めない。出自は manifest の `source`、ライセンスはプロジェクトの `LICENSE` に従う（`license` 欄）。

声やタッピングの録音を聴感用に足す場合は、同意と利用条件を確認したものだけを、出典 URL、著作者、ライセンス、改変と再配布の条件、取得日つきで記録する。利用条件が不明な素材は同梱しない。

## 容量方針

- 初期の fixture は git に WAV を入れない（生成物）。例外は音響回帰の固定入力と baseline（[`tests/fixtures/regression/`](../tests/fixtures/regression/README.md)）。baseline は「その時点の出力の記録」なので、生成器から作り直さず commit する。
- 外部素材を将来追加するときの上限は 1 ファイル 10 MiB、総量 50 MiB。超える場合は git に入れず、別途 artifact 方式にする。
