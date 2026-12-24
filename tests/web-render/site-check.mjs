// 配信している Web 版を開き、通信の制限が変換用の Worker にも効くことを確かめる（Issue #203）。
// 使い方: node site-check.mjs <配信元の URL>（手順は docs/release/web-site.md）
// 変換後の WAV には内蔵 HRTF が畳み込まれているので、保存しない。
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const [site] = process.argv.slice(2);
if (!site) {
  console.error("使い方: node site-check.mjs <配信元の URL>");
  process.exit(2);
}
const { origin } = new URL(site);
// Playwright はリポジトリの依存に入れず、環境にあるものを使う。
const { chromium } = createRequire(import.meta.url)("playwright");
const input = fileURLToPath(new URL("../fixtures/regression/input.wav", import.meta.url));

/** 外への通信を試し、止めた CSP の指定を返す。名前を引けないだけの失敗とは区別する。 */
const tryElsewhere = () =>
  new Promise((resolve) => {
    addEventListener("securitypolicyviolation", (event) => resolve(event.effectiveDirective), {
      once: true,
    });
    setTimeout(resolve, 3000, "CSP が止めていない");
    fetch("https://example.invalid/").catch(() => undefined);
  });

const browser = await chromium.launch();
try {
  const context = await browser.newContext();
  const page = await context.newPage();
  const responses = [];
  const elsewhere = [];
  context.on("response", (response) => {
    const url = response.url();
    if (url.startsWith(`${origin}/`)) {
      responses.push(response);
    } else if (!/^(blob|data):/.test(url)) {
      elsewhere.push(url);
    }
  });
  let workerUrl;
  page.on("worker", (worker) => {
    workerUrl = worker.url();
  });

  await page.goto(origin);
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "入力を選ぶ" }).click();
  await (await chooser).setFiles(input);
  await page.getByRole("button", { name: "変換を開始" }).click();
  await page.getByRole("status").filter({ hasText: "変換が終わりました" }).waitFor();
  assert.ok(workerUrl, "変換は Worker で行う");

  const notices = context.waitForEvent("page");
  await page.getByRole("link", { name: /著作権表示/ }).click();
  await (await notices).getByRole("heading", { name: /CIPIC HRTF Database/ }).waitFor();

  for (const response of responses.filter((item) => item.status() === 200)) {
    const headers = response.headers();
    assert.match(headers["content-security-policy"] ?? "", /connect-src 'self'/, response.url());
    assert.equal(headers["x-content-type-options"], "nosniff", response.url());
  }
  for (const name of ["worker", "web-render.mjs", "web_render.wasm", "licenses"]) {
    assert.ok(
      responses.some((item) => item.url().includes(name)),
      `取得していない: ${name}`,
    );
  }

  // 変換が終わると Worker は止まるので、同じファイルでもう一度作る。
  const started = page.waitForEvent("worker");
  await page.evaluate((url) => {
    window.probe = new Worker(url, { type: "module" });
  }, workerUrl);
  assert.equal(await (await started).evaluate(tryElsewhere), "connect-src", "Worker の通信");
  assert.equal(await page.evaluate(tryElsewhere), "connect-src", "ページの通信");
  assert.deepEqual(elsewhere, [], "配信元のほかと通信しない");
  console.log(
    JSON.stringify({ ok: true, responses: responses.length, browser: browser.version() }),
  );
} finally {
  await browser.close();
}
