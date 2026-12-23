//! preset の保存、復元、同梱、隔離（Issue #90）。

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use voice_compass_lib::dto::{PositionDto, PresetDraft, PresetList, PresetWarningCode, ToneDto};
use voice_compass_lib::error::ErrorCode;
use voice_compass_lib::presets::PresetStore;

const WHISPER: &str = "builtin.whisper.v1";

fn draft(id: &str, base_id: Option<&str>) -> PresetDraft {
    PresetDraft {
        id: id.to_owned(),
        base_id: base_id.map(str::to_owned),
        name: "耳元".to_owned(),
        position: PositionDto {
            azimuth_deg: 90.0,
            elevation_deg: -5.0,
            distance_m: 0.2,
        },
        tone: ToneDto {
            low_db: 1.5,
            high_db: -2.0,
            reverb_wet: 0.05,
            master_gain_db: -9.0,
        },
    }
}

fn store(dir: &TempDir) -> PresetStore {
    PresetStore::new(dir.path().join("presets"))
}

fn user_ids(list: &PresetList) -> Vec<&str> {
    list.presets
        .iter()
        .filter(|preset| !preset.builtin)
        .map(|preset| preset.id.as_str())
        .collect()
}

/// 保存先のファイル（隔離先を含む）の名前と内容。
fn files(directory: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(directory).expect("読める") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            let inner = files(&path);
            found.extend(
                inner
                    .into_iter()
                    .map(|(n, c)| (format!("quarantine/{n}"), c)),
            );
        } else {
            let name = path
                .file_name()
                .expect("名前")
                .to_string_lossy()
                .into_owned();
            found.push((name, fs::read_to_string(&path).unwrap_or_default()));
        }
    }
    found.sort();
    found
}

#[test]
fn a_saved_preset_is_restored_by_a_new_store() {
    let dir = TempDir::new().expect("tempdir");
    let saved = draft("user.one", None);
    store(&dir).save(&saved).expect("保存できる");

    // 再起動の代わりに、同じ保存先から作り直す。
    let list = store(&dir).list().expect("一覧");
    let restored = list
        .presets
        .iter()
        .find(|preset| preset.id == "user.one")
        .expect("復元される");
    assert!(!restored.builtin, "利用者の preset");
    assert_eq!(restored.name, saved.name, "名前");
    assert_eq!(restored.position, saved.position, "位置");
    assert_eq!(restored.tone, saved.tone, "音の設定");
    assert!(list.warnings.is_empty(), "{:?}", list.warnings);
    let names: Vec<_> = files(&dir.path().join("presets"))
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["user.one.json"], "一時ファイルは残らない");
}

#[test]
fn saving_the_same_id_replaces_the_file() {
    let dir = TempDir::new().expect("tempdir");
    let mut store = store(&dir);
    store.save(&draft("user.one", None)).expect("保存できる");
    let mut changed = draft("user.one", None);
    changed.name = "変更後".to_owned();
    store.save(&changed).expect("置き換えられる");

    let list = store.list().expect("一覧");
    assert_eq!(user_ids(&list), ["user.one"], "1 件のまま");
    assert_eq!(list.presets[list.presets.len() - 1].name, "変更後", "内容");
}

#[test]
fn bundled_presets_are_listed_read_only_and_can_be_duplicated() {
    let dir = TempDir::new().expect("tempdir");
    let mut store = store(&dir);
    let before = store.list().expect("一覧");
    assert!(
        before.presets.iter().any(|p| p.id == WHISPER && p.builtin),
        "同梱"
    );

    let save = store
        .save(&draft(WHISPER, None))
        .expect_err("上書きできない");
    let delete = store.delete(WHISPER).expect_err("削除できない");
    assert_eq!(save.code, ErrorCode::PresetReadOnly, "{save}");
    assert_eq!(delete.code, ErrorCode::PresetReadOnly, "{delete}");

    store
        .save(&draft("user.copy", Some(WHISPER)))
        .expect("複製できる");
    let after = store.list().expect("一覧");
    assert_eq!(
        after.presets[..before.presets.len()],
        before.presets,
        "同梱は不変"
    );
    assert_eq!(user_ids(&after), ["user.copy"], "複製");

    store
        .delete("user.copy")
        .expect("利用者の preset は削除できる");
    assert_eq!(store.list().expect("一覧"), before, "元に戻る");
    let missing = store.delete("user.copy").expect_err("もうない");
    assert_eq!(missing.code, ErrorCode::PresetNotFound, "{missing}");
    let base = store
        .save(&draft("user.other", Some("user.none")))
        .expect_err("複製元がない");
    assert_eq!(base.code, ErrorCode::PresetNotFound, "{base}");
}

