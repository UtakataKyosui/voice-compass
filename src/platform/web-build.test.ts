// Web 用のビルドの出力に Tauri の API が含まれないこと（Issue #201）と、通信先を限ること（Issue #206）。
import { build } from "vite-plus";
import { expect, it } from "vite-plus/test";

/** Tauri の API が呼び出しに使う、縮めても残る名前。 */
const TAURI = /__TAURI|plugin:(dialog|event)/;

/** `mode` でビルドし、書き出さずに JavaScript と HTML を返す。 */
async function bundle(mode: string): Promise<{ code: string; html: string; headers: string }> {
  const result = await build({ mode, logLevel: "silent", build: { write: false } });
  if (!("output" in result)) {
    throw new Error("ビルドの出力は 1 つのはず");
  }
  const text = (name: string) => {
    const file = result.output.find(({ fileName }) => fileName === name);
    return file?.type === "asset" ? String(file.source) : "";
  };
  return {
    code: result.output.map((file) => (file.type === "chunk" ? file.code : "")).join("\n"),
    html: text("index.html").replace(/&#39;/g, "'"),
    headers: text("_headers"),
  };
}

it("the web build has no Tauri API and may only connect to its own origin", async () => {
  const [desktop, web] = await Promise.all([bundle("production"), bundle("web")]);
  expect(desktop.code, "名前で見分けられること").toMatch(TAURI);
  expect(web.code).toContain("音声はサーバーに送らず");
  expect(web.code).not.toMatch(TAURI);
  expect(web.html).toContain("default-src 'none'");
  expect(web.html).toContain("connect-src 'self';");
  // Worker には HTML の指定が効かないので、公開先のヘッダにも同じ内容を入れる。
  const csp = /content="(default-src[^"]+)"/.exec(web.html)?.[1];
  expect(csp).toBeTruthy();
  expect(web.headers).toContain(`/*\n  Content-Security-Policy: ${csp};`);
  expect(desktop.html).not.toContain("Content-Security-Policy");
  expect(desktop.headers).toBe("");
}, 60_000);
