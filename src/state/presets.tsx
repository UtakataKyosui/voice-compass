import { createContext, type ReactNode, use, useCallback, useEffect, useState } from "react";
import { call, toIpcError } from "@/ipc/client";
import {
  type IpcError,
  type Preset,
  type PresetDraft,
  type PresetWarning,
  SCHEMA_VERSION,
} from "@/ipc/types";

/** preset の一覧。起動時に読むので、読めないファイルの警告はどの画面でも出せる。 */
interface Presets {
  presets: Preset[];
  warnings: PresetWarning[];
  /** 直近の操作の失敗。 */
  error: IpcError | null;
  /** 成功したら `true`。 */
  save: (draft: PresetDraft) => Promise<boolean>;
  remove: (id: string) => Promise<boolean>;
}

const PresetsContext = createContext<Presets | null>(null);

export function PresetsProvider({ children }: { children: ReactNode }) {
  const [list, setList] = useState<{ presets: Preset[]; warnings: PresetWarning[] }>({
    presets: [],
    warnings: [],
  });
  const [error, setError] = useState<IpcError | null>(null);

  const load = useCallback(async () => {
    const { presets, warnings } = await call("list_presets");
    setList({ presets, warnings });
  }, []);

  useEffect(() => {
    load().catch((failure) => setError(toIpcError(failure)));
  }, [load]);

  /** 変更してから一覧を読み直す。失敗は `error` に残す。 */
  async function change(operation: () => Promise<unknown>) {
    try {
      await operation();
      await load();
      setError(null);
      return true;
    } catch (failure) {
      setError(toIpcError(failure));
      return false;
    }
  }

  const value: Presets = {
    ...list,
    error,
    save: (preset) => change(() => call("save_preset", { schema_version: SCHEMA_VERSION, preset })),
    remove: (id) => change(() => call("delete_preset", { schema_version: SCHEMA_VERSION, id })),
  };

  return <PresetsContext value={value}>{children}</PresetsContext>;
}

export function usePresets(): Presets {
  const presets = use(PresetsContext);
  if (!presets) {
    throw new Error("PresetsProvider の内側で使ってください");
  }
  return presets;
}
