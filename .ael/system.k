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
    satisfies = [ref.requirement("ipc_contract_is_checked_on_both_sides")]
    preserves = [ref.invariant("preset_files_are_never_silently_overwritten"), ref.invariant("one_render_job_and_no_partial_output"), ref.invariant("only_completed_outputs_are_revealed"), ref.invariant("bundled_libphonon_resolves_by_rpath"), ref.invariant("one_muted_live_session_exclusive_with_render"), ref.invariant("level_meters_never_block_audio"), ref.invariant("builds_without_live_expose_no_live_surface"), ref.invariant("recording_result_reaches_the_ui_once"), ref.invariant("recording_failure_report_matches_the_files")]
    uses = [
        ael.Use(ref.component("live_capture")) {
            purpose = "Live の制御 thread で Recorder を持ち、録音を始めて止め、結果を UI に中継する（e06-record-routing の D11、Issue #96）。"
        }
        ael.Use(ref.component("live_record")) {
            purpose = "録音の指定と結果の型を使い、結果を DTO にする（e06-record-routing の D11、Issue #96）。"
        }
        ael.Use(ref.component("live_audio")) {
            purpose = "Live の開始・停止と状態の event を UI に中継する（e05-desktop-ui、Issue #12）。"
        }
        ael.Use(ref.component("preset")) {
            purpose = "preset の読み書きと検証を使い、app-data 配下へ保存する（e05-desktop-ui の preset-store、Issue #12）。"
        }
        ael.Use(ref.component("offline_render")) {
            purpose = "変換ジョブを worker で動かし、進捗と取消を UI に中継する（e05-desktop-ui の D10、Issue #12）。"
        }
        ael.Use(ref.component("dsp_core")) {
            purpose = "位置と音の設定の範囲の検査を DSP の型と揃える（e05-desktop-ui、Issue #85）。"
        }
        ael.Use(ref.component("audio_io")) {
            purpose = "変換と書き出しの上書きの指定と、WAV のエラーの分類を使う（Issue #92）。"
        }
        ael.Use(ref.component("trajectory")) {
            purpose = "書き出す軌跡の検証と、軌跡のエラーの code を使う（Issue #113）。"
        }
    ]
}

ael.Component("web_ui") {
    runtime = "react_webview"
    title = "Web UI"
    statement = "Vite+ でビルドし Tauri の WebView で動く React の画面。Rust 側の機能には Tauri コマンド経由でだけ触れる。"
    consumes = [ref.interface("tauri_commands")]
    satisfies = [ref.requirement("web_ui_keyboard_navigation"), ref.requirement("web_ui_position_control"), ref.requirement("web_ui_elevation_distance"), ref.requirement("web_ui_preset_manager"), ref.requirement("web_ui_file_render"), ref.requirement("web_ui_movement_templates"), ref.requirement("web_ui_live_control"), ref.requirement("web_ui_level_meters"), ref.requirement("web_ui_error_guidance"), ref.requirement("web_ui_recording"), ref.requirement("web_ui_recording_failures")]
    forbids = [ael.Forbid(ref.component("desktop_shell")) {
        reason = "UI から Rust 実装や DSP/SDK を直接参照しない（Epic #7 のレビュー観点）。境界は tauri_commands の IPC だけにする。"
    }]
}

ael.Component("repo_automation") {
    runtime = "node_ci_script"
    title = "リポジトリ自動化"
    statement = "CI から呼ばれる判定スクリプト。Claude Code Plugin 追加だけの PR を自動マージ対象と判定し、配布物の素材と license notice の一致、version と release checklist を検査する。"
    preserves = [
        ref.invariant("distributed_files_match_notices")
        ref.invariant("release_is_not_passed_without_evidence")
        ref.invariant("unsigned_package_is_labelled")
        ref.invariant("bundled_libphonon_resolves_by_rpath")
        ref.invariant("signing_secrets_stay_private")
        ref.invariant("microphone_permission_matches_usage_description")
    ]
}

ael.Invariant("release_is_not_passed_without_evidence") {
    title = "証拠のない項目を合格にしない"
    statement = "release checklist は証拠のない項目と未実測の証拠を合格にせず、アプリと CLI の version の不一致を通さない。"
    description = "検査は .github/scripts/release-check.mjs で、CI は check、公開の前に人が gate を実行する（e07-release-quality の release-gate、Issue #108）。"
    category = "consistency"
    scope = [ref.component("repo_automation")]
}

impl.Bind(ref.invariant("release_is_not_passed_without_evidence")) {
    verified_by = [impl.file(".github/scripts/release-check.test.mjs")]
    unverified = [impl.Gap {
        reason = "証拠の内容と URL の先は検査しない。人が確かめる"
    }]
}

ael.Invariant("distributed_files_match_notices") {
    title = "配布する素材は台帳と notice に一致する"
    statement = "配布物に入る素材は license 台帳に SHA-256 付きで載り、THIRD_PARTY_NOTICES は台帳から生成した内容と一致する（e07-release-quality の license-audit、Issue #106）。"
    scope = [ref.component("repo_automation")]
}

impl.Bind(ref.invariant("distributed_files_match_notices")) {
    verified_by = [impl.file(".github/scripts/license-notices.test.mjs")]
}

ael.Invariant("audio_output_is_compared_with_a_baseline") {
    category = "consistency"
    title = "出力は baseline と波形で比べる"
    statement = "固定入力の出力は、同じ engine と platform の baseline と frame 長、有限性、peak、差分波形で比べ、hash の一致だけで合否を決めない（e07-release-quality の audio-regression、Issue #102）。"
    scope = [ref.component("render_cli")]
}

impl.Bind(ref.invariant("audio_output_is_compared_with_a_baseline")) {
    verified_by = [impl.file("crates/voice-compass-cli/tests/audio_regression.rs")]
    unverified = [impl.Gap {
        reason = "Steam Audio の baseline は、内蔵 HRTF を公開する条件が未確認なので置いておらず、HRTF の出力の波形は比べない"
    }]
}

ael.Invariant("unsigned_package_is_labelled") {
    title = "未署名の配布物は名前で分かる"
    statement = "Developer ID 署名と notarization をしていない macOS の配布物は、ファイル名に unsigned を含む（e07-release-quality の macos-package、Issue #105）。"
    scope = [ref.component("repo_automation")]
}

impl.Bind(ref.invariant("unsigned_package_is_labelled")) {
    verified_by = [impl.file(".github/scripts/package-macos.test.mjs")]
}

ael.Invariant("bundled_libphonon_resolves_by_rpath") {
    title = "同梱した libphonon は @rpath で読む"
    statement = "macOS の配布物のアプリと vc-render は HRTF を有効にして libphonon に link し、@rpath で参照して、配布物の中の dylib を指す rpath を持つ。違えば配布物を作らない（e07-release-quality の macos-package、Issue #105、#116）。"
    scope = [ref.component("repo_automation"), ref.component("render_cli"), ref.component("desktop_shell")]
}

ael.Invariant("signing_secrets_stay_private") {
    category = "safety"
    title = "署名の資格情報を漏らさない"
    statement = "証明書、password、API の秘密鍵は GitHub Secrets から packaging の step にだけ渡し、出力、子 process の環境変数、コマンドの引数、配布物に出さない。資格情報の一部だけがある場合は未署名にせず失敗する（e07-release-quality の macos-package、Issue #117）。"
    scope = [ref.component("repo_automation")]
}

impl.Bind(ref.invariant("signing_secrets_stay_private")) {
    verified_by = [
        impl.file(".github/scripts/package-macos.test.mjs")
        impl.file(".github/scripts/package-workflow.test.mjs")
    ]
    unverified = [impl.Gap {
        reason = "security と notarytool は代役でテストする。実際の keychain への取り込みと、Actions の log の表示は資格情報のある run でだけ確かめられる"
    }]
}

impl.Bind(ref.invariant("bundled_libphonon_resolves_by_rpath")) {
    verified_by = [
        impl.file(".github/scripts/package-macos.test.mjs")
        impl.file(".github/scripts/package-workflow.test.mjs")
    ]
    unverified = [impl.Gap {
        reason = "テストは otool の代役を使う。macOS で link した binary の参照と dyld の読み込み、配布した .app からの変換は、package.yml の実行と実機でだけ確かめられる"
    }]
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
    code = [
        impl.symbol("run")
        impl.symbol("LiveController", file = "src-tauri/src/live.rs")
        impl.symbol("LiveGate", file = "src-tauri/src/render.rs")
    ]
}

impl.Bind(ref.interface("tauri_commands")) {
    code = [
        impl.symbol("app_features", file = "src-tauri/src/commands.rs")
        impl.symbol("list_devices", file = "src-tauri/src/commands.rs")
        impl.symbol("reveal_output", file = "src-tauri/src/commands.rs")
        impl.symbol("export_trajectory", file = "src-tauri/src/commands.rs")
        impl.symbol("start_live", file = "src-tauri/src/commands.rs")
        impl.symbol("stop_live", file = "src-tauri/src/commands.rs")
        impl.symbol("set_parameters", file = "src-tauri/src/commands.rs")
        impl.symbol("set_live_muted", file = "src-tauri/src/commands.rs")
        impl.symbol("get_diagnostics", file = "src-tauri/src/commands.rs")
        impl.symbol("start_render", file = "src-tauri/src/commands.rs")
        impl.symbol("cancel_render", file = "src-tauri/src/commands.rs")
        impl.symbol("list_presets", file = "src-tauri/src/commands.rs")
        impl.symbol("save_preset", file = "src-tauri/src/commands.rs")
        impl.symbol("delete_preset", file = "src-tauri/src/commands.rs")
    ]
}

ael.Requirement("ipc_contract_is_checked_on_both_sides") {
    title = "IPC の契約を両側で検査する"
    statement = "command の引数は検証してから使い、失敗は {code, message, retryable, details} で返す。Rust と TypeScript の契約テストは同じ fixture を読む。"
}

impl.Bind(ref.requirement("ipc_contract_is_checked_on_both_sides")) {
    verified_by = [
        impl.symbol("every_request_fixture_is_accepted_or_rejected_with_its_code", "src-tauri/tests/ipc_contract.rs")
        impl.symbol("event_fixtures_match_the_dto", "src-tauri/tests/ipc_contract.rs")
        impl.file("src/ipc/contract.test.ts")
    ]
}

ael.Invariant("preset_files_are_never_silently_overwritten") {
    category = "safety"
    title = "preset のファイルを黙って上書きしない"
    statement = "読めない JSON は隔離し、知らない schema_version と保存先の別のファイルは変えない。同梱 preset は変更と削除を拒否する。"
    scope = [ref.component("desktop_shell")]
}

impl.Bind(ref.invariant("preset_files_are_never_silently_overwritten")) {
    verified_by = [
        impl.symbol("broken_files_are_quarantined_and_the_others_are_read", "src-tauri/tests/presets.rs")
        impl.symbol("an_unknown_schema_version_is_kept_and_never_overwritten", "src-tauri/tests/presets.rs")
        impl.symbol("bundled_presets_are_listed_read_only_and_can_be_duplicated", "src-tauri/tests/presets.rs")
        impl.symbol("a_saved_preset_is_restored_by_a_new_store", "src-tauri/tests/presets.rs")
    ]
}

ael.Invariant("one_render_job_and_no_partial_output") {
    category = "safety"
    title = "変換は 1 件ずつで、失敗と取消は出力を変えない"
    statement = "同時に走る変換は 1 件で、Live の実行中は始めない。取消と失敗は既存の出力を変えず、一時ファイルを残さない。HRTF のないアプリは代替で変換せず失敗する。"
    scope = [ref.component("desktop_shell")]
}

impl.Bind(ref.invariant("one_render_job_and_no_partial_output")) {
    verified_by = [
        impl.symbol("start_returns_while_running_and_only_one_job_runs", "src-tauri/tests/render.rs")
        impl.symbol("shutdown_cancels_the_running_job_and_waits_for_it", "src-tauri/tests/render.rs")
        impl.symbol("no_job_starts_while_live_is_running", "src-tauri/tests/render.rs")
        impl.symbol("failures_carry_their_code_and_create_no_output", "src-tauri/tests/render.rs")
        impl.symbol("an_app_without_hrtf_fails_instead_of_pretending", "src-tauri/tests/render.rs")
        impl.symbol("an_app_with_hrtf_renders_with_the_deny_policy", "src-tauri/tests/render.rs")
    ]
}

ael.Invariant("only_completed_outputs_are_revealed") {
    category = "safety"
    title = "Finder で表示するのは書き出したファイルだけ"
    statement = "表示するパスは完了した変換ジョブの出力から引き、UI からパスを受け取らない。"
    scope = [ref.component("desktop_shell")]
}

impl.Bind(ref.invariant("only_completed_outputs_are_revealed")) {
    verified_by = [
        impl.symbol("only_the_output_of_a_completed_job_can_be_revealed", "src-tauri/tests/render.rs")
    ]
}

