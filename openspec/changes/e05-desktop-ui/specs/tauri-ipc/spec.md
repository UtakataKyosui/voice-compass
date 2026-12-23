## ADDED Requirements

### Requirement: command と event の契約
システムは list_devices / start_live / stop_live / set_parameters / start_render / cancel_render / list_presets / save_preset / delete_preset の command と、engine_state / render_progress / levels / engine_error の event を提供しなければならない（SHALL）。全変更 command は検証済み DTO を受け取り、失敗時に `{code, message, retryable, details}` を返さなければならない（SHALL）。IPC で PCM を送ってはならない（MUST NOT）。

#### Scenario: 不正な位置
- **WHEN** 距離 0m で set_parameters を呼ぶ
- **THEN** 設定は適用されず、code と理由を含むエラーが返る

#### Scenario: 未知の schema
- **WHEN** 未知の schema_version を含む DTO を送る
- **THEN** command はエラーを返し、状態は変わらない

### Requirement: 動かない機能の失敗
システムは処理がまだない command を成功にしてはならない（MUST NOT）。引数を検証した後に `not_implemented` を返さなければならない（SHALL）。

#### Scenario: 実行していない Live の操作
- **WHEN** Live が停止している状態で set_parameters を呼ぶ
- **THEN** code が `live_not_running` のエラーが返り、成功にならない

#### Scenario: 引数は先に検証する
- **WHEN** 距離 0m で start_live を呼ぶ
- **THEN** code が `invalid_position` のエラーが返る

### Requirement: 送信頻度
システムは render_progress を最大 10Hz（完了・取消・失敗は即時）、levels を最大 20Hz で送らなければならない（SHALL）。UI は set_parameters を最大 30Hz で送り、間の変更は最新値に集約しなければならない（SHALL）。

#### Scenario: 進捗の間引き
- **WHEN** 60 分の WAV を変換する
- **THEN** render_progress の間隔は 100ms 以上で、完了の event は遅れずに届く

### Requirement: 契約テスト
システムは Rust の serde DTO を契約の正本とし、Rust と TypeScript が同じ JSON fixture を読む契約テストを持たなければならない（SHALL）。fixture は error、未知の schema、不正な位置を含まなければならない（SHALL）。

#### Scenario: fixture の一致
- **WHEN** Rust と TypeScript の契約テストを実行する
- **THEN** 両方が同じ fixture を同じ値として解釈する

### Requirement: 公開範囲の最小化
システムは dialog で選んだパスだけを Rust に渡さなければならない（SHALL）。汎用の shell コマンド実行と任意 URL のロードを公開してはならない（MUST NOT）。使わない capability を許可してはならない（MUST NOT）。

#### Scenario: shell の不許可
- **WHEN** capability の設定を確認する
- **THEN** shell の実行を許す権限が含まれない
