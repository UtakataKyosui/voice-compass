// host.rs が呼ぶ関数。emcc の --js-library で wasm とつなぐ。
// 実体は、Worker が Module.webRenderHost に渡す（src/platform/web-render/run.ts）。
// メモリは伸びることがあるので、HEAPU8 は呼び出しのたびに取り直す。
addToLibrary({
  web_render_input_size: () => BigInt(Module["webRenderHost"].inputSize),
  web_render_read: (offset, buffer, length) => {
    const start = buffer >>> 0;
    const target = HEAPU8.subarray(start, start + length);
    return Module["webRenderHost"].read(Number(offset), target);
  },
  web_render_write: (offset, bytes, length) => {
    const start = bytes >>> 0;
    const source = HEAPU8.subarray(start, start + length);
    return Module["webRenderHost"].write(Number(offset), source);
  },
  web_render_progress: (processed, total) => {
    Module["webRenderHost"].progress(Number(processed), Number(total));
  },
  web_render_reply: (bytes, length) => {
    const start = bytes >>> 0;
    Module["webRenderHost"].reply(HEAPU8.slice(start, start + length));
  },
});
