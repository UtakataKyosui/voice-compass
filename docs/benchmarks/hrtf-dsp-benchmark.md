# HRTF の DSP 処理時間ベンチマーク（Issue #22）

Steam Audio 4.8.1 の binaural effect（#19 の `SteamAudioProcessor`）について、初期化時間、block ごとの処理時間、RTF を測った記録。**DSP の処理時間だけを測っており、入出力を含む遅延は測っていない。**

## 1. 判定

| 項目 | 判定 | 根拠 |
|---|---|---|
| **offline 可否**（目標: RTF < 1） | **この環境では可**（RTF 0.0006〜0.0018） | 5 節 |
| **live 準備可否**（基準: 256 frames で p99 <= 予算の 50%、steady の全 block で予算超過 0） | **この環境では基準を満たす**（p99 は予算の 0.3〜0.5%、超過 0）。ただし **live Go とは判定しない** | 5 節、2 節の制約 |
| E2E 遅延（入出力を含む。目標 30 ms 以下） | **不明**。この計測では保証できない | 7 節。#10 へ引き継ぐ |
| macOS arm64 | **未測定** | 2 節 |

live を Go としない理由は 3 つある。(1) 測定は共有コンテナの Linux x64 で、基準実機ではない。(2) macOS arm64 を測っていない。(3) block は止まらずに連続して処理しており、実際の audio callback の間隔（その間に cache が冷える）と、入出力 buffer、OS のスケジューラの影響を含まない。基準実機での再測定が残るので、PR は `Refs #22` とし `Closes` にしない。

## 2. 環境と制約

| 項目 | 値 |
|---|---|
| CPU | Intel Xeon 2.10 GHz（論理 4 コア、AVX2 と AVX-512 あり）。SDK 側は `IPL_SIMDLEVEL_AVX2` に固定 |
| OS | Ubuntu 24.04.5 LTS、カーネル 6.18.44（x86_64）。**共有コンテナ**（VM 上） |
| RAM | 約 16 GiB |
| 電源 | 電源デバイスなし。CPU governor と cgroup の CPU 制限も取得できなかった（JSON に null と理由） |
| 負荷 | 計測開始時の load average は 0.43 / 0.18 / 0.11、2 回目の終了時は 0.47 / 0.20 / 0.12。計測中に、こちらからほかの作業はしていない。ホストの他のテナントの負荷は不明 |
| Rust | rustc 1.97.0（release。ルート `Cargo.toml` の `opt-level = 3`、`lto`、`codegen-units = 1`、`panic = "abort"`） |
| SDK | Steam Audio 4.8.1。zip SHA-256 `4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449`（自分で計算した値。公式の checksum は未確認）。`libphonon.so` SHA-256 `faf7c4d69e0f104366f6553cda38d3f946f761f7db223baf12663f6fbf2387da`、`phonon.h` SHA-256 `cfab67684fe1ed75a16bb9bccb81c31276b6fb3bad904073407db900045229e7` |
| commit | `f0fda0f7`（計測は commit 済みの clean な tree で実施。tag は付けていない） |
| HRTF | Steam Audio 4.8.1 内蔵の既定 HRTF（`IPL_HRTFTYPE_DEFAULT`）、補間 bilinear、100% wet、直接音のみ |

**共有コンテナであり、基準実機ではない。** 絶対値は参考値で、特に最大値と p99 の揺れは他のテナントの影響を受けうる。**macOS arm64 は未測定**で、Apple Silicon の値はここから推定しない。

注: この文書の実測値は、補間が **bilinear** のときに測ったもの。その後、arm64 の不具合（`docs/spikes/steam-audio-arm64.md` の 6.8）を避けるためアプリは nearest に変えた。nearest の処理時間は、この文書では未測定。

## 3. 計測方法

実装は `crates/spatial-dsp/examples/dsp_bench.rs`（feature `steam-audio` が必須。ない環境ではビルド対象から外れる）と、SDK に依存しない `spatial_dsp::bench`（統計、JSON、計測ループ）。

```sh
export STEAM_AUDIO_SDK_DIR=/path/to/steamaudio
export LD_LIBRARY_PATH=$STEAM_AUDIO_SDK_DIR/lib/linux-x64     # macOS は DYLD_LIBRARY_PATH と lib/osx
cargo run --release -p spatial-dsp --features steam-audio --example dsp_bench -- \
  --blocks 128,256,512,1024 --runs 5 --output benchmark.json \
  --sdk-zip-sha256 4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449
```

