## ADDED Requirements

### Requirement: 計測の記録
CPU、メモリ、バッファ、リアルタイム headroom の計測は OS/CPU/RAM/機器/commit とともに `docs/benchmarks/` に記録しなければならない（SHALL）。未測定の項目を合格と書いてはならない（MUST NOT）。

#### Scenario: 記録の項目
- **WHEN** 基準機で計測する
- **THEN** 記録に端末情報と commit が書かれる

#### Scenario: 取得できない項目
- **WHEN** OS、CPU、RAM、commit のどれかを取得できない
- **THEN** 空欄にせず、取得できない理由を書く

#### Scenario: warm-up の除外
- **WHEN** 計測を集計する
- **THEN** CPU、RSS、queue 深さ、ドロップアウトは warm-up の後の読み取りだけから求める

#### Scenario: 実機でない環境
- **WHEN** 実機のない環境で fake の機器を使って測る
- **THEN** 値は参考値として記録し、基準実機の欄は未実測のままにする

### Requirement: 60 分 soak
基準機で 60 分 soak を行い、crash = 0、warm-up 後の dropout = 0、5 分〜60 分の RSS 増加 ≤ 20MiB を目標として記録しなければならない（SHALL）。停止/開始 20 回、デバイス切断、権限拒否、スリープ復帰を試さなければならない（SHALL）。未達なら原因を直すか ADR で判定する。

#### Scenario: RSS 増加
- **WHEN** 60 分後の RSS 増加が 20MiB を超える
- **THEN** allocator の一時増加と継続リークを分けて記録し、解消か ADR まで gate を保留する

#### Scenario: 短い実行
- **WHEN** 60 分に満たない実行で、停止もドロップアウトも RSS の超過もない
- **THEN** 合格ではなく未判定にする

#### Scenario: warm-up 後のドロップアウトと停止
- **WHEN** warm-up の後にドロップアウトがあるか、終了時に Running でない
- **THEN** 不合格にする

#### Scenario: 切断、権限拒否、時刻の飛び
- **WHEN** 切断か権限拒否が起きるか、callback のないまま 100ms 以上の時刻が経つ
- **THEN** 停止して原因を報告し、利用者が開始するまで再生しない
