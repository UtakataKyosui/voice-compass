## Why

Issue #12（Epic E-05 Tauri デスクトップ操作 UI v0.4）を詳細化する。`src/App.tsx` の greet の雛形を Voice Compass の操作画面に置き換え、位置・距離・preset・ファイル変換・ライブデバイスを UI から制御できるようにする。DSP の実行スレッドと UI を密結合しない。

根拠は #12 本文の「実装仕様・決定事項（2026-10-28）」節を最優先とする。前提は E-01（#8）のオフライン変換、E-02（#9）の位置の検証、E-03（#10）のライブ経路と状態の Tauri event（e03-realtime-audio の D10）、E-04（#11）の preset schema v1 と同梱 preset。

## 既に実装済みのもの（この change から除外）

main の UI は greet の雛形だけで、E-05 のタスクで実装済みのものはない。次は既存のもの、または他の change で作るものを使う。

- Tauri 2 + React + Vite+ の基盤と shadcn 系の UI 部品（`src/components/ui`）
- dialog プラグイン（`tauri-plugin-dialog`）
- 位置の検証 `Params::validate`（E-02）、preset の読み書きと検証（E-04、`crates/preset`）
- ライブ経路の状態機械と安全停止（E-03、`crates/live-audio`）

## What Changes

- 画面: Live / File / Presets / Settings の 4 画面。起動画面は File。greet とロゴの画面を削除する
- Commands: list_devices / start_live / stop_live / set_parameters / start_render / cancel_render / list_presets / save_preset / delete_preset。greet を削除する
- 全変更 command は検証済み DTO を受け取り、`Result<T, {code, message, retryable, details}>` を返す。render は job_id を即返す
- Events: engine_state / render_progress / levels / engine_error。progress は最大 10Hz（完了・取消・失敗は即時）、levels は最大 20Hz、UI からの設定送信は最大 30Hz で最新値に集約
- Rust の serde DTO を契約の正本とし、TypeScript の型と共有 JSON fixture による契約テストを置く
- 重い処理は worker で行い、同時 render は 1 件、live 中の render は拒否する。IPC で PCM を送らない
- 位置 UI: 上面図と角度の数値、仰角/距離スライダー、矢印キー 1°（Shift で 10°）、距離 0.1m 刻み。検証は #9 と同じ
- preset は app-data 配下の JSON に一時ファイルと rename で保存する。同梱 preset は読み取り専用で複製して編集する。壊れた JSON は隔離する
- ファイルは dialog で選んだパスだけを Rust に渡す。shell と opener の公開をやめ、不要な capability を外す
- render の状態は Idle/Running/Completed/Cancelled/Failed。取消は次の block 境界で受け付け、writer の終了後に Cancelled を通知する
- エラー UX: マイク拒否は OS 設定の案内、切断は再選択と明示 Start、SDK 欠如は診断コード。メーターは無信号を -∞dBFS と表示する

## Capabilities

### New Capabilities
- `ui-shell`: 4 画面のナビゲーションとキーボード操作
- `tauri-ipc`: command/event の契約、エラー型、送信頻度、契約テスト、capability の最小化
- `live-controls`: デバイス選択、Live の開始と停止、位置/仰角/距離の操作、レベル表示、エラー UX
- `file-render-ui`: ファイル選択、変換ジョブの開始・進捗・取消
- `preset-store`: preset の保存先、原子的な保存、同梱 preset の扱い、破損 JSON の隔離

### Modified Capabilities
なし

## Impact

- `src-tauri`（desktop_shell）: command と event、render と live の worker、preset の保存。`crates/preset`、`crates/live-audio`、オフライン変換の処理を使う
- `src/`（web_ui）: 画面の全面的な置き換え
- 新しい crate `crates/offline-render`（component `offline_render`）。vc-render の変換ループを移し、vc-render と desktop_shell が使う。ルート `Cargo.toml` の members に足し、`Cargo.lock` が更新される
- `src-tauri/capabilities/default.json` と `src-tauri/Cargo.toml`（shell と opener のプラグインの削除）
- `.ael/system.k`: tauri_commands の Bind を greet から新しい command に移す
- Out of Scope: Electron や Web サーバーへの移植、本格的な DAW タイムライン、ヘッドトラッキング、型生成ツール
