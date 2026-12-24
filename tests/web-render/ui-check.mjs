// Web 版の画面を、本物のブラウザと wasm でキーボードだけで操作して確かめる（Issue #206）。
// 使い方: vp run build:web の後に node ui-check.mjs <HRTF ありの wasm> [画面の画像の出力先]
// 変換後の WAV には内蔵 HRTF が畳み込まれているので、終わったら消す。
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const [wasm, screenshots] = process.argv.slice(2);
if (!wasm) {
  console.error("使い方: node ui-check.mjs <HRTF ありの wasm> [画面の画像の出力先]");
  process.exit(2);
}
// Playwright はリポジトリの依存に入れず、環境にあるものを使う。
const { chromium } = createRequire(import.meta.url)("playwright");
const dist = fileURLToPath(new URL("../../dist-web", import.meta.url));
const input = readFileSync(new URL("../fixtures/regression/input.wav", import.meta.url));
const work = mkdtempSync(join(tmpdir(), "web-ui-"));
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** 取消の時間を取るための長い入力。header は 44 bytes。 */
const long = join(work, "long.wav");
{
  const data = input.subarray(44);
  const times = Math.ceil((1200 * input.readUInt32LE(28)) / data.length);
  const header = Buffer.from(input.subarray(0, 44));
  header.writeUInt32LE(36 + times * data.length, 4);
  header.writeUInt32LE(times * data.length, 40);
  writeFileSync(long, Buffer.concat([header, ...Array.from({ length: times }, () => data)]));
}
const voice = join(work, "voice.wav");
writeFileSync(voice, input);

const TYPES = {
  html: "text/html",
  js: "text/javascript",
  mjs: "text/javascript",
  css: "text/css",
  woff2: "font/woff2",
  wasm: "application/wasm",
};
/** 配信元が受けた要求。 */
const received = [];
const server = createServer(({ method, url, headers }, response) => {
  received.push({ method, url, body: Number(headers["content-length"] ?? 0) });
  const path = url === "/" ? "/index.html" : url;
  const file = path.startsWith("/wasm/") ? join(wasm, path.slice(6)) : join(dist, path);
  if (!existsSync(file)) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": TYPES[file.split(".").at(-1)] });
  response.end(readFileSync(file));
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const browser = await chromium.launch();
try {
  const context = await browser.newContext({
    acceptDownloads: true,
    viewport: { width: 1000, height: 760 },
    deviceScaleFactor: 2,
  });
  // 画面が保存に使う Blob を、変換の出力として後で比べる。
  await context.addInitScript(() => {
    const create = URL.createObjectURL.bind(URL);
    URL.createObjectURL = (blob) => {
      window.lastOutput = blob;
      return create(blob);
    };
  });
  const page = await context.newPage();
  const errors = [];
  const elsewhere = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
  context.on("request", (request) => {
    if (!/^(blob|data):/.test(request.url()) && !request.url().startsWith(`${origin}/`)) {
      elsewhere.push(request.url());
    }
  });
  page.on("websocket", (socket) => elsewhere.push(socket.url()));
  await page.goto(origin);
  await page.getByText("音声はサーバーに送らず").waitFor();

  /** Tab だけで `target` まで進む。 */
  const tabTo = async (target, name) => {
    for (let step = 0; step < 40; step += 1) {
      if (await target.evaluate((element) => element === document.activeElement)) {
        return;
      }
      await page.keyboard.press("Tab");
    }
    assert.fail(`Tab で到達できない: ${name}`);
  };
  const press = async (name, key = "Enter") => {
    await tabTo(page.getByRole("button", { name }), name);
    await page.keyboard.press(key);
  };
  const choose = async (file) => {
    const chooser = page.waitForEvent("filechooser");
    await press("入力を選ぶ");
    await (await chooser).setFiles(file);
    await page.getByText(file.split("/").at(-1), { exact: true }).waitFor();
  };
  const status = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();

  // 選ぶ、位置を変える、変換する、保存する。
  await choose(voice);
  await tabTo(page.getByLabel("仰角（度）").first(), "仰角");
  const before = await page.getByLabel("仰角（度）").first().inputValue();
  await page.keyboard.press("ArrowUp");
  assert.notEqual(await page.getByLabel("仰角（度）").first().inputValue(), before, "矢印キー");
  await press("変換を開始");
  await status("変換が終わりました");
  const player = page.getByLabel("変換の結果");
  await page.waitForFunction(() => document.querySelector("audio")?.readyState > 0);
  assert.equal(await player.evaluate((audio) => audio.paused), true, "勝手に再生しない");
  if (screenshots) {
    await page.screenshot({ path: join(screenshots, "web-ui-completed.png") });
  }
  await player.evaluate((audio) => audio.play());
  await page.waitForFunction(() => document.querySelector("audio").currentTime > 0);

  const download = page.waitForEvent("download");
  await press("WAV を保存");
  const file = await download;
  assert.equal(file.suggestedFilename(), "voice-binaural.wav");
  const saved = readFileSync(await file.path());
  const output = await page.evaluate(async () => {
    const digest = await crypto.subtle.digest("SHA-256", await window.lastOutput.arrayBuffer());
    return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join(
      "",
    );
  });
  assert.equal(sha256(saved), output, "保存した WAV は変換の出力と同じ");
  assert.equal(saved.readUInt16LE(22), 2, "stereo");
  console.log(JSON.stringify({ saved: saved.length, name: file.suggestedFilename() }));

  // 取り消して、もう一度変換する。
  await choose(long);
  await press("変換を開始");
  await press("取消", "Space");
  await status("取り消しました");
  assert.equal(await page.getByText("WAV を保存").count(), 0, "取消の後に保存できない");
  await choose(voice);
  await press("変換を開始");
  await status("変換が終わりました");

  assert.deepEqual(elsewhere, [], "配信元のほかと通信しない");
  for (const { method, url, body } of received) {
    // 要求は固定のファイルの取得だけで、入力の名前や設定を含まない。
    assert.ok(method === "GET" && body === 0, `${method} ${url}`);
    assert.match(url, /^\/($|assets\/[\w.-]+$|wasm\/web[-_]render\.(mjs|wasm)$)/);
  }
  // CSP が、ページから外への通信を止める。
  const blocked = await page.evaluate(() =>
    fetch("https://example.invalid/").then(
      () => "allowed",
      () => "blocked",
    ),
  );
  assert.equal(blocked, "blocked");
  const violation = errors.filter((text) => text.includes("Content Security Policy"));
  assert.equal(violation.length, errors.length, `ほかのエラーがない: ${errors}`);
  assert.ok(
    violation.length > 0 && violation.every((text) => text.includes("example.invalid")),
    `CSP が止めたのは試した通信だけ: ${errors}`,
  );

  // SIMD のないブラウザ。
  const old = await context.newPage();
  await old.addInitScript(() => {
    WebAssembly.validate = () => false;
  });
  await old.goto(origin);
  await old.getByRole("alert").filter({ hasText: "SIMD" }).waitFor();
  assert.equal(await old.getByRole("button", { name: "変換を開始" }).isDisabled(), true);
  if (screenshots) {
    await old.screenshot({ path: join(screenshots, "web-ui-unsupported.png") });
  }
  console.log(JSON.stringify({ ok: true, requests: received.length, browser: browser.version() }));
} finally {
  await browser.close();
  server.close();
  rmSync(work, { recursive: true, force: true });
}
