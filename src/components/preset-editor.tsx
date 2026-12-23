import { useId, useState } from "react";
import { PositionControl } from "@/components/position-control";
import { TextField } from "@/components/text-field";
import { ToneControl } from "@/components/tone-control";
import { Button } from "@/components/ui/button";
import type { Preset } from "@/ipc/types";
import { usePresets } from "@/state/presets";

/** 利用者の preset の編集。保存するまで、他の画面の設定は変わらない。 */
export function PresetEditor({ preset, onClose }: { preset: Preset; onClose: () => void }) {
  const { save } = usePresets();
  const headingId = useId();
  const [name, setName] = useState(preset.name);
  const [position, setPosition] = useState(preset.position);
  const [tone, setTone] = useState(preset.tone);

  function reset() {
    setName(preset.name);
    setPosition(preset.position);
    setTone(preset.tone);
  }

  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-5 rounded-xl bg-card p-4">
      <h2 id={headingId} className="text-base font-semibold">
        「{preset.name}」の編集
      </h2>
      <TextField label="名前" value={name} onChange={setName} />
      <PositionControl position={position} onChange={setPosition} />
      <ToneControl tone={tone} onChange={setTone} />
      <div className="flex gap-2">
        <Button onClick={() => void save({ id: preset.id, base_id: null, name, position, tone })}>
          変更を保存
        </Button>
        <Button variant="outline" onClick={reset}>
          元に戻す
        </Button>
        <Button variant="ghost" onClick={onClose}>
          閉じる
        </Button>
      </div>
    </section>
  );
}
