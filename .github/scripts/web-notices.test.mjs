// Web 版の著作権表示のページ（Issue #203）。
import { fileURLToPath } from "node:url";
import { expect, it } from "vite-plus/test";
import { rustPackages } from "./license-notices.mjs";
import { renderPage, webEntries } from "./web-notices.mjs";

const root = fileURLToPath(new URL("../..", import.meta.url));
const item = {
  name: "a",
  version: "1",
  license: "MIT",
  url: "https://example.com/a",
  texts: ["x"],
};
const page = (overrides) =>
  renderPage({
    entries: [item],
    crates: [item],
    packages: [item],
    csp: "<meta csp>",
    ...overrides,
  });

it("wasm に入るライブラリとデータの表示が記録にある", () => {
  const html = page({ entries: webEntries(root) });
  for (const text of [
    "Copyright 2017-2023 Valve Corporation.",
    "Copyright (c) 2001 The Regents of the University of California. All Rights Reserved",
    "grant users permission to\nreproduce",
    "Google Spherical Harmonics Library",
    "FlatBuffers",
    "Dario Mambro",
    "Symonics GmbH",
    "Jean-loup Gailly",
    "Emscripten authors",
    "musl as a whole is licensed",
    "LLVM Exceptions",
  ]) {
    expect(html).toContain(text);
  }
});

it("表示の本文を HTML として解釈させない", () => {
  const html = page({ crates: [{ ...item, texts: ['<script>"&'] }] });
  expect(html).toContain("<pre>&lt;script>&quot;&amp;</pre>");
  expect(html).not.toContain("<script");
});

it("欠けた表示や、条件の分からない依存があれば失敗する", () => {
  expect(() => page({ crates: [] })).toThrow("Rust の crate");
  expect(() => page({ packages: [{ ...item, license: undefined }] })).toThrow(
    "license が分からない",
  );
});

it("指定した crate から到達する依存だけを集める", () => {
  const node = (id, ...deps) => ({
    id,
    deps: deps.map((pkg) => ({ pkg, dep_kinds: [{ kind: null }] })),
  });
  const metadata = {
    workspace_members: ["app", "web", "core"],
    packages: ["app", "web", "core", "gui", "wav"].map((id) => ({ id })),
    resolve: {
      nodes: [
        node("app", "gui"),
        node("web", "core"),
        node("core", "wav"),
        node("gui"),
        node("wav"),
      ],
    },
  };
  expect(rustPackages(metadata, ["web"]).map(({ id }) => id)).toEqual(["wav"]);
});
