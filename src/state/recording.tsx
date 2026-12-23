import { createContext, type ReactNode, use, useEffect, useState } from "react";
import { call, subscribe, toIpcError } from "@/ipc/client";
import { type IpcError, type RecordingStateEvent, SCHEMA_VERSION } from "@/ipc/types";

/** 録音の指定と状態。画面を切り替えても結果を受け取れるように、アプリの全体で持つ。 */
interface Recording {
  /** 選んだ録音先。未選択は空文字。 */
  path: string;
  overwrite: boolean;
  /** 直近の `recording_state`。 */
  latest: RecordingStateEvent | null;
  /** 停止を指示して、結果を待っている。 */
  stopping: boolean;
  /** 開始の呼び出しを待っている。 */
  pending: boolean;
  /** 直近の command の失敗。 */
  error: IpcError | null;
  choosePath: (path: string) => void;
  setOverwrite: (overwrite: boolean) => void;
  start: () => Promise<void>;
  stop: () => Promise<void>;
  fail: (error: unknown) => void;
}

const RecordingContext = createContext<Recording | null>(null);

export function RecordingProvider({ children }: { children: ReactNode }) {
  const [path, setPath] = useState("");
  const [overwrite, setOverwrite] = useState(false);
  const [latest, setLatest] = useState<RecordingStateEvent | null>(null);
  const [stopping, setStopping] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);

  useEffect(
    () =>
      subscribe("recording_state", (event) => {
        setLatest(event);
        setStopping(false);
      }),
    [],
  );

  function fail(failure: unknown) {
    setError(toIpcError(failure));
  }

  function choosePath(next: string) {
    setPath(next);
    // 上書きの指定は、選んだファイルごとに改めて確認する。
    setOverwrite(false);
    setError(null);
  }

  async function start() {
    setError(null);
    setPending(true);
    try {
      await call("start_recording", { schema_version: SCHEMA_VERSION, path, overwrite });
    } catch (failure) {
      fail(failure);
    }
    setPending(false);
  }

  async function stop() {
    setError(null);
    setStopping(true);
    try {
      await call("stop_recording", { schema_version: SCHEMA_VERSION });
    } catch (failure) {
      setStopping(false);
      fail(failure);
    }
  }

  return (
    <RecordingContext
      value={{
        path,
        overwrite,
        latest,
        stopping,
        pending,
        error,
        choosePath,
        setOverwrite,
        start,
        stop,
        fail,
      }}
    >
      {children}
    </RecordingContext>
  );
}

export function useRecording(): Recording {
  const recording = use(RecordingContext);
  if (!recording) {
    throw new Error("RecordingProvider の内側で使ってください");
  }
  return recording;
}
