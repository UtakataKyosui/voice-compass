import { createContext, type ReactNode, use, useEffect, useMemo, useState } from "react";
import { call, subscribe, toIpcError } from "@/ipc/client";
import { latestThrottle, PARAMETER_INTERVAL_MS } from "@/ipc/throttle";
import {
  type EngineState,
  type IpcError,
  type Position,
  type Preset,
  SCHEMA_VERSION,
  type Tone,
} from "@/ipc/types";
import { FRONT } from "@/position";

/** preset を読み込んでいないときに、preset として保存する音の設定。 */
export const NEUTRAL_TONE: Tone = { low_db: 0, high_db: 0, reverb_wet: 0, master_gain_db: -12 };

/** 画面をまたいで持つ音の設定と Live の状態。画面はアンマウントされるので、ここに置く。 */
interface Sound {
  position: Position;
  setPosition: (position: Position) => void;
  /** 読み込んだ preset の音の設定。`null` は空間化だけ。 */
  applied: { name: string; tone: Tone } | null;
  applyPreset: (preset: Preset) => void;
  engineState: EngineState;
  /** 直近の `set_parameters` の失敗。 */
  liveError: IpcError | null;
}

const SoundContext = createContext<Sound | null>(null);

export function SoundProvider({ children }: { children: ReactNode }) {
  const [position, setPosition] = useState(FRONT);
  const [applied, setApplied] = useState<Sound["applied"]>(null);
  const [engineState, setEngineState] = useState<EngineState>("stopped");
  const [liveError, setLiveError] = useState<IpcError | null>(null);

  useEffect(() => subscribe("engine_state", ({ state }) => setEngineState(state)), []);

  // Live の実行中だけ、位置の変更を最大 30Hz で送る。間の値は最新の 1 つにまとめる。
  const parameters = useMemo(
    () =>
      latestThrottle<Position>((next) => {
        call("set_parameters", { schema_version: SCHEMA_VERSION, position: next }).then(
          () => setLiveError(null),
          (error) => setLiveError(toIpcError(error)),
        );
      }, PARAMETER_INTERVAL_MS),
    [],
  );
  useEffect(() => {
    if (engineState === "running") {
      parameters.push(position);
    } else {
      parameters.cancel();
    }
  }, [engineState, position, parameters]);
  useEffect(() => parameters.cancel, [parameters]);

  return (
    <SoundContext
      value={{
        position,
        setPosition,
        applied,
        applyPreset: ({ name, position: saved, tone }) => {
          setPosition(saved);
          setApplied({ name, tone });
        },
        engineState,
        liveError,
      }}
    >
      {children}
    </SoundContext>
  );
}

export function useSound(): Sound {
  const sound = use(SoundContext);
  if (!sound) {
    throw new Error("SoundProvider の内側で使ってください");
  }
  return sound;
}
