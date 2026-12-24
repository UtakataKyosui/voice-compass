// Web 用のビルドの出力に Tauri の API が含まれないこと（Issue #201）。
import { build } from "vite-plus";
import { expect, it } from "vite-plus/test";

/** Tauri の API が呼び出しに使う、縮めても残る名前。 */
const TAURI = /__TAURI|plugin:(dialog|event)/;

/** `mode` でビルドし、書き出さずに JavaScript を返す。 */
async function bundle(mode: string): Promise<string> {
  const result = await build({ mode, logLevel: "silent", build: { write: false } });
  if (!("output" in result)) {
    throw new Error("ビルドの出力は 1 つのはず");
  }
  return result.output.map((file) => (file.type === "chunk" ? file.code : "")).join("\n");
}

it("only the desktop build contains the Tauri API", async () => {
  const [desktop, web] = await Promise.all([bundle("production"), bundle("web")]);
  expect(desktop, "名前で見分けられること").toMatch(TAURI);
  expect(web).toContain("Web 版の変換はまだ作っている途中");
  expect(web).not.toMatch(TAURI);
}, 60_000);