#[test]
fn broken_files_are_quarantined_and_the_others_are_read() {
    let dir = TempDir::new().expect("tempdir");
    let presets = dir.path().join("presets");
    store(&dir)
        .save(&draft("user.good", None))
        .expect("保存できる");
    fs::write(presets.join("broken.json"), "{ not json").expect("書ける");
    fs::write(presets.join("binary.json"), [0xff_u8, 0xfe]).expect("書ける");

    let mut store = store(&dir);
    let list = store.list().expect("一覧");
    assert_eq!(user_ids(&list), ["user.good"], "他は読める");
    let warned: Vec<_> = list
        .warnings
        .iter()
        .map(|w| (w.file.as_str(), w.code))
        .collect();
    let quarantined = PresetWarningCode::Quarantined;
    assert_eq!(
        warned,
        [("binary.json", quarantined), ("broken.json", quarantined)],
        "警告"
    );
    assert_eq!(
        fs::read_to_string(presets.join("quarantine/broken.json")).expect("残っている"),
        "{ not json",
        "内容は変えない"
    );
    assert!(!presets.join("broken.json").exists(), "元の場所にはない");
    assert_eq!(
        store.list().expect("一覧").warnings,
        list.warnings,
        "警告は残る"
    );

    // 同じ名前の壊れたファイルは、先に隔離したものを上書きしない。
    fs::write(presets.join("broken.json"), "second").expect("書ける");
    store.list().expect("一覧");
    assert_eq!(
        fs::read_to_string(presets.join("quarantine/broken.json")).expect("残っている"),
        "{ not json",
        "先のファイル"
    );
    assert_eq!(
        fs::read_to_string(presets.join("quarantine/1-broken.json")).expect("別名"),
        "second",
        "後のファイル"
    );
}

#[test]
fn an_unknown_schema_version_is_kept_and_never_overwritten() {
    let dir = TempDir::new().expect("tempdir");
    let presets = dir.path().join("presets");
    fs::create_dir_all(&presets).expect("作れる");
    let newer = r#"{"schema_version":2,"id":"user.new"}"#;
    fs::write(presets.join("user.new.json"), newer).expect("書ける");

    let mut store = store(&dir);
    let list = store.list().expect("一覧");
    assert!(user_ids(&list).is_empty(), "一覧に出さない");
    assert_eq!(
        list.warnings[0].code,
        PresetWarningCode::UnsupportedSchemaVersion,
        "警告"
    );
    let error = store
        .save(&draft("user.new", None))
        .expect_err("黙って上書きしない");
    assert_eq!(error.code, ErrorCode::PresetConflict, "{error}");
    assert_eq!(
        files(&presets),
        [("user.new.json".to_owned(), newer.to_owned())],
        "不変で、一時ファイルもない"
    );
}

#[test]
fn duplicate_ids_are_warned_and_left_alone() {
    let dir = TempDir::new().expect("tempdir");
    let presets = dir.path().join("presets");
    store(&dir)
        .save(&draft("user.one", None))
        .expect("保存できる");
    fs::copy(presets.join("user.one.json"), presets.join("z.json")).expect("複写");

    let list = store(&dir).list().expect("一覧");
    assert_eq!(user_ids(&list), ["user.one"], "1 件だけ");
    assert_eq!(
        list.warnings[0].code,
        PresetWarningCode::DuplicateId,
        "警告"
    );
    assert!(presets.join("z.json").exists(), "消さない");
}

#[test]
fn invalid_drafts_are_rejected_without_writing() {
    let dir = TempDir::new().expect("tempdir");
    let mut store = store(&dir);
    let mut far = draft("user.one", None);
    far.position.distance_m = 0.0;
    let mut loud = draft("user.one", None);
    loud.tone.master_gain_db = 1.0;
    for (bad, code) in [
        (far, ErrorCode::InvalidPreset),
        (loud, ErrorCode::InvalidPreset),
        (draft("../escape", None), ErrorCode::InvalidPreset),
    ] {
        let error = store.save(&bad).expect_err("拒否する");
        assert_eq!(error.code, code, "{error}");
    }
    assert!(!dir.path().join("presets").exists(), "何も作らない");
}
