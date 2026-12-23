## ADDED Requirements

### Requirement: monitor と録音の分離
システムは monitor mute と record start/stop を別の操作として提供しなければならない（SHALL）。録音は Live が Running の間に開始と停止ができ、monitor の mute の状態と出力の値を変えてはならない（MUST NOT）。グローバル Stop か Faulted では全経路を止め、録音を finalize しなければならない（SHALL）。出力デバイスは 1 系統だけとする。

#### Scenario: Live の途中で録音する
- **WHEN** Running の途中で録音を始め、途中で止める
- **THEN** monitor の出力は録音しない場合と同じで、WAV には始めた後に処理した block だけが入る

#### Scenario: monitor に出る値と一致
- **WHEN** ミュートを解いた状態で録音し、出力された値と WAV を比べる
- **THEN** 録音の区間は sample 単位で一致する

#### Scenario: Running でないときの録音
- **WHEN** Live が Running でないときに録音を始める
- **THEN** 録音は始まらず、ファイルは作られない

#### Scenario: 停止で finalize
- **WHEN** 録音中にグローバル Stop をする
- **THEN** 録音は別の操作なしで finalize され、`<name>.wav` になる

#### Scenario: Faulted で finalize
- **WHEN** 録音中にライブ経路が Faulted になる
- **THEN** 録音は別の操作なしで finalize され、`.partial.wav` として残り、保存済み frames と中断の原因が通知される

### Requirement: ループの拒否
システムは既知の仮想ループバックデバイス（BlackHole 2ch など）を入力に選んだとき、それと同じデバイス ID を出力に選ぶことを拒否しなければならない（SHALL）。物理の全二重インターフェースで入出力が同じ ID のときは拒否してはならない（MUST NOT）。外部ループを自動検知できると表示してはならない（MUST NOT）。

#### Scenario: BlackHole を入出力に選ぶ
- **WHEN** 入力と出力に同じ BlackHole 2ch を選ぶ
- **THEN** `output_loop` エラーが返り、Live は始まらない

#### Scenario: 既定のデバイスがループになる
- **WHEN** デバイスを指定せず、OS の既定の入力と出力が同じ BlackHole 2ch である
- **THEN** `output_loop` エラーが返り、Live は始まらない

#### Scenario: 判定できない経路
- **WHEN** 入力と出力の ID が違うか、同じ ID が既知の一覧にない
- **THEN** この理由では拒否せず、ループがないとは表示しない

### Requirement: 仮想デバイスの往復の確認
システムは仮想ループバックデバイスの確認を、デバイスの名前ではなく観測で判定しなければならない（SHALL）。指定した ID の入力と出力を 48kHz、2ch で開き、無音、左だけ、右だけを順に送って、両方の callback が進むことと、送った側にだけ信号が届くことを確かめる。どれかを満たさないときは、正常と表示してはならない（MUST NOT）。

#### Scenario: 開けたが音が戻らない
- **WHEN** 名前が BlackHole 2ch のデバイスを開けるが、送った信号が入力に届かない
- **THEN** 左右とも届かないことが問題として報告される

#### Scenario: 左右の入れ替わりと混合
- **WHEN** 左へ送った信号が右に届くか、左右の両方に届く
- **THEN** 届かなかった側と、漏れた向きが報告される

#### Scenario: callback が進まない
- **WHEN** 入力か出力の callback が呼ばれない
- **THEN** 進まないことが報告され、信号の有無からは正常と判定しない

#### Scenario: 2ch で開けないデバイス
- **WHEN** 入力か出力が 48kHz の 2ch で開けない
- **THEN** stream を使わずに理由を返す

### Requirement: OBS の手順書
`docs/OBS.md` は Voice Compass output → BlackHole 2ch → OBS Audio Input Capture の経路、48kHz と stereo の設定、OBS のモニタを有線ヘッドホンへ出すこと、二重モニタを OFF にすること、検証した BlackHole/OBS/macOS の版と設定画面、未導入時の案内を含まなければならない（SHALL）。アプリは BlackHole を同梱・自動導入してはならない（MUST NOT）。

#### Scenario: 左右の確認
- **WHEN** 左のみ・右のみのテスト音を OBS で録画する
- **THEN** ch の逆転、mono 化、二重音がない

#### Scenario: 録画の判定
- **WHEN** 左だけ 3 回、右だけ 3 回の短い音の録音を判定する
- **THEN** 左右の入れ替わり、両側に出た音、音の数と長さと音量の違いが報告され、無音の録音は問題になる

#### Scenario: 物理インターフェースの入出力
- **WHEN** 物理のオーディオインターフェースを入力と出力の両方に選ぶ
- **THEN** 拒否されず、Live を始められる
