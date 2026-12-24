// Web 用のビルドの出力に Tauri の API が含まれないこと（Issue #201）と、通信先を限ること（Issue #206）。
import { build } from "vite-plus";
import { expect, it } from "vite-plus/test";

/** Tauri の API が呼び出しに使う、縮めても残る名前。 */
const TAURI = /__TAURI|plugin:(dialog|event)/;

/** `mode` でビルドし、書き出さずに JavaScript と HTML を返す。 */
async function bundle(mode: string): Promise<{ code: string; html: string }> {
  const result = await build({ mode, logLevel: "silent", build: { write: false } });
  if (!("output" in result)) {
    throw new Error("ビルドの出力は 1 つのはず");
  }
  const html = result.output.find(({ fileName }) => fileName === "index.html");
  return {
    code: result.output.map((file) => (file.type === "chunk" ? file.code : "")).join("\n"),
    html: html?.type === "asset" ? String(html.source).replace(/&#39;/g, "'") : "",
  };
}

it("the web build has no Tauri API and may only connect to its own origin", async () => {
  const [desktop, web] = await Promise.all([bundle("production"), bundle("web")]);
  expect(desktop.code, "名前で見分けられること").toMatch(TAURI);
  expect(web.code).toContain("音声はサーバーに送らず");
  expect(web.code).not.toMatch(TAURI);
  expect(web.html).toContain("default-src 'none'");
  expect(web.html).toContain("connect-src 'self';");
  expect(desktop.html).not.toContain("Content-Security-Policy");
}, 60_000);
