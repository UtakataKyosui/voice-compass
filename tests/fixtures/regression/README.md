# 音響回帰の固定入力と baseline

`crates/voice-compass-cli/tests/audio_regression.rs` が、固定入力を `vc-render` で変換してここの baseline と比べます（Issue #102、OpenSpec `e07-release-quality` の audio-regression）。

## ほかの試験との違い

| 場所 | 見るもの |
|---|---|
| `crates/voice-compass-cli/tests/regression.rs`（Issue #47） | 長さ、終了コード、ファイルの健全性。baseline はない |
| `fixtures/listening/` の固定出力（Issue #59） | 人が聴いて評価する。出力は commit せず、自動判定しない |
| ここ（Issue #102） | 前回レビューした出力からの波形の変化。自動判定する |

## ファイル

| ファイル | 内容 |
|---|---|
| `input.wav` | 2 秒、48kHz mono PCM16。無音 0.25 秒、雑音 1 秒、1kHz 0.25 秒、インパルス 1 つを含む 0.5 秒。`cargo run -p audio-core --example generate_regression_input` で作った |
| `move.json` | 2 秒で左から正面を通って右へ動く軌跡 |
| `baseline/<engine と platform>/right.wav` | `--azimuth 90` の出力（`--tail preserve`、ほかは既定） |
| `baseline/<engine と platform>/move.wav` | `--trajectory move.json` の出力 |

| baseline | 作った環境 |
|---|---|
| `test-engine` | SDK なしの代替 processor（HRTF ではない）。Linux x64 で作成 |
| `steam-audio-linux-x64`、`steam-audio-macos-arm64` | **置いていない**。内蔵 HRTF を畳み込んだ出力で、入力が既知なら応答を逆算できる。公開リポジトリに置く条件が未確認（`docs/licenses/ledger.json` の `steam-audio-default-hrtf`） |

## 合否

- frame 長が baseline と同じ
- 全 sample が有限で、絶対値が 0.891251 以下
- 左右それぞれの差分波形の絶対値が 1e-6 以下（`docs/AUDIO_PIPELINE.md` の 10 節の 11 と同じ値）
- 別のケースで、無音の入力の出力が 1e-7 以下、音源の側の ch が大きい

hash は合否に使いません。

platform が違えば baseline を分けます。platform 間の差を吸収する許容差は、測っていないので設けません。
Steam Audio の出力は baseline がないため、波形を比べません（baseline との frame 長と差分は未検査です。有限性、peak、左右の向き、無音は検査します）。テストの出力と CI の summary に「波形は比べていない」と出ます。

同じ platform でも、CPU や libc が違う機械での一致は 1 台でしか確かめていません。CI で差が出たら、許容差を広げずに、下の手順で差分を調べます。

## baseline の更新

SDK や DSP を変えて出力が変わったときだけ更新します。テストは baseline を書き換えません。

1. 出力と差分を書き出す。`VC_REGRESSION_OUT` には絶対パスを指定する。

   ```sh
   VC_REGRESSION_OUT=/tmp/regression cargo test --locked -p voice-compass-cli --test audio_regression -- --nocapture
   # HRTF（STEAM_AUDIO_SDK_DIR と、Linux では LD_LIBRARY_PATH が要る）
   VC_REGRESSION_OUT=/tmp/regression cargo test --locked -p voice-compass-cli --features steam-audio --test audio_regression -- --nocapture
   ```

   HRTF の出力は、置く条件を確かめるまで commit も artifact への保存もしません。条件を確かめて足すときは、テストの `NotRecorded` を `Recorded` に変えます。

2. 作業した人は、テストが出す差（最大値、frames 数、最初の frame）と `*.diff.wav` の波形を確かめる。
3. **人が**ヘッドホンで baseline と新しい出力を聴き比べる。小さい音量から始める。
4. 新しい出力を `baseline/` に写し、この README の表と `docs/licenses/ledger.json` の SHA-256 を更新する。
5. PR に、変えた理由、SDK と platform、差の数値、聴いた人と結果を書く。聴いていなければ「未実施」と書き、merge しない。
6. **承認はリポジトリの owner がする。** 作業した担当や自動化は、自分の更新を承認しない。
