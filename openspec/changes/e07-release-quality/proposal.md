## Why

v0.1〜v0.5 の機能を v1.0 として配布するには、DSP の数値品質、長時間の安定性、ライセンス、配布物、利用者向け docs を証拠付きで確かめる必要がある（Issue #14）。

## What Changes

- DSP の数値テスト（固定 fixture）と、hash だけに頼らない音響回帰テスト（frame 長、finite、無音、peak、左右 ch、差分波形）を足す
- baseline WAV は数秒の固定入力とともにリポジトリの `tests/fixtures` に同梱し、SDK 更新時は差分波形と聴感のレビュー後に PR で更新する
- CPU・メモリ・headroom の計測と 60 分 soak を行い、`docs/benchmarks/` に端末情報と commit 付きで記録する
- `.github/workflows/package.yml` の matrix に macOS arm64 を明示し、.app/.dmg と CLI の arm64 archive を作る。Linux/Windows は experimental として残す。署名と notarization は資格情報があるときだけ行う
- license 台帳と `THIRD_PARTY_NOTICES` を作る
- 利用者向け docs と release checklist を作る。アプリと CLI の version を揃える

## Capabilities

### New Capabilities
- `dsp-quality-tests`: DSP の数値テスト
- `audio-regression`: baseline との音響回帰比較
- `resource-soak`: リソース計測と長時間試験
- `macos-package`: macOS arm64 の配布物
- `license-audit`: 第三者素材の台帳と notice
- `user-docs`: 利用者向け docs
- `release-gate`: リリース判定と version 方針

### Modified Capabilities
なし

## Impact

- `crates/*` のテスト、`tests/fixtures/`
- `.github/workflows/package.yml`（Package ジョブ。CI の ci.yml は変えない）
- `docs/benchmarks/`、`docs/`、`THIRD_PARTY_NOTICES`、`docs/release/CHECKLIST.md`
- `src-tauri/tauri.conf.json`、`package.json`、各 `Cargo.toml` の version
