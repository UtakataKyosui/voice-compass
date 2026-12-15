import ael
import ael.impl
import ael.ref

ael.Interface("tauri_commands") {
    mechanism = "api"
    compatibility = "web_ui と desktop_shell は同じリリースで更新する。コマンド名と引数を変えるときは両側を同じ PR で直す"
    title = "Tauri コマンド"
    statement = "web_ui が invoke で呼び出し、desktop_shell が tauri::command として提供する IPC 境界。"
}

ael.Component("desktop_shell") {
    runtime = "tauri_rust_crate"
    title = "デスクトップシェル"
    statement = "Tauri 2 アプリを起動し、プラグインの登録と IPC コマンドの提供を受け持つ Rust crate（voice-compass / voice_compass_lib）。"
    implements = [ref.interface("tauri_commands")]
}

ael.Component("web_ui") {
    runtime = "react_webview"
    title = "Web UI"
    statement = "Vite+ でビルドし Tauri の WebView で動く React の画面。Rust 側の機能には Tauri コマンド経由でだけ触れる。"
    consumes = [ref.interface("tauri_commands")]
    forbids = [ael.Forbid(ref.component("desktop_shell")) {
        reason = "UI から Rust 実装や DSP/SDK を直接参照しない（Epic #7 のレビュー観点）。境界は tauri_commands の IPC だけにする。"
    }]
}

ael.Component("repo_automation") {
    runtime = "node_ci_script"
    title = "リポジトリ自動化"
    statement = "CI から呼ばれる判定スクリプト。Claude Code Plugin 追加だけの PR を自動マージ対象と判定する。"
}

ael.Operation(ref.component("repo_automation"), "classify_plugin_addition") {
    title = "プラグイン追加 PR の判定"
    statement = "PR の差分が .claude/settings.json の enabledPlugins に登録済みマーケットプレイスのプラグインを足すだけかを判定する。"
    pre = ["CI が PR の変更ファイル一覧と settings.json の前後の内容を渡す。"]
    post = [
        "env、マーケットプレイス、既存プラグインの変更や削除を含む差分は対象外と判定する。"
        "対象外と判定された PR は通常のレビューを待つ。"
    ]
}

ael.Decision("plugin_pr_auto_merge") {
    title = "プラグイン追加 PR の自動マージ"
    statement = "Claude Code Plugin を足すだけの PR は CI の auto-merge-plugin ジョブが自動でマージし、手動ではマージしない。"
    rationale = "設定の追加だけの PR にレビュー待ちを発生させないため。判定を狭く保ち、それ以外の変更は人のレビューに回す（AGENTS.md）。"
    governs = [ref.component("repo_automation").operation("classify_plugin_addition")]
}

impl.Bind(ref.component("desktop_shell")) {
    owns = [impl.glob("src-tauri/src/**"), impl.glob("src-tauri/build.rs")]
    code = [impl.symbol("run")]
}

impl.Bind(ref.interface("tauri_commands")) {
    code = [impl.symbol("greet", file = "src-tauri/src/lib.rs")]
}

impl.Bind(ref.component("web_ui")) {
    owns = [impl.glob("src/**")]
    code = [impl.symbol("App")]
}

impl.Bind(ref.component("repo_automation")) {
    owns = [impl.glob(".github/scripts/**")]
}

impl.Bind(ref.component("repo_automation").operation("classify_plugin_addition")) {
    code = [impl.file(".github/scripts/is-plugin-addition.mjs")]
}
