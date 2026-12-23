import { createContext, type ReactNode, use, useCallback, useMemo, useState } from "react";
import { call, toIpcError } from "@/ipc/client";
import type { Device, IpcError } from "@/ipc/types";

/** 利用者が選んだ値。`null` はまだ選んでいないので、host の既定を使う。 */
interface DeviceChoice {
  host: string | null;
  inputId: string | null;
  outputId: string | null;
  channel: number;
}

/**
 * 入出力デバイスの一覧と選択。Live 画面と Settings が同じ値を使う（D11）。アプリを起動している
 * 間だけ保持する。
 */
interface Devices {
  /** `null` はまだ取得していない。 */
  list: Device[] | null;
  error: IpcError | null;
  refresh: () => Promise<void>;
  choose: (change: Partial<DeviceChoice>) => void;
  hosts: string[];
  host: string;
  inputs: Device[];
  outputs: Device[];
  /** 選んだデバイス。選んだものが一覧から消えた場合は `undefined`（選び直す）。 */
  input: Device | undefined;
  output: Device | undefined;
  channel: number;
}

const DevicesContext = createContext<Devices | null>(null);

/** 選んでいなければ既定、既定がなければ先頭。選んだ ID がなければ別のデバイスに置き換えない。 */
function selected(
  devices: Device[],
  direction: "input" | "output",
  id: string | null,
): Device | undefined {
  if (id !== null) {
    return devices.find((device) => device.id === id);
  }
  return devices.find((device) => device[direction]?.is_default) ?? devices[0];
}

export function DevicesProvider({ children }: { children: ReactNode }) {
  const [list, setList] = useState<Device[] | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const [choice, setChoice] = useState<DeviceChoice>({
    host: null,
    inputId: null,
    outputId: null,
    channel: 1,
  });

  const refresh = useCallback(async () => {
    try {
      const result = await call("list_devices");
      setList(result.devices);
      setError(null);
    } catch (failure) {
      setError(toIpcError(failure));
    }
  }, []);

  const choose = useCallback(
    (change: Partial<DeviceChoice>) => setChoice((current) => ({ ...current, ...change })),
    [],
  );

  const value = useMemo<Devices>(() => {
    const devices = list ?? [];
    const hosts = [...new Set(devices.map((device) => device.host))];
    const host =
      choice.host ?? devices.find((device) => device.output?.is_default)?.host ?? hosts[0] ?? "";
    const onHost = devices.filter((device) => device.host === host);
    const inputs = onHost.filter((device) => device.input);
    const outputs = onHost.filter((device) => device.output);
    return {
      list,
      error,
      refresh,
      choose,
      hosts,
      host,
      inputs,
      outputs,
      input: selected(inputs, "input", choice.inputId),
      output: selected(outputs, "output", choice.outputId),
      channel: choice.channel,
    };
  }, [list, error, choice, refresh, choose]);

  return <DevicesContext value={value}>{children}</DevicesContext>;
}

export function useDevices(): Devices {
  const devices = use(DevicesContext);
  if (!devices) {
    throw new Error("DevicesProvider の内側で使ってください");
  }
  return devices;
}
