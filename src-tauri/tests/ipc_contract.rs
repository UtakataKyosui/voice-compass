//! IPC の契約（e05-desktop-ui の tauri-ipc、Issue #85）。
//!
//! `tests/fixtures/ipc/` の JSON は `src/ipc/contract.test.ts` も読む。両方が同じ値として解釈する
//! ことで、Rust の DTO と TypeScript の型がずれないようにする。

use offline_render::engine::TestEnginePolicy;
#[cfg(feature = "live")]
use std::sync::Arc;

#[cfg(feature = "live")]
use live_audio::ThreadRunner;
#[cfg(feature = "live")]
use live_audio::fake::FakeBackend;
use live_audio::fake::{device, range_48k};
use live_audio::{DeviceInfo, Direction, SampleType};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::Manager as _;
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};
use tempfile::TempDir;
use voice_compass_lib::commands::Presets;
use voice_compass_lib::devices::DeviceSource;
use voice_compass_lib::dto::{
    AppFeatures, CancelRenderRequest, DeletePresetRequest, DeviceList, Diagnostics,
    EngineErrorEvent, EngineStateEvent, ExportTrajectoryRequest, LevelsEvent, PresetList,
    RecordingStateEvent, RenderProgressEvent, Request, RevealOutputRequest, SavePresetRequest,
    SetLiveMutedRequest, SetParametersRequest, StartLiveRequest, StartRecordingRequest,
    StartRenderRequest, StartRenderResponse, StopLiveRequest, StopRecordingRequest, decode,
};
use voice_compass_lib::error::{ErrorCode, IpcError};
#[cfg(feature = "live")]
use voice_compass_lib::live::{LiveController, LiveEvents, LiveHandle, NoHrtf};
use voice_compass_lib::presets::PresetStore;
use voice_compass_lib::render::RenderJobs;

/// 48kHz の 2ch の出力だけを持つ fake のデバイス。
fn fake_headphones() -> DeviceInfo {
    device(
        "out-1",
        Direction::Output,
        vec![range_48k(2, SampleType::F32)],
    )
}

/// feature `live` のときだけ登録する command（Issue #114）。
const LIVE_COMMANDS: [&str; 6] = [
    "start_live",
    "stop_live",
    "set_parameters",
    "set_live_muted",
    "start_recording",
    "stop_recording",
];

#[cfg(feature = "live")]
struct Silent;

#[cfg(feature = "live")]
impl LiveEvents for Silent {
    fn engine_state(&self, _event: EngineStateEvent) {}
    fn engine_error(&self, _event: EngineErrorEvent) {}
    fn levels(&self, _event: LevelsEvent) {}
    fn recording_state(&self, _event: RecordingStateEvent) {}
}

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("fixture は JSON")
}

struct Case {
    command: String,
    name: String,
    request: Value,
    error: Value,
}

fn cases() -> Vec<Case> {
    let text = |value: &Value| value.as_str().expect("文字列").to_owned();
    fixture(include_str!("fixtures/ipc/requests.json"))
        .as_array()
        .expect("配列")
        .iter()
        .map(|case| Case {
            command: text(&case["command"]),
            name: text(&case["case"]),
            request: case["request"].clone(),
            error: case["error"].clone(),
        })
        .collect()
}

fn check<T: Request>(value: Value) -> Result<(), IpcError> {
    decode::<T>(value).map(drop)
}

fn validate(command: &str, request: Value) -> Result<(), IpcError> {
    match command {
        "start_live" => check::<StartLiveRequest>(request),
        "stop_live" => check::<StopLiveRequest>(request),
        "set_live_muted" => check::<SetLiveMutedRequest>(request),
        "set_parameters" => check::<SetParametersRequest>(request),
        "start_recording" => check::<StartRecordingRequest>(request),
        "stop_recording" => check::<StopRecordingRequest>(request),
        "start_render" => check::<StartRenderRequest>(request),
        "cancel_render" => check::<CancelRenderRequest>(request),
        "export_trajectory" => check::<ExportTrajectoryRequest>(request),
        "reveal_output" => check::<RevealOutputRequest>(request),
        "save_preset" => check::<SavePresetRequest>(request),
        "delete_preset" => check::<DeletePresetRequest>(request),
        // どの fixture の期待値とも違うので、テストは失敗する。
        other => Err(IpcError::new(ErrorCode::Internal, other)),
    }
}

