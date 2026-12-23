<!--VITE PLUS START-->

# Using Vite+, the Unified Toolchain for the Web

This project is using Vite+, a unified toolchain built on top of Vite, Rolldown, Vitest, tsdown, Oxlint, Oxfmt, and Vite Task. Vite+ wraps runtime management, package management, and frontend tooling in a single global CLI called `vp`. Vite+ is distinct from Vite, and it invokes Vite through `vp dev` and `vp build`. Run `vp help` to print a list of commands and `vp <command> --help` for information about a specific command.

Docs are local at `node_modules/vite-plus/docs` or online at https://viteplus.dev/guide/.

## Built-in Commands vs Scripts

`vp <name>` runs a built-in command. `vp run <name>` runs a `package.json` script or a `vite.config.ts` task. Scripts cannot overwrite built-ins, so `vp dev` and `vp run dev` may do different things. Check `package.json` and `vite.config.ts` first, and run `vp run <name>` when the project defines a script or task with that name.

## Tool Versions

Run `vp toolchain` to show versions and relationships in the active Vite+
release. Add a tool name to select part of the graph. For example, run
`vp toolchain vite`. Use `--global` to ignore the local `vite-plus` package. Use
`vp why <package>` to show the package-manager dependency graph.

## Review Checklist

- [ ] Run `vp install` after pulling remote changes and before getting started.
- [ ] Run `vp check` and `vp test` to format, lint, type check and test changes.
- [ ] Check if there are `vite.config.ts` tasks or `package.json` scripts necessary for validation, run via `vp run <script>`.
- [ ] If setup, runtime, or package-manager behavior looks wrong, run `vp env doctor` and include its output when asking for help.

<!--VITE PLUS END-->

## 完了前の検証（verification-gate）

作業の完了を宣言する前に、次の検証条件を `mcp__verification-gate__verify_define` で登録し、変更後に `verify_run` を `{}` で実行する。条件は CI（`.github/workflows/ci.yml`）の手順と揃えてある。Rust を変更していないときは `rust-` で始まる条件を、フロントエンドを変更していないときは `fe-` で始まる条件を、`verify_run` の `id` で個別に省いてよい。

```json
{
  "conditions": [
    { "id": "fe-check", "description": "型・lint（vp check）", "command": ["vp", "check", "--no-fmt"], "timeout_sec": 300 },
    { "id": "fe-biome", "description": "Biome lint", "command": ["vp", "run", "lint:biome"], "timeout_sec": 300 },
    { "id": "fe-fallow", "description": "未使用コードの検出", "command": ["vp", "run", "lint:fallow"], "timeout_sec": 300 },
    { "id": "fe-dupes", "description": "重複コードの検出", "command": ["vp", "run", "lint:duplicates"], "timeout_sec": 300 },
    { "id": "fe-test", "description": "フロントエンドのテスト", "command": ["vp", "test", "--passWithNoTests"], "timeout_sec": 600 },
    { "id": "fe-build", "description": "ビルド（tsc と vp build）", "command": ["vp", "run", "build"], "timeout_sec": 600 },
    { "id": "rust-fmt", "description": "Rust の整形", "command": ["cargo", "fmt", "--all", "--check"], "timeout_sec": 120 },
    { "id": "rust-clippy", "description": "clippy（警告はエラー）", "command": ["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"], "timeout_sec": 900 },
    { "id": "rust-test", "description": "Rust のテスト", "command": ["cargo", "test", "--locked", "--workspace"], "timeout_sec": 900 },
    { "id": "rust-clippy-live", "description": "Live を有効にしたアプリの clippy", "command": ["cargo", "clippy", "--locked", "-p", "voice-compass", "--all-targets", "--features", "live", "--", "-D", "warnings"], "timeout_sec": 900 },
    { "id": "rust-test-live", "description": "Live を有効にしたアプリのテスト", "command": ["cargo", "test", "--locked", "-p", "voice-compass", "--features", "live"], "timeout_sec": 900 }
  ]
}
```

Rust のビルドには Tauri 用のシステムライブラリ（Linux では `libwebkit2gtk-4.1-dev` など）が要る。

## Rust の書き方

ルート `Cargo.toml` の `[workspace.lints]` と `clippy.toml` は [BeautifulRust](https://github.com/morganlinton/BeautifulRust) の `lints/` を、アプリ向けに調整して取り入れたもの。ライブラリ向けの `missing_docs`、`missing_panics_doc`、`missing_errors_doc`、`exhaustive_enums`、`print_stdout`、`print_stderr` は外してある。lint を抑えるときは `#[allow]` ではなく、理由を付けた `#[expect(..., reason = "...")]` を使う。

## Pull Request の運用

Claude Code Plugin の追加だけの Pull Request は、CI（`.github/workflows/ci.yml` の `auto-merge-plugin`）が自動でマージする。手動でマージしない。

対象は、`.claude/settings.json` だけを変更し、`enabledPlugins` に登録済みのマーケットプレイスのプラグインを追加するだけのもの。判定は `.github/scripts/is-plugin-addition.mjs` が行う。`env` やマーケットプレイスの変更、既存プラグインの変更や削除を含むものは対象外で、通常どおりレビューを待つ。

## Issue の仕様化（OpenSpec と AEL）

Issue を詳細化して仕様にするときは `.agents/skills/issue-spec-pipeline/SKILL.md` に、Epic を仕様化して Sub Issue と PR まで作るときは `.agents/skills/epic-spec-pipeline/SKILL.md` に従う。OpenSpec（`openspec/`）で人が読む仕様を書き、AEL（`.ael/`）で機械的に検証できる仕様に落とし、`openspec validate --strict`、`ael check --strict`、`ael vet` を通す。`ael pin` とコミットの前には利用者に確認する。
