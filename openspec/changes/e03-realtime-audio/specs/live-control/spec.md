## ADDED Requirements

### Requirement: バージョン付きの一括 snapshot
システムは位置・音量などの設定を 1 つの snapshot にまとめ、バージョン番号を付けて bounded SPSC で DSP worker に送らなければならない（SHALL）。設定の各値を個別の atomic で更新してはならない（MUST NOT）。

#### Scenario: 位置と音量の同時変更
- **WHEN** 制御側が方位と音量を同時に変える
- **THEN** DSP worker は新しい方位と古い音量の組み合わせを適用しない

### Requirement: 最新値への coalesce
システムは制御側で未送信の snapshot を最新値にまとめ、queue が満杯でも制御側をブロックしてはならない（MUST NOT）。

#### Scenario: 連続した位置更新
- **WHEN** 制御側が 1ms ごとに位置を 100 回更新する
- **THEN** 制御側はブロックせず、DSP worker は最後に送られたバージョンを適用する

### Requirement: ブロック境界での適用
システムは DSP worker が block の先頭でだけ snapshot を適用しなければならない（SHALL）。

#### Scenario: block の途中の更新
- **WHEN** block の処理中に新しい snapshot が届く
- **THEN** その block は前の snapshot のまま処理し、次の block から新しい値を使う
