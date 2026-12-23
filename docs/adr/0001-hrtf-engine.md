# ADR 0001: HRTF エンジンの選定

- 状態: 提案（Proposed）
- 日付: 2026-12-16
- 関連: Issue #20（本 ADR）、Issue #18（Steam Audio の arm64 実機 smoke）、Issue #17（`docs/AUDIO_PIPELINE.md`）、Issue #19（FFI PoC）、Epic #7

## 1. 状態と結論の要約

この ADR は **提案** であり、まだ採用（Accepted）ではない。理由は、候補 A（Steam Audio）の macOS arm64 実機 smoke（#18）が未実施で、A の Go 判定ができないため。

次の条件付き決定として記録する。

1. 第一候補は **A: Steam Audio C API 4.8.1（内蔵 HRTF）**。
2. #18 の smoke が **Go** なら、A を採用（Accepted）に更新する。B の本実装はしない。
3. A が **2 開発日で Go に達しない** 場合は、B（HRIR を 48 kHz の左右 FIR に変換して Rust で畳み込む）の固定左右／正面インパルス PoC に最大 2 開発日で移る。
4. A と B の **両方が No-Go** なら Gate A を停止し、阻害理由を残す。左右パンや人工 delay を HRTF 実装の代わりに合格させない。

Apple Silicon で動かせる見通し（Go / Conditional / No-Go）は次のとおり。

| 候補 | 判定 | 根拠 |
|---|---|---|
| A: Steam Audio 4.8.1 | 未確定（静的検査では arm64 slice があり見通しは良い。実機未検証のため Go とは書かない） | 3.1 節、#18 |
| B: HRIR + FIR 畳み込み | 未評価（HRIR データが未選定で、Go / No-Go を判定できない） | 3.2 節 |

「未検証」は成功ではない。実機のログがない項目は、すべて未検証として扱う。

## 2. 背景

Voice Compass は、mono 音声を 3D 位置に応じたバイノーラル（stereo）へ変換する。#20 は HRTF 実装の候補を比較し、Apple Silicon 上で最小限のバイノーラル処理に到達できる代替プランを決める調査 Issue である。代替エンジンの全実装は対象外。

比較軸は次の 6 つ。

- macOS arm64 でのビルド性と実行可否
- オフライン／リアルタイム利用
- 定位品質
- CPU とメモリ
- ライセンスと配布
- Rust への統合のしやすさ

比較する候補は A と B の 2 つだけにする。第 3 の SDK は網羅調査しない。

## 3. 候補の比較

### 3.1 候補 A: Steam Audio C API 4.8.1 + 内蔵 HRTF

SDK の既存の方向補間と tail API を再利用し、独自 DSP の保守を小さくする案。ゲームエンジンのプラグインは入れず、内蔵 HRTF と binaural effect だけを使う。

公式 release: <https://github.com/ValveSoftware/steam-audio/releases/tag/v4.8.1>

#### 動作証拠

実機での動作証拠は **まだない**。ある証拠は Linux 上の静的検査だけである（実行はしていない）。

| 項目 | 静的検査で確認できたこと |
|---|---|
| asset | `steamaudio_4.8.1.zip`（Content-Length 181171027）。URL から取得できた。名前は release の asset 一覧からではなく URL から確認した。他の asset は未確認 |
| zip の SHA-256 | `4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449`（自分で計算した値。公式の checksum は未確認） |
| macOS の配布物 | `lib/osx/libphonon.dylib` と `lib/osx/phonon.bundle/Contents/MacOS/phonon` の 2 つ |
| `libphonon.dylib` の SHA-256 | `7cedf26c7e1fdb378971989236c52af6723246226381f14da855a028f142f92c` |
| `phonon`（bundle）の SHA-256 | `31a8a485037a2a8760f746f05f57a34c2958e615bcb1dbe80f6dba8d2153db44` |
| アーキテクチャ | どちらも universal binary（x86_64 と arm64 の 2 slice）。fat header で確認 |
| arm64 slice | `LC_BUILD_VERSION`（platform macos、minos 11.0、SDK 14.2）。Xcode 15C500b でビルドされている |
| 依存 | Accelerate、libc++、libSystem（x86_64 と arm64 で同じ） |
| export | arm64 slice に `iplBinauralEffectCreate`、`Apply`、`Release`、`GetTail`、`GetTailSize` がある |
| tail API | `phonon.h`（`STEAMAUDIO_VERSION` 4.8.1）に `Reset`、`Apply`、`GetTailSize`、`GetTail` がある。`GetTail` の出力は 2ch で、`IPL_AUDIOEFFECTSTATE_TAILCOMPLETE` が返るまで呼ぶ |
| source build | v4.8.1 タグの `core/CMakeLists.txt` が macOS を `x86_64;arm64` の universal でビルドする設定。`core/doc/build-instructions.rst` は arm64 を Android と iOS で利用可と書き、macOS arm64 は書いていない |
| 非対応 | Linux arm64 のバイナリは配布物に含まれない |

