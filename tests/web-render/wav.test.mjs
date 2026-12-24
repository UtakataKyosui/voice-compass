import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, it } from "vite-plus/test";
import { compare, writeLong } from "./wav.mjs";

let work;
beforeEach(() => {
  work = mkdtempSync(join(tmpdir(), "wav-"));
});
afterEach(() => rmSync(work, { recursive: true, force: true }));

/** `audio-io` と同じ拡張形式の、48kHz、2ch、float32 の WAV。 */
function stereo(name, values) {
  const wav = Buffer.alloc(68 + values.length * 4);
  wav.write("RIFF", 0, "latin1");
  wav.write("WAVEfmt ", 8, "latin1");
  wav.writeUInt16LE(0xfffe, 20);
  wav.writeUInt16LE(2, 22);
  wav.writeUInt32LE(48_000, 24);
  wav.writeUInt16LE(3, 44);
  wav.write("data", 60, "latin1");
  wav.writeUInt32LE(values.length * 4, 64);
  values.forEach((value, index) => wav.writeFloatLE(value, 68 + index * 4));
  const path = join(work, name);
  writeFileSync(path, wav);
  return path;
}

it("writes a WAV of the requested length", () => {
  const path = join(work, "long.wav");
  writeLong(0.1, path);
  const wav = readFileSync(path);
  expect(wav.readUInt32LE(4)).toBe(wav.length - 8);
  expect(wav.readUInt32LE(40)).toBe(wav.length - 44);
  expect(wav.readUInt32LE(40) / wav.readUInt32LE(28)).toBeGreaterThanOrEqual(6);
  expect(() => writeLong(0.1, path), "既存のファイルを上書きしない").toThrow(/EEXIST/);
});

it("reports the largest difference only for outputs that can be compared", () => {
  const base = stereo("base.wav", [0, 0.5, 0, 0]);
  expect(compare(base, stereo("near.wav", [0, 0.25, 0, 0]))).toEqual({
    frames: [2, 2],
    finite: true,
    difference: 0.25,
  });
  expect(compare(base, stereo("short.wav", [0, 0.5])).difference).toBeNull();
  expect(compare(base, stereo("nan.wav", [0, Number.NaN, 0, 0]))).toMatchObject({
    finite: false,
    difference: null,
  });
  const input = new URL("../fixtures/regression/input.wav", import.meta.url).pathname;
  expect(() => compare(base, input)).toThrow("float32");
});
