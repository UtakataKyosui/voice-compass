// wasm の vc-render を Chromium の Web Worker で動かし、ネイティブ版の出力と比べる。
// 使い方: node compare.mjs <build.sh の出力先> <ネイティブの vc-render>
// 出力の WAV には内蔵 HRTF が畳み込まれているので、比べたあとに消す。
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const [wasmDir, native] = process.argv.slice(2);
if (!wasmDir || !native) {
	console.error("使い方: node compare.mjs <wasm の出力先> <ネイティブの vc-render>");
	process.exit(2);
}
// Playwright はリポジトリの依存に入れず、環境にあるものを使う。
const { chromium } = createRequire(import.meta.url)("playwright");

const here = fileURLToPath(new URL(".", import.meta.url));
const fixtures = join(here, "../fixtures/regression");
const input = readFileSync(join(fixtures, "input.wav"));
const trajectory = readFileSync(join(fixtures, "move.json"));

/** chunk を探し、その本体を返す。 */
function chunk(wav, id) {
	for (let at = 12; at + 8 <= wav.length; ) {
		const size = wav.readUInt32LE(at + 4);
		if (wav.toString("latin1", at, at + 4) === id) {
			return wav.subarray(at + 8, at + 8 + size);
		}
		at += 8 + size + (size % 2);
	}
	throw new Error(`WAV に ${id} がありません`);
}

function samples(wav) {
	const data = chunk(wav, "data");
	return Array.from({ length: data.length / 4 }, (_, i) => data.readFloatLE(i * 4));
}

/** mono PCM の WAV を、中身を繰り返して seconds 秒にする。 */
function repeated(wav, seconds) {
	const format = chunk(wav, "fmt ");
	const data = chunk(wav, "data");
	const length = seconds * format.readUInt32LE(8);
	const body = Buffer.alloc(length, data);
	const header = Buffer.alloc(12);
	header.write("RIFF", 0, "latin1");
	header.writeUInt32LE(4 + 8 + format.length + 8 + length, 4);
	header.write("WAVE", 8, "latin1");
	const head = (id, size) => {
		const bytes = Buffer.alloc(8);
		bytes.write(id, 0, "latin1");
		bytes.writeUInt32LE(size, 4);
		return bytes;
	};
	return Buffer.concat([header, head("fmt ", format.length), format, head("data", length), body]);
}

const routes = {
	"/": ["text/html", () => "<!doctype html><title>wasm-spike</title>"],
	"/worker.mjs": ["text/javascript", () => readFileSync(new URL("./worker.mjs", import.meta.url))],
	"/wasm/vc-render.mjs": ["text/javascript", () => readFileSync(join(wasmDir, "vc-render.mjs"))],
	"/wasm/vc_render.wasm": ["application/wasm", () => readFileSync(join(wasmDir, "vc_render.wasm"))],
};
const server = createServer((request, response) => {
	const route = routes[request.url];
	response.writeHead(route ? 200 : 404, { "content-type": route?.[0] ?? "text/plain" });
	response.end(route?.[1]());
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));

const work = mkdtempSync(join(tmpdir(), "wasm-spike-"));
const browser = await chromium.launch();
try {
	const page = await browser.newPage();
	await page.goto(`http://127.0.0.1:${server.address().port}/`);

	const renderInBrowser = async (args, files) => {
		const encoded = Object.entries(files).map(([name, bytes]) => [name, bytes.toString("base64")]);
		const result = await page.evaluate(
			async ([workerArgs, entries]) => {
				const decoded = await Promise.all(
					entries.map(async ([name, text]) => {
						const response = await fetch(`data:application/octet-stream;base64,${text}`);
						return [name, new Uint8Array(await response.arrayBuffer())];
					}),
				);
				const worker = new Worker("/worker.mjs", { type: "module" });
				const reply = await new Promise((resolve) => {
					worker.addEventListener("message", ({ data }) => resolve(data));
					worker.addEventListener("error", ({ message }) => resolve({ error: message }));
					worker.postMessage({
						module: "/wasm/vc-render.mjs",
						args: workerArgs,
						files: Object.fromEntries(decoded),
					});
				});
				worker.terminate();
				if (reply.error) {
					return reply;
				}
				const url = await new Promise((resolve) => {
					const reader = new FileReader();
					reader.addEventListener("load", () => resolve(reader.result));
					reader.readAsDataURL(new Blob([reply.wav]));
				});
				return { ...reply, wav: url.slice(url.indexOf(",") + 1) };
			},
			[args, encoded],
		);
		if (result.error) {
			throw new Error(result.error);
		}
		return { ...result, wav: Buffer.from(result.wav, "base64") };
	};

	const cases = [
		["正面", ["--azimuth", "0"]],
		["右", ["--azimuth", "90"]],
		["左", ["--azimuth", "-90"]],
		["右後ろの上", ["--azimuth", "135", "--elevation", "30"]],
		["移動", ["--trajectory", "/move.json"]],
	];
	for (const [name, options] of cases) {
		const output = join(work, "native.wav");
		const nativeOptions = options.map((o) => (o === "/move.json" ? join(fixtures, "move.json") : o));
		execFileSync(native, [
			...["render", "--input", join(fixtures, "input.wav")],
			...nativeOptions,
			...["--output", output, "--overwrite"],
		]);
		const expected = samples(readFileSync(output));
		const { wav } = await renderInBrowser(["render", "--input", "/in.wav", ...options], {
			"/in.wav": input,
			"/move.json": trajectory,
		});
		const actual = samples(wav);
		const sameLength = actual.length === expected.length;
		const finite = actual.every(Number.isFinite);
		const difference = expected.reduce((max, v, i) => Math.max(max, Math.abs(v - actual[i])), 0);
		const peak = expected.reduce((max, v) => Math.max(max, Math.abs(v)), 0);
		console.log(JSON.stringify({ name, sameLength, finite, peak, difference }));
		if (!sameLength || !finite) {
			process.exitCode = 1;
		}
	}

	const seconds = 60;
	const long = repeated(input, seconds);
	for (let round = 0; round < 3; round += 1) {
		const { loadMs, renderMs } = await renderInBrowser(["render", "--input", "/in.wav"], {
			"/in.wav": long,
		});
		console.log(JSON.stringify({ seconds, loadMs, renderMs }));
	}
	console.log(JSON.stringify({ browser: browser.version() }));
} finally {
	await browser.close();
	server.close();
	rmSync(work, { recursive: true, force: true });
}