実機で確認が必要な項目は次のとおり（#18 の smoke の範囲。48 kHz / 1024 frames、内蔵 HRTF）。

- arm64 slice が実際に `dlopen` できること（Gatekeeper、コード署名、`@rpath` の解決、Accelerate のリンクを含む）。
- `iplContextCreate`、`iplHRTFCreate`、`iplBinauralEffectCreate` が成功すること。
- 無音入力で出力が無音になること。インパルス入力で 2ch の出力が得られること。
- `GetTailSize` が 0 より大きくなり、`GetTail` が `TAILCOMPLETE` に達すること。
- `Release` 後にクラッシュやリークがないこと。
- IPP と Embree の arm64 slice での動作。

実機の記録は `docs/spikes/steam-audio-arm64.md`（#18、別 PR で追加予定）に残る。この ADR は、その記録が出てから更新する。初期化だけの成功は Go にしない。

公式が Apple Silicon を保証しているとは確認できていない。v4.6.0 のリリースノートの Apple Silicon の記述は Wwise plugin についてのもので、v4.8.1 のリリースノートには言及がなく、C API の文書が挙げる macOS は 64-bit Intel だけだった（`docs/spikes/steam-audio-arm64.md` の 4.1）。arm64 slice が配布物に入っていることは確認できたが、それは公式保証の証拠ではない。CI の `sdk-integration` job（macOS arm64 runner）の結果は同書の 6.7 に書く。

#### 配布条件

- SDK 本体は Apache License 2.0（v4.8.1 タグ、commit `0da18255cca520771f363ee01f100572b39a308e` の `LICENSE.md`）。アプリへの同梱と再配布は可能。
- zip には LICENSE ファイルがなく、ライセンス関連の同梱物は `THIRDPARTY.md` だけ。同梱時はリポジトリ側の `LICENSE.md` を添える必要があると見ている（推測）。NOTICE ファイルは zip にもリポジトリ直下にも見当たらなかった。
- `THIRDPARTY.md` に Intel IPP（Intel Simplified Software License）、FFTS（BSD 3-clause）、PFFFT、MySOFA（BSD 3-clause）、Intel Embree（Apache-2.0）、AMD RadeonRays、AMD TrueAudio Next（MIT）、CIPIC HRTF Database（謝辞）、Google Spherical Harmonics Library が載っている。AMD RadeonRays と Google Spherical Harmonics Library は見出しのみ確認した。バイナリで配布するときは、これらの著作権表示と許諾文を同梱ファイルまたはアプリのライセンス表示に載せる義務があると見るのが安全。
- Intel IPP は、著作権表示と利用条件の再掲、Intel 名での宣伝の禁止、リバースエンジニアリングと改変の禁止が条件。
- 商標は `TRADEMARK_RIGHTS.md` で別扱い。中身は未確認。
- arm64 slice に IPP と Embree が入っているかは未確認。コード署名が ad-hoc か Developer ID か、notarization の状態も未確認（Linux 上では判定できない）。
- 法務の確認を経た結論ではない。公開配布の可否は、未確認の項目が解消するまで確定しない。

#### CPU・メモリ

- CPU: **未測定**
- メモリ: **未測定**
- 初期化時間: **未測定**

#### 統合工数

