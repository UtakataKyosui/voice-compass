## 1. 基盤

- [x] 1.1 Cargo virtual workspace と `crates/audio-core` を作る（#15）
- [ ] 1.2 CI と package.yml を workspace 対応にする（#16）
- [ ] 1.3 `docs/AUDIO_PIPELINE.md` に PCM/DSP 仕様を書く（#17）
- [ ] 1.4 fixtures generator と manifest、ライセンス台帳を作る（#21）

## 2. HRTF 方式の判定

- [ ] 2.1 Steam Audio 4.8.1 の arm64 spike とログ（#18）
- [ ] 2.2 比較 ADR `docs/adr/0001-hrtf-engine.md`（#20）
- [x] 2.3 smoke を script にし、実 SDK の統合検査の job を CI に足す（#40。macOS arm64 の結果の記録は 2.1 と 3.x に残る）

## 3. PoC と測定

- [ ] 3.1 Rust HRTF 最小 PoC（#19）
- [ ] 3.2 DSP ベンチマーク（#22）
- [ ] 3.3 Gate A 判定を ADR に記録（#7）
