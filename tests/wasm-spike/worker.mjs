// Web Worker の中で wasm の vc-render を 1 回だけ実行し、出力の WAV と計測値を返す。
self.addEventListener("message", async ({ data: { module: moduleUrl, args, files } }) => {
	try {
		const errors = [];
		const loadStart = performance.now();
		const { default: createModule } = await import(moduleUrl);
		const module = await createModule({
			print: () => {},
			printErr: (line) => errors.push(line),
		});
		const loadMs = performance.now() - loadStart;
		for (const [name, bytes] of Object.entries(files)) {
			module.FS.writeFile(name, bytes);
		}
		const renderStart = performance.now();
		const code = module.callMain([...args, "--output", "/out.wav"]);
		const renderMs = performance.now() - renderStart;
		if (code !== 0) {
			throw new Error(`終了コード ${code}: ${errors.join(" ")}`);
		}
		self.postMessage({ wav: module.FS.readFile("/out.wav"), loadMs, renderMs });
	} catch (error) {
		self.postMessage({ error: String(error) });
	}
});
