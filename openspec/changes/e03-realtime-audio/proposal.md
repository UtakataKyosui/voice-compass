## Why

Issue #10（Epic E-03 リアルタイム音声処理 v0.2）を詳細化する。E-00〜E-02 の DSP コア（`audio-core`、`spatial-dsp`）はオフライン変換でしか使われていない。コンデンサマイクの入力を同じ HRTF DSP に通し、有線ヘッドホンへ安定して再生できるようにする。入出力の独立クロック、遅延、ドロップアウト、ハウリングと過大音量を、実測と安全停止で扱う。

根拠は #10 本文の「実装仕様・決定事項（2026-10-28）」節を最優先とする。前提は #8 の出力 sample peak 制限（`e01-offline-wav-render`）、#9 の位置と 20ms ramp（`e02-spatial-trajectory`）、#22 の DSP 単体計測、`docs/AUDIO_PIPELINE.md` の `AudioProcessor` 契約。

## 既に実装済みのもの（この change から除外）

main にリアルタイム経路の実装はない（cpal、rubato、ring buffer はどの crate にもない）。次は既存のものをそのまま使う。

- `AudioProcessor` の prepare/process/flush 契約と、block 先頭で `Params` をスナップショットする約束（`crates/audio-core`）
- 方向ベクトルの変換と Steam Audio adapter（`crates/spatial-dsp`）
- 位置の範囲検査と 20ms ramp（E-02 の #53、#57 で実装する）

## What Changes

- cpal による入出力デバイスの列挙（host、device、対応形式・レート・ch、既定デバイスの変化）
- 入力 stream: 選択した 1ch（既定 ch1、平均化しない）を f32/i16/u16 から f32 に変換して受け取る。それ以外の sample 型と 48kHz 非対応機器は開始前に拒否する
- 出力 stream: 2ch。callback サイズを固定値と仮定せず adapter で組み直す
- 入力 callback → bounded SPSC → 専用 DSP worker → bounded SPSC → 出力 callback の構成。両 ring は初期容量 4096 frames、出力起動前の蓄積目標 512 frames
- 出力クロック基準で、worker 内の rubato 非同期リサンプラーにより入力クロック差を吸収する（±1000ppm、急変を制限）
- overflow は新規サンプルを破棄、underflow はゼロ埋めし、それぞれカウントする。1 秒内に連続 10 callback の不足/超過、または 100ms の無進捗でミュートして Faulted にする
- 状態機械 Stopped→Starting→Running→Stopping→Stopped と Faulted。権限拒否・切断・レート変更は安全停止し、再接続しても自動再生しない
- 開始時ミュート、明示的な Unmute 後に -12dB から 20ms で ramp。出力 sample peak は #8 の制限を共用する
- 設定更新はバージョン付きの一括 snapshot を bounded SPSC で送り、audio 側はブロック境界で適用する
- RT 中（callback と DSP worker の処理）は allocation/lock/IO/ログを禁止し、カウンタだけを更新する
- E2E 遅延の測定（有線機器で p95 30ms を目標、p50/p95/max、100 回以上、記録項目を固定）と、±200ppm の合成クロック差の 60 分仮想時間試験

## Capabilities

### New Capabilities
- `live-device`: デバイスの列挙、対応形式の判定、入力 ch の選択、sample 型の変換
- `live-pipeline`: ring buffer と DSP worker、callback サイズの組み直し、クロック差の吸収、overflow/underflow の扱い
- `live-safety`: 状態機械、Faulted への遷移、開始時ミュートと ramp、出力 peak 制限、切断・権限拒否・レート変更での安全停止
- `live-control`: バージョン付き設定 snapshot のブロック境界での適用
- `live-measurement`: E2E 遅延と長時間安定性の測定・記録、RT 安全性の監査

### Modified Capabilities
なし

## Impact

- 新しい crate（D1 で場所を決める。cpal、rubato と SPSC ring の crate が要る）。ルート `Cargo.toml` の members に足し、`Cargo.lock` が更新される
- `crates/spatial-dsp` は変更しない想定。block 長 256 frames で `prepare` できることを確かめる
- #8 の sample peak 制限を共用するため、E-01 の制限処理を CLI から再利用できる場所に置く必要がありうる（Open Questions）
- UI 通知は E-05（#12）の範囲。この change は状態と原因を観測できる API までを作る
- Out of Scope: OBS 仮想入力、ファイル録音、ASMR プリセット、GUI の完成、48kHz 以外のレート変換、Bluetooth を合否対象にすること
