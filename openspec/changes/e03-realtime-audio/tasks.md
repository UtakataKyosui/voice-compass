## 1. 基盤とデバイス（live-device）

- [ ] 1.1 `crates/live-audio` を作り workspace に追加する（cpal、rubato、SPSC ring）。D1 の承認後
- [ ] 1.2 デバイスの列挙（host/device、対応形式・レート・ch、既定デバイス）（03-01）
- [ ] 1.3 入力 stream: ch 選択（既定 ch1、平均化しない）、f32/i16/u16 の変換、対応外の拒否、入力レベルの観測（03-02）
- [ ] 1.4 出力 stream: 2ch の出力、開始/停止/エラーの制御、無音と試験信号の再生（03-03）

## 2. パイプライン（live-pipeline）

- [ ] 2.1 bounded SPSC ring（容量 4096、起動前 512 蓄積）、overflow/underflow のカウンタ（03-04）
- [ ] 2.2 callback サイズの組み直しと、rubato によるクロック差の吸収（±1000ppm、急変制限）、±200ppm の 60 分仮想時間試験（03-05）
- [ ] 2.3 DSP worker で HRTF processor を block 256 で動かし、マイク→立体化→ヘッドホンを通す（03-06）

## 3. 制御と安全（live-control、live-safety）

- [ ] 3.1 バージョン付き snapshot と coalesce、block 境界での適用（03-07）
- [ ] 3.2 状態機械、Faulted の条件、開始時ミュートと Unmute ramp、出力 peak 制限（03-10 の前提として 3.3 と同じ Issue にまとめず、03-06 の後に置く）
- [ ] 3.3 切断・権限拒否・レート変更での安全停止と自動再生しないこと、停止/開始 20 回（03-10）

## 4. 測定と監査（live-measurement）

- [ ] 4.1 RT 安全性の監査（allocation 検出、使用スレッド、最悪 block 時間）（03-09）
- [ ] 4.2 E2E 遅延の測定（128/256/512、100 回以上、p50/p95/max と記録項目）と 60 分実機試験のレポート（03-08）
