import {
  type Commands,
  ERROR_CODES,
  type Events,
  type IpcError,
  SCHEMA_VERSION,
} from "@/ipc/types";
import platform from "@/platform/desktop";

function isIpcError(value: unknown): value is IpcError {
  if (typeof value !== "object" || value === null) {
    return false;
  }
  const { code, message } = value as Partial<IpcError>;
  return ERROR_CODES.some((known) => known === code) && typeof message === "string";
}

/** command の失敗を {@link IpcError} にそろえる。Tauri 自体の失敗は文字列で届くので `internal` にする。 */
export function toIpcError(error: unknown): IpcError {
  if (isIpcError(error)) {
    return error;
  }
  return { code: "internal", message: String(error), retryable: false, details: null };
}

/** command を呼ぶ。失敗は {@link IpcError} で reject する。 */
export async function call<K extends keyof Commands>(
  command: K,
  ...[request]: Commands[K]["request"] extends undefined ? [] : [Commands[K]["request"]]
): Promise<Commands[K]["result"]> {
  try {
    // 形は契約テスト（`contract.test.ts`）が確かめる。
    return (await platform.invoke(command, request ? { request } : {})) as Commands[K]["result"];
  } catch (error) {
    throw toIpcError(error);
  }
}

/**
 * event を購読し、解除する関数を返す。知らない `schema_version` の event は捨てる。
 * 購読できない環境では event が届かないだけにする。
 */
export function subscribe<K extends keyof Events>(
  event: K,
  handler: (payload: Events[K]) => void,
): () => void {
  let active = true;
  const unlisten = (async () => {
    try {
      return await platform.listen(event, (received) => {
        const payload = received as Events[K];
        if (active && payload.schema_version === SCHEMA_VERSION) {
          handler(payload);
        }
      });
    } catch {
      return undefined;
    }
  })();
  return () => {
    active = false;
    // 解除に失敗しても、`active` が false なので event は届かない。
    void unlisten.then((stop) => stop?.()).catch(() => undefined);
  };
}
