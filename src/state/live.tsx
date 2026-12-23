import { createContext, type ReactNode, use, useEffect, useState } from "react";
import { call, subscribe, toIpcError } from "@/ipc/client";
import { type IpcError, SCHEMA_VERSION } from "@/ipc/types";
import { useDevices } from "@/state/devices";
import { useSound } from "@/state/sound";

/** Live の操作と、直近の失敗。状態は `engine_state` を受ける `useSound` が持つ。 */
interface Live {
  /** 出力をミュートしているか。開始した直後はミュートしている。 */
  muted: boolean;
  /** 開始の呼び出しを待っている。 */
  pending: boolean;
  /** 直近の command の失敗。 */
  error: IpcError | null;
  /** 直近の停止の原因（`engine_error`）。次の開始か停止で消す。 */
  engineError: IpcError | null;
  start: () => Promise<void>;
  stop: () => Promise<void>;
  setMuted: (muted: boolean) => Promise<void>;
}

const LiveContext = createContext<Live | null>(null);

export function LiveProvider({ children }: { children: ReactNode }) {
  const { position, engineState } = useSound();
  const { host, input, output, channel, choose, refresh } = useDevices();
  const [muted, setMutedState] = useState(true);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);
  const [engineError, setEngineError] = useState<IpcError | null>(null);

  useEffect(() => subscribe("engine_error", (event) => setEngineError(event.error)), []);
  // 切断の後は一覧を取り直し、なくなったデバイスは選び直してもらう。開始は利用者が押すまでしない。
  useEffect(() => {
    if (engineState === "reconnect_required") {
      void refresh();
    }
  }, [engineState, refresh]);

  async function run(action: () => Promise<unknown>) {
    setError(null);
    try {
      await action();
      return true;
    } catch (failure) {
      setError(toIpcError(failure));
      return false;
    }
  }

  async function start() {
    if (!(input && output)) {
      return;
    }
    // 使うデバイスを選択として残す。切れた後に、別の既定デバイスへ黙って移らない。
    choose({ host, inputId: input.id, outputId: output.id });
    setEngineError(null);
    setMutedState(true);
    setPending(true);
    await run(() =>
      call("start_live", {
        schema_version: SCHEMA_VERSION,
        input_device_id: input.id,
        output_device_id: output.id,
        input_channel: channel,
        position,
      }),
    );
    setPending(false);
  }

  async function stop() {
    if (await run(() => call("stop_live", { schema_version: SCHEMA_VERSION }))) {
      setEngineError(null);
    }
  }

  async function setMuted(next: boolean) {
    if (await run(() => call("set_live_muted", { schema_version: SCHEMA_VERSION, muted: next }))) {
      setMutedState(next);
    }
  }

  return (
    <LiveContext value={{ muted, pending, error, engineError, start, stop, setMuted }}>
      {children}
    </LiveContext>
  );
}

export function useLive(): Live {
  const live = use(LiveContext);
  if (!live) {
    throw new Error("LiveProvider の内側で使ってください");
  }
  return live;
}