数値の見積もりは持っていない。分かっている範囲は次のとおり。

- C API の binaural effect を FFI で包む。SDK の `IPLAudioBuffer`（deinterleaved）などの型は FFI adapter の中に閉じる（`docs/AUDIO_PIPELINE.md` の 1 節）。
- HRTF の補間（`NEAREST` / `BILINEAR`）と tail は SDK が提供する。独自の補間や tail 管理を書かなくてよい。ただし 4.8.1 の `BILINEAR` は arm64 で ITD が失われるので、`NEAREST` を使う（下のリスク）。
- `Apply` は in-place 不可、入力は 1 または 2ch、出力は 2ch。Voice Compass の入力は mono なので、そのまま使える。
- `steam-audio-sys` crate は #19 で追加する。この PR（#20）では追加しない。
- 動的ライブラリの同梱と `@rpath` の設定が、Tauri のパッケージングで必要になる。実機で未確認。

#### 採用理由と棄却理由

採用理由（A を第一候補にする理由）:

- SDK が方向補間と tail API を持つ。独自 DSP の保守が最小で済む。
- 配布物に arm64 slice があり、source build の CMake も universal を前提にしている。
- 内蔵 HRTF が付属し、HRIR データの選定とライセンス確認を別途しなくてよい。
- SDK 本体が Apache-2.0。

懸念（棄却に至りうる条件）:

- 実機で `dlopen` や初期化に失敗する。
- 処理が失敗する、または tail が期待どおりにならない。
- 署名や third-party の条件で、配布が成立しない。

追記したリスク（状態は変えない）:

