/**
 * 1 回に読み書きする大きさ。wasm は細かく読み書きするので、ブラウザの API を呼ぶ回数をここで
 * 減らす。Worker のメモリに載るのは、入力と出力でこの大きさずつになる。
 */
export const CHUNK_BYTES = 1024 * 1024;

/** 入力を `CHUNK_BYTES` ずつ読む。`readSlice` は `[start, end)` の中身を返す。 */
export function chunkedInput(
  size: number,
  readSlice: (start: number, end: number) => Uint8Array,
): (offset: number, target: Uint8Array) => number {
  let start = 0;
  let chunk: Uint8Array = new Uint8Array(0);
  return (offset, target) => {
    if (offset >= size) {
      return 0;
    }
    if (offset < start || offset >= start + chunk.length) {
      chunk = readSlice(offset, Math.min(offset + CHUNK_BYTES, size));
      start = offset;
    }
    const found = chunk.subarray(offset - start, offset - start + target.length);
    target.set(found);
    return found.length;
  };
}

/**
 * 出力を `CHUNK_BYTES` ずつ `Blob` にする。`Blob` の中身はブラウザが管理し、wasm のメモリに載らない。
 * 書けるのは末尾への追加と、最初の書き込み（WAV の header）の書き直しだけ。
 */
export function chunkedOutput() {
  let header: Uint8Array<ArrayBuffer> | null = null;
  const parts: Blob[] = [];
  let chunk = new Uint8Array(CHUNK_BYTES);
  let used = 0;
  let size = 0;

  function append(bytes: Uint8Array) {
    for (let at = 0; at < bytes.length;) {
      const taken = bytes.subarray(at, at + CHUNK_BYTES - used);
      chunk.set(taken, used);
      used += taken.length;
      at += taken.length;
      if (used === CHUNK_BYTES) {
        parts.push(new Blob([chunk]));
        chunk = new Uint8Array(CHUNK_BYTES);
        used = 0;
      }
    }
  }

  return {
    write(offset: number, bytes: Uint8Array) {
      if (header === null && offset === 0) {
        header = new Uint8Array(bytes);
        size = bytes.length;
      } else if (header && offset + bytes.length <= header.length) {
        header.set(bytes, offset);
      } else if (offset === size) {
        append(bytes);
        size += bytes.length;
      } else {
        throw new Error(`書けない位置です: ${offset}`);
      }
    },
    /** 書いたものを 1 つの WAV にする。 */
    finish: () =>
      new Blob([header ?? "", ...parts, chunk.subarray(0, used)], { type: "audio/wav" }),
  };
}
