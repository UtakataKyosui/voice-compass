// check.mjs がブラウザで開くページ。製品の createRenderer をそのまま使う。
import type { RenderProgressEvent } from "@/ipc/types";
import type { RenderSettings } from "@/platform/web-render/messages";
import { createRenderer } from "@/platform/web-render/renderer";

type Timed = RenderProgressEvent & { at: number };

/** 48kHz mono の WAV の data を繰り返して、およそ `seconds` 秒にする。 */
function repeated(wav: ArrayBuffer, seconds: number): Blob {
  const head = wav.slice(0, 44);
  const data = wav.slice(44);
  const view = new DataView(head);
  const times = Math.ceil((seconds * view.getUint32(28, true)) / data.byteLength);
  view.setUint32(4, 36 + times * data.byteLength, true);
  view.setUint32(40, times * data.byteLength, true);
  const part = new Blob([data]);
  return new Blob([head, ...Array.from({ length: times }, () => part)]);
}

async function base64(blob: Blob): Promise<string> {
  const reader = new FileReader();
  const done = new Promise((resolve) => reader.addEventListener("load", resolve));
  reader.readAsDataURL(blob);
  await done;
  return String(reader.result).split(",")[1];
}

async function render(
  moduleUrl: string,
  settings: RenderSettings,
  { seconds = 0, cancel = false, startTwice = false, keepOutput = false } = {},
) {
  const wav = await (await fetch("/input.wav")).arrayBuffer();
  const input = seconds === 0 ? new Blob([wav]) : repeated(wav, seconds);
  const events: Timed[] = [];
  let secondStart: unknown = null;
  let longestStall = 0;
  let last = performance.now();
  const startedAt = last;
  const output = await new Promise<Blob | null>((resolve) => {
    const renderer = createRenderer({
      moduleUrl,
      onEvent(event, blob) {
        events.push({ ...event, at: performance.now() });
        if (event.state !== "running") {
          resolve(blob);
        } else if (cancel && event.processed_frames > 0) {
          renderer.cancel(event.job_id);
        }
      },
    });
    renderer.start(input, settings);
    if (startTwice) {
      try {
        renderer.start(input, settings);
      } catch (error) {
        secondStart = error;
      }
    }
    const tick = () => {
      const now = performance.now();
      longestStall = Math.max(longestStall, now - last);
      last = now;
      if (events.at(-1)?.state === "running" || events.length === 0) {
        requestAnimationFrame(tick);
      }
    };
    requestAnimationFrame(tick);
  });
  return {
    events,
    secondStart,
    longestStall,
    elapsed: performance.now() - startedAt,
    outputBytes: output?.size ?? null,
    output: keepOutput && output ? await base64(output) : null,
  };
}

Object.assign(window, { render });
