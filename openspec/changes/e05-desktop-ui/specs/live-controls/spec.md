## ADDED Requirements

### Requirement: デバイス選択
システムは入力と出力の host・sample rate・チャンネル数を選べ、権限と再接続の状態を表示しなければならない（SHALL）。対応外のデバイスを選んだとき、理由を表示しなければならない（SHALL）。

#### Scenario: 対応外のデバイス
- **WHEN** 48kHz に対応しない出力デバイスを選ぶ
- **THEN** Start できず、理由が表示される

### Requirement: Live の開始と停止
システムは UI から Live を開始・停止できなければならない（SHALL）。二重の Start でストリームを重ねてはならない（MUST NOT）。アプリ終了時は処理を止めなければならない（SHALL）。

#### Scenario: 二重 Start
- **WHEN** Running 中に start_live を呼ぶ
- **THEN** エラーが返り、ストリームは 1 つのまま

### Requirement: 位置・仰角・距離の操作
システムは上面図と角度の数値入力、仰角と距離のスライダーを提供しなければならない（SHALL）。矢印キーで 1°、Shift で 10°、距離は 0.1m 刻みで動かなければならない（SHALL）。検証は #9 と同じ範囲でなければならない（SHALL）。

#### Scenario: マウスとキーボードの一致
- **WHEN** 上面図で右（90°）を指定し、次に数値で 90 を入力する
- **THEN** 両者は同じ Params になり、音は右に定位する

### Requirement: レベル表示
システムは入力と出力の RMS・peak とクリップ警告を最大 20Hz で表示しなければならない（SHALL）。無信号は -∞dBFS と表示し、NaN を表示してはならない（MUST NOT）。メーターの更新が DSP をブロックしてはならない（MUST NOT）。

#### Scenario: 無信号
- **WHEN** 入力が無音
- **THEN** メーターは -∞dBFS を表示する

### Requirement: エラーの案内
システムはマイク拒否に OS 設定の案内、デバイス切断に再選択と明示的な Start、SDK 欠如に診断コードを表示しなければならない（SHALL）。

#### Scenario: デバイス切断
- **WHEN** Live 中に入力デバイスを外す
- **THEN** 状態が停止に移り、再選択と Start を促す表示が出る