ael.Invariant("one_muted_live_session_exclusive_with_render") {
    category = "safety"
    title = "Live は 1 つで、ミュートで始まる"
    statement = "Live の stream は重ねず、出力はミュートで始まり、変換と同時に動かさない。HRTF のないアプリは開始に失敗する。"
    description = "session は制御 thread が持つ。排他は変換の開始と同じロックで取る。異常の後は自動で再開せず、アプリの終了では stream を閉じる。"
    scope = [ref.component("desktop_shell")]
}

impl.Bind(ref.invariant("one_muted_live_session_exclusive_with_render")) {
    verified_by = [
        impl.symbol("start_reaches_running_muted_and_stop_returns_to_stopped", "src-tauri/tests/live.rs")
        impl.symbol("a_second_start_fails_and_keeps_the_one_stream", "src-tauri/tests/live.rs")
        impl.symbol("live_does_not_start_while_a_render_job_holds_the_gate", "src-tauri/tests/live.rs")
        impl.symbol("a_disconnect_stops_releases_the_gate_and_needs_an_explicit_start", "src-tauri/tests/live.rs")
        impl.symbol("shutdown_stops_the_streams", "src-tauri/tests/live.rs")
        impl.symbol("an_app_without_hrtf_does_not_start_live", "src-tauri/tests/live.rs")
        impl.symbol("no_job_starts_while_live_is_running", "src-tauri/tests/render.rs")
    ]
}

ael.Invariant("microphone_permission_matches_usage_description") {
    category = "security"
    title = "マイク権限と用途の説明を揃える"
    statement = "Live を含む配布物だけがマイクの entitlement と用途の説明を両方持ち、片方だけなら配布物を作らない。"
    scope = [ref.component("repo_automation")]
}

impl.Bind(ref.invariant("microphone_permission_matches_usage_description")) {
    verified_by = [
        impl.file(".github/scripts/package-macos.test.mjs")
        impl.file(".github/scripts/package-workflow.test.mjs")
    ]
}

ael.Requirement("web_ui_live_control") {
    title = "Live の開始と停止の操作"
    statement = "web_ui は対応外のデバイスの理由を示し、Live の開始、停止、ミュート解除を操作でき、切断の後は自動で開始しない。"
}

impl.Bind(ref.requirement("web_ui_live_control")) {
    verified_by = [impl.file("src/screens/live.test.tsx")]
}

ael.Requirement("web_ui_recording") {
    title = "録音の操作と結果の表示"
    statement = "web_ui は録音先を dialog で選び、上書きの指定を明示させ、録音の開始と停止を操作でき、結果のファイルと frames を表示する。保存形式の選択肢は出さない（e06-record-routing の record-export、Issue #96）。"
}

impl.Bind(ref.requirement("web_ui_recording")) {
    verified_by = [impl.file("src/screens/record.test.tsx")]
}

ael.Invariant("recording_result_reaches_the_ui_once") {
    category = "consistency"
    title = "録音の結果は 1 回だけ届く"
    statement = "desktop_shell は録音の結果を Live の停止、Faulted、再開始のどの順序でも 1 回だけ送り、アプリの終了では送らずに録音を確定する（e06-record-routing の live-record、D11、Issue #96）。"
    scope = [ref.component("desktop_shell")]
}

impl.Bind(ref.invariant("recording_result_reaches_the_ui_once")) {
    verified_by = [
        impl.symbol("a_recording_reports_its_start_and_one_result_that_matches_the_file", "src-tauri/tests/record.rs")
        impl.symbol("stopping_live_finishes_the_recording_and_reports_it_once", "src-tauri/tests/record.rs")
        impl.symbol("a_fault_saves_a_partial_file_and_reports_it_once", "src-tauri/tests/record.rs")
        impl.symbol("a_restart_while_the_writer_is_busy_keeps_the_result", "src-tauri/tests/record.rs")
        impl.symbol("shutdown_finalizes_the_recording_without_events", "src-tauri/tests/record.rs")
        impl.symbol("shutdown_after_a_fault_waits_for_the_partial_file", "src-tauri/tests/record.rs")
    ]
    unverified = [impl.Gap { reason = "実機とアプリの終了操作では確かめていない" }]
}

ael.Requirement("web_ui_recording_failures") {
    title = "録音の失敗の表示"
    statement = "web_ui は録音の失敗の原因、残ったファイルの名前と frames と状態を、受け取った結果のとおりに表示し、中断はライブ経路の原因と案内を示す（e06-record-routing の routing-failures、Issue #100）。"
}

impl.Bind(ref.requirement("web_ui_recording_failures")) {
    verified_by = [impl.file("src/screens/record-failures.test.tsx")]
}

ael.Invariant("recording_failure_report_matches_the_files") {
    category = "consistency"
    title = "録音の失敗の通知は残ったファイルと一致する"
    statement = "desktop_shell は録音の失敗の原因、ファイル名、frames、状態を録音の結果のとおりに送り、中断にはライブ経路の原因を組み合わせ、保存先の失敗だけでは Live を止めない（e06-record-routing の routing-failures、D12、Issue #100）。"
    scope = [ref.component("desktop_shell")]
}

impl.Bind(ref.invariant("recording_failure_report_matches_the_files")) {
    verified_by = [
        impl.symbol("a_full_disk_reports_what_is_on_disk_and_live_continues", "src-tauri/tests/record_failures.rs")
        impl.symbol("losing_the_write_permission_reports_what_is_on_disk_and_live_continues", "src-tauri/tests/record_failures.rs")
        impl.symbol("a_denied_destination_creates_no_file_and_live_continues", "src-tauri/tests/record_failures.rs")
        impl.symbol("a_queue_overrun_reports_what_is_on_disk_and_live_continues", "src-tauri/tests/record_failures.rs")
        impl.symbol("a_header_that_cannot_be_finalized_is_reported_as_unfinalized", "src-tauri/tests/record_failures.rs")
        impl.symbol("a_disconnect_reports_the_live_cause_with_the_partial_file", "src-tauri/tests/record_failures.rs")
        impl.symbol("the_live_cause_survives_a_restart_before_the_writer_finishes", "src-tauri/tests/record_failures.rs")
    ]
    unverified = [impl.Gap { reason = "実際のディスク満杯、権限の拒否、デバイスの切断は未実測" }]
}

ael.Invariant("level_meters_never_block_audio") {
    category = "safety"
    title = "レベル表示は音声を止めない"
    statement = "レベルは音声 callback が atomic に書き、実行中だけ最大 20Hz で送り、無信号と有限でない値は null にする。"
    scope = [ref.component("desktop_shell")]
}

impl.Bind(ref.invariant("level_meters_never_block_audio")) {
    verified_by = [
        impl.symbol("levels_are_sent_only_while_running_and_at_most_at_20_hz", "src-tauri/tests/live.rs")
        impl.symbol("the_meter_measures_what_is_played", "crates/live-audio/src/live_output.rs")
        impl.symbol("silence_and_non_finite_values_become_null", "src-tauri/src/live.rs")
    ]
}

ael.Requirement("web_ui_level_meters") {
    title = "入出力のレベル表示"
    statement = "web_ui は入出力の RMS と peak を表示し、無信号は -∞dBFS、クリップは消すまで残る警告にする。"
}

impl.Bind(ref.requirement("web_ui_level_meters")) {
    verified_by = [impl.file("src/screens/live.test.tsx")]
}

ael.Requirement("web_ui_error_guidance") {
    title = "失敗の原因ごとの案内"
    statement = "web_ui はマイク拒否に OS の設定、切断に再選択と明示の開始を案内し、SDK を使えなければ Settings に診断コードを表示する。"
}

impl.Bind(ref.requirement("web_ui_error_guidance")) {
    verified_by = [
        impl.file("src/screens/live.test.tsx")
        impl.file("src/screens/settings.test.tsx")
        impl.symbol("a_denied_permission_at_start_is_reported_with_its_code", "src-tauri/tests/live.rs")
        impl.symbol("a_failed_prepare_keeps_the_sdk_code", "src-tauri/src/diagnostics.rs")
    ]
}

ael.Invariant("builds_without_live_expose_no_live_surface") {
    category = "safety"
    title = "v1.0 は Live を公開しない"
    statement = "feature live のないビルドは Live の画面、command、event、マイクの権限を持たず、画面は Rust の指定に従う。"
    description = "指定は src-tauri の Cargo feature の 1 か所で、画面は app_features で読む。"
    scope = [ref.component("desktop_shell"), ref.component("repo_automation")]
}

impl.Bind(ref.invariant("builds_without_live_expose_no_live_surface")) {
    verified_by = [
        impl.symbol("a_build_without_live_does_not_register_the_live_commands", "src-tauri/tests/ipc_contract.rs")
        impl.symbol("app_features_reports_whether_live_is_built_in", "src-tauri/tests/ipc_contract.rs")
        impl.file("src/App.test.tsx")
        impl.file(".github/scripts/package-workflow.test.mjs")
    ]
}

impl.Bind(ref.component("web_ui")) {
    owns = [impl.glob("src/**")]
    code = [
        impl.symbol("App")
        impl.symbol("availableScreens", file = "src/screens.ts")
        impl.symbol("LiveScreen", file = "src/screens/live.tsx")
        impl.symbol("LiveProvider", file = "src/state/live.tsx")
        impl.symbol("DeviceFields", file = "src/components/device-fields.tsx")
        impl.symbol("LevelMeters", file = "src/components/level-meters.tsx")
        impl.symbol("ErrorNotice", file = "src/components/error-notice.tsx")
        impl.symbol("SdkDiagnostics", file = "src/components/sdk-diagnostics.tsx")
        impl.symbol("RecordPanel", file = "src/components/record-panel.tsx")
        impl.symbol("RecordingProvider", file = "src/state/recording.tsx")
    ]
}

ael.Requirement("web_ui_keyboard_navigation") {
    title = "キーボードでの画面移動"
    statement = "web_ui は起動時に File 画面を表示し、キーボードだけで表示中の全画面を移動して移動先の見出しにフォーカスを移す。"
}

impl.Bind(ref.requirement("web_ui_keyboard_navigation")) {
    verified_by = [impl.file("src/App.test.tsx")]
}

ael.Requirement("web_ui_position_control") {
    title = "位置の操作"
    statement = "web_ui の上面図と数値入力は同じ位置を変え、矢印キーは 1°（Shift で 10°）動かし、Live の実行中でなければ Live 画面の操作を無効にする。"
}

impl.Bind(ref.requirement("web_ui_position_control")) {
    verified_by = [
        impl.file("src/components/position-control.test.tsx")
    ]
}

ael.Requirement("web_ui_elevation_distance") {
    title = "仰角と距離の操作"
    statement = "web_ui の距離は 0.1m 刻みで動き、範囲外の入力を黙って書き換えず、command のエラーを表示する。"
}

impl.Bind(ref.requirement("web_ui_elevation_distance")) {
    verified_by = [
        impl.file("src/components/range-field.test.tsx")
    ]
}

ael.Requirement("web_ui_preset_manager") {
    title = "preset の管理画面"
    statement = "web_ui は同梱 preset に編集と削除を出さず、複製して編集でき、読めなかったファイルの警告を起動直後の画面に表示する。"
}

impl.Bind(ref.requirement("web_ui_preset_manager")) {
    verified_by = [
        impl.file("src/screens/presets.test.tsx")
    ]
}

ael.Requirement("web_ui_file_render") {
    title = "File 画面の変換"
    statement = "web_ui は dialog で選んだ入力と保存先で変換を始め、進捗と状態を表示して取り消せる。指定と状態は画面を切り替えても残る。"
}

impl.Bind(ref.requirement("web_ui_file_render")) {
    verified_by = [
        impl.file("src/screens/file.test.tsx")
    ]
}

ael.Requirement("web_ui_movement_templates") {
    title = "移動テンプレート"
    statement = "web_ui は 4 種の移動テンプレートから軌跡 schema v1 の JSON を作り、変換ジョブに渡し、書き出せる。"
}

