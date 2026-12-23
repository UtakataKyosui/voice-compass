## 1. chain と遅延（dsp-chain）

- [x] 1.1 `crates/effects` を作り、共通 chain の順序と HRTF 100% wet、遅延と tail の合算、オフラインの補償を実装する（04-01、#74）
- [x] 1.2 ライブ経路の DSP worker を chain に通し、EQ と input/master gain を一括 snapshot に載せる（#74。実機の音と E2E 遅延は未実測）

## 2. エフェクト（asmr-effects、output-limiter）

- [x] 2.1 shelf EQ（200Hz/4kHz、±6dB、係数の検査）を実装する（04-02、#75）
- [x] 2.2 ゲインの 20ms ramp と EQ の 20ms crossfade を実装する（04-04、#77）
- [x] 2.3 stereo-linked limiter と最終 guard、異常値のミュートを実装する（04-05、#78）
- [x] 2.4 軽量 reverb（初期反射 1 種、tail 2 秒上限、200ms fade）を実装し、OFF/ON の tail 長と費用を #10 の条件と比べて記録する（04-06、#79）

## 3. preset（asmr-preset）

- [x] 3.1 `crates/preset` に schema v1 の読み書きと検証を実装する（04-08、#81）
- [x] 3.2 同梱 preset 4 種とサンプル WAV を作る（04-09、#82）

## 4. 評価（effect-evaluation）

- [ ] 4.1 近接感 PoC: 左右耳元の聴感比較と限界を記録する（04-03、#76）
- [x] 4.2 ノイズ除去 Spike: ゲート PoC と無処理を比較して記録する（04-07、#80）
