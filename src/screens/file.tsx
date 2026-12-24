import { useState } from "react";
import { ActionBar } from "@/components/action-bar";
import { CheckField } from "@/components/check-field";
import { ErrorNotice } from "@/components/error-notice";
import { PathField } from "@/components/path-field";
import { PositionControl } from "@/components/position-control";
import { RenderStatus } from "@/components/render-status";
import { TemplateControl } from "@/components/template-control";
import { WebNotice } from "@/components/web-notice";
import { Button } from "@/components/ui/button";
import { toIpcError } from "@/ipc/client";
import type { IpcError, Placement } from "@/ipc/types";
import platform from "@/platform/desktop";
import { type RenderForm, useRender } from "@/state/render";
import { useSound } from "@/state/sound";
import { templateJson } from "@/templates";

const WAV = [{ name: "WAV", extensions: ["wav"] }];
const JSON_FILE = [{ name: "軌跡 JSON", extensions: ["json"] }];

const MODES = [
  { mode: "fixed", label: "固定の位置" },
  { mode: "trajectory", label: "軌跡の JSON" },
  { mode: "template", label: "移動テンプレート" },
] as const;

const choosesOutput = platform.capabilities.output === "path";

export function FileScreen() {
  const { position, setPosition, applied } = useSound();
  const { form, update, busy, start } = useRender();
  const [dialogError, setDialogError] = useState<IpcError | null>(null);
  const { input, output, mode, trajectoryPath, template, overwrite, useTone } = form;
  /** 選んだ方向の指定。足りなければ `null`。 */
  function placement(): Placement | null {
    if (mode === "fixed") {
      return { kind: "fixed", position };
    }
    if (mode === "trajectory") {
      return trajectoryPath === "" ? null : { kind: "trajectory_file", path: trajectoryPath };
    }
    const json = templateJson(template);
    return json === null ? null : { kind: "trajectory_json", json };
  }
  const chosen = placement();
  const unsupported = platform.unsupportedReason();
  const ready =
    input !== "" && (output !== "" || !choosesOutput) && chosen !== null && unsupported === null;

  /** 選ばなかった場合は、前の指定を残す。 */
  async function choose(
    key: keyof Pick<RenderForm, "input" | "output" | "trajectoryPath">,
    dialog: () => Promise<string | null>,
  ) {
    try {
      const path = await dialog();
      if (path !== null) {
        update({ [key]: path });
      }
      setDialogError(null);
    } catch (failure) {
      setDialogError(toIpcError(failure));
    }
  }

  function convert() {
    if (chosen) {
      void start(chosen, useTone && applied ? applied.tone : null);
    }
  }

  return (
    <div className="flex flex-1 flex-col gap-5">
      {!choosesOutput && <WebNotice unsupported={unsupported} />}
      <div className="flex flex-col gap-2">
        <PathField
          label="入力"
          note="（48kHz mono の WAV）"
          action="入力を選ぶ"
          path={input}
          disabled={busy}
          onChoose={() => void choose("input", () => platform.openFile(WAV))}
        />
        {choosesOutput && (
          <>
            <PathField
              label="保存先"
              action="保存先を選ぶ"
              path={output}
              disabled={busy}
              onChoose={() => void choose("output", () => platform.saveFile(WAV))}
            />
            <div className="pl-37">
              <CheckField
                checked={overwrite}
                disabled={busy}
                onChange={(checked) => update({ overwrite: checked })}
              >
                保存先にファイルがあれば上書きする
              </CheckField>
            </div>
          </>
        )}
      </div>
      <fieldset className="flex flex-col gap-3" disabled={busy}>
        <legend className="mb-2 text-base font-semibold">方向</legend>
        <div className="flex w-fit gap-1 rounded-lg bg-muted p-1 text-sm">
          {MODES.map((option) => (
            <label
              key={option.mode}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-1 has-checked:bg-background has-checked:font-medium has-checked:shadow-sm has-disabled:cursor-not-allowed has-disabled:opacity-60"
            >
              <input
                type="radio"
                className="accent-primary"
                name="placement"
                checked={mode === option.mode}
                onChange={() => update({ mode: option.mode })}
              />
              {option.label}
            </label>
          ))}
        </div>
        {mode === "fixed" && (
          <PositionControl position={position} disabled={busy} onChange={setPosition} />
        )}
        {mode === "template" && <TemplateControl />}
        {mode === "trajectory" && (
          <PathField
            label="軌跡"
            action="軌跡を選ぶ"
            path={trajectoryPath}
            disabled={busy}
            onChoose={() => void choose("trajectoryPath", () => platform.openFile(JSON_FILE))}
          />
        )}
      </fieldset>
      {applied && (
        <CheckField
          checked={useTone}
          disabled={busy}
          onChange={(checked) => update({ useTone: checked })}
        >
          preset「{applied.name}」の音の設定（EQ、reverb、音量）を使う
        </CheckField>
      )}
      <ActionBar>
        <div className="flex flex-wrap items-start gap-x-4 gap-y-2">
          <Button size="lg" className="px-4" disabled={busy || !ready} onClick={convert}>
            変換を開始
          </Button>
          <div className="min-w-64 flex-1">
            <RenderStatus />
          </div>
        </div>
        {dialogError && <ErrorNotice error={dialogError} />}
      </ActionBar>
    </div>
  );
}