impl.Bind(ref.requirement("web_ui_movement_templates")) {
    verified_by = [
        impl.file("src/templates.test.ts")
        impl.file("src/screens/file.test.tsx")
        impl.symbol("the_orbit_turns_right_all_the_way_round", "src-tauri/tests/templates.rs")
        impl.symbol("export_trajectory_writes_the_json_and_never_overwrites_silently", "src-tauri/tests/ipc_contract.rs")
    ]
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
    statement = "audio-core と spatial-dsp、E-04 で足す effects。AudioProcessor 契約、HRTF 空間化、ASMR 向けの EQ・reverb・limiter と共通 DSP chain を提供する。File IO、GUI、CLI には依存しない。"
    uses = [ael.Use(ref.component("steam_audio_sys")) {
        purpose = "spatial-dsp の feature steam-audio で、Steam Audio の binaural effect を safe な API に包む。"
    }]
    preserves = [
        ref.invariant("sample_peak_ceiling")
        ref.invariant("position_out_of_range_rejected")
    ]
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
        ael.Forbid(ref.component("trajectory")) {
            reason = "Issue #9（e02-spatial-trajectory の D1）: DSP コアは軌跡 JSON を知らず、block ごとの Params だけを受け取る。E-03（#10）のリアルタイム処理で serde_json を持ち込まないため。"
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
    preserves = [ref.invariant("sdk_integration_uses_pinned_sdk")]
}

impl.Bind(ref.component("dsp_core")) {
    owns = [
        impl.glob("crates/audio-core/**")
        impl.glob("crates/spatial-dsp/**")
        impl.glob("crates/effects/**")
    ]
}

impl.Bind(ref.component("steam_audio_sys")) {
    owns = [impl.glob("crates/steam-audio-sys/**")]
}

ael.Invariant("sdk_integration_uses_pinned_sdk") {
    title = "実 SDK の検査は固定した版と hash だけを使う"
    statement = "Steam Audio の smoke と統合検査は、固定した版と SHA-256 が一致する SDK でだけ実行し、不一致なら別の版に切り替えずに失敗する。runner の結果は基準実機の合格として扱わない。"
    scope = [ref.component("steam_audio_sys")]
}

impl.Bind(ref.invariant("sdk_integration_uses_pinned_sdk")) {
    verified_by = [impl.file(".github/scripts/fetch-sdk-asset.test.mjs")]
    unverified = [impl.Gap {
        reason = "crates/steam-audio-sys/smoke/run-smoke.sh の hash 照合には自動テストがない"
    }]
}

ael.Invariant("sample_peak_ceiling") {
    category = "safety"
    title = "出力の sample peak 上限"
    statement = "audio-core の sample peak 制限を通した出力は finite で、全サンプルの絶対値が 0.891251 以下になる。"
    description = "CLI（#8）とライブ経路（#10）が同じ limit_sample_peak を共有する（#73）。確保、ロック、IO をしない。true-peak は保証しない。"
    scope = [ref.component("dsp_core")]
}

impl.Bind(ref.invariant("sample_peak_ceiling")) {
    verified_by = [
        impl.symbol("values_over_the_ceiling_are_clamped_and_counted", "crates/audio-core/src/peak.rs")
        impl.symbol("non_finite_values_become_silence_and_are_counted", "crates/audio-core/src/peak.rs")
    ]
}

# ---- E-01 オフライン WAV のバイノーラル変換（OpenSpec change: e01-offline-wav-render、Issue #8）----
# spec-first: crate ができた時点で impl.Bind（owns と code）を足す。

ael.Component("audio_io") {
    runtime = "rust_library_crate"
    title = "WAV 入出力"
    statement = "crates/audio-io。hound で 48kHz/1ch PCM16・float32 WAV をストリーミングで読み、2ch float32 WAV を一時ファイル経由で書く（e01-offline-wav-render の wav-io、Issue #8）。"
    preserves = [ref.invariant("existing_output_preserved")]
    forbids = [
        ael.Forbid(ref.component("render_cli")) {
            reason = "Issue #8: WAV 入出力は CLI から使われる側で、CLI の引数や終了コードに依存しない。"
        }
        ael.Forbid(ref.component("desktop_shell")) {
            reason = "Issue #8 の Out of Scope: E-01 は Tauri UI を扱わない。"
        }
    ]
}

impl.Bind(ref.component("audio_io")) {
    owns = [impl.glob("crates/audio-io/**")]
}

ael.Invariant("existing_output_preserved") {
    category = "safety"
    title = "失敗しても既存の出力は不変"
    statement = "WAV の書き出しは、finalize と rename に成功した場合を除いて、既存の出力ファイルを変えない。"
    description = "同じディレクトリの一時ファイルに書き、成功後に rename する。上書き指定のない既存出力と、入力と同じファイルは拒否する（e01-offline-wav-render の wav-io）。"
    scope = [ref.component("audio_io")]
}

impl.Bind(ref.invariant("existing_output_preserved")) {
    verified_by = [
        impl.symbol("abandoned_write_keeps_the_existing_output_and_removes_the_temporary_file", "crates/audio-io/tests/writer.rs")
        impl.symbol("bad_inputs_leave_no_output_and_keep_the_existing_one", "crates/voice-compass-cli/tests/regression.rs")
    ]
}

ael.Component("render_cli") {
    runtime = "rust_binary_crate"
    title = "vc-render CLI"
    statement = "crates/voice-compass-cli（バイナリ vc-render）。render サブコマンド、終了コード 0/2/3/4、stdout の JSON レポートを提供する（e01-offline-wav-render の offline-render、Issue #8）。"
    uses = [
        ael.Use(ref.component("offline_render")) { purpose = "引数から作った指定で、ファイルからファイルへの変換を実行する（e05-desktop-ui の D10、Issue #91）。" }
        ael.Use(ref.component("dsp_core")) { purpose = "引数の位置を Params にする。" }
        ael.Use(ref.component("audio_io")) { purpose = "--overwrite の指定を Overwrite にする。" }
    ]
    preserves = [
        ref.invariant("no_silent_hrtf_substitute")
        ref.invariant("audio_output_is_compared_with_a_baseline")
    ]
    forbids = [ael.Forbid(ref.component("desktop_shell")) {
        reason = "Issue #8: CLI はアプリ本体 voice-compass と分け、Tauri に依存しない。"
    }]
}

impl.Bind(ref.component("render_cli")) {
    owns = [impl.glob("crates/voice-compass-cli/**")]
}

impl.Bind(ref.component("render_cli").operation("render")) {
    code = [impl.file("crates/offline-render/src/job.rs")]
    verified_by = [
        impl.symbol("a_four_second_pass_moves_from_left_to_right", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("the_log_has_one_line_per_block_with_the_applied_values", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("a_full_scale_signal_stays_finite_and_below_the_ceiling", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("silence_stays_exactly_silent_while_moving", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("the_same_input_and_trajectory_give_the_same_output_and_log", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("invalid_trajectories_exit_2_without_creating_files", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("argument_conflicts_and_missing_files_have_the_specified_exit_codes", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("existing_files_are_not_replaced_without_overwrite", "crates/voice-compass-cli/tests/trajectory.rs")
        impl.symbol("a_failure_during_conversion_leaves_every_file_as_it_was", "crates/voice-compass-cli/tests/trajectory.rs")
    ]
}

ael.Invariant("no_silent_hrtf_substitute") {
    category = "safety"
    title = "代替を HRTF と偽らない"
    statement = "HRTF を含まないビルドは、利用者が --allow-test-engine を明示しない限り変換を失敗させる。"
    description = "許可した場合は engine を test-pan-not-hrtf と報告し、stderr に警告する（e01-offline-wav-render の design D7、Issue #14）。"
    scope = [ref.component("render_cli"), ref.component("offline_render")]
}

impl.Bind(ref.invariant("no_silent_hrtf_substitute")) {
    verified_by = [
        impl.symbol("without_hrtf_the_default_policy_fails", "crates/voice-compass-cli/tests/spatial.rs")
        impl.symbol("engine_name_tells_hrtf_and_test_engine_apart", "crates/voice-compass-cli/tests/spatial.rs")
    ]
}

ael.Operation(ref.component("render_cli"), "render") {
    title = "WAV のバイノーラル変換"
    statement = "モノラル WAV を指定方向に定位した 2ch float32 WAV に変換する（e01-offline-wav-render、Issue #8）。"
    pre = [
        "入力は RIFF/WAVE、48,000Hz、1ch、PCM16 または float32。"
        "入力と出力は別のパス。出力が既にあるときは --overwrite が指定されている。"
        "--gain-db は -60〜0。"
        "--trajectory を指定するときは、軌跡 JSON が schema v1 の検証を通り、全キーの time_s が入力長以下（e02-spatial-trajectory、Issue #9）。"
        "--trajectory は --azimuth/--elevation/--distance と同時に指定しない。--position-log は --trajectory のときだけ指定する。"
    ]
    post = [
        "出力は 48,000Hz、2ch、L/R interleaved、IEEE float32。"
        "全サンプルの絶対値は 0.891251 以下で、制限した数を limited_samples に報告する。"
        "preserve では output_frames = input_frames + tail_frames、trim では output_frames = input_frames。"
        "stdout に input_frames/output_frames/tail_frames/peak/limited_samples/engine/version の JSON を書き、終了コード 0。"
        "--trajectory のとき、各 block の位置は block 先頭の入力フレーム番号 / 48000 秒で評価した値で、block ごとの位置を JSON Lines のログに残し、読み込んだ軌跡の写しも書く（Issue #9）。"
        "位置ログと軌跡の写しは、--overwrite がなければ既存のファイルを置き換えない。失敗した場合は作らず、変えない。"
    ]
    errors = {
        "exit_2_invalid_input" = "引数と入力仕様の誤り（対応外形式、破損 header、NaN/Inf/範囲外、空入力、既存出力、同一パス、不正な軌跡と終端を越えるキー）。終了コード 2 で、既存の出力ファイルは変わらない。"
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

# ---- E-02 3D 定位・移動・距離制御（OpenSpec change: e02-spatial-trajectory、Issue #9）----
# spec-first: crate ができた時点で impl.Bind（owns と code）を足す。
# 方向ベクトル変換（spatial-dsp の coords.rs）と方位の正規化は E-00 で実装済みで、dsp_core に属する。

ael.Component("trajectory") {
    runtime = "rust_library_crate"
    title = "音源の軌跡"
    statement = "crates/trajectory。軌跡 JSON schema v1 の読み込みと検証、位置の補間、block 先頭での評価を行い、Params の列を返す（e02-spatial-trajectory の trajectory、Issue #9）。"
    uses = [ael.Use(ref.component("dsp_core")) {
        purpose = "audio-core の Params と Params::validate を使い、キーの位置の範囲検査を DSP と揃える。"
    }]
    forbids = [
        ael.Forbid(ref.component("audio_io")) {
            reason = "Issue #9（D1）: 軌跡は WAV 入出力を知らない。入力長は呼び出し側がフレーム数で渡す。"
        }
        ael.Forbid(ref.component("render_cli")) {
            reason = "Issue #9（D1）: 軌跡は CLI から使われる側で、E-05（#12）の UI からも再利用する。"
        }
        ael.Forbid(ref.component("desktop_shell")) {
            reason = "Issue #9（D1）: 軌跡のモデルは GUI に依存しない。"
        }
    ]
}

ael.Operation(ref.component("trajectory"), "parse") {
    title = "軌跡 JSON の読み込み"
    statement = "軌跡 JSON schema v1 を読み、検証を通ったキーフレーム列を返す（e02-spatial-trajectory の trajectory、Issue #9）。"
    pre = ["入力は UTF-8 の JSON。"]
    post = [
        "キーは 1 つ以上、先頭の time_s は 0、時刻は有限かつ厳密昇順。"
        "各キーの方位角・仰角・距離は Params::validate を通る（仰角 [-90, 90]、距離 [0.1, 10] m）。"
        "キーの順序は入力のまま。並べ替えも clamp もしない。"
        "schema v1 にない field と重複 field は受け付けない。"
    ]
    errors = {
        "invalid_json" = "JSON として読めない。位置 $ と行・列を返す。"
        "schema_violation" = "型の違い、必須 field の欠落、未知の field、重複 field。JSON の中の位置と理由を返す。"
        "unsupported_schema_version" = "schema_version が 1 でない。フィールド schema_version と理由を返す。"
        "empty_keyframes" = "keyframes が空。"
        "first_time_not_zero" = "先頭キーの time_s が 0 でない。keyframes[0].time_s と理由を返す。"
        "not_strictly_increasing" = "負の時刻、重複、順不同。最初に崩れたキーの JSON パスと理由を返す。"
        "not_finite" = "時刻または位置に NaN/Inf がある。"
        "out_of_range" = "仰角または距離が範囲外。"
    }
}

ael.Operation(ref.component("trajectory"), "ensure_within") {
    title = "入力の終端の検査"
    statement = "軌跡の全キーの時刻が入力の終端以下であることを検査する（e02-spatial-trajectory の trajectory、Issue #9）。"
    pre = ["軌跡は parse を通っている。入力ファイルの長さ（入力フレーム数）が分かっている。"]
    post = ["成功したとき、全キーの time_s は入力フレーム数 / 48000 以下。"]
    errors = {
        "beyond_end_of_input" = "入力の終端より後の time_s を持つキーがある。最初のそのキーの time_s を返す。"
    }
}

impl.Bind(ref.component("trajectory")) {
    owns = [impl.glob("crates/trajectory/**")]
}

impl.Bind(ref.component("trajectory").operation("parse")) {
    code = [impl.symbol("Trajectory::parse", "crates/trajectory/src/lib.rs")]
    verified_by = [
        impl.symbol("the_example_of_the_epic_is_read", "crates/trajectory/tests/parse.rs")
        impl.symbol("invalid_times_are_rejected_with_the_field", "crates/trajectory/tests/parse.rs")
        impl.symbol("invalid_positions_are_rejected_with_the_field", "crates/trajectory/tests/parse.rs")
        impl.symbol("schema_violations_are_rejected_with_the_field", "crates/trajectory/tests/parse.rs")
        impl.symbol("the_order_of_keys_is_never_changed", "crates/trajectory/tests/parse.rs")
    ]
}

impl.Bind(ref.component("trajectory").operation("ensure_within")) {
    code = [impl.symbol("Trajectory::ensure_within", "crates/trajectory/src/lib.rs")]
    verified_by = [impl.symbol("keys_after_the_end_of_the_input_are_rejected", "crates/trajectory/tests/parse.rs")]
}

ael.Operation(ref.component("trajectory"), "position_at") {
    title = "時刻の位置の評価"
    statement = "検証済みの軌跡を指定時刻で評価し、補間した位置を Params として返す（e02-spatial-trajectory の trajectory、Issue #9）。"
    pre = ["軌跡は parse を通っている。時刻は 0 以上の有限値。"]
    post = [
        "方位は最短角度の線形補間で、差がちょうど 180° のときは正方向を選ぶ。結果は [-180, 180) に正規化する。"
        "仰角と距離は時刻に対して線形補間する。"
        "最終キーより後の時刻では最後のキーの位置を返す。"
        "返す Params は Params::validate を通る。"
    ]
}

impl.Bind(ref.component("trajectory").operation("position_at")) {
    code = [
        impl.symbol("Trajectory::position_at", "crates/trajectory/src/lib.rs")
        impl.symbol("Trajectory::position_at_frame", "crates/trajectory/src/lib.rs")
        impl.symbol("Params::interpolate", "crates/audio-core/src/processor.rs")
    ]
    verified_by = [
        impl.symbol("azimuth_crosses_the_back_the_short_way", "crates/trajectory/tests/interpolation.rs")
        impl.symbol("a_half_turn_goes_the_positive_way", "crates/trajectory/tests/interpolation.rs")
        impl.symbol("keys_every_quarter_turn_make_one_positive_revolution", "crates/trajectory/tests/interpolation.rs")
        impl.symbol("elevation_and_distance_are_linear_and_the_last_key_is_held", "crates/trajectory/tests/interpolation.rs")
        impl.symbol("a_block_is_evaluated_at_its_first_frame", "crates/trajectory/tests/interpolation.rs")
    ]
}

ael.Operation(ref.component("dsp_core"), "apply_position") {
    title = "block の位置の適用"
    statement = "block 先頭でスナップショットした位置から方向と距離ゲインを決め、その block 全体に適用する（e02-spatial-trajectory の spatial-position、Issue #9）。"
    pre = ["Params は Params::validate を通っている（距離 [0.1, 10] m）。"]
    post = [
        "方向は (cos(e)sin(a), sin(e), -cos(e)cos(a)) の単位ベクトルで、SDK の型への変換は adapter の中だけで行う。"
        "左右両チャネルに振幅ゲイン min(1, 1/distance_m) を掛ける。ゲインは 0.1 以上 1 以下。"
        "近接 HRTF、伝搬遅延、Doppler は適用しない。"
        "オフラインでは追加の ramp をかけない。ライブの手動更新は 20ms（960 frames）で線形に ramp する。"
    ]
    errors = {
        "invalid_parameter" = "非 finite、仰角範囲外、距離が [0.1, 10] m の外。InvalidParameter を返し、clamp しない。"
    }
}

ael.Invariant("position_out_of_range_rejected") {
    category = "safety"
    title = "範囲外の位置を拒否する"
    statement = "Params::validate は、非有限値、仰角 [-90, 90] 外、距離 [0.1, 10] m 外の位置を InvalidParameter で拒否する。"
    description = "黙って clamp しない（e02-spatial-trajectory の spatial-position、Issue #9、#53）。"
    scope = [ref.component("dsp_core")]
}

impl.Bind(ref.invariant("position_out_of_range_rejected")) {
    verified_by = [impl.symbol("invalid_params_are_rejected_with_invalid_parameter", "crates/audio-core/src/processor.rs")]
}

impl.Bind(ref.component("dsp_core").operation("apply_position")) {
    code = [
        impl.symbol("distance_gain", "crates/spatial-dsp/src/distance.rs")
        impl.symbol("apply_distance_gain", "crates/spatial-dsp/src/distance.rs")
        impl.symbol("PositionSource::position", "crates/offline-render/src/convert.rs")
    ]
    verified_by = [
        impl.symbol("representative_distances_give_the_specified_gains", "crates/spatial-dsp/src/distance.rs")
        impl.symbol("distance_scales_the_energy_by_the_square_of_the_gain", "crates/voice-compass-cli/tests/spatial.rs")
        impl.symbol("engine_distance_scales_the_whole_output_including_the_tail", "crates/spatial-dsp/tests/processor/engine.rs")
        impl.symbol("a_position_given_during_a_block_applies_from_the_next_block", "crates/offline-render/src/convert.rs")
        impl.symbol("impulses_render_in_six_directions_and_left_right_are_mirrored", "crates/voice-compass-cli/tests/spatial.rs")
    ]
}

ael.Operation(ref.component("dsp_core"), "ramp_position") {
    title = "ライブの位置更新の ramp"
    statement = "ライブの手動更新で、今の位置から新しい位置へ 20ms（960 frames）かけて線形に変える（e02-spatial-trajectory の spatial-position、Issue #9、#57）。"
    pre = ["始点と目標は Params::validate を通る。"]
    post = [
        "方位は最短の向き、仰角と距離は線形で、960 frames で目標に到達する。"
        "block の位置は block 先頭の値。同じ目標を繰り返しても ramp は始め直さない。"
        "確保、ロック、IO をしない。"
    ]
    errors = {
        "invalid_parameter" = "Params::validate を通らない目標は InvalidParameter で拒否し、状態を変えない。"
    }
}

impl.Bind(ref.component("dsp_core").operation("ramp_position")) {
    code = [
        impl.symbol("PositionRamp::set_target", "crates/spatial-dsp/src/ramp.rs")
        impl.symbol("PositionRamp::next_block", "crates/spatial-dsp/src/ramp.rs")
    ]
    verified_by = [
        impl.symbol("left_to_right_moves_forward_and_arrives_after_960_frames", "crates/spatial-dsp/src/ramp.rs")
        impl.symbol("each_block_uses_the_value_at_its_head", "crates/spatial-dsp/src/ramp.rs")
        impl.symbol("repeating_the_target_does_not_restart_the_ramp", "crates/spatial-dsp/src/ramp.rs")
        impl.symbol("invalid_positions_are_rejected_without_changing_the_state", "crates/spatial-dsp/src/ramp.rs")
        impl.symbol("offline_evaluation_has_no_ramp_delay", "crates/trajectory/tests/interpolation.rs")
    ]
}

ael.Decision("e02_trajectory_outside_dsp_core") {
    title = "軌跡を DSP コアの外に置く"
    statement = "軌跡 JSON の読み込みと補間は trajectory crate に置き、DSP コアは block ごとの Params だけを受け取る。"
    rationale = "Issue #9 の確定仕様は方向を block 先頭で評価するとだけ定める。DSP コアを JSON に依存させないことで、E-03（#10）のリアルタイム処理と E-05（#12）の UI で同じ部品を再利用できる（e02-spatial-trajectory の D1）。"
    rejected_alternatives = {
        "trajectory_in_spatial_dsp" = "DSP コアが serde_json に依存し、リアルタイム処理で不要な依存が残る。"
        "trajectory_in_cli" = "UI（#12）から同じ軌跡のモデルを使えない。"
    }
    governs = [ref.component("trajectory"), ref.component("trajectory").operation("parse")]
}

ael.Decision("e02_reject_out_of_range_positions") {
    title = "範囲外の位置を拒否する"
    statement = "範囲外や非有限の位置と不正な軌跡は、clamp や並べ替えをせずにフィールドと理由付きで拒否する。"
    rationale = "Issue #9 の確定仕様が「範囲外を拒否（黙って clamp しない）」「順不同を勝手に並べ替えず、フィールドと理由を返す」と定めるため。"
    rejected_alternatives = {
        "clamp_distance" = "距離 0 などの誤りが気づかれずに出力され、意図しない音量になる。"
        "sort_keyframes" = "書き手の誤りが隠れ、再現用の軌跡とログが入力と食い違う。"
    }
    governs = [ref.component("trajectory").operation("parse"), ref.component("dsp_core").operation("apply_position")]
}

# ---- E-03 リアルタイム音声処理（OpenSpec change: e03-realtime-audio、Issue #10）----
# spec-first: crate ができた時点で impl.Bind（owns と code）と verified_by を足す。
# crate の場所（crates/live-audio）は design.md の D1 で、PR #72 のレビューで承認済み。

ael.Component("live_audio") {
    runtime = "rust_library_crate"
    title = "リアルタイム音声経路"
    statement = "crates/live-audio。cpal の入出力 stream、bounded SPSC ring、専用 DSP worker、rubato によるクロック差の吸収、状態機械と安全停止を受け持つ（e03-realtime-audio、Issue #10）。"
    uses = [ael.Use(ref.component("dsp_core")) {
        purpose = "DSP worker で共通 DSP chain（effects の Chain）を block 単位で呼び、マイク入力に EQ、HRTF、reverb、ゲイン、limiter を掛ける。"
    }]
    preserves = [
        ref.invariant("live_audio_loopback_judged_by_observation")
        ref.invariant("live_audio_recording_check_rejects_bad_routing")
        ref.invariant("live_audio_rejects_known_loopback")
        ref.invariant("live_audio_tap_released_to_control")
    ]
    forbids = [
        ael.Forbid(ref.component("live_record")) {
            reason = "Issue #99（e06-record-routing の D10）: 録音は出力の受け口を通して live_capture が組み合わせる。live_audio は録音を知らない。"
        }
        ael.Forbid(ref.component("live_capture")) {
            reason = "Issue #99（D10）: live_capture が live_audio を使う向きに限る。"
        }
        ael.Forbid(ref.component("desktop_shell")) {
            reason = "Issue #10（e03-realtime-audio の D1）: UI なしで合成クロック差の試験と測定ができるよう、リアルタイム経路は Tauri に依存しない。"
        }
        ael.Forbid(ref.component("audio_io")) {
            reason = "Issue #10 の Out of Scope: ファイル録音は扱わない。WAV 入出力に依存しない。"
        }
        ael.Forbid(ref.component("render_cli")) {
            reason = "Issue #10: リアルタイム経路はオフライン CLI と独立に使われる。"
        }
        ael.Forbid(ref.component("trajectory")) {
            reason = "Issue #10: 位置はバージョン付き snapshot で受け取り、軌跡 JSON を知らない。"
        }
    ]
}

impl.Bind(ref.component("live_audio")) {
    owns = [impl.glob("crates/live-audio/**")]
    code = [impl.file("crates/live-audio/src/lib.rs")]
}

ael.Invariant("live_audio_rejects_before_open") {
    title = "対応外の機器は開始前に拒否する"
    statement = "live_audio は 48kHz、f32/i16/u16、選んだ ch、出力 2ch のいずれかを満たさないデバイスの stream を開かない。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_rejects_before_open")) {
    verified_by = [
        impl.symbol("output_without_48khz_is_rejected_with_reason", "crates/live-audio/tests/devices.rs")
    ]
    unverified = [impl.Gap { reason = "実機の backend が申告と違う形式で開く回帰は検出できない" }]
}

ael.Invariant("live_audio_selected_channel_only") {
    title = "選んだ 1ch だけを使う"
    statement = "live_audio の入力は選んだ 1ch だけを [-1, 1] の有限値にして下流へ渡し、複数チャネルを平均化しない。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_selected_channel_only")) {
    verified_by = [
        impl.symbol("stereo_input_defaults_to_the_first_channel_without_averaging", "crates/live-audio/tests/input.rs")
    ]
    unverified = [impl.Gap { reason = "OS が開いた構成の中で混ぜる回帰は検出できない" }]
}

ael.Invariant("live_audio_ring_never_blocks") {
    title = "ring は待たずに数える"
    statement = "live_audio の ring は満杯で新規 frame を捨て、空で無音を返し、どちらも待たずに回数と frames を数える。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_ring_never_blocks")) {
    verified_by = [
        impl.symbol("full_ring_keeps_old_frames_and_counts_dropped_new_ones", "crates/live-audio/tests/ring.rs")
        impl.symbol("empty_ring_is_filled_with_silence_and_counted", "crates/live-audio/tests/ring.rs")
    ]
    unverified = [impl.Gap { reason = "callback 内の確保とロックは監査（#69）まで検査しない" }]
}

ael.Invariant("live_audio_bounded_correction") {
    title = "クロック補正は上限内でゆっくり変わる"
    statement = "live_audio の入力クロック補正は ±1000ppm 以内で、変化は 100ppm/秒以下である。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_bounded_correction")) {
    verified_by = [
        impl.symbol("correction_is_clamped_and_changes_slowly", "crates/live-audio/src/drift.rs")
        impl.file("crates/live-audio/tests/drift.rs")
    ]
    unverified = [impl.Gap { reason = "実機のクロック差は測っていない" }]
}

ael.Invariant("live_audio_dsp_off_callbacks") {
    title = "HRTF とリサンプリングは worker だけ"
    statement = "live_audio の callback は HRTF とリサンプリングを行わず、専用の DSP worker だけが行う。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_dsp_off_callbacks")) {
    verified_by = [
        impl.symbol("callbacks_neither_resample_nor_call_the_dsp", "crates/live-audio/tests/pipeline.rs")
        impl.symbol("the_threaded_worker_processes_off_the_callback_thread_and_stops", "crates/live-audio/tests/pipeline.rs")
    ]
    unverified = [impl.Gap { reason = "実機の backend の callback thread は試験していない" }]
}

ael.Invariant("live_audio_settings_are_atomic") {
    title = "設定は一括で block 境界に適用する"
    statement = "live_audio は位置、input gain、EQ、master gain を 1 つの snapshot で受け取り、block の先頭でだけ適用する。制御側は queue が満杯でも待たない。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_settings_are_atomic")) {
    verified_by = [
        impl.symbol("azimuth_and_gain_move_together_and_never_mix_old_and_new", "crates/live-audio/tests/control.rs")
        impl.symbol("an_update_during_a_block_takes_effect_from_the_next_block", "crates/live-audio/tests/control.rs")
        impl.symbol("a_full_queue_never_blocks_and_keeps_only_the_latest", "crates/live-audio/tests/control.rs")
        impl.symbol("eq_and_gains_change_together_at_the_next_block_boundary", "crates/live-audio/tests/chain.rs")
    ]
    unverified = [impl.Gap { reason = "移動中の聞こえ方は人が試聴していない" }]
}

ael.Invariant("live_audio_faults_mute_and_latch") {
    title = "連続異常と無進捗はミュートして Faulted"
    statement = "live_audio は連続 10 callback の不足か超過、100ms の無進捗で出力をミュートして Faulted にし、明示的な reset まで開始しない。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_faults_mute_and_latch")) {
    verified_by = [
        impl.symbol("ten_consecutive_underflows_mute_and_fault_with_the_cause", "crates/live-audio/tests/session.rs")
        impl.symbol("a_stopped_dsp_worker_faults_after_100_ms_even_without_underflows", "crates/live-audio/tests/session.rs")
        impl.symbol("faulted_needs_an_explicit_reset_and_never_restarts_by_itself", "crates/live-audio/tests/session.rs")
    ]
    unverified = [impl.Gap { reason = "実機で callback が止まる故障は起こしていない" }]
}

ael.Invariant("live_audio_muted_until_unmute") {
    title = "開始直後はミュート"
    statement = "live_audio は Running に入った直後の出力を無音にし、明示的な Unmute の後に目標の -12dB から 960 frames で目標ゲインにする。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_muted_until_unmute")) {
    verified_by = [
        impl.symbol("output_is_silent_until_unmute_and_reaches_the_target_after_960_frames", "crates/live-audio/tests/session.rs")
        impl.symbol("the_ramp_is_relative_to_the_configured_gain", "crates/live-audio/tests/session.rs")
    ]
    unverified = [impl.Gap { reason = "聞こえ方は試聴していない" }]
}

ael.Invariant("live_audio_loopback_judged_by_observation") {
    title = "仮想デバイスは観測で判定する"
    statement = "live_audio の往復の確認は、デバイスの名前ではなく、48kHz 2ch で開けたこと、両方の callback の進行、送った側にだけ信号が届くことで判定し、欠ければ問題を返す（e06-record-routing の audio-routing、Issue #97）。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_loopback_judged_by_observation")) {
    verified_by = [
        impl.symbol("a_silent_loop_is_reported_even_though_the_device_opened", "crates/live-audio/tests/loopback.rs")
        impl.symbol("swapped_channels_are_reported", "crates/live-audio/tests/loopback.rs")
        impl.symbol("a_mono_mix_is_reported_as_leak_on_both_sides", "crates/live-audio/tests/loopback.rs")
        impl.symbol("callbacks_that_never_run_are_reported_and_signals_are_not_judged", "crates/live-audio/tests/loopback.rs")
        impl.symbol("only_48khz_stereo_devices_are_opened_whatever_the_name", "crates/live-audio/tests/loopback.rs")
    ]
    unverified = [impl.Gap { reason = "BlackHole と macOS の実機では実行していない（docs/spikes/blackhole-2ch.md）" }]
}

ael.Invariant("live_audio_recording_check_rejects_bad_routing") {
    title = "録画の左右の判定は崩れた経路を合格にしない"
    statement = "live_audio の録画の判定は、左右の入れ替わり、両側に出た音、音の数と長さと音量の違い、無音の録音を問題として返す（e06-record-routing の audio-routing、Issue #98）。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_recording_check_rejects_bad_routing")) {
    verified_by = [
        impl.symbol("swapped_channels_are_reported_for_every_burst", "crates/live-audio/tests/routing_check.rs")
        impl.symbol("a_mono_mix_is_reported", "crates/live-audio/tests/routing_check.rs")
        impl.symbol("a_delayed_copy_shows_as_more_bursts_or_a_longer_burst", "crates/live-audio/tests/routing_check.rs")
        impl.symbol("an_aligned_copy_shows_as_a_level_change", "crates/live-audio/tests/routing_check.rs")
        impl.symbol("a_silent_recording_is_reported", "crates/live-audio/tests/routing_check.rs")
    ]
    unverified = [impl.Gap { reason = "OBS の録画では実行していない（docs/OBS.md）。30ms より短い遅れの二重音は見逃すことがある" }]
}

