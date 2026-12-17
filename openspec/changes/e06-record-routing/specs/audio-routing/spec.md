## ADDED Requirements

### Requirement: monitor と録音の分離
システムは monitor mute と record start/stop を別の操作として提供しなければならない（SHALL）。グローバル Stop か Faulted では全経路を止め、録音を finalize しなければならない（SHALL）。出力デバイスは 1 系統だけとする。

#### Scenario: Faulted で finalize
- **WHEN** 録音中にライブ経路が Faulted になる
- **THEN** 録音は finalize され、保存済み frames が通知される

### Requirement: ループの拒否
システムは既知の仮想ループバックデバイス（BlackHole 2ch など）を入力に選んだとき、それと同じデバイス ID を出力に選ぶことを拒否しなければならない（SHALL）。物理の全二重インターフェースで入出力が同じ ID のときは拒否してはならない（MUST NOT）。外部ループを自動検知できると表示してはならない（MUST NOT）。

#### Scenario: BlackHole を入出力に選ぶ
- **WHEN** 入力と出力に同じ BlackHole 2ch を選ぶ
- **THEN** `output_loop` エラーが返り、Live は始まらない

### Requirement: OBS の手順書
`docs/OBS.md` は Voice Compass output → BlackHole 2ch → OBS Audio Input Capture の経路、48kHz と stereo の設定、OBS のモニタを有線ヘッドホンへ出すこと、二重モニタを OFF にすること、検証した BlackHole/OBS/macOS の版と設定画面、未導入時の案内を含まなければならない（SHALL）。アプリは BlackHole を同梱・自動導入してはならない（MUST NOT）。

#### Scenario: 左右の確認
- **WHEN** 左のみ・右のみのテスト音を OBS で録画する
- **THEN** ch の逆転、mono 化、二重音がない

#### Scenario: 物理インターフェースの入出力
- **WHEN** 物理のオーディオインターフェースを入力と出力の両方に選ぶ
- **THEN** 拒否されず、Live を始められる
