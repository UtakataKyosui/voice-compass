## Context

- 根拠は Issue #11 の「実装仕様・決定事項（2026-10-28）」節
- 処理は 48kHz、block 256 frames（E-03）。入力は mono、HRTF の後は stereo
- `AudioProcessor` は prepare/process/flush と `latency_frames`/`tail_frames` を持つ（#17、`crates/audio-core`）
- 出力の sample peak 制限 ±0.891251 は #73 で `audio-core` に置く
- E-03 の live 経路は DSP worker で processor を block 単位に呼ぶ（e03-realtime-audio の D2）

## Goals / Non-Goals

**Goals:**
- ファイルとライブで同じ順序の DSP chain を 1 つの実装で提供する
- 極端な設定、急な切替、無音、インパルスでも finite で、sample peak が 0.891252 以下
- preset を保存して読み戻し、同じ設定と同じ出力（許容誤差 1e-6）を再現する
- 各エフェクトのコスト、音質上のトレードオフ、限界を記録する

**Non-Goals:**
- 一般の dry/wet、true-peak 制御、聴覚保護の保証
- ノイズ除去の製品機能、AI モデル、外部 SDK
- preset の保存先と UI（E-05、#12）

## Decisions

### D1. エフェクトは新しい crate `crates/effects` に置く（承認済み）
EQ、gain ramp、reverb、limiter、guard と chain の組み立てを `crates/effects` に置き、component は `dsp_core` に含める。`audio-core` の `AudioProcessor` 契約を使い、`vc-render` と `live-audio` の両方から使う。#11 は crate 構成を定めていない。
- 却下: `audio-core` に入れる案。契約と実装が同じ crate に混ざる
- 却下: `spatial-dsp` に入れる案。Steam Audio への依存がエフェクトにも及ぶ

### D2. preset は新しい crate `crates/preset` に置く（承認済み）
preset schema v1 の JSON の読み書きと検証を `crates/preset`（component `preset`）に置く。DSP コアに serde_json を持ち込まない（e02-spatial-trajectory の D1）。preset の trajectory は E-02 の軌跡 schema v1 をそのまま使い、検証は `trajectory` crate に任せる。
- 却下: `trajectory` crate に入れる案。crate の責務が広がる

### D3. chain の順序を 1 か所で固定する
input gain → mono EQ → 距離 gain → HRTF → 任意 stereo reverb → master gain → stereo-linked limiter → sample-peak guard（#11）。順序は chain の型が決め、呼び出し側（CLI、live）は並べ替えられない。HRTF は 100% wet で、wet を調整できるのは reverb だけ（0〜0.15、既定 0）。

### D4. パラメータ変更は block 境界で受け取り、20ms で移す
ゲインは 20ms（960 frames）の ramp、EQ は旧/新フィルタの 20ms crossfade（#11）。係数が NaN か不安定極になる設定は適用前に拒否し、旧設定を保つ。

### D5. limiter は stereo-linked、最後に guard
左右共通の gain で、ceiling -1dBFS、lookahead 240 frames、release 50ms（#11）。その後に ±0.891251 の guard を掛け、NaN/Inf などの異常値は出力をミュートしてエラーを返す。limiter は true-peak や聴覚保護を保証する機能として扱わない。

### D6. 遅延と tail は chain 全体で合算する
chain の `latency_frames` は各段の和（limiter の 240 を含む）、`tail_frames` は HRTF と reverb（上限 2 秒）の tail と lookahead から決める。offline は出力時間軸から latency を差し引いて補償し、live は E2E 測定（#10）に加える。#17 の契約を拡張する。

### D7. reverb は軽量なアルゴリズムで、tail を打ち切る
静的な初期反射パターン 1 種と残響 tail を分け、tail は上限 2 秒、最後の 200ms を fade して打ち切る（#11）。初期 OFF。IR の追加配布はしない。

### D8. preset schema v1
フィールドは id/name/schema_version/position/trajectory/eq/reverb/master_gain_db（#11）。未知の version、非 finite、範囲外は拒否する。録音パスとデバイス ID は含めない。同梱 preset の値を聴感評価で変えるときは version を上げる。

## Risks / Trade-offs

- limiter の lookahead 240 frames（5ms）が live の E2E 遅延に加わる。E-03 の目標 p95 30ms に収まらない可能性がある
- reverb ON で処理費用が増える。#10 の性能条件を再評価する
- 過度なコンプレッションは ASMR の小音量ディテールを潰す。limiter は ceiling 付近だけで働くよう保守的にする
- 近接感は距離 gain と EQ の演出で、1m 未満の物理的な近接 HRTF は再現しない。UI と文書でそう示さない

## Open Questions

- shelf フィルタの形（slope または Q）と、係数の計算式
- limiter の attack（lookahead 内でどう gain を下げるか）
- reverb のアルゴリズム（例: FDN、Schroeder）と初期反射パターンの値
- preset の trajectory を JSON に埋め込むか、別ファイルを参照するか
- Orbit の 8 秒周回の具体的な軌跡（半径、仰角、方向）
- 「#10 の性能条件」の具体的な CPU 予算の数値
- 「操作中のクリックが許容範囲」の判定方法（数値基準か聴感か）