ael.Invariant("live_audio_output_peak_ceiling") {
    title = "ライブ出力の peak 制限"
    statement = "live_audio の出力 callback の値の絶対値は 0.891251 以下である。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_output_peak_ceiling")) {
    verified_by = [
        impl.symbol("loud_dsp_output_never_exceeds_the_sample_peak_ceiling", "crates/live-audio/tests/session.rs")
        impl.symbol("the_callback_limits_the_peak_on_its_own", "crates/live-audio/src/live_output.rs")
    ]
    unverified = [impl.Gap { reason = "デバイスの形式への変換と OS の音量の後の値は検査しない" }]
}

ael.Invariant("live_audio_no_auto_resume") {
    title = "デバイス異常は安全停止し自動で再開しない"
    statement = "live_audio は切断、経路の切り替え、構成の変更、権限拒否でミュートして停止し、利用者が開始するまで stream を開かない。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_no_auto_resume")) {
    verified_by = [
        impl.symbol("a_disconnected_output_stops_muted_and_does_not_resume_on_reconnect", "crates/live-audio/tests/safety.rs")
        impl.symbol("rate_change_route_change_and_permission_loss_stop_the_session", "crates/live-audio/tests/safety.rs")
        impl.symbol("denied_permission_never_reaches_running", "crates/live-audio/tests/safety.rs")
    ]
    unverified = [impl.Gap { reason = "実機の backend が何を報告するかは確かめていない" }]
}

