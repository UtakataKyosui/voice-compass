//! preset の保存（e05-desktop-ui の preset-store、Issue #90）。
//!
//! 利用者の preset は 1 件 1 ファイルの JSON で、保存先のディレクトリに一時ファイルへ書いてから
//! rename する。同梱 preset は読み取り専用。読めない JSON は `quarantine/` に移し、知らない
//! `schema_version` のファイルは触らない。読み書きの検証は `crates/preset` が行う。

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use preset::{Preset, Reason};
use serde_json::{Value, json};
use tempfile::NamedTempFile;

use crate::dto::{
    PresetDraft, PresetDto, PresetList, PresetWarning, PresetWarningCode, SCHEMA_VERSION, ToneDto,
    check_preset_id,
};
use crate::error::{ErrorCode, IpcError};

/// 隔離先のディレクトリ名。
const QUARANTINE: &str = "quarantine";

fn io_error(error: &io::Error) -> IpcError {
    IpcError::new(
        ErrorCode::IoFailed,
        format!("preset の保存先を読み書きできません: {error}"),
    )
}

fn invalid_preset(error: &preset::PresetError) -> IpcError {
    IpcError::new(
        ErrorCode::InvalidPreset,
        format!("preset が不正です: {error}"),
    )
    .with_details(json!({ "field": error.field }))
}

fn read_only() -> IpcError {
    IpcError::new(
        ErrorCode::PresetReadOnly,
        "同梱の preset は変更できません。複製して編集してください",
    )
}

fn not_found(id: &str) -> IpcError {
    IpcError::new(ErrorCode::PresetNotFound, "preset がありません")
        .with_details(json!({ "id": id }))
}

fn bundled() -> Result<Vec<Preset>, IpcError> {
    preset::bundled().map_err(|error| invalid_preset(&error))
}

/// 利用者の preset の DTO。同梱は呼び出し側が `builtin` を立てる。
fn dto(preset: &Preset) -> PresetDto {
    let settings = preset.chain_settings();
    PresetDto {
        id: preset.id().to_owned(),
        name: preset.name().to_owned(),
        builtin: false,
        position: preset.position().into(),
        tone: ToneDto {
            low_db: settings.eq.low_db(),
            high_db: settings.eq.high_db(),
            reverb_wet: settings.reverb.value(),
            master_gain_db: settings.master_gain.db(),
        },
    }
}

/// 読み込んだ利用者の preset とそのファイル。
struct Stored {
    path: PathBuf,
    preset: Preset,
}

/// 保存先の 1 回の走査の結果。
struct Scan {
    user: Vec<Stored>,
    warnings: Vec<PresetWarning>,
}

/// 利用者の preset の保存先。
#[derive(Debug)]
pub struct PresetStore {
    directory: PathBuf,
    /// 隔離したファイルの警告。隔離した後の走査では見つからないので、起動している間は持つ。
    quarantined: Vec<PresetWarning>,
}

fn warning(file: &Path, code: PresetWarningCode, message: impl Into<String>) -> PresetWarning {
    PresetWarning {
        file: file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        code,
        message: message.into(),
    }
}