#[test]
fn every_request_fixture_is_accepted_or_rejected_with_its_code() {
    for case in cases() {
        let code = validate(&case.command, case.request)
            .err()
            .map_or(Value::Null, |error| json!(error.code));
        assert_eq!(code, case.error, "{} {}", case.command, case.name);
    }
}

fn roundtrip<T: DeserializeOwned + Serialize>(value: &Value) {
    let parsed: T = serde_json::from_value(value.clone()).expect("読める");
    let written = serde_json::to_value(parsed).expect("書ける");
    assert_eq!(&written, value, "同じ JSON に戻る");
}

#[test]
fn response_fixtures_match_the_dto() {
    let responses = fixture(include_str!("fixtures/ipc/responses.json"));
    roundtrip::<StartRenderResponse>(&responses["start_render"]);
    roundtrip::<DeviceList>(&responses["list_devices"]);
    roundtrip::<Diagnostics>(&responses["get_diagnostics"]);
    roundtrip::<AppFeatures>(&responses["app_features"]);
    roundtrip::<PresetList>(&responses["list_presets"]);
}

#[test]
fn event_fixtures_match_the_dto() {
    let events = fixture(include_str!("fixtures/ipc/events.json"));
    let each = |name: &str| events[name].as_array().expect("配列").clone();
    for value in each("engine_state") {
        roundtrip::<EngineStateEvent>(&value);
    }
    for value in each("render_progress") {
        roundtrip::<RenderProgressEvent>(&value);
    }
    for value in each("levels") {
        roundtrip::<LevelsEvent>(&value);
    }
    for value in each("engine_error") {
        roundtrip::<EngineErrorEvent>(&value);
    }
}

#[test]
fn recording_event_fixtures_match_the_dto() {
    let events = fixture(include_str!("fixtures/ipc/events.json"));
    for value in events["recording_state"].as_array().expect("配列") {
        roundtrip::<RecordingStateEvent>(value);
    }
}

#[test]
fn the_error_codes_are_exactly_those_of_the_fixture() {
    let errors = fixture(include_str!("fixtures/ipc/errors.json"));
    assert_eq!(errors["codes"], json!(ErrorCode::ALL), "code の一覧");
    for sample in errors["samples"].as_array().expect("配列") {
        roundtrip::<IpcError>(sample);
        let error: IpcError = serde_json::from_value(sample.clone()).expect("読める");
        assert_eq!(error.retryable, error.code.retryable(), "{error}");
    }
}

/// preset の保存先を一時ディレクトリにした mock のアプリ。
struct App {
    window: WebviewWindow<MockRuntime>,
    directory: TempDir,
}

fn app() -> App {
    let directory = TempDir::new().expect("tempdir");
    let app = voice_compass_lib::register_commands(tauri::test::mock_builder())
        .build(mock_context(noop_assets()))
        .expect("mock の app を作れる");
    app.manage(Presets::new(PresetStore::new(
        directory.path().to_path_buf(),
    )));
    let jobs = RenderJobs::new(TestEnginePolicy::Deny);
    #[cfg(feature = "live")]
    let gate = jobs.live_gate();
    app.manage(jobs);
    // 実機の音声デバイスは使わない。
    app.manage(DeviceSource::new(|| Ok(vec![fake_headphones()])));
    #[cfg(feature = "live")]
    app.manage(
        LiveHandle::spawn(move || {
            LiveController::<FakeBackend, ThreadRunner, NoHrtf>::new(None, gate, Arc::new(Silent))
        })
        .expect("thread を作れる"),
    );
    let window = WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("window を作れる");
    App { window, directory }
}

