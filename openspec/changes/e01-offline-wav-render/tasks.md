## 1. audio-io crate

- [x] 1.1 `crates/audio-io` を作り workspace に追加する（hound 依存）
- [x] 1.2 WAV デコーダ: 48kHz/1ch/PCM16/float32 のストリーミング読み出しと、対応外形式・破損 header・NaN/Inf/範囲外・空入力のエラー（#42）
- [x] 1.3 WAV エンコーダ: 2ch float32 interleaved、一時ファイル → rename、`--overwrite`、同一パス拒否、RIFF 上限での中止（#43）

## 2. レンダリング

- [x] 2.0 AudioBuffer 型: frames×channels、sample_rate、interleaved/planar の所有権を型で表す（#41、01-01。`AudioProcessor` 契約（01-02）は E-00 で実装済み）
- [ ] 2.1 ブロック処理: 1024 frames の分割、padding、flush による tail、preserve/trim の長さ（#44）
- [x] 2.3 sample peak 制限を `audio-core` に置く（#73）
- [ ] 2.2 HRTF 処理の統合: 採用エンジンを `AudioProcessor` 越しに使い、ゲインとピーク制限、制限数の集計（#45）

## 3. CLI

- [ ] 3.1 `crates/voice-compass-cli`（`vc-render`）: `render` の引数、終了コード 0/2/3/4、stderr のエラー、stdout の JSON（#46）

## 4. 回帰テストと文書

- [ ] 4.1 回帰テスト: 境界長、不正入力と既存ファイル不変、60 分ストリーミングのメモリ、独立 header 検査、再現性（#47）
- [ ] 4.2 README/docs に v0.1 の使用手順、音声例、入力 hash・エンジン版・波形指標を記録する（#46）
