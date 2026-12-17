## Why

Issue #11（Epic E-04 ASMR 専用 DSP・音質調整 v0.3）を詳細化する。HRTF による方向に加えて、囁き・タッピング・ブラッシングに要る近接感、ダイナミクス、音量の安全性を調整できるようにする。プリセットは忠実なバイノーラル録音の復元ではなく、聴感上の演出として扱う。

根拠は #11 本文の「実装仕様・決定事項（2026-10-28）」節を最優先とする。前提は #8 の出力 sample peak 制限（#73 で `audio-core` に移す）、#9 の距離 gain と位置の 20ms ramp、#10 の処理予算と live 経路、#17 の `latency_frames`/`tail_frames` 契約。

## 既に実装済みのもの（この change から除外）

main に EQ、limiter、reverb、preset の実装はない。次は既存のもの、または他の change で作るものを使う。

- `AudioProcessor` の prepare/process/flush 契約と `latency_frames`/`tail_frames`（`crates/audio-core`）
- HRTF の空間化（`crates/spatial-dsp`）
- 距離 gain と位置の 20ms ramp（E-02、#9）
- 出力の sample peak 制限 ±0.891251（#73 で `audio-core` に置く）
- 軌跡 JSON schema v1（E-02、`crates/trajectory`）

## What Changes

- 共通 DSP chain: input gain → mono EQ → 距離 gain → HRTF → 任意 stereo reverb → master gain → stereo-linked limiter → sample-peak guard。ファイルとライブで同じ順序
- EQ: low shelf 200Hz / high shelf 4kHz、各 -6〜+6dB、初期 0dB。NaN/不安定極の係数は拒否。変更は旧/新フィルタの 20ms crossfade、ゲインは 20ms ramp
- HRTF は 100% wet。一般の dry/wet は対象外。reverb だけ wet 0〜0.15、既定 0
- limiter: 左右共通 gain、ceiling -1dBFS、lookahead 5ms（240 frames）、release 50ms。最後に ±0.891251 guard、異常値はミュートとエラー
- lookahead の遅延を offline では出力時間軸から補償し、live では E2E 測定に加える。#17 の `latency_frames`/`tail_frames` 契約を拡張する
- reverb: 任意の軽量アルゴリズム。静的初期反射 1 種、tail 上限 2 秒、最終 200ms を fade して打ち切る。初期 OFF。IR の追加配布はしない
- preset schema v1: id/name/schema_version/position/trajectory/eq/reverb/master_gain_db を JSON で保存。未知 version・非 finite・範囲外を拒否。録音パスとデバイス ID は含めない
- 同梱 preset: Whisper、Tapping、Brushing、Orbit。すべて master -12dB、limiter 有効
- 近接感 PoC（左右耳元は方位 ±90°/距離 0.2m）と、ノイズ除去 Spike（ゲートの自前 PoC と無処理の比較記録。製品には入れない）

## Capabilities

### New Capabilities
- `dsp-chain`: 共通の処理順序、ファイルとライブでの共用、遅延と tail の契約の拡張
- `asmr-effects`: EQ、ゲインの ramp、reverb
- `output-limiter`: stereo-linked limiter と最終 guard
- `asmr-preset`: preset schema v1 と同梱 preset
- `effect-evaluation`: 近接感 PoC、ノイズ除去 Spike、コストと限界の記録

### Modified Capabilities
なし

## Impact

- 新しい crate `crates/effects`（dsp_core に属する）と `crates/preset`（新しい component `preset`）。ルート `Cargo.toml` の members に足し、`Cargo.lock` が更新される
- `audio-core` の `latency_frames`/`tail_frames` 契約を拡張する（chain 全体の遅延と tail を合算する）
- `vc-render`（E-01）と `live-audio`（E-03）が chain を使うようにする
- preset の保存先と UI は E-05（#12）の範囲。この change は schema と読み書きの API までを作る
- Out of Scope: 個人 HRTF 測定、AI による方向推定、マルチソース分離、ASMR としての効能保証、true-peak と聴覚保護の保証、AI モデルや外部ノイズ除去 SDK
