# HRTF PoC の記録（Issue #19）

mono f32 PCM を stereo f32 PCM にする最小 PoC を、Steam Audio 4.8.1 の C API で実装し、Linux x64 の実エンジンで検証した記録。

## 合否判定

| 項目 | 判定 |
|---|---|
| Linux x64 の実エンジンでの契約テスト（本書の 5 節） | 通過 |
| **macOS arm64 での実 HRTF 合格** | **未検証。合格としない** |
| 主観的な左右・前後の評価（ヘッドホン試聴） | **未評価** |

Issue #19 は「実 HRTF の合格には macOS arm64 の実行ログが必須」としている。この PoC の実行環境は Linux x64 だけで、macOS arm64 のログはない。Linux x64 の結果は、FFI、所有権、L/T、flush の契約の検証であり、Apple Silicon で動くことの証拠ではない。そのため PR は `Refs #19` とし、`Closes` にしない。

主観評価も行っていない。ILD と ITD の符号と大きさは測ったが、「左から聞こえる」ことの確認には、ヘッドホンでの聴取が別に必要。個人の HRTF との差による限界もある。

## 1. 採用エンジンと環境

- エンジン: Steam Audio 4.8.1 の C API（内蔵 HRTF、binaural effect）。選定は #20（`docs/adr/0001-hrtf-engine.md`、別 PR）、arm64 の静的検査は #18（`docs/spikes/steam-audio-arm64.md`、別 PR）。どちらも未マージのため、この文書からは参照だけをして、結論は引用しない。
- SDK: `steamaudio_4.8.1.zip`
  - SHA-256: `4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449`（自分で計算した値。公式の checksum は未確認）
  - `lib/linux-x64/libphonon.so` の SHA-256: `faf7c4d69e0f104366f6553cda38d3f946f761f7db223baf12663f6fbf2387da`
  - `include/phonon.h` の SHA-256: `cfab67684fe1ed75a16bb9bccb81c31276b6fb3bad904073407db900045229e7`
  - `include/phonon_version.h`（`STEAMAUDIO_VERSION` 4.8.1）の SHA-256: `ed3a14daa8a32c5884400ff12fe9acaee80b324279450f16083519cfc25270b1`
  - SDK はリポジトリに含めない。
- 実行環境: Linux 6.18 x86_64、Intel Xeon 2.10 GHz（AVX2、AVX-512 あり）、rustc 1.97.0、cargo 1.97.0。実エンジンは `IPL_SIMDLEVEL_AVX2` までに制限して動かした。
- 設定: 48 kHz、`block_frames = 1024`（offline の PoC 値。64〜16384 が対応範囲）、内蔵 HRTF、100% wet（`spatialBlend = 1.0`）、直接音のみ、補間は nearest（当初は bilinear。5.6 節）、`peakDelays` は使わない。距離は検査するだけで、ゲインにも遅延にも使わない（距離減衰は #9 の範囲）。

## 2. 構成

```text
crates/audio-core        契約: AudioProcessor、Params、Timing、FlushResult、AudioError（SDK に依存しない）
crates/steam-audio-sys   手書き FFI。feature steam-audio が既定オフ。オフのときは何もリンクしない
crates/spatial-dsp       coords（座標変換）と steam_audio（feature）。
  steam_audio/ffi.rs       unsafe はここだけ。SDK object の所有権と Drop
  steam_audio/processor.rs AudioProcessor の実装。unsafe なし
```

