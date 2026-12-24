// ci.yml の web-render job の約束を照合する。内蔵 HRTF を含むものを残さないことと、取得する版が
// 固定されていること（Issue #205）。
import { readFileSync } from "node:fs";
import { expect, it } from "vite-plus/test";

const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const workflow = read("../workflows/ci.yml");
const job = /^ {2}web-render:\n((?: {4}.*\n|\n)+)/m.exec(workflow)?.[1] ?? "";

it("wasm と WAV を artifact にも cache にも残さない", () => {
  expect(job).toContain(".github/scripts/web-render.sh");
  expect(job).not.toMatch(/upload-artifact|rust-cache|sccache/);
  // cache に置くのは、配布元の SDK の zip だけ。
  const cached = [...job.matchAll(/^ {10}path: (.*)$/gm)].map(([, path]) => path);
  expect(cached).toEqual(["${{ runner.temp }}/steamaudio.zip"]);
});

it("取得するものの版を固定する", () => {
  expect(workflow).toMatch(/^ {2}EMSDK_COMMIT: [0-9a-f]{40}$/m);
  expect(workflow).toMatch(/^ {2}PLAYWRIGHT_VERSION: "\d+\.\d+\.\d+"$/m);
  const emsdk = /^ {2}EMSDK_VERSION: "(.+)"$/m.exec(workflow)?.[1];
  expect(read("web-render.sh")).toContain(`grep -qF ' ${emsdk} '`);
  const dependencies = read("../../tests/wasm-spike/build-deps.sh").match(/^fetch \w+ .*$/gm);
  expect(dependencies).toHaveLength(2);
  expect(dependencies?.every((line) => / [0-9a-f]{40}$/.test(line))).toBe(true);
});