そのほかの引数は `--init-runs`（既定 10）、`--warmup-secs`（2）、`--run-secs`（30）、`--seed`（22）、`--load-note`（他アプリの負荷の記録）。

- 入力: 48 kHz の mono。seed 付きの一様雑音（xorshift32、振幅 0.5、seed 22）を、計測の前にメモリへ作る。出力は stereo。同じ seed と block 長なら同一の入力になる（`fixture_fingerprint_fnv1a64` で確認できる。1 反復の長さが block 長で切り捨てられるため、128 と 256、512 と 1024 でそれぞれ同じ長さ）。
- 方向: 固定の右 90 度（仰角 0、距離 1 m）と、水平面を 8 秒で 1 周する条件（block の先頭で方位を更新）。
- cold: block 長と方向ごとに、新しい processor を作って `prepare` する時間と、直後の最初の 1 block の時間を 10 回測る。
- steady: 1 つの processor で、2 秒の warm-up（記録しない）の後に、30 秒相当の音声を 5 反復。block 長で切り捨てるので、1 反復は 11250 / 5625 / 2812 / 1406 block（128 / 256 / 512 / 1024 frames）。反復の間で `reset` はしない（方向だけ反復の先頭に戻る）。block 時間は事前に確保した配列に保存し、1 block ごとの標準出力はしない。出力の finite の検査は block ごとに行うが、計測区間の外。
- 統計: p50 / p95 / p99 / 最大は nearest-rank。RTF = `process` の呼出し時間の合計 / 音声の秒数。headroom = `1 - p99 / budget`。budget = `frames / 48000`（128 / 256 / 512 / 1024 で約 2.667 / 5.333 / 10.667 / 21.333 ms）。「steady 全体」は 5 反復の全 block（128 frames で 56250 block）をまとめた値。
- Rust の allocation: 別の processor と別の試行で、global allocator に数えさせる。`prepare` と、warm-up から 1 反復の steady までを別に数える。
- JSON には、環境、commit、Rust と SDK の版と hash、データの識別子、timestamp、反復ごとの統計と block 時間の生データ（約 1.1 MB）を入れる。取得できない項目は `null` と `<key>_unavailable_reason` にする。**生の JSON は大きいので commit しない。** この文書は要約。
- CI の `rust` ジョブは SDK を持たないので、この example をビルドしない。`sdk-integration` ジョブは SDK を取得して実行し、JSON を artifact に残す（10 節）。CI で検査するのは、統計、JSON、計測ループ（ダミーの processor を使う）の単体テストで、**性能の閾値は CI の合否に使わない**。

## 4. 実行したコマンドと回数

上のコマンドを同じ条件で 2 回続けて実行した（run1、run2）。4 block 長 x 2 方向 x 5 反復 x 2 回。各 run は 3 秒ほどで終わる（RTF が小さいため）。ほかに、debug ビルドで 256 frames、1 反復 10 秒の確認を 1 回行った（6 節）。

## 5. 結果

### 5.1 steady state（run1、5 反復をまとめた値）

単位は p50 から最大までが us。

| block | 方向 | p50 | p95 | p99 | 最大 | 予算 | p99 / 予算 | headroom | RTF | 予算超過 |
|---|---|---|---|---|---|---|---|---|---|---|
| 128 | 固定右 90 | 3.7 | 5.6 | 9.6 | 865.6 | 2.667 ms | 0.36% | 99.64% | 0.00157 | 0 |
| 128 | 周回 | 3.8 | 6.4 | 12.5 | 1968.5 | 2.667 ms | 0.47% | 99.53% | 0.00178 | 0 |
| 256 | 固定右 90 | 6.0 | 7.0 | 17.1 | 316.9 | 5.333 ms | 0.32% | 99.68% | 0.00120 | 0 |
| 256 | 周回 | 6.1 | 9.0 | 17.1 | 937.1 | 5.333 ms | 0.32% | 99.68% | 0.00127 | 0 |
| 512 | 固定右 90 | 7.8 | 10.5 | 25.3 | 492.5 | 10.667 ms | 0.24% | 99.76% | 0.00078 | 0 |
| 512 | 周回 | 8.8 | 10.7 | 20.5 | 55.1 | 10.667 ms | 0.19% | 99.81% | 0.00082 | 0 |
| 1024 | 固定右 90 | 13.9 | 18.9 | 37.0 | 66.4 | 21.333 ms | 0.17% | 99.83% | 0.00067 | 0 |
| 1024 | 周回 | 16.2 | 19.8 | 40.3 | 168.4 | 21.333 ms | 0.19% | 99.81% | 0.00076 | 0 |