- bindgen は使っていない。外部の crate の依存は増えていない（`Cargo.lock` の差分は workspace の新しい 2 member だけ）。
- リンク: feature `steam-audio` が有効なとき、`build.rs` が環境変数 `STEAM_AUDIO_SDK_DIR`（展開済み SDK のルート）の `include/phonon_version.h` で版が 4.8.1 であることを確かめ、`lib/<platform>/` を検索パスに足して `libphonon` にリンクする。対応する組は linux/x86_64（`lib/linux-x64`）、macOS（`lib/osx`、universal binary）、windows/x86_64。環境変数がない、版が違う、ディレクトリがない場合は、ビルドエラーになる。
- 実行時の動的ライブラリの解決は呼出し側の責務。Linux は `LD_LIBRARY_PATH`、macOS は `DYLD_LIBRARY_PATH` か `@rpath` の設定（Tauri の同梱は #22 以降）。
- SDK の object は context、HRTF、binaural effect、入力と出力の staging buffer（`iplAudioBufferAllocate`）の 5 つ。`prepare` で 1 度だけ作り、block ごとの再生成はしない。解放は作成の逆順。`Engine`（`ffi.rs`）は生ポインタを持つので `Send` でも `Sync` でもない（`unsafe impl` はない）。作成、`process`、解放は同じ thread で行う。
- 呼出し側の slice のポインタは SDK に渡さない。mono を staging buffer にコピーし、SDK が確保した aligned な出力 buffer から左右の slice にコピーする（1 block あたり 3 回、各 4 KiB のコピー）。`IPLAudioBuffer` と `IPLBinauralEffectParams` は呼出しごとにスタック上に作り、呼出しが戻ったら使わない。alignment が揃っていない slice（4 byte だけ揃った offset の slice）でも処理できることをテストしている。

## 3. 座標と方向ベクトル

座標は #9 に従う。右手系で +X 右、+Y 上、-Z 正面。方位は正面 0 deg、右 +90 deg、左 -90 deg。方向ベクトルは `(cos(e) sin(a), sin(e), -cos(e) cos(a))`。これは Steam Audio の座標系（+X 右、+Y 上、-Z 正面）と同じ向きなので、成分をそのまま `IPLBinauralEffectParams.direction`（listener から音源へ向かう単位ベクトル）に渡す。詰め替えは `ffi.rs` の中だけで行う。方位は `[-180, 180)` に正規化してから変換する。

| 方向 | 方位 / 仰角 (deg) | direction (x, y, z) |
|---|---|---|
| 正面 | 0 / 0 | (0, 0, -1) |
| 右 | +90 / 0 | (1, 0, 0) |
| 左 | -90 / 0 | (-1, 0, 0) |
| 背面 | 180 / 0 | (0, 0, 1) |
| 上 | 0 / +90 | (0, 1, 0) |
| 下 | 0 / -90 | (0, -1, 0) |

`coords.rs` の単体テストで、6 方向、単位ベクトル、極点（仰角 ±90 deg は方位によらない）、±180 deg の折返し、距離が方向に影響しないことを確かめている。座標変換が正しいことと、HRTF の左右が物理的に正しいことは別の話で、後者は 5.4 節の ILD と ITD の符号で確かめた（主観評価は未実施）。

## 4. 再現手順

SDK を任意の場所に展開し、次を実行する。

```sh
export STEAM_AUDIO_SDK_DIR=/path/to/steamaudio            # include/ と lib/ を含むルート
export LD_LIBRARY_PATH=$STEAM_AUDIO_SDK_DIR/lib/linux-x64  # macOS は DYLD_LIBRARY_PATH と lib/osx
cargo test -p spatial-dsp --features steam-audio           # 実エンジン（lib 15 件 + 統合 17 件）
cargo test -p spatial-dsp -p audio-core -p steam-audio-sys # SDK なし（CI と同じ。mock と coords のみ）
cargo test -p spatial-dsp --features steam-audio -- --nocapture   # METRIC 行に 5 節の数値が出る
```

メモリの検査には valgrind を使った。

```sh
valgrind --leak-check=full target/debug/deps/spatial_dsp-<hash> --test-threads=1 steam_audio::
```

## 5. 結果（Linux x64、4.8.1）

### 5.1 テスト

| 区分 | 内容 | 結果 |
|---|---|---|
| 信号 | 無音、インパルス（先頭、末尾）、1 kHz 正弦波（振幅 0.5）、seed 付き一様雑音（xorshift32、振幅 0.5） | 通過 |
| block | N = 1、1023、1024、1025、4096（1 block、4 block、最終 block のゼロ padding） | 通過 |
| 方向 | 正面、左、右 | 通過 |
| 長さと値 | preserve が `N + T`、trim が `N`。全サンプルが finite。非無音の入力は非無音 | 通過 |
| 無音 | 全方向で出力 abs <= 1e-7（tail を含む） | 通過 |
| reset | reset 後に同じ入力で誤差 <= 1e-6（flush を途中で打ち切った状態からの reset も） | 通過 |
| 契約 | 状態遷移、`UnsupportedFormat`、`InvalidParameter`、`InvalidState`、`BufferLength`、`NonFiniteSample`（block 内の位置付き）、`Faulted` からの reset、flush の会計（`L + P + T` で `Complete`、再 flush は 0 / `Complete`） | 通過 |
| 異常 | SDK のエラー（サンプルレート 0 は `BackendFailure`、コード 1）、初期化の 5 段階での失敗の注入、長さ不一致が panic にも leak にもならない | 通過 |
| 解放 | 作成した SDK object の数を thread ごとに数え、失敗後も、どの状態で drop した後も 0 に戻る | 通過 |
| メモリ | valgrind で definitely / indirectly lost 0 byte（5.5 節） | 通過 |