impl PresetStore {
    /// `directory` は最初の保存まで作らない。
    #[must_use]
    pub const fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            quarantined: Vec::new(),
        }
    }

    /// `path` を上書きせずに隔離先へ移す。
    fn quarantine(&mut self, path: &Path, reason: &str) -> Result<(), PresetWarning> {
        let failed = |error: io::Error| {
            let message = format!("読めないファイルを隔離できませんでした: {error}");
            warning(path, PresetWarningCode::Unreadable, message)
        };
        let directory = self.directory.join(QUARANTINE);
        fs::create_dir_all(&directory).map_err(failed)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut target = directory.join(name.as_ref());
        let mut suffix = 1_u32;
        while fs::symlink_metadata(&target).is_ok() {
            target = directory.join(format!("{suffix}-{name}"));
            suffix += 1;
        }
        fs::rename(path, &target).map_err(failed)?;
        let message = format!("読めないため {QUARANTINE}/ に移しました: {reason}");
        self.quarantined
            .push(warning(path, PresetWarningCode::Quarantined, message));
        Ok(())
    }

    /// 1 つのファイルを読む。使えない場合は警告を返す。隔離した場合は `None`。
    fn load(&mut self, path: &Path) -> Result<Option<Preset>, PresetWarning> {
        let json = match fs::read_to_string(path) {
            Ok(json) => json,
            // UTF-8 でない内容は、読めない JSON として隔離する。
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                return self.quarantine(path, "UTF-8 ではありません").map(|()| None);
            }
            Err(error) => {
                let message = format!("読み込めません: {error}");
                return Err(warning(path, PresetWarningCode::Unreadable, message));
            }
        };
        match Preset::parse(&json) {
            Ok(preset) => Ok(Some(preset)),
            // 新しい版が書いたファイルかもしれないので、残す。
            Err(error) if error.reason == Reason::UnsupportedVersion => Err(warning(
                path,
                PresetWarningCode::UnsupportedSchemaVersion,
                "対応していない schema_version の preset です。ファイルは残しています",
            )),
            Err(error) => self.quarantine(path, &error.to_string()).map(|()| None),
        }
    }

    fn scan(&mut self) -> Result<Scan, IpcError> {
        let mut paths = Vec::new();
        match fs::read_dir(&self.directory) {
            Ok(entries) => {
                for entry in entries {
                    let path = entry.map_err(|error| io_error(&error))?.path();
                    if path.extension().is_some_and(|ext| ext == "json") && !path.is_dir() {
                        paths.push(path);
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(&error)),
        }
        paths.sort();

        let mut seen: HashSet<String> = bundled()?
            .iter()
            .map(|preset| preset.id().to_owned())
            .collect();
        let mut scan = Scan {
            user: Vec::new(),
            warnings: Vec::new(),
        };
        for path in paths {
            match self.load(&path) {
                Ok(Some(preset)) if check_preset_id(preset.id()).is_err() => {
                    scan.warnings.push(warning(
                        &path,
                        PresetWarningCode::Unreadable,
                        "ID に使えない文字があります。ファイルは残しています",
                    ));
                }
                Ok(Some(preset)) if !seen.insert(preset.id().to_owned()) => {
                    scan.warnings.push(warning(
                        &path,
                        PresetWarningCode::DuplicateId,
                        "他の preset と ID が同じです。ファイルは残しています",
                    ));
                }
                Ok(Some(preset)) => scan.user.push(Stored { path, preset }),
                Ok(None) => {}
                Err(warning) => scan.warnings.push(warning),
            }
        }
        Ok(scan)
    }

    /// 同梱と利用者の preset。読めない JSON はここで隔離する。
    ///
    /// # Errors
    /// 保存先のディレクトリを読めない場合。
    pub fn list(&mut self) -> Result<PresetList, IpcError> {
        let scan = self.scan()?;
        let mut presets: Vec<PresetDto> = bundled()?
            .iter()
            .map(|preset| PresetDto {
                builtin: true,
                ..dto(preset)
            })
            .collect();
        presets.extend(scan.user.iter().map(|stored| dto(&stored.preset)));
        let mut warnings = self.quarantined.clone();
        warnings.extend(scan.warnings);
        Ok(PresetList {
            schema_version: SCHEMA_VERSION,
            presets,
            warnings,
        })
    }

    /// 利用者の preset を保存する。同じ ID があれば置き換える。
    ///
    /// # Errors
    /// 同梱の ID、内容の不正、複製元がない、保存先に別のファイルがある、書けない場合。
    pub fn save(&mut self, draft: &PresetDraft) -> Result<(), IpcError> {
        check_preset_id(&draft.id)?;
        let bundled = bundled()?;
        if bundled.iter().any(|preset| preset.id() == draft.id) {
            return Err(read_only());
        }
        let scan = self.scan()?;
        let mut presets = bundled.iter().chain(scan.user.iter().map(|s| &s.preset));
        let existing = scan.user.iter().find(|s| s.preset.id() == draft.id);
        // 画面にない項目（軌跡など）は、置き換える preset か複製元のものを残す。
        let base = match (existing, &draft.base_id) {
            (Some(stored), _) => Some(&stored.preset),
            (None, Some(base_id)) => Some(
                presets
                    .find(|preset| preset.id() == base_id)
                    .ok_or_else(|| not_found(base_id))?,
            ),
            (None, None) => None,
        };
        let json = compose(base, draft)?;

        fs::create_dir_all(&self.directory).map_err(|error| io_error(&error))?;
        let mut file = NamedTempFile::new_in(&self.directory).map_err(|error| io_error(&error))?;
        file.write_all(json.as_bytes())
            .and_then(|()| file.as_file().sync_all())
            .map_err(|error| io_error(&error))?;
        let written = match existing {
            Some(stored) => file.persist(&stored.path),
            None => file.persist_noclobber(self.directory.join(format!("{}.json", draft.id))),
        };
        written.map(drop).map_err(|error| {
            if error.error.kind() == io::ErrorKind::AlreadyExists {
                IpcError::new(
                    ErrorCode::PresetConflict,
                    "保存先に別のファイルがあるため、保存しませんでした",
                )
            } else {
                io_error(&error.error)
            }
        })
    }

    /// 利用者の preset を削除する。
    ///
    /// # Errors
    /// 同梱の ID、指定の preset がない、削除できない場合。
    pub fn delete(&mut self, id: &str) -> Result<(), IpcError> {
        if bundled()?.iter().any(|preset| preset.id() == id) {
            return Err(read_only());
        }
        let scan = self.scan()?;
        let stored = scan
            .user
            .iter()
            .find(|stored| stored.preset.id() == id)
            .ok_or_else(|| not_found(id))?;
        fs::remove_file(&stored.path).map_err(|error| io_error(&error))
    }
}

/// `base` の JSON の画面にある項目を `draft` で置き換え、`crates/preset` の検査を通す。
fn compose(base: Option<&Preset>, draft: &PresetDraft) -> Result<String, IpcError> {
    let mut document: Value = match base {
        Some(preset) => {
            let json = preset.to_json().map_err(|error| invalid_preset(&error))?;
            serde_json::from_str(&json)
                .map_err(|error| IpcError::new(ErrorCode::Internal, error.to_string()))?
        }
        None => json!({ "schema_version": preset::SCHEMA_VERSION, "trajectory": null }),
    };
    let tone = draft.tone;
    document["id"] = json!(draft.id);
    document["name"] = json!(draft.name);
    document["position"] = json!(draft.position);
    document["eq"] = json!({ "low_db": tone.low_db, "high_db": tone.high_db });
    document["reverb"] = json!({ "wet": tone.reverb_wet });
    document["master_gain_db"] = json!(tone.master_gain_db);
    Preset::parse(&document.to_string())
        .and_then(|preset| preset.to_json())
        .map_err(|error| invalid_preset(&error))
}
