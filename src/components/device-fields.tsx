import { useEffect } from "react";
import { ErrorNotice } from "@/components/error-notice";
import { SelectField } from "@/components/select-field";
import { Button } from "@/components/ui/button";
import type { Device } from "@/ipc/types";
import { useDevices } from "@/state/devices";

/** 対応するサンプルレートは 48kHz だけで、他へは変換しない（e03-realtime-audio）。 */
const SAMPLE_RATE = [{ value: "48000", label: "48000 Hz（固定）" }];

const RESELECT = { value: "", label: "選び直してください" };

function options(devices: Device[], chosen: Device | undefined) {
  const list = devices.map((device) => ({ value: device.id, label: device.name }));
  return chosen ? list : [RESELECT, ...list];
}

/**
 * host、入出力デバイス、入力 ch の選択。`prefix` はラベルの前置き（Settings は「既定の」）。
 * 表示するたびに一覧を取り直す。
 */
export function DeviceFields({ prefix = "", disabled }: { prefix?: string; disabled?: boolean }) {
  const { list, error, refresh, choose, hosts, host, inputs, outputs, input, output, channel } =
    useDevices();

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const channels = Math.max(0, ...(input?.input?.configs.map((config) => config.channels) ?? []));
  // 選んだ ch が使える範囲を超えても黙って変えない。範囲外で出すのはその ch だけにする。
  const channelNumbers = Array.from({ length: channels }, (_, index) => index + 1);
  if (channel > channels) {
    channelNumbers.push(channel);
  }
  const empty = list !== null && list.length === 0;

  return (
    <div className="grid grid-cols-2 items-start gap-x-6 gap-y-4">
      <SelectField
        label={`${prefix}ホスト`}
        value={host}
        options={hosts.map((name) => ({ value: name, label: name }))}
        disabled={disabled || hosts.length === 0}
        onChange={(next) => choose({ host: next, inputId: null, outputId: null, channel: 1 })}
      />
      <SelectField
        label={`${prefix}入力デバイス`}
        value={input?.id ?? ""}
        options={options(inputs, input)}
        disabled={disabled || inputs.length === 0}
        reason={input?.input?.error?.message}
        onChange={(inputId) => choose({ host, inputId, channel: 1 })}
      />
      <SelectField
        label={`${prefix}入力チャンネル`}
        value={String(channel)}
        options={channelNumbers.map((number) => ({ value: String(number), label: `ch${number}` }))}
        disabled={disabled || channels === 0}
        onChange={(next) => choose({ channel: Number(next) })}
      />
      <SelectField
        label={`${prefix}出力デバイス`}
        value={output?.id ?? ""}
        options={options(outputs, output)}
        disabled={disabled || outputs.length === 0}
        reason={output?.output?.error?.message}
        onChange={(outputId) => choose({ host, outputId })}
      />
      <SelectField label={`${prefix}サンプルレート`} value="48000" options={SAMPLE_RATE} />
      <div className="self-end">
        <Button variant="outline" disabled={disabled} onClick={() => void refresh()}>
          デバイス一覧を更新
        </Button>
      </div>
      <p className="col-span-full text-sm text-muted-foreground">
        出力は 2ch です。48kHz に対応しないデバイスは使えません。
      </p>
      {empty && <p className="col-span-full text-sm">音声デバイスが見つかりません。</p>}
      {error && (
        <div className="col-span-full">
          <ErrorNotice error={error} />
        </div>
      )}
    </div>
  );
}
