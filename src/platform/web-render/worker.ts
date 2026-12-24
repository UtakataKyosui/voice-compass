// 変換の Web Worker。1 回変換したら、画面の側が終了させる。
import type { RenderJob } from "@/platform/web-render/messages";
import { type ModuleFactory, runRender } from "@/platform/web-render/run";

/** Worker にだけある API。画面用の型定義（`lib.dom`）には含まれない。 */
declare class FileReaderSync {
  readAsArrayBuffer(blob: Blob): ArrayBuffer;
}

self.addEventListener("message", ({ data }: MessageEvent<RenderJob>) => {
  const { moduleUrl, input, settings } = data;
  // wasm は同期的に読むので、同期的に読める API を使う。Worker の中にだけある。
  const reader = new FileReaderSync();
  void runRender(settings, {
    loadModule: async () => {
      const loaded = (await import(/* @vite-ignore */ moduleUrl)) as { default: ModuleFactory };
      return loaded.default;
    },
    input: {
      size: input.size,
      readSlice: (start, end) => new Uint8Array(reader.readAsArrayBuffer(input.slice(start, end))),
    },
    now: () => performance.now(),
    post: (message) => self.postMessage(message),
  });
});
