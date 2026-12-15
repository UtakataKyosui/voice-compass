---
paths:
  - "src/**"
  - "vite.config.ts"
  - "index.html"
  - "package.json"
  - "tsconfig*.json"
  - "biome.json"
  - "components.json"
---

# フロントエンドのコーディング規則

## ツール
- ツールは Vite+（`vp`）に統一します。`npm`、`npx`、`vite` を直接呼ばず、`vp install`、`vp dev`、`vp run <script>` を使います。パッケージマネージャは pnpm です（`packageManager` で版を固定）。
- lint は Oxlint（`vp lint`、`vp check` に含まれる）と Biome（`vp run lint:biome`）の 2 本立てです。Biome は lint だけに使い、整形には使いません（`formatter.enabled = false`）。
- 整形は `vp fmt`（Oxfmt）です。編集後は Hook が自動で整形します。リポジトリ全体を一度に整形し直すことはしません。

## TypeScript と React
- `tsconfig.json` は `strict` で、未使用の変数と引数はエラーです。`any`、`@ts-ignore`、非 null アサーション `!` で型の問題を隠しません。
- `src/` 配下の import には `@/` エイリアスを使います（例: `@/lib/utils`）。
- コンポーネントは関数コンポーネントと hooks で書きます。
- Rust 側の呼び出しは `@tauri-apps/api` の `invoke` を使い、コマンド名と引数・戻り値の型を 1 か所にまとめます。

## UI
- UI 部品は shadcn/ui（`components.json`、style は `base-nova`、アイコンは lucide）を使います。部品の追加は shadcn の CLI で行い、`src/components/ui/` を手で書き起こしません。
- スタイルは Tailwind CSS v4 で書き、クラスの結合には `cn`（`@/lib/utils`）を使います。

## 検証
- 完了前に `vp check --no-fmt`、`vp run lint:biome`、`vp run lint:fallow`、`vp run lint:duplicates`、`vp test --passWithNoTests`、`vp run build` を通します。
- 未使用のエクスポートと重複コードは fallow が検出します。ベースライン（`.fallow-baseline.json`）を増やして通すことはしません。
