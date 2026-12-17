## ADDED Requirements

### Requirement: 4 画面のナビゲーション
システムは Live / File / Presets / Settings の 4 画面を提供し、起動時に File 画面を表示しなければならない（SHALL）。greet とロゴの雛形画面を残してはならない（MUST NOT）。

#### Scenario: 起動
- **WHEN** アプリを起動する
- **THEN** File 画面が表示され、4 画面へのナビゲーションが見える

### Requirement: キーボード操作
システムはキーボードだけで File の変換・取消・保存先の指定、Live の開始と停止に到達できなければならない（SHALL）。

#### Scenario: キーボードだけで変換
- **WHEN** マウスを使わずに入力ファイルと保存先を選び、変換を開始して取り消す
- **THEN** すべての操作に Tab と Enter/Space で到達でき、状態が Cancelled になる
