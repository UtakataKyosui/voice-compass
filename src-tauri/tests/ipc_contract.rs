//! IPC の契約（e05-desktop-ui の tauri-ipc、Issue #85）。
//!
//! `tests/fixtures/ipc/` の JSON は `src/ipc/contract.test.ts` も読む。両方が同じ値として解釈する
//! ことで、Rust の DTO と TypeScript の型がずれないようにする。

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};
use voice_compass_lib::dto::{
    CancelRenderRequest, DeletePresetRequest, DeviceList, EngineErrorEvent, EngineStateEvent,
    LevelsEvent, PresetList, RenderProgressEvent, Request, SavePresetRequest, SetParametersRequest,
    StartLiveRequest, StartRenderRequest, StartRenderResponse, StopLiveRequest, decode,
};
use voice_compass_lib::error::{ErrorCode, IpcError};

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
        "set_parameters" => check::<SetParametersRequest>(request),
        "start_render" => check::<StartRenderRequest>(request),
        "cancel_render" => check::<CancelRenderRequest>(request),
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
fn the_error_codes_are_exactly_those_of_the_fixture() {
    let errors = fixture(include_str!("fixtures/ipc/errors.json"));
    assert_eq!(errors["codes"], json!(ErrorCode::ALL), "code の一覧");
    for sample in errors["samples"].as_array().expect("配列") {
        roundtrip::<IpcError>(sample);
        let error: IpcError = serde_json::from_value(sample.clone()).expect("読める");
        assert_eq!(error.retryable, error.code.retryable(), "{error}");
    }
}

fn window() -> WebviewWindow<MockRuntime> {
    let app = voice_compass_lib::register_commands(tauri::test::mock_builder())
        .build(mock_context(noop_assets()))
        .expect("mock の app を作れる");
    WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("window を作れる")
}

/// UI と同じ名前と引数で invoke し、失敗の内容を返す。
fn invoke_error(window: &WebviewWindow<MockRuntime>, command: &str, body: Value) -> Value {
    let url = if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    get_ipc_response(
        window,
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
    .expect_err("失敗を返す")
}

#[test]
fn nine_commands_are_registered_and_never_report_false_success() {
    let window = window();
    for case in cases() {
        let body = json!({ "request": case.request });
        let error = invoke_error(&window, &case.command, body);
        let expected = match case.error {
            Value::Null => json!("not_implemented"),
            code => code,
        };
        assert_eq!(error["code"], expected, "{} {}", case.command, case.name);
        assert!(error["message"].is_string(), "message: {error}");
        assert!(error["retryable"].is_boolean(), "retryable: {error}");
        assert!(error.get("details").is_some(), "details: {error}");
    }
    for command in ["list_devices", "list_presets"] {
        let error = invoke_error(&window, command, json!({}));
        assert_eq!(error["code"], "not_implemented", "{command}");
    }
}

#[test]
fn greet_is_gone() {
    let error = invoke_error(&window(), "greet", json!({ "name": "x" }));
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
