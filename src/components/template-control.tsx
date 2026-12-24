import { useId, useState } from "react";
import { ErrorNotice } from "@/components/error-notice";
import { RangeField } from "@/components/range-field";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { call, toIpcError } from "@/ipc/client";
import { type IpcError, SCHEMA_VERSION } from "@/ipc/types";
import platform from "@/platform/desktop";
import { DISTANCE_RANGE, ELEVATION_RANGE } from "@/position";
import { useRender } from "@/state/render";
import {
  COUNT_RANGE,
  DURATION_RANGE,
  newTemplate,
  SHAPES,
  TEMPLATE_KINDS,
  type Template,
  templateJson,
} from "@/templates";

/** 移動テンプレートの選択と主な値。軌跡の JSON として書き出せる。 */
export function TemplateControl() {
  const { form, update, busy } = useRender();
  const { template, overwrite } = form;
  const selectId = useId();
  const [exported, setExported] = useState<string | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const json = templateJson(template);
  const { countLabel } = SHAPES[template.kind];

  function change(next: Partial<Template>) {
    setExported(null);
    update({ template: { ...template, ...next } });
  }

  function choose(value: string) {
    const kind = TEMPLATE_KINDS.find((candidate) => candidate === value);
    if (kind) {
      // 距離の既定値はテンプレートごとに違うので、作り直す。
      change(newTemplate(kind));
    }
  }

  async function write() {
    setExported(null);
    setError(null);
    try {
      const path = await platform.saveFile([{ name: "軌跡 JSON", extensions: ["json"] }]);
      if (path !== null && json !== null) {
        await call("export_trajectory", {
          schema_version: SCHEMA_VERSION,
          path,
          json,
          overwrite,
        });
        setExported(path);
      }
    } catch (failure) {
      setError(toIpcError(failure));
    }
  }

  return (
    <div className="grid grid-cols-2 items-start gap-x-6 gap-y-4">
      <div className="flex flex-col gap-1">
        <Label htmlFor={selectId}>テンプレート</Label>
        <NativeSelect
          id={selectId}
          className="w-full"
          value={template.kind}
          disabled={busy}
          onChange={(event) => choose(event.target.value)}
        >
          {TEMPLATE_KINDS.map((kind) => (
            <NativeSelectOption key={kind} value={kind}>
              {SHAPES[kind].label}
            </NativeSelectOption>
          ))}
        </NativeSelect>
      </div>
      <RangeField
        label="長さ"
        unit="秒"
        value={template.duration_s}
        {...DURATION_RANGE}
        step={1}
        bigStep={10}
        disabled={busy}
        onChange={(duration_s) => change({ duration_s })}
      />
      <p className="col-span-full text-sm text-muted-foreground">
        長さは入力の WAV の長さ以下にしてください。移動の後は最後の位置にとどまります。
      </p>
      <RangeField
        label="距離"
        unit="m"
        value={template.distance_m}
        {...DISTANCE_RANGE}
        step={0.1}
        bigStep={1}
        disabled={busy}
        onChange={(distance_m) => change({ distance_m })}
      />
      <RangeField
        label="仰角"
        unit="度"
        value={template.elevation_deg}
        {...ELEVATION_RANGE}
        step={1}
        bigStep={10}
        disabled={busy}
        onChange={(elevation_deg) => change({ elevation_deg })}
      />
      {countLabel && (
        <RangeField
          label={countLabel}
          unit="回"
          value={template.count}
          {...COUNT_RANGE}
          step={1}
          bigStep={10}
          disabled={busy}
          onChange={(count) => change({ count })}
        />
      )}
      {platform.capabilities.output === "path" && (
        <div className="col-span-full">
          <Button size="sm" variant="outline" disabled={json === null} onClick={() => void write()}>
            軌跡を JSON に書き出す
          </Button>
        </div>
      )}
      {exported && <p className="col-span-full text-sm break-all">書き出しました: {exported}</p>}
      {error && (
        <div className="col-span-full">
          <ErrorNotice error={error} />
        </div>
      )}
    </div>
  );
}
