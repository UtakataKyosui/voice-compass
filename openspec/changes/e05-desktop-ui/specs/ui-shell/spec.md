## ADDED Requirements

### Requirement: 4 画面のナビゲーション
システムは Live / File / Presets / Settings の画面を提供し、起動時に File 画面を表示しなければならない（SHALL）。Live 画面は feature `live` を有効にしたビルドだけで出さなければならない（SHALL）。greet とロゴの雛形画面を残してはならない（MUST NOT）。

#### Scenario: 起動
- **WHEN** Live を有効にしたアプリを起動する
- **THEN** File 画面が表示され、4 画面へのナビゲーションが見える

#### Scenario: v1.0 の起動
- **WHEN** Live を無効にしたアプリを起動する
- **THEN** File 画面が表示され、ナビゲーションは File、Presets、Settings の 3 つになる

### Requirement: 画面の移動とフォーカス
システムは表示するすべての画面へ Tab と Enter/Space だけで移動できなければならない（SHALL）。移動したら移動先の見出しにフォーカスを移し、ナビゲーションは現在の画面を支援技術に伝えなければならない（SHALL）。起動直後はフォーカスを移してはならない（MUST NOT）。

#### Scenario: キーボードで画面を移動する
- **WHEN** Tab で Settings のナビゲーション項目に移り、Enter か Space を押す
- **THEN** Settings 画面が表示され、その見出しがフォーカスを持ち、Settings の項目だけが現在の画面として示される

### Requirement: 未対応の機能の表示
システムはまだ動かない機能を「未対応」と示さなければならない（SHALL）。動くように見える操作を有効な状態で置いてはならない（MUST NOT）。

#### Scenario: 未実装の項目
- **WHEN** 機能が未実装の項目を開く
- **THEN** 「未対応」の表示があり、その項目に有効な操作部品はない

### Requirement: Settings の項目
システムは Settings に入力と出力の既定デバイス、SDK の診断コード、ログの場所の項目を置かなければならない（SHALL）。値を得られない項目は「未対応」と示さなければならない（SHALL）。

#### Scenario: 値がまだ得られない
- **WHEN** ログをファイルに書かないアプリで Settings を開く
- **THEN** 4 つの項目が表示され、ログの場所には値の代わりに「未対応」が出る

### Requirement: キーボード操作
システムはキーボードだけで File の変換・取消・保存先の指定、Live の開始と停止に到達できなければならない（SHALL）。

#### Scenario: キーボードだけで変換
- **WHEN** マウスを使わずに入力ファイルと保存先を選び、変換を開始して取り消す
- **THEN** すべての操作に Tab と Enter/Space で到達でき、状態が Cancelled になる