ael.Invariant("live_audio_rt_no_alloc") {
    title = "RT 経路は確保しない"
    statement = "live_audio の callback と DSP worker の処理ループはヒープの確保と解放をしない。"
    category = "safety"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_rt_no_alloc")) {
    verified_by = [
        impl.symbol("callbacks_and_the_worker_loop_do_not_allocate", "crates/live-audio/tests/rt_audit.rs")
        impl.symbol("the_worker_loop_with_the_real_hrtf_does_not_allocate", "crates/live-audio/tests/rt_audit_sdk.rs")
        impl.symbol("recording_keeps_the_worker_and_the_callbacks_allocation_free", "crates/live-capture/tests/rt_audit.rs")
    ]
    unverified = [impl.Gap { reason = "実機の backend と macOS の SDK 内の確保は検査しない。lock、IO、ログはコードの確認による" }]
}

ael.Invariant("live_audio_uses_the_common_chain") {
    title = "ライブも共通 DSP chain を通す"
    statement = "live_audio の DSP worker は HRTF の processor を必ず effects の Chain に入れて呼ぶ。出力側の ring へ積む値は master gain と limiter の後で、出力 callback のミュートの前である。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_uses_the_common_chain")) {
    verified_by = [
        impl.symbol("the_live_worker_and_the_offline_chain_produce_the_same_output", "crates/live-audio/tests/chain.rs")
        impl.symbol("the_worker_output_is_already_limited_and_delayed_by_the_lookahead", "crates/live-audio/tests/chain.rs")
        impl.symbol("the_configured_reverb_reaches_the_live_output", "crates/live-audio/tests/chain.rs")
    ]
    unverified = [impl.Gap { reason = "実機での聞こえ方と、limiter の 240 frames を含む E2E 遅延は測っていない" }]
}

ael.Invariant("live_audio_resource_record_names_the_machine") {
    title = "資源の記録は機械と commit を持つ"
    statement = "live_audio の資源の記録は OS、CPU、RAM、入出力の機器、commit を持ち、取得できない項目は理由を書く。値は warm-up の後の読み取りから求める（e07-release-quality の resource-soak、Issue #103）。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_resource_record_names_the_machine")) {
    verified_by = [
        impl.symbol("the_record_names_the_machine_the_devices_and_the_commit", "crates/live-audio/tests/resource.rs")
        impl.symbol("the_summary_covers_only_the_samples_after_the_warm_up", "crates/live-audio/tests/resource.rs")
    ]
    unverified = [impl.Gap { reason = "基準実機の値と、macOS の ps と sysctl の読み取りは確かめていない" }]
}

ael.Invariant("live_audio_soak_passes_only_with_evidence") {
    title = "soak は 60 分の結果でだけ合格にする"
    statement = "live_audio の soak は、停止、warm-up 後のドロップアウト、5 分からの RSS の 20MiB を超える増加を不合格にし、60 分に満たない実行を合格にしない。callback のないまま時刻が飛べば停止し、自動で再生を再開しない（e07-release-quality の resource-soak、Issue #104）。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_soak_passes_only_with_evidence")) {
    verified_by = [
        impl.symbol("a_soak_passes_only_after_60_minutes_without_stop_or_dropout", "crates/live-audio/tests/resource.rs")
        impl.symbol("rss_growth_is_judged_from_5_minutes_and_separates_transient_growth", "crates/live-audio/tests/resource.rs")
        impl.symbol("a_gap_without_callbacks_stops_muted_and_does_not_resume", "crates/live-audio/tests/safety.rs")
    ]
    unverified = [impl.Gap { reason = "基準実機の 60 分 soak と、実機のスリープ復帰で stream がどう振る舞うかは確かめていない" }]
}

ael.Invariant("live_audio_latency_judged_with_100_samples") {
    title = "遅延の判定は 100 回以上で行う"
    statement = "live_audio の測定は 100 回に満たない結果で 30ms の達成や未達を判定しない。"
    category = "consistency"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_latency_judged_with_100_samples")) {
    verified_by = [
        impl.symbol("percentiles_use_the_nearest_rank_and_judge_only_with_100_samples", "crates/live-audio/tests/measure.rs")
    ]
    unverified = [impl.Gap { reason = "実機の遅延と 60 分の安定性は測っていない" }]
}

ael.Invariant("live_audio_rejects_known_loopback") {
    category = "safety"
    title = "同じ仮想ループバックへの出力を拒否する"
    statement = "live_audio は入力と出力の ID が同じで、それが既知の仮想ループバック（BlackHole の公式のビルド）のとき、stream を開かずに output_loop を返す。物理の全二重デバイスは ID が同じでも拒否しない（e06-record-routing の audio-routing、D9、Issue #99）。"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_rejects_known_loopback")) {
    verified_by = [
        impl.symbol("the_same_known_loopback_for_input_and_output_is_refused_before_opening", "crates/live-audio/tests/tap.rs")
        impl.symbol("physical_duplex_devices_and_different_ids_are_not_refused", "crates/live-audio/tests/tap.rs")
        impl.symbol("every_known_id_is_refused_and_a_name_alone_is_not", "crates/live-audio/tests/tap.rs")
        impl.symbol("every_live_error_has_its_own_code", "src-tauri/tests/devices.rs")
    ]
    unverified = [impl.Gap { reason = "macOS の実機が返す BlackHole の ID は確かめていない。ID の違う経路で作るループは判定の対象外" }]
}

ael.Invariant("live_audio_tap_released_to_control") {
    category = "safety"
    title = "出力の受け口は制御側で破棄する"
    statement = "live_audio の DSP worker は出力の受け口を破棄せず制御側へ返し、制御側は終わりの理由を知らせる前に受け口を破棄しない（e06-record-routing の D10、Issue #99）。"
    scope = [ref.component("live_audio")]
}

