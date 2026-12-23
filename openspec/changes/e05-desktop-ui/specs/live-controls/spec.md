## ADDED Requirements

### Requirement: デバイス選択
システムは入力と出力の host・sample rate・チャンネル数を選べ、権限と再接続の状態を表示しなければならない（SHALL）。対応外のデバイスを選んだとき、理由を表示しなければならない（SHALL）。

#### Scenario: 対応外のデバイス
- **WHEN** 48kHz に対応しない出力デバイスを選ぶ
- **THEN** Start できず、理由が表示される

#### Scenario: サンプルレートで ch 数が違う入力
- **WHEN** 44.1kHz では 8ch、48kHz では 2ch の入力デバイスを選ぶ
- **THEN** 選べるのは ch1 と ch2 だけである

#### Scenario: 選んだデバイスがなくなる
- **WHEN** 開始に使ったデバイスが一覧からなくなる
- **THEN** 別のデバイスに置き換えず、選び直すまで Start できない

### Requirement: Live の開始と停止
システムは UI から Live を開始・停止できなければならない（SHALL）。二重の Start でストリームを重ねてはならない（MUST NOT）。アプリ終了時は処理を止めなければならない（SHALL）。

#### Scenario: 二重 Start
- **WHEN** Running 中に start_live を呼ぶ
- **THEN** エラーが返り、ストリームは 1 つのまま

#### Scenario: アプリの終了
- **WHEN** Live 中にアプリを終了する
- **THEN** 入力と出力の stream と DSP worker が止まる

### Requirement: 開始時のミュート
システムは Live の開始直後の出力をミュートし、利用者の明示の操作でだけ解除しなければならない（SHALL）。

#### Scenario: 解除
- **WHEN** Running 中に「ミュートを解除」を押す
- **THEN** set_live_muted が呼ばれ、解除まで無音だった出力に音が出る

### Requirement: 変換との排他
システムは変換の実行中に Live を始めてはならず、Live の実行中に変換を始めてはならない（MUST NOT）。確認と記録の間に他方が始まってはならない（MUST NOT）。

#### Scenario: Live 中の変換
- **WHEN** Live の開始中か実行中に start_render を呼ぶ
- **THEN** code が `live_running` のエラーが返る

#### Scenario: 変換中の Live
- **WHEN** 変換の実行中に start_live を呼ぶ
- **THEN** code が `render_busy` のエラーが返り、stream は開かれない

### Requirement: HRTF のない Live
システムは HRTF エンジンのないビルドで、代替の処理で Live を動かしてはならない（MUST NOT）。`hrtf_unavailable` で失敗しなければならない（SHALL）。

#### Scenario: HRTF がない
- **WHEN** steam-audio feature なしのアプリで start_live を呼ぶ
- **THEN** code が `hrtf_unavailable` のエラーが返り、stream は開かれない

### Requirement: 位置・仰角・距離の操作
システムは上面図と角度の数値入力、仰角と距離のスライダーを提供しなければならない（SHALL）。矢印キーで 1°、Shift で 10°、距離は 0.1m 刻みで動かなければならない（SHALL）。検証は #9 と同じ範囲でなければならない（SHALL）。

#### Scenario: マウスとキーボードの一致
- **WHEN** 上面図で右（90°）を指定し、次に数値で 90 を入力する
- **THEN** 両者は同じ Params になり、音は右に定位する

### Requirement: 停止中の Live の操作
システムは Live が実行中でない間、Live 画面の位置の操作を無効にしなければならない（SHALL）。

#### Scenario: 停止中
- **WHEN** Live が停止している状態で Live 画面の上面図を押す
- **THEN** 値は変わらず、set_parameters は呼ばれない

#### Scenario: キーボードで方位角を動かす
- **WHEN** 上面図のスライダーにフォーカスして右矢印を押し、続けて Shift と右矢印を押す
- **THEN** 方位角は 1° 進み、さらに 10° 進む

### Requirement: 仰角と距離の範囲外
システムは範囲外の仰角と距離を、command のエラーで拒否しなければならない（SHALL）。画面は入力した値を書き換えてはならない（MUST NOT）。

#### Scenario: 距離 0m
- **WHEN** 距離に 0 を入力する
- **THEN** 値は 0 のまま表示され、範囲が示され、set_parameters は `invalid_position` を返す

### Requirement: レベル表示
システムは入力と出力の RMS・peak とクリップ警告を最大 20Hz で表示しなければならない（SHALL）。無信号は -∞dBFS と表示し、NaN を表示してはならない（MUST NOT）。メーターの更新が DSP をブロックしてはならない（MUST NOT）。

#### Scenario: 無信号
- **WHEN** 入力が無音
- **THEN** メーターは -∞dBFS を表示する

#### Scenario: クリップ
- **WHEN** 入力が full scale に達する
- **THEN** 消すまで残るクリップ警告が表示される

#### Scenario: 送信の上限
- **WHEN** Live が 1 秒間実行される
- **THEN** levels は 20 件以下で、停止中は送られない

### Requirement: エラーの案内
システムはマイク拒否に OS 設定の案内、デバイス切断に再選択と明示的な Start、SDK 欠如に診断コードを表示しなければならない（SHALL）。

#### Scenario: デバイス切断
- **WHEN** Live 中に入力デバイスを外す
- **THEN** 状態が停止に移り、再選択と Start を促す表示が出る

#### Scenario: マイクの拒否
- **WHEN** start_live が `permission_denied` で失敗する
- **THEN** OS の設定でマイクを許可する案内が表示される

#### Scenario: 権限がないのに無音になる
- **WHEN** 開始してから入力の値がずっと 0
- **THEN** 拒否と断定せずに、権限の確認を促す

#### Scenario: SDK 欠如
- **WHEN** HRTF エンジンのないアプリで Settings を開く
- **THEN** 診断コード `hrtf_unavailable` が表示される

### Requirement: Live を含まないビルド
システムは feature `live` を無効にしたビルドで、Live 画面を出してはならず、Live の command を登録してはならず、Live の event を送ってはならない（MUST NOT）。v1.0 の配布物は無効でビルドし、マイクの権限を付けてはならない（MUST NOT）。

#### Scenario: command がない
- **WHEN** Live を無効にしたアプリで start_live を呼ぶ
- **THEN** command が見つからない失敗になる

#### Scenario: 配布物の指定
- **WHEN** 配布の workflow を検査する
- **THEN** feature `live`、マイクの用途の説明、entitlement のどれも指定されていない
