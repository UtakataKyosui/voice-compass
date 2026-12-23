## 1. テスト（dsp-quality-tests、audio-regression）

- [x] 1.1 DSP の数値テストを固定 fixture で足す（07-01、#101）
- [ ] 1.2 baseline を同梱した音響回帰テストを作る（07-02、#102）

## 2. 計測（resource-soak）

- [ ] 2.1 CPU・メモリ・headroom の計測を記録する（07-03、#103。道具、手順、書式、container の参考値は作成済み。基準実機は未実測）
- [ ] 2.2 60 分 soak と停止/開始・切断・スリープ復帰の試験を記録する（07-04、#104）（手順、判定の道具、fake の試験、書式は作成済み。基準実機は未実測）

## 3. 配布（macos-package、license-audit）

- [ ] 3.1 package.yml に macOS arm64 を足し、署名と notarization の口を作る（07-05、#105）
- [x] 3.2 license 台帳と THIRD_PARTY_NOTICES を作る（07-06、#106）
- [ ] 3.3 libphonon.dylib を .app と CLI archive に同梱して署名し、実機で読み込みを確かめる（07-09、#116）
- [ ] 3.4 Developer ID 署名、notarization、staple を資格情報のある run で通す（07-10、#117）

## 4. docs と判定（user-docs、release-gate）

- [ ] 4.1 利用者向け docs を書く（07-07、#107。docs は作成済み。人による初回導入の確認は未実測）
- [x] 4.2 release checklist と version 方針を作る（07-08、#108）
