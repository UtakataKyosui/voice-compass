## ADDED Requirements

### Requirement: バージョン付きの一括 snapshot
システムは位置・EQ・ゲインなどの設定を 1 つの snapshot にまとめ、バージョン番号を付けて bounded SPSC で DSP worker に送らなければならない（SHALL）。設定の各値を個別の atomic で更新してはならない（MUST NOT）。

#### Scenario: 位置と音量の同時変更
- **WHEN** 制御側が方位と音量を同時に変える
- **THEN** DSP worker は新しい方位と古い音量の組み合わせを適用しない

#### Scenario: 不正な値
- **WHEN** 制御側が非有限の値、範囲外の位置、-60〜0dB の外のゲイン、±6dB の外の EQ を指定する
- **THEN** 送らずにエラーを返し、DSP worker は直前の設定を使い続ける

#### Scenario: 移動中の連続性
- **WHEN** 位置の更新が続く
- **THEN** 適用する位置は 20ms の ramp で連続的に変わり、音は止まらない

### Requirement: 最新値への coalesce
システムは制御側で未送信の snapshot を最新値にまとめ、queue が満杯でも制御側をブロックしてはならない（MUST NOT）。

#### Scenario: 連続した位置更新
- **WHEN** 制御側が 1ms ごとに位置を 100 回更新する
- **THEN** 制御側はブロックせず、DSP worker は最後に送られたバージョンを適用する

### Requirement: ブロック境界での適用
システムは DSP worker が block の先頭でだけ snapshot を適用しなければならない（SHALL）。

#### Scenario: block の途中の更新
- **WHEN** block の処理中に新しい snapshot が届く
- **THEN** その block は前の snapshot のまま処理し、次の block から新しい目標への ramp を始める