契約の検査（`tests/processor/suite.rs`）は mock と実エンジンの両方にかけている。mock（`tests/processor/mock.rs`）は SDK なしの契約テスト専用で、検査自体が正しいことを確かめるためのもの。HRTF の合格判定には使っていない。

### 5.2 L と T

| block_frames | L | `GetTailSize` (F) | T = F - L |
|---|---|---|---|
| 64 | 16 | 448 | 432 |
| 100 | 25 | 412 | 387 |
| 250 | 62 | 774 | 712 |
| 256 | 64 | 768 | 704 |
| 512 | 128 | 512 | 384 |
| 1000 | 250 | 1048 | 798 |
| **1024** | **256** | **1024** | **768** |
| 4096 | 1024 | 4096 | 3072 |

- L: 単位インパルスの応答が 1e-6（-120 dBFS）を超えるのは、入力位置の `block_frames / 4`（切り捨て）frames 後。インパルスを block の先頭、中央、末尾に置いても、方向を変えても同じ。上の 6 つの block 長でテストしている。HRTF の耳間時間差（ITD、5.4 節）は方向に依存するので、純粋遅延とは見なさず L に含めない。
- F: `GetTailSize` は、1 block 以上処理した後は方向と入力の内容によらず一定の値を返す（処理前と `reset` 後は 0）。これを「最後の入力 frame の後に出力すべき frames」とみなし、契約の `L + T` に当てて `T = F - L` とした（ストリーム長は `L + P + T = P + F`）。インパルスの応答は、入力位置から最大でも約 `L + 255` frames 後（1e-6 基準。block 1024 で 511 frames）に収まるので、F はそれより大きい。
- `T` は振幅の threshold で決めていない。SDK の値を使っている。
- 実測の確認: インパルスを `(N, 位置) = (1024, 0)`、`(1024, 1)`、`(1024, 512)`、`(1024, 768)`、`(1024, 769)`、`(1024, 1023)`、`(1, 0)`、`(1025, 1024)`、`(2048, 2047)` に置き、flush の出力が「同じ入力にゼロ block を 6 個足して `process` だけで流した全ストリーム」の `[L, L + N + T)` と 1e-6 以内で一致し、`L + N + T` の後に 1e-6 を超える応答が残らないことを確かめた。
- 小さい block: `block_frames` が 4〜7 のとき、SDK は NaN を返す。8〜63 では応答が 1 block に収まらない。この PoC は 64 を下限（`MIN_BLOCK_FRAMES`）、16384 を上限とし、範囲外は `prepare` が `InvalidParameter` を返す。上限は実測の上限ではない（65536 まで動いたが、確保量を抑えるために置いた値）。

### 5.3 `GetTail` の切り捨て（4.8.1）

SDK の `iplBinauralEffectGetTail` は、最後に処理した block の末尾 `block_frames / 4` frames の入力に対する応答を欠く。`block_frames = 1024`、方向 `(0.5, 0.2, -0.8)` で、block 内の位置 `pos` にインパルスを置き、`GetTail` の出力と、続けて無音を `Apply` した出力を比べた。

- `pos` が 0〜768 では 1e-5 以内で一致する。
- `pos >= 769`（`1024 - 1024 / 4 + 1`）から差が出る。最大差は 1.03（インパルスの応答のピークとほぼ同じ）で、`pos = 1023` では応答がすべて欠ける。
- `GetTailSize` は常に 1024 を返し、`GetTail` は 1 回で `TAILCOMPLETE` になる。完了を示す状態にも異常は出ない。

