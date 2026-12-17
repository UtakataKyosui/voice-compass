## ADDED Requirements

### Requirement: 変換ジョブ
システムは dialog で入力と保存先を選び、方向を設定して変換を開始できなければならない（SHALL）。start_render は job_id を即返し、変換は worker で行わなければならない（SHALL）。同時に走る render は 1 件で、live 中の render は拒否しなければならない（SHALL）。

#### Scenario: 長いファイル
- **WHEN** 60 分の WAV を変換する
- **THEN** 変換中も画面を操作でき、進捗が見える

#### Scenario: live 中の render
- **WHEN** Live が Running のときに start_render を呼ぶ
- **THEN** エラーが返り、render は始まらない

### Requirement: 状態と取消
システムは render の状態を Idle/Running/Completed/Cancelled/Failed で表さなければならない（SHALL）。取消は次の処理 block 境界で受け付け、writer の終了後に Cancelled を通知しなければならない（SHALL）。取消では一時ファイルを破棄し、既存の出力ファイルを変えてはならない（MUST NOT）。

#### Scenario: 取消
- **WHEN** 既存の出力パスを指定した変換を途中で取り消す
- **THEN** 状態は Cancelled、既存の出力は変わらず、一時ファイルは残らない