impl.Bind(ref.invariant("live_audio_tap_released_to_control")) {
    verified_by = [
        impl.symbol("a_worker_thread_never_drops_a_tap", "crates/live-audio/tests/tap.rs")
        impl.symbol("a_failed_worker_does_not_end_the_tap_before_the_session_does", "crates/live-audio/tests/tap.rs")
        impl.symbol("stop_fault_and_drop_end_the_tap_once_with_the_reason", "crates/live-audio/tests/tap.rs")
    ]
    unverified = [impl.Gap { reason = "終わらない worker を切り離した直後に session を破棄すると、受け口は worker の thread の終了と一緒に破棄されうる" }]
}

ael.Operation(ref.component("live_audio"), "start") {
    title = "ライブ経路の開始"
    preserves = [
        ref.invariant("live_audio_rejects_before_open")
        ref.invariant("live_audio_selected_channel_only")
        ref.invariant("live_audio_rejects_known_loopback")
    ]
    statement = "選んだ入出力デバイスで stream を開き、DSP worker を起動して Running にする（e03-realtime-audio の live-device、live-pipeline、live-safety、Issue #10）。"
    pre = [
        "状態は Stopped。"
        "入出力とも 48kHz に対応し、sample 型は f32/i16/u16。入力 ch は存在する（既定 ch1）。"
    ]
    post = [
        "出力 ring に 512 frames を蓄積してから出力を始める。両 ring の容量は 4096 frames。"
        "Running に入った直後は出力がミュート。Unmute 後は -12dB から 20ms で ramp する。"
        "出力の最終段で sample peak を ±0.891251 に制限する（#8 と共用）。"
        "入力 ch は選んだ 1ch だけを使い、平均化しない。"
    ]
    errors = {
        "unsupported_rate" = "入力か出力が 48kHz に対応しない。stream を開かない。"
        "unsupported_sample_format" = "f32/i16/u16 以外。stream を開かない。"
        "invalid_channel" = "存在しない入力 ch。"
        "output_loop" = "入力と出力が同じ既知の仮想ループバックデバイス。stream を開かない。"
        "permission_denied" = "OS がマイクの権限を拒否した。Running にならない。"
    }
}

ael.Operation(ref.component("live_audio"), "run_realtime") {
    title = "リアルタイム処理の実行中の約束"
    preserves = [
        ref.invariant("live_audio_ring_never_blocks")
        ref.invariant("live_audio_bounded_correction")
        ref.invariant("live_audio_dsp_off_callbacks")
        ref.invariant("live_audio_settings_are_atomic")
        ref.invariant("live_audio_faults_mute_and_latch")
        ref.invariant("live_audio_muted_until_unmute")
        ref.invariant("live_audio_output_peak_ceiling")
        ref.invariant("live_audio_no_auto_resume")
        ref.invariant("live_audio_rt_no_alloc")
        ref.invariant("live_audio_uses_the_common_chain")
        ref.invariant("live_audio_resource_record_names_the_machine")
        ref.invariant("live_audio_soak_passes_only_with_evidence")
        ref.invariant("live_audio_latency_judged_with_100_samples")
        ref.invariant("live_audio_tap_released_to_control")
    ]
    statement = "Running 中の入力 callback、DSP worker、出力 callback が守る約束（e03-realtime-audio の live-pipeline、live-control、live-safety、live-measurement、Issue #10）。"
    pre = ["状態は Running。"]
    post = [
        "callback と DSP worker の処理ループは allocation、lock、IO、ログをせず、カウンタだけを更新する。"
        "HRTF とリサンプリングは DSP worker で行い、callback では行わない。"
        "出力クロック基準で、入力クロック差を ±1000ppm の範囲で吸収し、補正比を急変させない。"
        "ring が満杯なら新規サンプルを捨てて overflow を、空ならゼロで埋めて underflow を数える。"
        "設定はバージョン付き snapshot を block 境界でだけ適用する。"
    ]
    errors = {
        "faulted_xrun" = "1 秒内に連続 10 callback の不足または超過。ミュートして Faulted。"
        "faulted_stall" = "100ms 進捗がない。ミュートして Faulted。"
        "device_lost" = "切断・権限拒否・レート変更。ミュートして停止し、再接続しても自動で再生しない。"
    }
}

ael.Measure("live_e2e_latency_p95") {
    title = "ライブ経路の E2E 遅延 p95"
    statement = "有線機器の loopback で 100 回以上測った E2E 遅延の 95 パーセンタイル（e03-realtime-audio の live-measurement、Issue #10）。"
    description = "暫定目標は p95 30ms 以下（Bluetooth は対象外）。測定（03-08）と benchmark ができるまで Constraint の bound にはしない。未達なら計測値と原因を記録し、ADR で目標を変えるか改善するまで Gate C を保留する。"
    scope = [ref.component("live_audio")]
    unit = "ms"
}

ael.Decision("e03_output_clock_with_dsp_worker") {
    title = "出力クロック基準と専用 DSP worker"
    statement = "入力 callback → SPSC → DSP worker → SPSC → 出力 callback で処理し、worker 内のリサンプラーで出力クロックに合わせる。"
    rationale = "Issue #10 の確定仕様。入出力の stream は独立クロックで駆動され、callback サイズも一定でないため、DSP を callback から切り離して差を吸収する場所を作る（e03-realtime-audio の D2、D3）。"
    rejected_alternatives = {
        "dsp_in_output_callback" = "callback サイズが変わると処理時間が読めず、入力クロックとの差を吸収する場所がない。"
        "per_field_atomics" = "複数の atomic を個別に更新すると、途中の組み合わせが audio 側に見える（D7）。"
    }
    governs = [ref.component("live_audio"), ref.component("live_audio").operation("run_realtime")]
}

# ---- E-04 ASMR 専用 DSP・音質調整（OpenSpec change: e04-asmr-dsp、Issue #11）----
# spec-first: crate ができた時点で impl.Bind（owns と code）を足す。crates/effects は dsp_core に属する。

ael.Component("preset") {
    runtime = "rust_library_crate"
    title = "ASMR preset"
    statement = "crates/preset。preset schema v1 の JSON の読み書きと検証、同梱 preset を提供する（e04-asmr-dsp の asmr-preset、Issue #11）。"
    uses = [
        ael.Use(ref.component("dsp_core")) {
            purpose = "effects の設定型と範囲検査を使い、preset の値の検証を DSP と揃える。"
        }
        ael.Use(ref.component("trajectory")) {
            purpose = "preset の trajectory を E-02 の軌跡 schema v1 として検証する。"
        }
    ]
    forbids = [
        ael.Forbid(ref.component("audio_io")) {
            reason = "Issue #11: preset は録音パスやデバイスを含まず、WAV 入出力を知らない。"
        }
        ael.Forbid(ref.component("render_cli")) {
            reason = "Issue #11（D2）: preset は CLI と UI（E-05、#12）から使われる側。"
        }
        ael.Forbid(ref.component("desktop_shell")) {
            reason = "Issue #11（D2）: preset のモデルは GUI に依存しない。保存先と UI は E-05（#12）の範囲。"
        }
        ael.Forbid(ref.component("live_audio")) {
            reason = "Issue #11: preset はデバイス ID を含まず、ライブ経路を知らない。"
        }
    ]
}

ael.Operation(ref.component("preset"), "parse") {
    title = "preset JSON の読み込み"
    statement = "preset schema v1 を読み、検証を通った preset を返す（e04-asmr-dsp の asmr-preset、Issue #11）。"
    pre = ["入力は UTF-8 の JSON。"]
    post = [
        "フィールドは id/name/schema_version/position/trajectory/eq/reverb/master_gain_db。録音パスとデバイス ID は含まない。"
        "EQ の各ゲインは -6〜+6dB、reverb wet は 0〜0.15、値はすべて finite。"
        "serialize して deserialize すると同じ設定値になる。"
    ]
    errors = {
        "unsupported_schema_version" = "schema_version が 1 でない。フィールドと理由を返す。"
        "not_finite" = "NaN/Inf の値がある。フィールドと理由を返す。"
        "out_of_range" = "範囲外の値がある。フィールドと理由を返す。"
    }
}

impl.Bind(ref.component("preset")) {
    owns = [impl.glob("crates/preset/**")]
}

impl.Bind(ref.component("preset").operation("parse")) {
    code = [
        impl.symbol("Preset::parse", "crates/preset/src/lib.rs")
        impl.symbol("bundled", "crates/preset/src/lib.rs")
    ]
    verified_by = [
        impl.symbol("round_trip_keeps_every_setting", "crates/preset/tests/schema.rs")
        impl.symbol("the_orbit_preset_goes_around_once_clockwise_in_8_s", "crates/preset/tests/schema.rs")
        impl.symbol("unknown_versions_are_rejected_first", "crates/preset/tests/schema.rs")
        impl.symbol("out_of_range_and_non_finite_values_name_the_field", "crates/preset/tests/schema.rs")
        impl.symbol("recording_paths_and_device_ids_are_not_part_of_the_schema", "crates/preset/tests/schema.rs")
        impl.symbol("a_trajectory_is_read_and_survives_a_round_trip", "crates/preset/tests/schema.rs")
        impl.symbol("keyframe_times_survive_a_round_trip_exactly", "crates/preset/tests/schema.rs")
        impl.symbol("trajectory_errors_name_the_field_inside_the_preset", "crates/preset/tests/schema.rs")
        impl.symbol("the_distance_range_applies_to_the_position_and_the_trajectory", "crates/preset/tests/schema.rs")
        impl.symbol("bundled_presets_have_the_specified_values_and_round_trip", "crates/preset/tests/schema.rs")
        impl.symbol("every_bundled_preset_reproduces_its_output", "crates/voice-compass-cli/tests/presets.rs")
    ]
}

ael.Operation(ref.component("dsp_core"), "process_chain") {
    title = "ASMR DSP chain の処理"
    statement = "input gain → mono EQ → 距離 gain → HRTF → 任意 stereo reverb → master gain → stereo-linked limiter → sample-peak guard の順で 1 block を処理する（e04-asmr-dsp の dsp-chain、Issue #11）。"
    pre = ["chain は prepare 済み。設定は範囲検査を通っている（EQ ±6dB、reverb wet 0〜0.15）。"]
    post = [
        "ファイル変換とライブ処理で同じ段を同じ順序で使う。HRTF は 100% wet。"
        "出力は finite で、全サンプルの絶対値は 0.891251 以下。"
        "limiter は左右共通の gain で、ceiling -1dBFS、lookahead 240 frames、release 50ms。"
        "latency_frames は各段の遅延の和で、limiter 有効時は 240 を含む。"
        "ゲインの変更は 20ms の ramp、EQ の変更は 20ms の crossfade で移る。"
    ]
    errors = {
        "non_finite_output" = "段の途中で NaN/Inf が生じた。出力をミュートしてエラーを返す。"
        "invalid_coefficients" = "EQ の係数が NaN か不安定極になる。設定を拒否し、旧設定のまま処理を続ける。"
    }
}

impl.Bind(ref.component("dsp_core").operation("process_chain")) {
    code = [
        impl.symbol("Chain::process", "crates/effects/src/chain.rs")
        impl.symbol("Chain::flush", "crates/effects/src/chain.rs")
        impl.symbol("Chain::set_eq", "crates/effects/src/chain.rs")
        impl.symbol("Chain::set_input_gain", "crates/effects/src/chain.rs")
        impl.symbol("Chain::set_master_gain", "crates/effects/src/chain.rs")
        impl.symbol("EqSettings::new", "crates/effects/src/eq.rs")
        impl.symbol("Limiter::process", "crates/effects/src/limiter.rs")
        impl.symbol("Reverb::process", "crates/effects/src/reverb.rs")
    ]
    verified_by = [
        impl.symbol("stages_run_in_the_fixed_order", "crates/effects/src/chain/tests.rs")
        impl.symbol("distance_gain_is_applied_once_through_the_chain", "crates/voice-compass-cli/tests/chain.rs")
        impl.symbol("hrtf_output_is_fully_wet", "crates/effects/src/chain/tests.rs")
        impl.symbol("latency_is_the_sum_of_hrtf_and_lookahead", "crates/effects/src/chain/tests.rs")
        impl.symbol("block_size_does_not_change_the_output", "crates/effects/src/chain/tests.rs")
        impl.symbol("non_finite_stage_output_mutes_and_faults", "crates/effects/src/chain/tests.rs")
        impl.symbol("lookahead_is_compensated_in_offline_rendering", "crates/voice-compass-cli/tests/chain.rs")
        impl.symbol("eq_switch_crossfades_without_clicks", "crates/effects/src/chain/tests.rs")
        impl.symbol("gain_switch_ramps_without_clicks", "crates/effects/src/chain/tests.rs")
        impl.symbol("a_change_during_the_crossfade_is_applied_after_it", "crates/effects/src/chain/tests.rs")
        impl.symbol("gain_ramps_down_over_the_lookahead_and_meets_the_ceiling", "crates/effects/src/limiter/tests.rs")
        impl.symbol("gain_recovers_with_a_50_ms_time_constant", "crates/effects/src/limiter/tests.rs")
        impl.symbol("both_channels_share_one_gain", "crates/effects/src/limiter/tests.rs")
        impl.symbol("silence_and_full_scale_impulses_stay_below_the_ceiling", "crates/effects/src/limiter/tests.rs")
        impl.symbol("tail_fades_out_over_the_last_200_ms_and_is_zero_after_2_s", "crates/effects/src/reverb.rs")
        impl.symbol("reverb_adds_its_tail_only_when_enabled", "crates/effects/src/chain/tests.rs")
        impl.symbol("reverb_tail_is_rendered_to_the_end", "crates/voice-compass-cli/tests/chain.rs")
        impl.symbol("maximum_eq_stays_finite_and_below_the_ceiling", "crates/effects/src/chain/tests.rs")
        impl.symbol("rejected_eq_keeps_the_previous_setting", "crates/effects/src/chain/tests.rs")
        impl.symbol("non_finite_and_unstable_coefficients_are_rejected", "crates/effects/src/eq/tests.rs")
        impl.symbol("impulse_response_l1_norm_stays_below_4", "crates/effects/src/eq/tests.rs")
    ]
}

