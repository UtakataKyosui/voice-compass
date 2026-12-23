## Why

ライブで加工した音を WAV に録音し、OBS などへ送る導線がない（Issue #13）。仮想オーディオドライバは独自開発せず、既存の BlackHole 2ch を使う経路を実機で検証して手順にする。

## What Changes

- 新しい crate `crates/live-record` を足す。DSP worker から録音専用の bounded SPSC（96,000 stereo frames）で受け、writer thread で 48kHz stereo float32 WAV に書く
- 録音は `.part.wav` に書き、停止時に drain → finalize → rename する。異常時は `.partial.wav` として残し、保存済み frames と原因を通知する
- 60 分ごとに `name_001.wav` 形式の連番ファイルへ分割する
- monitor mute と record start/stop を別に制御する。グローバル Stop/Faulted で録音も finalize する
- 出力先の既存ファイルは既定で拒否する。上書きは明示指定のときだけで、元ファイルは finalize が成功するまで変えない
- 仮想入力と同じデバイスへの出力を、既知の ID が一致するときに拒否する
- `docs/OBS.md` に BlackHole 2ch と OBS の経路、検証した版、未導入時の案内を書く

## Capabilities

### New Capabilities
- `live-record`: ライブ録音の queue、writer、finalize、分割
- `record-export`: 保存形式、出力先、上書きの規則
- `audio-routing`: monitor と録音の分離、BlackHole/OBS の経路、ループの拒否
- `routing-failures`: 切断、overrun、容量不足、権限拒否の扱い

### Modified Capabilities
なし

## Impact

- 新しい crate: `crates/live-record`
- `crates/live-audio`（DSP worker の出力の受け口、ループの拒否）
- 新しい crate: `crates/live-capture`（live-audio と live-record の組み合わせ）
- `src-tauri`（録音 command と event）、`src/`（録音 UI）
- `docs/OBS.md`