このため processor の flush は `GetTail` を使わず、無音を入力した `Apply` を `F` frames 分続ける。無音を足して `Apply` する方法は、通常の `process` と同じ経路で、基準と完全に一致した。この挙動は 4.8.1 で測った値で、SDK を更新したら `ffi.rs` の `get_tail_loses_the_response_of_the_last_quarter_block` を測り直す（欠けなくなると、このテストが失敗して知らせる）。

### 5.4 左右の指標

`block_frames = 1024`、`N = 4096` の seed 付き雑音（振幅 0.5）の RMS から ILD を、単位インパルスの応答の peak 位置の差から ITD を求めた。符号は「左耳が大きい / 左耳が先に届く」を正にする。

この表は **bilinear** で測った値。現在の nearest の値は 5.6 節。

| 方向 | ILD（左 / 右、dB） | ITD（右 peak - 左 peak、frames） | インパルス応答の peak（L / R） |
|---|---|---|---|
| 正面（0 deg） | -2.06 | -1（約 -0.02 ms） | 0.4116 / 0.5553 |
| 左（-90 deg） | +15.85 | +26（約 0.54 ms） | 0.7945 / 0.0880 |
| 右（+90 deg） | -17.39 | -28（約 -0.58 ms） | 0.0713 / 0.6726 |

- どの方向でも左右のチャンネルは同一ではない（最大差 > 1e-3）。
- 左では左耳が 15.85 dB 大きく先に届き、右では逆になる。符号は座標変換（3 節）と矛盾しない。正面でも ILD が 2 dB 残るのは、内蔵 HRTF が左右対称ではないため。
- ここでの合格条件は「ILD の符号と大きさ（側方は 3 dB 超、正面は 3 dB 未満）、ITD の符号」。主観的な左右は評価していない。

### 5.5 そのほかの実測

- 出力 peak: 入力の絶対値が 1 以内でも、出力は 1 を超える。直流 1.0 を 1024 frames 入れたとき、正面 1.83、左 2.39、右 2.12。単位インパルスの peak は 1.03 前後。契約が求める最終段の sample-peak guard は、この PoC にはない。#8 で実装し、guard の方式（クリップ、リミッタ、正規化）は聴感で決める必要がある。
- 方向切替: 1 kHz の正弦波（振幅 0.5）で、4 block 目から左→右に切り替えた。切替の前後を含む全体の最大サンプル間差分は、定常区間と同じ（比 1.00）。この条件では block 境界のクリックは出ていない。広帯域雑音、小さい block、連続的な移動では未測定。このため、履歴を保持した 2 経路の 20 ms crossfade は、この PoC では追加していない。必要かどうかは #22 で測る。
- 補間: この節の値は bilinear で測った。nearest への変更と比較は 5.6 節。
- valgrind（Memcheck）: `steam_audio::` の単体テスト 10 件と、統合テストの 4 件（再利用、alignment、timing、無音）で、definitely lost 0、indirectly lost 0。SDK の `iplHRTFCreate` の内部で `posix_memalign() invalid size value: 0` が 1 件報告される（HRTF の作成ごと。SDK 側の挙動で、こちらの呼出しの誤りではない）。ほかに、Rust の test harness の thread の 48 byte が possibly lost。
- CPU 時間と初期化時間は測っていない（#22）。

### 5.6 補間を nearest にした理由と値

