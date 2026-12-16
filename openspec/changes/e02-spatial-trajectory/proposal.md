## Why

Issue #9（Epic E-02 3D 定位・移動・距離制御 v0.1）を詳細化する。E-01（#8）の `vc-render` は固定方向のバイノーラル化しかできない。HRTF へ渡す音源方向を 3D 座標とキーフレームで指定し、左右・上下・前後に移動する音をオフラインで書き出せるようにする。距離による振幅減衰は、HRTF の近接モデルとは区別して扱う。

根拠は #9 本文の「実装仕様・決定事項（2026-10-28）」節を最優先とする。前提は #8 のオフラインレンダラー、#17 の座標と PCM の契約（`docs/AUDIO_PIPELINE.md`）、#21 のテスト信号。

## 既に実装済みのもの（この change から除外）

main の E-00 実装で次は済んでいる。この change では作り直さず、そのまま使う。

- 方位角・仰角から単位方向ベクトル `(cos(e)sin(a), sin(e), -cos(e)cos(a))` への変換（`crates/spatial-dsp/src/coords.rs` の `direction_from_angles`）と、6 方向・単位ベクトル・極点・±180 wrap・-190→170 のテスト（02-01 と 02-02 の大部分）
- 方位角の `[-180, 180)` への正規化（`audio_core::Params::normalized_azimuth_deg`）
- 仰角 `[-90, 90]` の範囲外と非 finite の拒否（`Params::validate`、黙って clamp しない）
- SDK の型への詰め替えを `steam_audio` module（adapter）だけに置く構成

## What Changes

- 距離の許可範囲を `[0.1, 10]` m に狭め、範囲外・0・NaN・Inf を拒否する（現状の `Params::validate` は `distance_m > 0` だけを検査している）
- 距離の振幅ゲイン `min(1, 1/distance_m)` を DSP に入れる。近接 HRTF、伝搬遅延、Doppler は実装しない
- キーフレームの軌跡 JSON（schema v1）の型、読み込み、検証を追加する。順不同・重複・負時刻・非 finite・先頭が 0 でない・ファイル終端より後のキーを、フィールドと理由付きで拒否する
- 位置の補間を追加する。方位は最短角度の線形補間（同距離 180° は正方向）、仰角と距離は線形、最終キー以降は保持
- 各 DSP block の先頭時刻（入力フレーム番号 / 48000）で位置を評価し、processor に渡す
- `vc-render render` に `--trajectory <json>` と、block ごとの適用位置ログの出力を追加する
- ライブの手動位置更新に使う 20ms の角度・距離 ramp を追加する（オフラインのキーフレームには追加 ramp をかけない）
- 聴感テスト用の固定出力（6 方向の静止音、4 秒の左→正面→右、背面跨ぎ、8 秒の周回）と評価票を用意する
- 定位の強みと限界を docs に書く

## Capabilities

### New Capabilities
- `spatial-position`: 位置（方位角・仰角・距離）の検査、距離ゲイン、block ごとの位置の DSP への反映、ライブ更新の ramp
- `trajectory`: 軌跡 JSON schema v1、検証とエラー報告、補間、block 先頭での評価
- `trajectory-render`: `vc-render` の `--trajectory`、位置ログ、聴感テスト用の固定出力と評価票、定位の限界の文書

### Modified Capabilities
なし（E-01 の `offline-render` は未アーカイブの change で定義中のため、ここでは `trajectory-render` として追加分だけを定義する）

## Impact

- `crates/audio-core`: `Params::validate` の距離範囲を変える。既存のテスト（`distance_m > 0` 前提）の更新が要る
- `crates/spatial-dsp`: 距離ゲインと ramp を processor の出力段に入れる
- 新しい crate `crates/trajectory`（JSON の読み込みに `serde` と `serde_json` が要る）。ルート `Cargo.toml` の members に足し、`Cargo.lock` が更新される
- `crates/voice-compass-cli`（E-01 で作る）に `--trajectory` とログ出力を足す。E-01 の #46 が先に入っている必要がある
- `docs/AUDIO_PIPELINE.md` の `Params` の距離の記述を更新する
- Out of Scope: 頭部追跡、視線センサー、個別 HRTF 測定、複数同時音源の分離、近接 HRTF、伝搬遅延、Doppler、HRTF 側の切替処理の検証（#19）
