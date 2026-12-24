// 対応ブラウザの確認（docs/release/web-browsers.md、Issue #202）で使う WAV の道具。
// 使い方:
//   node wav.mjs long <分> <出力>        回帰試験の入力を繰り返した、48kHz mono の長い WAV を作る
//   node wav.mjs compare <WAV> <WAV>     変換の出力どうしの長さ、有限値、差の最大を調べる
import { closeSync, openSync, readFileSync, writeSync } from "node:fs";
import process from "node:process";
import { fileURLToPath } from "node:url";

const INPUT = new URL("../fixtures/regression/input.wav", import.meta.url);
/** 上の入力の header の大きさ。 */
const HEADER_BYTES = 44;

/** `minutes` 分以上になるまで入力を繰り返して書く。 */
export function writeLong(minutes, path) {
  const input = readFileSync(INPUT);
  const data = input.subarray(HEADER_BYTES);
  const times = Math.ceil((minutes * 60 * input.readUInt32LE(28)) / data.length);
  const header = Buffer.from(input.subarray(0, HEADER_BYTES));
  header.writeUInt32LE(HEADER_BYTES - 8 + times * data.length, 4);
  header.writeUInt32LE(times * data.length, HEADER_BYTES - 4);
  const file = openSync(path, "wx");
  try {
    writeSync(file, header);
    for (let count = 0; count < times; count += 1) {
      writeSync(file, data);
    }
  } finally {
    closeSync(file);
  }
}

/** 変換の出力（48kHz、2ch、float32）の data chunk。header は `audio-io` が書く拡張形式。 */
function samples(path) {
  const wav = readFileSync(path);
  const start = wav.indexOf("data", 12, "latin1") + 8;
  const format = [wav.readUInt16LE(20), wav.readUInt16LE(22), wav.readUInt32LE(24)];
  // 拡張形式（0xFFFE）の sample の種類は、44 byte 目からの GUID の先頭にある。3 は float。
  if (format.join() !== "65534,2,48000" || wav.readUInt16LE(44) !== 3) {
    throw new Error(`変換の出力（48kHz、2ch、float32）ではありません: ${path}`);
  }
  return wav.subarray(start, start + wav.readUInt32LE(start - 4));
}

/** 長さは frames。`difference` は長さが同じときだけ、全 sample の差の絶対値の最大。 */
export function compare(first, second) {
  const [a, b] = [samples(first), samples(second)];
  const frames = [a.length / 8, b.length / 8];
  let difference = 0;
  let finite = true;
  for (let at = 0; at < Math.max(a.length, b.length); at += 4) {
    const x = at < a.length ? a.readFloatLE(at) : 0;
    const y = at < b.length ? b.readFloatLE(at) : 0;
    finite &&= Number.isFinite(x) && Number.isFinite(y);
    difference = Math.max(difference, Math.abs(x - y));
  }
  const comparable = finite && a.length === b.length;
  return { frames, finite, difference: comparable ? difference : null };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [command, first, second] = process.argv.slice(2);
  if (command === "long" && Number(first) > 0 && second) {
    writeLong(Number(first), second);
  } else if (command === "compare" && second) {
    const result = compare(first, second);
    console.log(JSON.stringify(result));
    process.exitCode = result.difference === null ? 1 : 0;
  } else {
    console.error("使い方: node wav.mjs long <分> <出力> | node wav.mjs compare <WAV> <WAV>");
    process.exitCode = 2;
  }
}