/// UI と同じ名前と引数で invoke する。失敗は `Err` に内容を返す。
fn invoke(app: &App, command: &str, body: Value) -> Result<Value, Value> {
    let url = if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    get_ipc_response(
        &app.window,
        InvokeRequest {
            cmd: command.to_owned(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: url.parse().expect("URL"),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: tauri::http::HeaderMap::default(),
            invoke_key: INVOKE_KEY.to_owned(),
        },
    )
    .map(|body| body.deserialize().expect("JSON の応答"))
}

/// fixture の正常系の引数。
fn valid_request(command: &str) -> Value {
    let case = cases()
        .into_iter()
        .find(|case| case.command == command && case.name == "valid")
        .expect("正常系の fixture");
    json!({ "request": case.request })
}

#[test]
fn every_command_rejects_its_bad_requests_with_the_fixture_code() {
    let app = app();
    for case in cases() {
        // 正常系は、別のテストで確かめる。登録していない command は code を返せない。
        let unregistered =
            !cfg!(feature = "live") && LIVE_COMMANDS.contains(&case.command.as_str());
        if case.error.is_null() || unregistered {
            continue;
        }
        let body = json!({ "request": case.request });
        let error = invoke(&app, &case.command, body).expect_err("失敗を返す");
        assert_eq!(error["code"], case.error, "{} {}", case.command, case.name);
        assert!(error["message"].is_string(), "message: {error}");
        assert!(error["retryable"].is_boolean(), "retryable: {error}");
        assert!(error.get("details").is_some(), "details: {error}");
    }
}

/// HRTF のないアプリの Live は、成功に見せずに失敗する。
#[cfg(feature = "live")]
#[test]
fn live_commands_never_report_success_without_a_live_engine() {
    let app = app();
    for (command, code) in [
        ("start_live", "hrtf_unavailable"),
        ("set_parameters", "live_not_running"),
        ("set_live_muted", "live_not_running"),
        ("start_recording", "live_not_running"),
    ] {
        let error = invoke(&app, command, valid_request(command)).expect_err("失敗を返す");
        assert_eq!(error["code"], code, "{command}");
    }
    invoke(&app, "stop_live", valid_request("stop_live")).expect("停止中の停止は何もしない");
    invoke(&app, "stop_recording", valid_request("stop_recording"))
        .expect("録音していないときの停止は何もしない");
}

/// Live のないビルド（v1.0 の配布物）は、Live の command を登録しない。
#[cfg(not(feature = "live"))]
#[test]
fn a_build_without_live_does_not_register_the_live_commands() {
    let app = app();
    for command in LIVE_COMMANDS {
        let error = invoke(&app, command, valid_request(command)).expect_err("失敗する");
        assert_eq!(
            error.as_str(),
            Some(format!("Command {command} not found").as_str()),
            "登録されていない"
        );
    }
}

#[test]
fn app_features_reports_whether_live_is_built_in() {
    let features = invoke(&app(), "app_features", json!({})).expect("成功する");
    assert_eq!(
        features,
        json!({ "schema_version": 1, "live": cfg!(feature = "live") })
    );
}

#[test]
fn list_devices_returns_the_enumerated_devices() {
    let list = invoke(&app(), "list_devices", json!({})).expect("一覧");
    assert_eq!(list["schema_version"], 1, "{list}");
    assert_eq!(list["devices"][0]["id"], "out-1", "{list}");
    assert_eq!(list["devices"][0]["output"]["error"], Value::Null, "{list}");
}

#[test]
fn preset_commands_save_list_and_delete() {
    let app = app();
    let ids = || {
        let list = invoke(&app, "list_presets", json!({})).expect("一覧");
        list["presets"]
            .as_array()
            .expect("配列")
            .iter()
            .map(|preset| preset["id"].clone())
            .collect::<Vec<_>>()
    };
    let bundled = ids();

    invoke(&app, "save_preset", valid_request("save_preset")).expect("保存できる");
    assert!(ids().contains(&json!("user.sample")), "一覧に出る");
    invoke(&app, "delete_preset", valid_request("delete_preset")).expect("削除できる");
    assert_eq!(ids(), bundled, "元に戻る");
}

#[test]
fn greet_is_gone() {
    let error = invoke(&app(), "greet", json!({ "name": "x" })).expect_err("失敗する");
    assert!(
        error.as_str().is_some_and(|text| text.contains("greet")),
        "登録されていない: {error}"
    );
}

#[test]
fn neither_shell_nor_opener_is_allowed_or_linked() {
    let capability = fixture(include_str!("../capabilities/default.json"));
    let permissions = capability["permissions"].as_array().expect("配列");
    for permission in permissions {
        let name = permission.as_str().expect("文字列");
        assert!(
            !name.starts_with("shell:") && !name.starts_with("opener:"),
            "{name}"
        );
    }
    let manifest = include_str!("../Cargo.toml");
    for plugin in ["tauri-plugin-shell", "tauri-plugin-opener"] {
        assert!(!manifest.contains(plugin), "{plugin} を削除する");
    }
}

#[test]
fn render_commands_return_a_job_id_and_reject_unknown_jobs() {
    let app = app();
    let directory = app.directory.path();
    let request = json!({ "request": {
        "schema_version": 1,
        "input": directory.join("missing.wav"),
        "output": directory.join("out.wav"),
        "placement": { "kind": "fixed", "position": {
            "azimuth_deg": 0.0, "elevation_deg": 0.0, "distance_m": 1.0 } },
        "overwrite": false,
        "tone": null,
    } });
    let started = invoke(&app, "start_render", request).expect("job を返す");
    assert_eq!(started, json!({ "job_id": 1 }), "job_id はすぐに返る");
    let cancel = json!({ "request": { "schema_version": 1, "job_id": 99 } });
    let error = invoke(&app, "cancel_render", cancel).expect_err("知らない job");
    assert_eq!(error["code"], "unknown_job", "{error}");
    let reveal = json!({ "request": { "schema_version": 1, "job_id": 99 } });
    let error = invoke(&app, "reveal_output", reveal).expect_err("知らない job");
    assert_eq!(error["code"], "unknown_job", "{error}");
}

#[test]
fn export_trajectory_writes_the_json_and_never_overwrites_silently() {
    let app = app();
    let path = app.directory.path().join("path.json");
    let json = include_str!("fixtures/ipc/templates/orbit.json");
    let export = |json: &str, overwrite: bool| {
        let request = json!({ "request": {
            "schema_version": 1, "path": path, "json": json, "overwrite": overwrite,
        } });
        invoke(&app, "export_trajectory", request)
    };

    export(json, false).expect("書き出せる");
    assert_eq!(
        std::fs::read_to_string(&path).expect("読める"),
        json,
        "内容"
    );
    let other = include_str!("fixtures/ipc/templates/left_to_right.json");
    let error = export(other, false).expect_err("上書きしない");
    assert_eq!(error["code"], "output_exists", "{error}");
    assert_eq!(
        std::fs::read_to_string(&path).expect("読める"),
        json,
        "不変"
    );
    let error = export("{}", true).expect_err("不正な軌跡");
    assert_eq!(error["code"], "invalid_trajectory", "{error}");
    assert_eq!(
        std::fs::read_to_string(&path).expect("読める"),
        json,
        "不変"
    );
    export(other, true).expect("上書きの指定があれば置き換える");
    let names: Vec<_> = std::fs::read_dir(app.directory.path())
        .expect("読める")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["path.json"], "一時ファイルは残らない");
}
