// ブラウザの Worker での変換を、製品の TypeScript と wasm で確かめる（Issue #204）。
// 使い方: node check.mjs <HRTF ありの wasm> <HRTF なしの wasm> <ネイティブの vc-render>
// wasm は crates/web-render/build-wasm.sh で作る。出力の WAV には内蔵 HRTF が畳み込まれているので残さない。
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "vite-plus";

const [withHrtf, withoutHrtf, native] = process.argv.slice(2);
if (!native) {
  console.error("使い方: node check.mjs <HRTF ありの wasm> <HRTF なしの wasm> <vc-render>");
  process.exit(2);
}
// Playwright はリポジトリの依存に入れず、環境にあるものを使う。
const { chromium } = createRequire(import.meta.url)("playwright");
const path = (relative) => fileURLToPath(new URL(relative, import.meta.url));
const fixtures = path("../fixtures/regression");
const work = mkdtempSync(join(tmpdir(), "web-render-"));

await build({
  configFile: false,
  logLevel: "warn",
  resolve: { alias: { "@": path("../../src") } },
  build: {
    outDir: join(work, "page"),
    rollupOptions: {
      input: fileURLToPath(new URL("./page.ts", import.meta.url)),
      output: { entryFileNames: "page.js" },
    },
  },
});

/** 変換の後の wasm のメモリの大きさ（減ることはないので、最大量になる）を知らせる入口。 */
const probe = `import create from "/hrtf/web-render.mjs";
export default async (options) => {
  const module = await create(options);
  return { callMain(args) {
    const code = module.callMain(args);
    const request = new XMLHttpRequest();
    request.open("POST", "/memory?" + module.HEAPU8.length, false);
    request.send();
    return code;
  } };
};`;
const TYPES = { js: "text/javascript", mjs: "text/javascript", wasm: "application/wasm" };
let memory = 0;
const server = createServer(({ url }, response) => {
  const send = (type, body) => response.writeHead(200, { "content-type": type }).end(body);
  if (url === "/") {
    return send("text/html", '<!doctype html><script type="module" src="/page.js"></script>');
  }
  if (url === "/probe.mjs") {
    return send("text/javascript", probe);
  }
  if (url.startsWith("/memory?")) {
    memory = Number(url.split("?")[1]);
    return send("text/plain", "");
  }
  const file =
    url === "/input.wav"
      ? join(fixtures, "input.wav")
      : url.startsWith("/hrtf/")
        ? join(withHrtf, url.slice(6))
        : url.startsWith("/none/")
          ? join(withoutHrtf, url.slice(6))
          : join(work, "page", url);
  if (!existsSync(file)) {
    return response.writeHead(404).end();
  }
  return send(TYPES[file.split(".").at(-1)] ?? "application/octet-stream", readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));

/** 出力（header の最後が data chunk の大きさ）の sample。 */
function samples(wav) {
  const data = wav.subarray(wav.indexOf("data", 0, "latin1") + 8);
  return Array.from({ length: data.length / 4 }, (_, index) => data.readFloatLE(index * 4));
}

const HRTF = "/hrtf/web-render.mjs";
const at = (azimuth_deg, elevation_deg = 0) => ({
  placement: { kind: "fixed", position: { azimuth_deg, elevation_deg, distance_m: 1 } },
  tone: null,
});
const move = join(fixtures, "move.json");
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.waitForFunction(() => "render" in window);
  const render = (...args) => page.evaluate((values) => window.render(...values), args);
  const last = ({ events }) => events.at(-1);

  const cases = [
    ["正面", at(0), ["--azimuth", "0"]],
    ["右", at(90), ["--azimuth", "90"]],
    ["左", at(-90), ["--azimuth", "-90"]],
    ["右後ろの上", at(135, 30), ["--azimuth", "135", "--elevation", "30"]],
    [
      "移動",
      {
        placement: { kind: "trajectory_json", json: readFileSync(move, "utf8") },
        tone: null,
      },
      ["--trajectory", move],
    ],
  ];
  for (const [name, settings, options] of cases) {
    const file = join(work, "native.wav");
    const input = join(fixtures, "input.wav");
    execFileSync(native, ["render", "--input", input, ...options, "--output", file, "--overwrite"]);
    const expected = samples(readFileSync(file));
    const result = await render(HRTF, settings, { keepOutput: true });
    assert.equal(last(result).state, "completed", `${name}: ${JSON.stringify(last(result))}`);
    const actual = samples(Buffer.from(result.output, "base64"));
    assert.equal(actual.length, expected.length, `${name}: 長さ`);
    assert.ok(actual.every(Number.isFinite), `${name}: 有限値`);
    const difference = expected.reduce((max, v, i) => Math.max(max, Math.abs(v - actual[i])), 0);
    console.log(JSON.stringify({ name, difference }));
  }

  const peaks = [];
  for (const seconds of [60, 1200]) {
    memory = 0;
    const result = await render("/probe.mjs", at(90), { seconds });
    assert.equal(last(result).state, "completed", `${seconds} 秒`);
    assert.ok(result.outputBytes >= seconds * 48_000 * 8, "出力の全体がある");
    const progress = result.events.slice(0, -1);
    const gaps = progress.slice(1).map((event, index) => event.at - progress[index].at);
    // 最後の通知を除いた平均の間隔。1 回ごとの到着は、画面の側の都合で前後する。
    const interval = gaps.reduce((sum, gap) => sum + gap, 0) / gaps.length;
    if (gaps.length > 5) {
      assert.ok(interval >= 95, `進捗は最大 10Hz（平均 ${interval} ms）`);
    }
    peaks.push(memory);
    const { elapsed, longestStall } = result;
    console.log(
      JSON.stringify({
        seconds,
        elapsed,
        wasmMemory: memory,
        progress: progress.length,
        longestStall,
      }),
    );
  }
  assert.equal(peaks[0], peaks[1], "wasm のメモリは入力の長さで増えない");

  const busy = await render(HRTF, at(0), { seconds: 60, startTwice: true });
  assert.equal(busy.secondStart?.code, "render_busy");
  assert.equal(last(busy).state, "completed", "実行中の変換は続く");

  const cancelled = await render(HRTF, at(0), { seconds: 1200, cancel: true });
  assert.equal(last(cancelled).state, "cancelled");
  assert.equal(cancelled.outputBytes, null, "途中の出力を渡さない");
  assert.equal(last(await render(HRTF, at(0))).state, "completed", "取消の後に変換できる");

  const unavailable = await render("/none/web-render.mjs", at(0));
  assert.equal(last(unavailable).error?.code, "hrtf_unavailable");
  assert.equal(unavailable.outputBytes, null);

  const missing = await render("/missing.mjs", at(0));
  assert.equal(last(missing).error?.code, "internal", "wasm を読み込めない");

  assert.deepEqual(errors, []);
  console.log(JSON.stringify({ ok: true, browser: browser.version() }));
} finally {
  await browser.close();
  server.close();
  rmSync(work, { recursive: true, force: true });
}