ael.Decision("e04_effects_in_dsp_core_preset_separate") {
    title = "エフェクトは DSP コア、preset は別 crate"
    statement = "EQ・reverb・limiter と chain は dsp_core に属する crates/effects に置き、preset schema の JSON は crates/preset に置く。"
    rationale = "Issue #11 の確定仕様がファイルとライブで同じ chain を求める。DSP コアに serde_json を持ち込まない方針（e02-spatial-trajectory の D1）を保つため、JSON は別 crate にする。"
    rejected_alternatives = {
        "effects_in_audio_core" = "契約と実装が同じ crate に混ざる。"
        "effects_in_spatial_dsp" = "Steam Audio への依存がエフェクトにも及ぶ。"
        "preset_in_trajectory" = "trajectory crate の責務が広がる。"
    }
    governs = [ref.component("preset"), ref.component("dsp_core").operation("process_chain")]
}

ael.Operation(ref.component("desktop_shell"), "start_render") {
    title = "変換ジョブの開始"
    statement = "dialog で選んだ入力と保存先で変換ジョブを worker に起こし、job_id を即返す（e05-desktop-ui の file-render-ui、Issue #12）。"
    pre = ["DTO は検証を通っている。入力と保存先は dialog で選ばれたパス。"]
    post = [
        "同時に走る render は 1 件。状態は Idle/Running/Completed/Cancelled/Failed で、render_progress は最大 10Hz、完了・取消・失敗は即時に通知する。"
        "取消は次の block 境界で受け付け、writer の終了後に Cancelled を通知する。一時ファイルを破棄し、既存の出力ファイルは変えない。"
    ]
    errors = {
        "render_busy" = "別の render が Running。"
        "live_running" = "Live が Running。v0.4 では CPU の競合を避けるため拒否する。"
        "invalid_dto" = "DTO が検証を通らない（未知の schema、範囲外の位置など）。code/message/retryable/details を返す。"
    }
}

ael.Operation(ref.component("desktop_shell"), "save_preset") {
    title = "preset の保存"
    statement = "preset を app-data 配下の JSON に一時ファイルと rename で保存する（e05-desktop-ui の preset-store、Issue #12）。"
    pre = ["preset は schema v1 の検証を通っている。"]
    post = ["保存は原子的で、再起動後に同じ設定値で読み込める。同梱 preset は変更しない。"]
    errors = {
        "builtin_read_only" = "同梱 preset を上書きまたは削除しようとした。複製を求める。"
        "io_failed" = "書き込みか rename に失敗した。既存のファイルは変えない。"
    }
}

ael.Decision("e05_rust_owns_audio_ui_controls") {
    title = "音声とファイルの処理は Rust、UI は制御と表示だけ"
    statement = "desktop_shell が worker で render と live を動かし、web_ui は検証済み DTO の command と間引いた event だけでやり取りする。IPC で PCM を送らない。"
    rationale = "Issue #12 の確定仕様。UI の state 更新を音声 callback に直接流さず、60 分の変換中も UI が応答するようにする。"
    rejected_alternatives = {
        "pcm_over_ipc" = "高頻度の PCM 往復は IPC と WebView を詰まらせる。"
        "type_generation_tool" = "#12 は型生成ツールを初期必須にしない。共有 fixture の契約テストで一致を確かめる。"
    }
    governs = [ref.component("desktop_shell").operation("start_render"), ref.component("desktop_shell").operation("save_preset")]
}

ael.Component("offline_render") {
    runtime = "rust_library_crate"
    title = "オフライン変換"
    statement = "crates/offline-render。vc-render の変換ループ（WAV 読み込み、DSP、一時ファイル経由の書き出し）を進捗の通知と block 境界の取消つきで提供する（e05-desktop-ui の D10、Issue #12）。"
    uses = [
        ael.Use(ref.component("dsp_core")) { purpose = "block ごとに DSP chain を呼ぶ。" }
        ael.Use(ref.component("audio_io")) { purpose = "WAV を読み、一時ファイル経由で書く。" }
        ael.Use(ref.component("trajectory")) { purpose = "軌跡 JSON から block ごとの Params を得る。" }
    ]
    preserves = [ref.invariant("cancelled_render_leaves_no_trace")]
    forbids = [
        ael.Forbid(ref.component("desktop_shell")) { reason = "Issue #12（D10）: CLI と UI の両方から使う側で、Tauri に依存しない。" }
        ael.Forbid(ref.component("render_cli")) { reason = "Issue #12（D10）: CLI が変換ループを呼ぶ向きに限る。" }
    ]
}

impl.Bind(ref.component("offline_render")) {
    owns = [impl.glob("crates/offline-render/**")]
    code = [
        impl.symbol("render_file", "crates/offline-render/src/job.rs")
        impl.symbol("render_file_observed", "crates/offline-render/src/job.rs")
    ]
}

ael.Invariant("cancelled_render_leaves_no_trace") {
    category = "safety"
    title = "取消した変換は何も残さない"
    statement = "block 境界か確定の直前で取り消した変換は、既存の出力、位置ログ、軌跡の写しを変えず、一時ファイルも残さない。"
    scope = [ref.component("offline_render")]
}

impl.Bind(ref.invariant("cancelled_render_leaves_no_trace")) {
    verified_by = [
        impl.symbol("cancel_at_a_block_boundary_keeps_the_existing_output", "crates/offline-render/tests/observe.rs")
        impl.symbol("cancel_keeps_the_existing_sidecar_files", "crates/offline-render/tests/observe.rs")
    ]
}

# ---- E-06 録音・配信音声ルーティング（OpenSpec change: e06-record-routing、Issue #13）----

ael.Component("live_record") {
    runtime = "rust_library_crate"
    title = "ライブ録音"
    statement = "crates/live-record。DSP worker から録音専用の bounded SPSC で受け、writer thread で 48kHz stereo float32 WAV に書く。.part/.partial の finalize と 60 分分割を受け持つ（e06-record-routing の D1、Issue #13）。"
    uses = [
        ael.Use(ref.component("audio_io")) { purpose = "WAV の header と書き出しを使う。" }
    ]
    forbids = [
        ael.Forbid(ref.component("desktop_shell")) { reason = "Issue #13（D1）: 録音は GUI に依存せず、desktop_shell から使われる側。" }
        ael.Forbid(ref.component("render_cli")) { reason = "Issue #13: 録音はライブ経路の機能で CLI を知らない。" }
        ael.Forbid(ref.component("live_audio")) { reason = "Issue #13（D1）: live_audio が queue に push する向きに限り、逆の依存を作らない。" }
    ]
    preserves = [
        ref.invariant("recording_has_no_hidden_gap")
        ref.invariant("record_push_never_waits")
        ref.invariant("recording_never_replaces_a_file")
        ref.invariant("overwrite_keeps_the_original_until_complete")
    ]
}

impl.Bind(ref.component("live_record")) {
    owns = [impl.glob("crates/live-record/**")]
}

impl.Bind(ref.component("live_record").operation("record")) {
    code = [
        impl.symbol("start_with", "crates/live-record/src/lib.rs")
        impl.file("crates/live-record/src/writer.rs")
    ]
    verified_by = [
        impl.symbol("a_one_second_recording_keeps_every_frame_in_order", "crates/live-record/tests/record.rs")
        impl.symbol("twenty_start_stop_cycles_leave_twenty_readable_files", "crates/live-record/tests/record.rs")
        impl.symbol("crossing_the_split_length_gives_two_files_without_a_gap", "crates/live-record/tests/record.rs")
        impl.symbol("the_sixty_minute_boundary_splits_a_block_without_losing_frames", "crates/live-record/src/writer.rs")
        impl.symbol("a_full_disk_leaves_a_partial_file_that_matches_the_report", "crates/live-record/tests/failures.rs")
        impl.symbol("a_denied_start_creates_no_file", "crates/live-record/tests/failures.rs")
    ]
    unverified = [impl.Gap {
        reason = "実際のディスク満杯と権限拒否は差し替えた書き込み先でだけ確かめた"
    }]
}

ael.Invariant("recording_has_no_hidden_gap") {
    category = "consistency"
    title = "録音の欠落を隠さない"
    statement = "queue が満杯か書き込みに失敗した録音は止まって原因を返し、残るファイルは開始から途切れのない frame だけを持つ（e06-record-routing の D3、D4、Issue #95）。"
    scope = [ref.component("live_record")]
}

impl.Bind(ref.invariant("recording_has_no_hidden_gap")) {
    verified_by = [
        impl.symbol("a_queue_overrun_stops_the_recording_and_keeps_what_was_queued", "crates/live-record/tests/failures.rs")
        impl.symbol("a_full_disk_leaves_a_partial_file_that_matches_the_report", "crates/live-record/tests/failures.rs")
    ]
}

ael.Invariant("record_push_never_waits") {
    category = "liveness"
    title = "録音の push は待たない"
    statement = "録音 queue への push は確保、ロック、IO、writer の待ち合わせをせず、DSP worker を止めない（e06-record-routing の live-record、Issue #95）。"
    scope = [ref.component("live_record")]
}

impl.Bind(ref.invariant("record_push_never_waits")) {
    verified_by = [impl.symbol("push_does_not_allocate_even_when_it_overruns", "crates/live-record/tests/realtime.rs")]
    unverified = [impl.Gap {
        reason = "テストは確保と解放だけを数える。ロックと system call がないことは code の review による"
    }]
}

ael.Invariant("recording_never_replaces_a_file") {
    title = "録音は既存ファイルを置き換えない"
    statement = "上書きの指定がない録音は、出力先、途中ファイル、連番の既存ファイルを置き換えず、名前があれば始めない（e06-record-routing の record-export、Issue #95）。"
    scope = [ref.component("live_record")]
}

impl.Bind(ref.invariant("recording_never_replaces_a_file")) {
    verified_by = [
        impl.symbol("existing_files_are_never_replaced", "crates/live-record/tests/record.rs")
        impl.symbol("a_target_created_during_the_recording_is_not_clobbered", "crates/live-record/tests/record.rs")
    ]
}

ael.Invariant("overwrite_keeps_the_original_until_complete") {
    category = "safety"
    title = "上書きは録音全体が成功するまで元のファイルを変えない"
    statement = "上書きを指定した録音は、開始の時点にあった出力先だけを、録音全体が失敗なく確定した後に置き換え、途中ファイルと連番は置き換えない（e06-record-routing の record-export、D6、Issue #96）。"
    scope = [ref.component("live_record")]
}

impl.Bind(ref.invariant("overwrite_keeps_the_original_until_complete")) {
    verified_by = [
        impl.symbol("the_original_is_unchanged_until_the_recording_is_finalized", "crates/live-record/tests/overwrite.rs")
        impl.symbol("an_interrupted_overwrite_keeps_the_original_and_saves_a_partial_file", "crates/live-record/tests/overwrite.rs")
        impl.symbol("a_failure_after_the_split_keeps_the_original", "crates/live-record/tests/overwrite.rs")
        impl.symbol("overwrite_applies_to_the_chosen_file_only", "crates/live-record/tests/overwrite.rs")
        impl.symbol("a_file_created_during_the_recording_is_not_replaced", "crates/live-record/tests/overwrite.rs")
    ]
}