4.8.1 は arm64 で bilinear の位相が失われる。`core/src/core/neon_float4.h` の `round` が ±0.5 を足すだけで丸めず、`HRTFDatabase::wrapPhase` が位相を 0 にするため（上流 Issue: [ValveSoftware/steam-audio #581](https://github.com/ValveSoftware/steam-audio/issues/581)）。GitHub Actions macos-15 での実測（2026-12-22、bilinear）では、smoke の初期化、無音、インパルス、tail、解放は通ったが、実エンジンのテストは ITD が 0 frames で失敗した。

| 方向 | macos-15（arm64）bilinear の ILD / ITD | Linux x64 bilinear の ILD / ITD | Linux x64 nearest の ILD / ITD |
|---|---|---|---|
| 正面 | -2.08 dB / 0 | -2.06 dB / -1 | -2.06 dB / -1 |
| 左 | +15.84 dB / 0 | +15.85 dB / +26 | +16.30 dB / +31 |
| 右 | -17.23 dB / 0 | -17.39 dB / -28 | -16.71 dB / -30 |

このため、全プラットフォームで nearest にした（`ffi.rs` の `HRTF_INTERPOLATION`）。nearest の macOS arm64 の値は未実測。±90 deg には測定点がなく、80 deg か 100 deg の点が使われる（測定点の間隔は `openspec/changes/e00-hrtf-poc/design.md`）。

方位を block ごとに 2 deg ずつ 1 周させた 1 kHz の正弦波（振幅 0.5、Linux x64、nearest）の、隣り合う sample の差の最大:

| block | ear | 方向固定の最大 | 移動中の最大 | 比 | クロスフェードなしの場合 |
|---|---|---|---|---|---|
| 256 | L | 0.11825 | 0.13115 | 1.109 | 0.40025 |
| 256 | R | 0.11868 | 0.11868 | 1.000 | 0.42463 |
| 1024 | L | 0.11825 | 0.11957 | 1.011 | 0.40025 |
| 1024 | R | 0.11868 | 0.11868 | 1.000 | 0.42463 |

SDK は IR の切替を長さ `block_frames / 4` の窓でクロスフェードする。テストの判定は「クロスフェードなしの場合より小さい」だけで、比は記録。聴感は未評価。

## 6. アーキテクチャ差、リンク、CI、配布

- SDK の配布物（`steamaudio_4.8.1.zip`）に Linux arm64 はない。macOS の `libphonon.dylib` は x86_64 と arm64 の universal binary（`lib/osx`）。この文書の実行は Linux x64 のみ。macOS arm64 は未検証。
- CI（`.github/workflows/ci.yml`）の `rust` ジョブは SDK を持たず、feature `steam-audio` はオフで、SDK なしの契約テスト（mock と `coords`）と `steam-audio-sys` の宣言だけを検査する。**mock だけが通った CI は HRTF の合格ではない。** 本物の SDK は `sdk-integration` ジョブが扱う（macOS arm64 と Linux x64、手順は `docs/spikes/steam-audio-arm64.md` の 6 章）。runner は仮想環境で基準実機ではない。
- ライセンスと配布条件（SDK は Apache License 2.0、IPP と Embree などの third-party の条件、コード署名、notarization、Tauri への同梱）は、#20 と #18 の記録の範囲で、この PR では確認していない。

## 7. 未検証と未解決のリスク

1. **macOS arm64 での実行**: `dlopen`、初期化、無音、インパルス、tail、解放のログがない。実 HRTF の合格はこの結果待ち。
2. 主観評価（ヘッドホンでの左右、前後の判別）。
3. 最終段の peak guard（5.5 節。出力は 1 を超える）。
4. 距離ゲインと、時間変化するパラメータの block 内補間（`docs/AUDIO_PIPELINE.md` の 6 節）。この PoC は block ごとの方向をそのまま SDK に渡す。
5. 広帯域雑音、64 frames などの小さい block でのクリックの測定と、20 ms crossfade の要否（#22）。連続的な移動は 1 kHz でだけ測った（5.6 節）。
6. CPU 時間とメモリ（#22）。
7. `GetTail` の切り捨て（5.3 節）は 4.8.1 の観察。上流への報告はしていない。
8. live の block 長（256）での動作は契約テストで確認したが、遅延、underrun、実機の入出力は未検証。
9. 実エンジンの CI ジョブは追加した（6 節）。macOS arm64 の結果は未実測（8 節）。

## 8. macOS arm64 の結果（未実測）

`sdk-integration` ジョブ、または基準実機で `.github/scripts/sdk-integration.sh` を実行した結果を、実行した環境を分けて追記する。`test.stdout` の `test result` 行と `METRIC` 行を写す。

| 項目 | macOS arm64 runner（仮想環境） | 基準実機 |
|---|---|---|
| 実行日、commit、環境 | 2026-12-22、GitHub Actions macos-15（arm64）。bilinear の実行 | 未実測 |
| `cargo test -p spatial-dsp --features steam-audio` | bilinear では ITD の 1 件が失敗（5.6 節）。nearest では未実測 | 未実測 |
| 広帯域音の左右の主観評価（ヘッドホン） | 対象外（runner では聴けない） | 未実測 |