- 4.8.1 の `BILINEAR` は arm64 で耳間時間差（ITD）が失われる（上流 Issue: [ValveSoftware/steam-audio #581](https://github.com/ValveSoftware/steam-audio/issues/581)。GitHub Actions macos-15 での実測でも ITD は 0 frames）。全プラットフォームで `NEAREST` を使って避ける。方向の切替が測定点の単位になり、動く音源の聴感は未評価。上流が直った SDK で `BILINEAR` の ITD が arm64 で確かめられたら、戻すことを検討する（`docs/spikes/steam-audio-arm64.md` の 6.8）。

現時点で棄却はしていない。

### 3.2 候補 B: HRIR を 48 kHz の左右 FIR に変換して Rust で畳み込む

ライセンスを確認した HRIR を、事前に 48 kHz の左右 FIR へ変換し、Rust で畳み込む案。runtime で SOFA を読まない。SOFA の入力は別層（事前変換）に置く。**A が失敗したときだけ着手する。**

#### 動作証拠

**なし。** 実装も測定もしていない。B は条件付きの実装経路として記録するだけで、動作は未検証。

#### 設計

1. **データ変換（事前、オフライン）**: HRIR を 48 kHz の左右別 FIR に変換して、アプリが読める形式で持つ。測定点、左右順、サンプルレート、座標の原点と軸を変換時に確認する。
2. **畳み込み**: 初期実装は **直接 FIR**。#22 で CPU 予算を超えたら、partitioned FFT に切り替える。
3. **角度補間**: 方向の単位ベクトルに対し、球面三角形の重みで 3 つの測定点の HRIR を補間する。球面のカバーが足りない、または補間できない方向は、明示エラーにする。遅延差を無視して補間すると音色が劣化するので、試聴で評価する。
4. **PoC の範囲**: 固定の左右インパルスと正面インパルスを最大 2 開発日で作る。

直接 FIR の演算量は、タップ数を `N` とすると、2ch 分で毎秒 `2 × N × 48000` 回の積和になる。`N` は HRIR データが決まるまで確定しないため、実際の CPU 時間は **未測定**。

#### HRIR データ（未選定）

HRIR データは **まだ選んでいない**。次の項目は **未確定** である。

| 項目 | 状態 |
|---|---|
| データセット名 | 未確定 |
| 取得 URL | 未確定 |
| hash | 未確定 |
| 再配布条件 | 未確定 |
| 測定点・左右順・サンプルレート・原点と軸 | 未確認 |

**SOFA は形式であって、利用許諾ではない。** SOFA ファイルであることは、再配布してよいことを意味しない。データの利用条件を確認できない場合は、B も No-Go とする。

データ未選定を「解決済み」とは扱わない。A が失敗したときにだけ必要になる、条件付きの作業として残す。B に着手するときは、データ選定とライセンス確認を先に完了し、上の表を埋めてからこの ADR を更新する。

参考: Steam Audio の `THIRDPARTY.md` には CIPIC HRTF Database の謝辞があるが、これは SDK の third-party 一覧にあるだけで、B のデータとして選んだという意味ではない。

#### 配布条件

HRIR データの再配布条件に完全に依存する。未確定のため、**判断できない**。FIR 畳み込みの Rust コードは自前なので、SDK のバイナリ配布の条件（A の third-party notice）は発生しない。

#### CPU・メモリ

- CPU: **未測定**（直接 FIR の演算量は上の式のみ）
- メモリ: **未測定**
- 初期化時間: **未測定**

#### 統合工数

数値の見積もりは持っていない。A より増える作業は次のとおり。

- HRIR データの選定とライセンス確認。
- 事前変換ツール（SOFA 読込、リサンプル、FIR 書出し）。
- 畳み込みと球面三角形補間の実装と、境界の扱い。
- 必要なら partitioned FFT への切替（#22）。
- 定位品質の試聴評価。

#### 採用理由と棄却理由

採用理由（B に移る理由）:

- SDK のバイナリに依存しない。Rust だけで完結する。
- arm64 の配布やコード署名の問題を、SDK の slice に左右されない形で扱える。

棄却理由（A が Go なら B を実装しない理由）:

- 独自 DSP の保守（補間、tail、畳み込みの最適化）を抱える。
- データの選定とライセンス確認が先に必要で、工数が A より大きい。
- 動作証拠も測定値もない。

## 4. 決定

条件付き決定として次を記録する。

| 条件 | 結果 |
|---|---|
| #18 の smoke が Go | A を採用（Accepted）に更新する。B の本実装はしない |
| #18 の smoke が Conditional | 動作はするが、配布や性能に限定された追跡課題が残る。開発 PoC は進めてよい。未確認の素材の公開配布はしない。追跡課題を ADR に記録して、A を採用するか判断する |
| A が 2 開発日で Go に達しない | B の PoC（固定の左右・正面インパルス）に最大 2 開発日で移る。先にデータ選定とライセンス確認を完了する |
| A も B も No-Go | Gate A を停止し、阻害理由を残す。左右パンや人工 delay をHRTF 実装の代わりに合格させない |

再試行は、条件を変えたときだけ行う。実機を使えていない、またはログがない状態は「未検証」であり、成功とは扱わない。

## 5. 共通 interface（SDK にロックインしない境界）

エンジンの差は `spatial-dsp` の adapter の内部で吸収する。一般 API には、SDK 固有の型（`IPLAudioBuffer`、HRTF バッファ、SOFA など）を出さない。

adapter が満たす interface は `docs/AUDIO_PIPELINE.md`（#17）の `AudioProcessor` と同じである。

| 操作 | 契約（`docs/AUDIO_PIPELINE.md` の該当節） |
|---|---|
| `prepare(sample_rate, block_frames)` | 48,000 Hz 固定。`Created` からだけ呼べる（2 節） |
| `process(mono, left, right, params)` | 長さはすべて `block_frames`。planar、出力は L, R（3 節、4 節） |
| `flush(left, right)` | tail を `block_frames` ずつ出す。最大 `valid_frames` が有効（3 節、4 節） |
| `reset()` | 履歴と tail を消去し `Prepared` に戻す（2 節） |
| `timing()` | `latency_frames`（L）と `tail_frames`（T）を返す（3 節、5 節） |

エンジンごとの対応は次のとおり。

| interface | A（Steam Audio） | B（FIR） |
|---|---|---|
| `process` | `iplBinauralEffectApply` | 直接 FIR（必要なら partitioned FFT）で畳み込み |
| `flush` | 無音入力で `iplBinauralEffectApply` を呼び、残りを押し出す（4.8.1 の `iplBinauralEffectGetTail` は最終 block 末尾 B/4 の応答を欠くため使わない。#19 の実測） | FIR の履歴を無音入力で押し出す |
| `reset` | `iplBinauralEffectReset` | 履歴バッファを 0 にする |
| `tail_frames` | prepare 時に実測して固定する T（#19 では `GetTailSize − L`）。`iplBinauralEffectGetTailSize` は残量で処理につれ変わるため、T には使わず flush の残量確認だけに使う | `N - 1`（`N` は FIR のタップ数） |
| `latency_frames` | #19 の実測（`docs/AUDIO_PIPELINE.md` のテストケース 12） | 実装で決まる値。#19 と同じ方法で実測する |

`AudioProcessor` の契約の詳細（状態遷移、エラー、L と T の定義）は `docs/AUDIO_PIPELINE.md` が正本であり、この ADR では再定義しない。

## 6. #19 へ渡す確定 engine / data

現時点（提案の段階）の引き継ぎは次のとおり。**A が Go になるまでは、確定ではなく候補** である。

| 項目 | 値 |
|---|---|
| engine | Steam Audio C API 4.8.1（候補。#18 の smoke で Go なら確定） |
| 取得元 | <https://github.com/ValveSoftware/steam-audio/releases/tag/v4.8.1> |
| asset | `steamaudio_4.8.1.zip`（名前は URL から確認。asset 一覧は未確認） |
| zip の SHA-256 | `4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449`（自分で計算した値） |
| `lib/osx/libphonon.dylib` の SHA-256 | `7cedf26c7e1fdb378971989236c52af6723246226381f14da855a028f142f92c` |
| HRTF データ | Steam Audio の内蔵 HRTF（外部データは取らない） |
| 使う API | context、HRTF、binaural effect だけ。ゲームエンジンのプラグインは導入しない |
| 入力条件 | 48 kHz / mono / 1024 frames（offline）。live は 256 frames を初期値にする |
| 追加する crate | `steam-audio-sys`（#19 で追加。この PR では追加しない） |

#19 の PoC では、次を行う。

1. 配布物の SHA-256 を、この表の値と照合する（asset 名と hash を実装 PR で固定する）。
2. `docs/AUDIO_PIPELINE.md` のテストケース 12 の方法で、adapter の L と T を実測する。
3. 必要な third-party notice（`THIRDPARTY.md` と `LICENSE.md`）を同梱物に含める。

A が No-Go で B に移った場合、この表は B 用に書き換える。そのときは、HRIR のデータセット名、取得 URL、hash、再配布条件を先に固定する。

## 7. 未確定・未検証の項目

- A の macOS arm64 実機 smoke（#18）。arm64 slice の `dlopen`、初期化、2ch 出力、tail、解放。
- A の CPU、メモリ、初期化時間。
- B の CPU、メモリ、初期化時間（実装していないため全て未測定）。
- A の asset の全一覧と公式 checksum の有無。
- Apple Silicon の公式保証。リリースノートと C API の文書は確認した（`docs/spikes/steam-audio-arm64.md` の 4.1）。C API の配布物を保証する記述は見つかっていない。
- arm64 slice の IPP と Embree の同梱、コード署名の種類、notarization の状態。
- NOTICE と `TRADEMARK_RIGHTS.md` の内容。
- B の HRIR データ（データセット名、取得 URL、hash、再配布条件、測定点、左右順、サンプルレート、原点と軸）。
- 商用利用を含む法的判断。この ADR は法務の確認を経ていない。

## 8. 参照

- Steam Audio v4.8.1: <https://github.com/ValveSoftware/steam-audio/releases/tag/v4.8.1>
- Steam Audio v4.6.0（補足、内容は `docs/spikes/steam-audio-arm64.md` の 4.1）: <https://github.com/ValveSoftware/steam-audio/releases/tag/v4.6.0>
- Binaural effect の C API: <https://valvesoftware.github.io/steam-audio/doc/capi/binaural-effect.html>
- `docs/AUDIO_PIPELINE.md`（#17）
- `docs/spikes/steam-audio-arm64.md`（#18、別 PR で追加予定）
