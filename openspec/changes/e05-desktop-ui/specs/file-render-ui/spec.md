## ADDED Requirements

### Requirement: CLI と UI が同じ変換を使う
システムはオフライン変換を `crates/offline-render` にまとめ、vc-render と desktop_shell の両方がこれを使わなければならない（SHALL）。変換は進捗を通知し、処理 block の境界と出力の確定の直前で取消を受け付けなければならない（SHALL）。

#### Scenario: block 境界での取消
- **WHEN** 途中経過を受け取る関数が中止を返す
- **THEN** 変換は取消として終わり、既存の出力、位置ログ、軌跡の写しは変わらず、一時ファイルは残らない

#### Scenario: vc-render の挙動
- **WHEN** 切り出しの後に vc-render のテストを実行する
- **THEN** 引数、終了コード、出力が変わっていない

### Requirement: 変換ジョブ
システムは dialog で入力と保存先を選び、方向を設定して変換を開始できなければならない（SHALL）。start_render は job_id を即返し、変換は worker で行わなければならない（SHALL）。同時に走る render は 1 件で、live 中の render は拒否しなければならない（SHALL）。

#### Scenario: 長いファイル
- **WHEN** 60 分の WAV を変換する
- **THEN** 変換中も画面を操作でき、進捗が見える

#### Scenario: live 中の render
- **WHEN** Live が Running のときに start_render を呼ぶ
- **THEN** エラーが返り、render は始まらない

#### Scenario: HRTF のないビルド
- **WHEN** `steam-audio` を含まないアプリで変換を始める
- **THEN** 状態は Failed、code は `hrtf_unavailable` で、出力は作られない

#### Scenario: 書くファイル
- **WHEN** 軌跡 JSON を指定して変換する
- **THEN** 作るのは出力の WAV だけで、位置ログと軌跡の写しは書かない

### Requirement: 移動テンプレート
システムは左→右、右→左、頭の周りの周回、耳元の往復のテンプレートから軌跡 schema v1 を作り、変換ジョブに渡せなければならない（SHALL）。長さ、距離、仰角、回数をキーボードで変えられ、作った軌跡を JSON に書き出せなければならない（SHALL）。

#### Scenario: テンプレートで変換
- **WHEN** 左から右へのテンプレートで変換を始める
- **THEN** 正面を通って左から右へ動く軌跡が変換ジョブに渡る

#### Scenario: 上書きを指定していない書き出し
- **WHEN** 既にある `.json` を保存先にして書き出す
- **THEN** `output_exists` になり、ファイルは変わらない

### Requirement: 書き出した WAV の表示
システムは完了した変換の表示から、出力を Finder で表示できなければならない（SHALL）。表示できるのは完了した変換ジョブの出力だけで、UI からパスを受け取ってはならない（MUST NOT）。

#### Scenario: 完了していない job
- **WHEN** 失敗か取消で終わった job、または知らない job の表示を頼む
- **THEN** `unknown_job` になり、何も表示しない

### Requirement: 状態と取消
システムは render の状態を Idle/Running/Completed/Cancelled/Failed で表さなければならない（SHALL）。取消は次の処理 block 境界で受け付け、writer の終了後に Cancelled を通知しなければならない（SHALL）。取消では一時ファイルを破棄し、既存の出力ファイルを変えてはならない（MUST NOT）。

#### Scenario: 取消
- **WHEN** 既存の出力パスを指定した変換を途中で取り消す
- **THEN** 状態は Cancelled、既存の出力は変わらず、一時ファイルは残らない