run2 も同じ傾向だった（p50 は 3.7〜11.4 us、p99 は 10.2〜28.0 us、RTF は 0.00056〜0.00175、予算超過は全条件で 0）。256 frames の p99 は run1 が 17.1 us、run2 が 16.4〜24.9 us で、予算の 0.3〜0.5%。反復ごとの p99 は、同じ条件でも最大 3 倍超ばらつく（例: 256 frames・固定の run1 は 10.5〜35.1 us）。run 間の差はこの揺れの範囲内で、厳密な一致は求めていない。

- **offline**: 全条件で RTF < 1（最悪の反復でも 0.0024）。30 秒の音声は約 20〜50 ms で処理できる。**offline の目標を満たす**。
- **live 準備**（256 frames）: p99 は予算の 0.3〜0.5%（基準は 50% 以下）、steady の全 block で予算超過 0。**この環境では基準を満たす**。余裕は 2 桁ある。
- 処理時間の p50 は block 長より緩やかに増える（128 frames で約 3.7 us、1024 frames で約 11〜16 us。frames は 8 倍）。
- **最大値は p99 の 10〜100 倍になる**。128 frames の最大は 0.15〜2.16 ms（予算 2.667 ms の最大 81%）。1 ms を超えた block は 128 frames・周回の run1 で 4 件。予算超過はなかったが、128 frames では余裕が薄くなる瞬間がある。共有コンテナのスケジューラ由来の可能性が高いが、原因は切り分けていない（8 節）。

### 5.2 cold（初期化）

`prepare`（context、HRTF、effect、buffer の作成）の時間。同じ process 内で 10 回繰り返した値の p50 で、run1 は 6.5〜16.5 ms、run2 は 8.1〜11.6 ms。block 長が大きいほど長い傾向がある（HRTF の周波数領域の準備）。1 回目は 2 回目以降より長い傾向がある（例: 1024 frames・固定の run1 は 1 回目 24.2 ms、2 回目以降は 13.6〜22.4 ms）。**process の起動直後の cold（libphonon の初回ロードを含む）は、この example では別に測っていない。** 初期化後の最初の 1 block は 5〜20 us 程度で、まれに 40〜120 us（steady の p50 の数倍から 10 倍）。cold と steady は混ぜていない。

### 5.3 メモリと allocation

- **Rust の allocation（process 内、global allocator で計数）**: 全 8 条件の、warm-up から 1 反復（30 秒）の steady で **0 回**（run1、run2 とも）。`prepare` で 3 回（合計 1.5〜12 KiB で、block 長に比例する）。
- **これは C の SDK の `malloc` が 0 という結論ではない。** libphonon は C の `malloc` で確保するので、Rust の allocator は通らず、この計測では見えない。valgrind、perf、ltrace などの native profiling は**この計測では行っていない**（JSON の `native_profiling.performed` は false）。#19 の valgrind の結果（leak なし）は、確保の回数ではなく、解放漏れを調べたもの。
- メモリ: process 全体の最大 RSS（`VmHWM`）は約 58 MB（4 block 長を 1 process で測った値）。`prepare` 後の RSS の増加は、128 frames で約 2 MB、1024 frames で約 0.2 MB（先に確保した領域の再利用を含むので、block 長ごとの正確な使用量ではない）。
- steady の最中に確保しないことと、real-time callback で使えるかは別の問題で、後者は C 側の確保（8 節）の確認が済むまで判定しない。

## 6. debug と release の差

debug ビルド（256 frames、1 反復 10 秒、初期化 3 回）の p99 は 17.9〜21.3 us、RTF は 0.0014〜0.0017 で、release（17.1 us、0.0012〜0.0013）とほぼ同じだった。**重い処理は SDK（ネイティブの release 済みライブラリ）の中にあり、debug になるのは Rust 側の copy と検査だけなので、差が小さい。** ただし、アプリ全体の debug ビルドが同じとは限らないので、判断に使う値は release で測る（この文書の値は release）。

