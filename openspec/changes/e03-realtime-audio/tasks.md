## 1. 基盤とデバイス（live-device）

- [x] 1.1 `crates/live-audio` を作り workspace に追加する（cpal、rubato、SPSC ring）（#61）
- [x] 1.2 デバイスの列挙（host/device、対応形式・レート・ch、既定デバイス）（#61）
- [x] 1.3 入力 stream: ch 選択（既定 ch1、平均化しない）、f32/i16/u16 の変換、対応外の拒否、入力レベルの観測（#62。実マイクは未実測）
- [x] 1.4 出力 stream: 2ch の出力、開始/停止/エラーの制御、無音と試験信号の再生（#63。実機の再生は未実測）

## 2. パイプライン（live-pipeline）

- [x] 2.1 bounded SPSC ring（容量 4096、起動前 512 蓄積）、overflow/underflow のカウンタ（#64）
- [x] 2.2 callback サイズの組み直しと、rubato によるクロック差の吸収（±1000ppm、急変制限）、±200ppm の 60 分仮想時間試験（#65）
- [x] 2.3 DSP worker で HRTF processor を block 256 で動かし、マイク→立体化→ヘッドホンを通す（#66。実機のマイクとヘッドホンは未実測）

## 3. 制御と安全（live-control、live-safety）

- [x] 3.1 バージョン付き snapshot と coalesce、block 境界での適用（#67。移動中の聞こえ方は未実測）
- [x] 3.2 状態機械、Faulted の条件、開始時ミュートと Unmute ramp、出力 peak 制限（#71。実機は未実測）
- [x] 3.3 切断・権限拒否・レート変更での安全停止と自動再生しないこと、停止/開始 20 回（#70。実機は未実測）

## 4. 測定と監査（live-measurement）

- [x] 4.1 RT 安全性の監査（allocation 検出、使用スレッド、最悪 block 時間）（#69。基準実機と macOS の SDK は未実測）
- [ ] 4.2 E2E 遅延の測定（128/256/512、100 回以上、p50/p95/max と記録項目）と 60 分実機試験のレポート（#68。測定の道具と手順は実装済み、実機の測定と 60 分試験は未実測）
