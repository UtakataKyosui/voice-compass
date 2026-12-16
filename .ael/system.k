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

# ---- E-00 で追加した DSP の crate（Issue #49）----

ael.Component("dsp_core") {
    runtime = "rust_library_crate"
    title = "DSP コア"
    statement = "audio-core と spatial-dsp。AudioProcessor 契約と HRTF 空間化を提供する。File IO、GUI、CLI には依存しない。"
    uses = [ael.Use(ref.component("steam_audio_sys")) {
        purpose = "spatial-dsp の feature steam-audio で、Steam Audio の binaural effect を safe な API に包む。"
    }]
    forbids = [
        ael.Forbid(ref.component("desktop_shell")) {
            reason = "DSP コアは GUI（Tauri）に依存しない。リアルタイム処理とオフライン変換の両方で再利用するため（Issue #8、#10）。"
        }
        ael.Forbid(ref.component("audio_io")) {
            reason = "Issue #8 の受け入れ条件「DSP コアは File IO/GUI へ依存しない」。E-03（#10）のリアルタイム処理で再利用するため。"
        }
        ael.Forbid(ref.component("render_cli")) {
            reason = "Issue #8: DSP コアは CLI に依存せず、CLI が DSP を呼ぶ向きに限る。"
        }
    ]
}

ael.Component("steam_audio_sys") {
    runtime = "rust_ffi_crate"
    title = "Steam Audio FFI"
    statement = "Steam Audio 4.8.1 の C API のうち binaural effect に必要な部分だけを手書きで宣言する FFI crate。safe な API は dsp_core の spatial-dsp が作る。"
    forbids = [ael.Forbid(ref.component("dsp_core")) {
        reason = "FFI の宣言は依存される側に限る。spatial-dsp が steam-audio-sys を使う向きだけを許す。"
    }]
}

impl.Bind(ref.component("dsp_core")) {
    owns = [impl.glob("crates/audio-core/**"), impl.glob("crates/spatial-dsp/**")]
}

impl.Bind(ref.component("steam_audio_sys")) {
    owns = [impl.glob("crates/steam-audio-sys/**")]
}

# ---- E-01 オフライン WAV のバイノーラル変換（OpenSpec change: e01-offline-wav-render、Issue #8）----
# spec-first: crate ができた時点で impl.Bind（owns と code）を足す。

ael.Component("audio_io") {
    runtime = "rust_library_crate"
    title = "WAV 入出力"
    statement = "crates/audio-io。hound で 48kHz/1ch PCM16・float32 WAV をストリーミングで読み、2ch float32 WAV を一時ファイル経由で書く（e01-offline-wav-render の wav-io、Issue #8）。"
    forbids = [
        ael.Forbid(ref.component("render_cli")) {
            reason = "Issue #8: WAV 入出力は CLI から使われる側で、CLI の引数や終了コードに依存しない。"
        }
        ael.Forbid(ref.component("desktop_shell")) {
            reason = "Issue #8 の Out of Scope: E-01 は Tauri UI を扱わない。"
        }
    ]
}

ael.Component("render_cli") {
    runtime = "rust_binary_crate"
    title = "vc-render CLI"
    statement = "crates/voice-compass-cli（バイナリ vc-render）。render サブコマンド、終了コード 0/2/3/4、stdout の JSON レポートを提供する（e01-offline-wav-render の offline-render、Issue #8）。"
    forbids = [ael.Forbid(ref.component("desktop_shell")) {
        reason = "Issue #8: CLI はアプリ本体 voice-compass と分け、Tauri に依存しない。"
    }]
}

ael.Operation(ref.component("render_cli"), "render") {
    title = "WAV のバイノーラル変換"
    statement = "モノラル WAV を指定方向に定位した 2ch float32 WAV に変換する（e01-offline-wav-render、Issue #8）。"
    pre = [
        "入力は RIFF/WAVE、48,000Hz、1ch、PCM16 または float32。"
        "入力と出力は別のパス。出力が既にあるときは --overwrite が指定されている。"
        "--gain-db は -60〜0。"
    ]
    post = [
        "出力は 48,000Hz、2ch、L/R interleaved、IEEE float32。"
        "全サンプルの絶対値は 0.891251 以下で、制限した数を limited_samples に報告する。"
        "preserve では output_frames = input_frames + tail_frames、trim では output_frames = input_frames。"
        "stdout に input_frames/output_frames/tail_frames/peak/limited_samples/engine/version の JSON を書き、終了コード 0。"
    ]
    errors = {
        "exit_2_invalid_input" = "引数と入力仕様の誤り（対応外形式、破損 header、NaN/Inf/範囲外、空入力、既存出力、同一パス）。終了コード 2 で、既存の出力ファイルは変わらない。"
        "exit_3_io" = "IO の失敗と RIFF 上限への到達。終了コード 3 で、既存の出力ファイルは変わらない。"
        "exit_4_dsp" = "DSP の失敗。終了コード 4 で、既存の出力ファイルは変わらない。"
    }
}

ael.Decision("e01_wav_via_hound_in_separate_crate") {
    title = "WAV 入出力を DSP コアと別の crate にする"
    statement = "WAV の読み書きは hound を使う audio-io crate に置き、DSP コアには入れない。"
    rationale = "Issue #8 の確定仕様が crate 構成（audio-io / voice-compass-cli / spatial-dsp）を指定し、受け入れ条件が DSP コアの IO 非依存を求めるため。"
    rejected_alternatives = {
        "wav_io_in_audio_core" = "DSP コアが hound に依存し、リアルタイム処理（#10）での再利用時に不要な依存が残る。"
    }
    governs = [ref.component("audio_io"), ref.component("render_cli").operation("render")]
}
