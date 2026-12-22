## ADDED Requirements

### Requirement: shelf EQ
システムは low shelf 200Hz と high shelf 4kHz を持ち、各ゲインは -6〜+6dB、初期値 0dB でなければならない（SHALL）。係数が NaN になる設定と不安定極になる設定は適用前に拒否し、旧設定を保たなければならない（SHALL）。

#### Scenario: 範囲外のゲイン
- **WHEN** low shelf に +7dB を指定する
- **THEN** 設定は拒否され、旧設定のまま処理が続く

#### Scenario: 最大 EQ
- **WHEN** 両 shelf を +6dB にしてインパルスと最大振幅の正弦波を処理する
- **THEN** 出力はすべて finite で、sample peak は 0.891252 以下

### Requirement: パラメータの滑らかな切替
システムはゲインの変更を 20ms で ramp し、EQ の変更を旧/新フィルタの 20ms crossfade で移さなければならない（SHALL）。変更は block 境界で受け取らなければならない（SHALL）。

#### Scenario: 急な切替
- **WHEN** 処理中に EQ を -6dB から +6dB に、ゲインを最小から最大に切り替える
- **THEN** 出力は finite で、切替は 960 frames で完了し、sample peak は 0.891252 以下

### Requirement: 軽量 reverb
システムは静的な初期反射パターン 1 種と残響 tail を持つ reverb を提供しなければならない（SHALL）。tail は reverb への入力が無音になってから 2 秒を上限とし、最後の 200ms を fade して打ち切らなければならない（SHALL）。初期状態は OFF でなければならない（SHALL）。

#### Scenario: tail の打ち切り
- **WHEN** reverb を ON にしてインパルスを処理する
- **THEN** 2 秒後以降の出力は 0 で、最後の 200ms は単調に下がる fade が掛かる

#### Scenario: 初期状態
- **WHEN** 既定の設定で chain を作る
- **THEN** reverb は OFF で、`tail_frames` に reverb の tail は含まれない
