## ADDED Requirements

### Requirement: stereo-linked limiter
システムは左右共通の gain で動く limiter を持ち、ceiling -1dBFS、lookahead 240 frames、release 50ms でなければならない（SHALL）。左右を独立に圧縮してはならない（MUST NOT）。

#### Scenario: 定位の維持
- **WHEN** 左だけが ceiling を超える stereo 信号を入力する
- **THEN** 左右に同じ gain が掛かり、左右の振幅比は入力と同じ

### Requirement: 最終の sample peak guard
システムは limiter の後で ±0.891251 の guard を掛けなければならない（SHALL）。NaN/Inf などの異常値を検出したら出力をミュートし、エラーを返さなければならない（SHALL）。

#### Scenario: 無音とインパルス
- **WHEN** 無音とフルスケールのインパルスを処理する
- **THEN** 出力は finite で、sample peak は 0.891252 以下

#### Scenario: 異常値
- **WHEN** 段の途中で NaN が生じる
- **THEN** 出力はミュートされ、エラーが返る