ael.Operation(ref.component("live_record"), "record") {
    title = "ライブ録音"
    statement = "master/limiter 後・monitor mute 前の信号を録音し、停止時に finalize する（e06-record-routing の live-record、record-export、routing-failures、Issue #13）。"
    pre = [
        "ライブ経路は Running。出力先に既存ファイルがないか、上書きが明示指定されている。"
    ]
    post = [
        "48kHz stereo float32、L/R interleaved。録音開始時点を 0 frame とし、開始前の音を含めない。"
        "queue は 96,000 stereo frames の bounded SPSC。DSP worker は録音のために allocation、lock、IO をしない。"
        "書込中は .part.wav。停止時は queue を drain して header を確定し rename する。"
        "60 分（172,800,000 frames）ごとに分割し、2 本目から <name>_002.wav のように連番を付ける。"
        "上書き指定でも finalize 成功まで元ファイルを変えない。"
    ]
    errors = {
        "output_exists" = "出力先に既存ファイルがあり、上書きの指定がない。録音を始めない。"
        "queue_overrun" = "queue が満杯。録音を止めて .partial.wav を残し、ライブは続ける。"
        "disk_full" = "ディスク満杯。.partial.wav と保存済み frames を通知し、ライブは続ける。"
        "permission_denied" = "書き込めない。ファイルを作らない。"
    }
}

ael.Decision("e06_record_crate_and_blackhole_routing") {
    title = "録音は別 crate、配信は外部の BlackHole 2ch"
    statement = "録音の queue と writer は crates/live-record に置き、配信経路は利用者が入れる BlackHole 2ch → OBS を手順で示す。"
    rationale = "Issue #13 の確定仕様。live_audio を IO から切り離し、仮想オーディオドライバは独自開発しない。"
    rejected_alternatives = {
        "record_in_live_audio" = "リアルタイム経路の crate に IO と finalize が混ざる。"
        "bundle_virtual_driver" = "#13 は同梱・再配布・自動導入をしない。"
        "silent_drop_on_overrun" = "欠落を隠して続けると録音が壊れていることに気づけない。"
    }
    governs = [ref.component("live_record"), ref.component("live_record").operation("record")]
}

ael.Component("live_capture") {
    runtime = "rust_library_crate"
    title = "ライブと録音の組み合わせ"
    statement = "crates/live-capture。live_audio の出力の受け口を live_record の queue につなぎ、停止と Faulted で録音を確定する（e06-record-routing の D10、Issue #99）。"
    uses = [
        ael.Use(ref.component("live_audio")) { purpose = "LiveSession に出力の受け口を付け、停止と Faulted の通知を受ける。" }
        ael.Use(ref.component("live_record")) { purpose = "録音 queue と writer を始め、停止か中断を指示して結果を受け取る。" }
        ael.Use(ref.component("dsp_core")) { purpose = "LiveSession の型引数の AudioProcessor を指定する。" }
    ]
    forbids = [
        ael.Forbid(ref.component("desktop_shell")) { reason = "Issue #99（D10）: 画面なしで試験できるようにし、desktop_shell から使われる側にする。" }
        ael.Forbid(ref.component("render_cli")) { reason = "Issue #13: 録音はライブ経路の機能で CLI を知らない。" }
    ]
    preserves = [
        ref.invariant("monitor_and_record_are_independent")
        ref.invariant("recording_finalized_on_stop_and_fault")
    ]
}

impl.Bind(ref.component("live_capture")) {
    owns = [impl.glob("crates/live-capture/**")]
    code = [impl.file("crates/live-capture/src/lib.rs")]
}

ael.Invariant("monitor_and_record_are_independent") {
    category = "consistency"
    title = "monitor の mute と録音は独立"
    statement = "録音には mute と Unmute の ramp の前の、master と limiter の後の値が入り、録音の開始と停止は monitor の出力と mute の状態を変えない（e06-record-routing の audio-routing、D7、Issue #99）。"
    scope = [ref.component("live_capture")]
}

impl.Bind(ref.invariant("monitor_and_record_are_independent")) {
    verified_by = [
        impl.symbol("the_wav_matches_the_monitor_signal_sample_by_sample", "crates/live-capture/tests/capture.rs")
        impl.symbol("a_muted_monitor_records_the_same_sound_as_an_unmuted_one", "crates/live-capture/tests/capture.rs")
        impl.symbol("starting_and_stopping_a_recording_does_not_change_the_monitor", "crates/live-capture/tests/capture.rs")
    ]
    unverified = [impl.Gap { reason = "実機の音では確かめていない" }]
}

ael.Invariant("recording_finalized_on_stop_and_fault") {
    category = "consistency"
    title = "停止と Faulted で録音を確定する"
    statement = "録音中の停止は呼び出し側の操作なしで <name>.wav に、Faulted は .partial.wav（原因は中断）に確定し、指示は writer の IO を待たない（e06-record-routing の audio-routing、live-record、D3、D4、Issue #99）。"
    scope = [ref.component("live_capture")]
}

impl.Bind(ref.invariant("recording_finalized_on_stop_and_fault")) {
    verified_by = [
        impl.symbol("stopping_the_live_path_completes_the_recording_by_itself", "crates/live-capture/tests/capture.rs")
        impl.symbol("a_faulted_live_path_finalizes_the_recording_as_partial", "crates/live-capture/tests/capture.rs")
        impl.symbol("a_fault_does_not_wait_for_a_stalled_writer", "crates/live-capture/tests/capture.rs")
        impl.symbol("dropping_the_session_completes_the_recording", "crates/live-capture/tests/capture.rs")
    ]
    unverified = [impl.Gap { reason = "実機の切断では確かめていない" }]
}

# ---- E-07 品質保証・配布・ドキュメント（OpenSpec change: e07-release-quality、Issue #14）----

ael.Measure("soak_rss_growth_60min") {
    title = "60 分 soak の RSS 増加"
    statement = "基準機で 5 分の warm-up 後から 60 分までの RSS 増加（e07-release-quality の resource-soak、Issue #14）。"
    description = "目標は 20MiB 以下。allocator の一時増加と継続リークを分けて docs/benchmarks/ に記録する。未達なら原因を解消するか根拠付きの ADR で判定する。実測までは Constraint の bound にしない。"
    scope = [ref.component("live_audio")]
    unit = "MiB"
}

ael.Decision("e07_macos_arm64_release_with_evidence") {
    title = "macOS arm64 を正式対象とし、証拠付きでリリースを判定する"
    statement = "package.yml の matrix に macOS arm64 を明示して .app/.dmg と CLI archive を作り、Linux/Windows は experimental で残す。v1.0 は署名と notarization を必須とし、release checklist で未実測の項目を合格にしない。"
    rationale = "Issue #14 の確定仕様。採用 SDK と検証環境が macOS arm64 に限られ、他 OS の matrix を無断で消さない。"
    rejected_alternatives = {
        "separate_release_workflow" = "package.yml と二重管理になる（利用者の回答）。"
        "hash_only_regression" = "SDK 更新で hash は変わるため、差分波形と聴感で判断する。"
        "drop_linux_windows" = "#14 は既存 matrix の維持を求める。"
    }
    governs = [ref.component("desktop_shell"), ref.component("render_cli")]
}

# ---- E-08 Web 版（OpenSpec change: e08-web-render、Issue #198）----
# Web 版の画面からの変換はまだない。残りの verified_by は、テストができた PR で足す。

ael.Interface("web_render_worker") {
    mechanism = "api"
    compatibility = "Web 用のビルドで web_ui と web_render を同時に配信する。メッセージの形を変えるときは両側を同じ PR で直す"
    title = "Web Worker の変換メッセージ"
    statement = "web_ui が Web Worker に変換を頼み、web_render が進捗、完了、失敗を返す境界。"
    description = "取消は Worker の終了で行い、完了の通知が届いた出力だけを画面に渡す（e08-web-render の D4、Issue #198）。"
}

ael.Component("web_render") {
    runtime = "wasm32_emscripten_module"
    title = "ブラウザ内の変換"
    statement = "crates/web-render。offline_render の変換を WebAssembly にして、Web Worker から呼べる入口を提供する。"
    description = "JavaScript との受け渡しだけを受け持つ。Worker の側は web_ui の src/platform/web-render にある（e08-web-render の D1、Issue #204）。"
    implements = [ref.interface("web_render_worker")]
    uses = [
        ael.Use(ref.component("offline_render")) { purpose = "パスを使わない変換を呼び、進捗を受け取る（e08-web-render の D1）。" }
        ael.Use(ref.component("dsp_core")) { purpose = "位置と音の設定をデスクトップ版と同じ型と範囲で検証する。" }
        ael.Use(ref.component("trajectory")) { purpose = "軌跡 JSON をデスクトップ版と同じ規則で読む。" }
        ael.Use(ref.component("audio_io")) { purpose = "WAV を区切って読み書きし、エラーを分類する（e08-web-render の D5）。" }
    ]
    forbids = [
        ael.Forbid(ref.component("desktop_shell")) { reason = "Issue #198（D1）: Web 版は Tauri を含まない。" }
        ael.Forbid(ref.component("render_cli")) { reason = "Issue #198（D1）: 仮想ファイルシステムと CLI の引数を通さず、変換を直接呼ぶ。" }
        ael.Forbid(ref.component("live_audio")) { reason = "Issue #198: ブラウザでのリアルタイム処理は範囲外。" }
        ael.Forbid(ref.component("live_record")) { reason = "Issue #198: ブラウザでの録音は範囲外。" }
    ]
    preserves = [
        ref.invariant("web_audio_never_leaves_the_browser")
        ref.invariant("web_failure_exposes_no_partial_output")
        ref.invariant("no_silent_hrtf_substitute")
    ]
}

ael.Invariant("web_audio_never_leaves_the_browser") {
    category = "security"
    title = "音声をブラウザの外に送らない"
    statement = "Web 版は入力、出力、ファイル名、変換の設定をブラウザの外に送らない。"
    description = "Content Security Policy で通信先を配信元だけにし、変換の間に通信がないことをブラウザのテストで確かめる（e08-web-render の D9、Issue #206）。"
    scope = [ref.component("web_render"), ref.interface("web_render_worker")]
}

ael.Invariant("web_failure_exposes_no_partial_output") {
    category = "safety"
    title = "途中の出力を渡さない"
    statement = "Web 版で失敗したか取り消した変換は、途中までの出力を試聴も保存もできる状態にしない。"
    description = "偽の Worker を使うテストと、実際の wasm を使うブラウザのテストで確かめる（e08-web-render の browser-render、Issue #204、#206）。"
    scope = [ref.component("web_render"), ref.interface("web_render_worker")]
}

ael.Decision("e08_browser_only_render_in_worker") {
    title = "ブラウザの Worker だけで変換する"
    statement = "Web 版は offline_render を wasm32-unknown-emscripten でビルドし、スレッドなしの Web Worker で変換し、取消は Worker の終了で行う。"
    rationale = "Issue #198 の方針。#199 の試作で、スレッドなしの Chromium でネイティブ版との差が最大 1.8e-7 だった。SharedArrayBuffer 用の HTTP ヘッダも要らない。"
    rejected_alternatives = {
        "vc_render_in_virtual_fs" = "入出力の全体が wasm のメモリに載り、ハードリンクがないため上書きしない保存が失敗する。"
        "shared_memory_cancel_flag" = "SharedArrayBuffer が要り、COOP と COEP を返せる公開先に限られる。"
        "server_side_render" = "音声をサーバーに送ることになり、#198 の方針に反する。"
    }
    governs = [ref.component("web_render"), ref.interface("web_render_worker")]
}

ael.Assumption("e08_builtin_hrtf_may_be_served_on_the_web") {
    title = "内蔵 HRTF の Web 配布"
    statement = "Steam Audio の内蔵 HRTF を含む wasm を、公開の Web ページから配布できる。"
    description = "元データの利用条件を確かめ、著作権表示を付けて公開すると決めた。配布元の原文と、変更したデータの再配布の扱いは未確認（e08-web-render の D10、Issue #203）。"
    if_broken = "Web 版を公開できず、条件の明確な HRTF データを使う別の処理が要る。"
}

impl.Bind(ref.invariant("web_audio_never_leaves_the_browser")) {
    verified_by = [impl.file("tests/web-render/ui-check.mjs")]
    unverified = [impl.Gap { reason = "確かめたのは Chromium だけ。HTML の CSP は Worker に効かないので、公開先の HTTP ヘッダでの確認が残る（Issue #202、#203）" }]
}

impl.Bind(ref.invariant("web_failure_exposes_no_partial_output")) {
    verified_by = [
        impl.file("src/platform/web-render/run.test.ts")
        impl.file("src/platform/web-render/renderer.test.ts")
        impl.file("tests/web-render/check.mjs")
        impl.file("tests/web-render/ui-check.mjs")
    ]
    unverified = [impl.Gap { reason = "確かめたのは Chromium だけ（Issue #202）" }]
}

impl.Bind(ref.component("web_render")) {
    owns = [impl.glob("crates/web-render/**")]
    code = [impl.symbol("render", "crates/web-render/src/lib.rs")]
}