## 7. E2E 遅延は不明（#10 へ引き継ぐ）

この計測は、`process` の呼出しにかかった時間だけで、入力から出力までの遅延ではない。次の要素が含まれない。

- 入力デバイス、OS の audio stack、出力デバイス（DAC）の buffer と遅延。
- アプリの受渡し（Tauri 側の buffer、thread 間の queue）の遅延。
- processor 自体の純粋遅延 L（`block_frames / 4`。256 frames で 64 frames = 約 1.33 ms、1024 frames で約 5.33 ms）。
- block 長による入力の蓄積時間（256 frames で 5.33 ms、512 frames で 10.67 ms）。

したがって、「DSP が速いので入出力遅延 30 ms 以下を満たす」とは言えない。実機の測定（外部のマイクと DAC を使う）は #10 で行う。

## 8. #10（E-03）へ引き継ぐ性能リスク

1. **基準実機での再測定**: macOS arm64（Apple Silicon）は未測定。SDK の SIMD は arm64 で別の経路になる。同じコマンドで測り、この表と比べる。
2. **最大値の揺れ**: 128 frames で最大 2.16 ms（予算の 81%）。共有コンテナのスケジューラの影響と思われるが、未切り分け。基準実機で、優先度の高い audio thread（実時間のスケジュール）と、電源モードの影響を測る。
3. **連続処理と callback 間隔の違い**: この計測は block を止まらずに処理するので、実際の callback 間隔で cache が冷える影響と、clock の揺れを含まない。callback 駆動（実時間の間隔で呼ぶ）の計測が要る。
4. **C SDK の allocation**: libphonon の `malloc` の回数は未測定。valgrind（callgrind、massif）、`ltrace`、`LD_PRELOAD` の計数などで、steady の `process` 中に確保がないことを確かめる。確かめるまでは、audio callback で直接使えるとは判定しない。
5. **cold の初期化**: `prepare` は 6〜25 ms で、audio callback では呼べない。起動時に済ませる設計（DSP worker）にする。process の起動直後の初回ロードは別に測る。
6. **方向の切替**: block ごとの方向をそのまま渡す。連続的な移動でのクリックの有無と、20 ms の crossfade の要否は、時間変化するパラメータの補間（`docs/AUDIO_PIPELINE.md`）と合わせて #9 以降で判断する。この計測の周回は 8 秒で 1 周する滑らかな移動だが、聴感は評価していない。
7. **block 長の選択**: 本環境では 128〜1024 frames のどれでも予算に収まる。block 長は DSP の速度ではなく、遅延（7 節）と callback の安定で決める。512 frames への切替の再評価は、今回の結果では要らない。
8. **距離ゲイン、peak guard、複数音源**: この計測に入っていない（#19 の 7 節）。追加すると時間は増える。
9. **長時間の安定**: 1 回の計測は 30 秒 x 5 反復。熱による周波数の低下（thermal throttling）など、長時間で出る影響は測っていない。

## 9. 未検証の項目

- macOS arm64、基準実機（上記）。
- E2E 遅延と、入出力を含む underrun（#10）。
- C SDK の allocation と native profiling。
- process 起動直後の cold（初回ロード）、長時間の連続処理、複数 process の同時実行。
- 出力の聴感（計測は finite と frames の検査だけ。HRTF の正しさは #19 の契約テストで確認した範囲）。
- CI の rustc 1.100 での clippy（ローカルは 1.97.0）。

## 10. macOS arm64 の結果の書き込み場所（未実測）

`sdk-integration` ジョブは `--blocks 128,256,512,1024 --runs 5` で測り、`benchmark.json` を artifact に残す。runner は仮想環境なので、この値では live 準備の可否を決めない。判定は、基準実機（Apple Silicon、OS / CPU / RAM / commit を記録）で同じコマンドを実行して行う。

| 項目 | macOS arm64 runner（参考値） | 基準実機（判定に使う） |
|---|---|---|
| 実行日、commit、OS / CPU / RAM | 未実測 | 未実測 |
| 256 frames の p99 と予算比、予算超過の block 数 | 未実測 | 未実測 |
| live 準備の可否 | 判定しない | 未実測 |
