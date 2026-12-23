import { open, save } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { ErrorNotice } from "@/components/error-notice";
import { PathField } from "@/components/path-field";
import { PositionControl } from "@/components/position-control";
import { RenderStatus } from "@/components/render-status";
import { Button } from "@/components/ui/button";
import { toIpcError } from "@/ipc/client";
import type { IpcError, Placement } from "@/ipc/types";
import { type RenderForm, useRender } from "@/state/render";
import { useSound } from "@/state/sound";

const WAV = [{ name: "WAV", extensions: ["wav"] }];
const JSON_FILE = [{ name: "軌跡 JSON", extensions: ["json"] }];

const MODES = [
  { mode: "fixed", label: "固定の位置" },
  { mode: "trajectory", label: "軌跡の JSON" },
] as const;

export function FileScreen() {
  const { position, setPosition, applied } = useSound();
  const { form, update, busy, start } = useRender();
  const [dialogError, setDialogError] = useState<IpcError | null>(null);
  const { input, output, mode, trajectoryPath, overwrite, useTone } = form;
  const fixed = mode === "fixed";
  const ready = input !== "" && output !== "" && (fixed || trajectoryPath !== "");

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
    const placement: Placement = fixed
      ? { kind: "fixed", position }
      : { kind: "trajectory_file", path: trajectoryPath };
    void start(placement, useTone && applied ? applied.tone : null);
  }

  return (
    <div className="flex flex-col gap-6">
      <PathField
        label="入力（48kHz mono の WAV）"
        action="入力を選ぶ"
        path={input}
        disabled={busy}
        onChoose={() => void choose("input", () => open({ filters: WAV }))}
      />
      <PathField
        label="保存先"
        action="保存先を選ぶ"
        path={output}
        disabled={busy}
        onChoose={() => void choose("output", () => save({ filters: WAV }))}
      />
      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={overwrite}
          disabled={busy}
          onChange={(event) => update({ overwrite: event.target.checked })}
        />
        保存先にファイルがあれば上書きする
      </label>
      <fieldset className="flex flex-col gap-3" disabled={busy}>
        <legend className="mb-2 text-sm font-medium">方向</legend>
        <div className="flex gap-4 text-sm">
          {MODES.map((option) => (
            <label key={option.mode} className="flex items-center gap-2">
              <input
                type="radio"
                name="placement"
                checked={mode === option.mode}
                onChange={() => update({ mode: option.mode })}
              />
              {option.label}
            </label>
          ))}
        </div>
        {fixed ? (
          <PositionControl position={position} disabled={busy} onChange={setPosition} />
        ) : (
          <PathField
            label="軌跡"
            action="軌跡を選ぶ"
            path={trajectoryPath}
            disabled={busy}
            onChoose={() => void choose("trajectoryPath", () => open({ filters: JSON_FILE }))}
          />
        )}
      </fieldset>
      {applied && (
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={useTone}
            disabled={busy}
            onChange={(event) => update({ useTone: event.target.checked })}
          />
          preset「{applied.name}」の音の設定（EQ、reverb、音量）を使う
        </label>
      )}
      <div>
        <Button disabled={busy || !ready} onClick={convert}>
          変換を開始
        </Button>
      </div>
      {dialogError && <ErrorNotice error={dialogError} />}
      <RenderStatus />
    </div>
  );
}
