import { useState } from "react";
import { ErrorNotice } from "@/components/error-notice";
import { PresetEditor } from "@/components/preset-editor";
import { TextField } from "@/components/text-field";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import type { Preset } from "@/ipc/types";
import { usePresets } from "@/state/presets";
import { NEUTRAL_TONE, useSound } from "@/state/sound";

const newId = () => `user.${crypto.randomUUID()}`;

function PresetRow({ preset, onEdit }: { preset: Preset; onEdit: (id: string) => void }) {
  const { save, remove } = usePresets();
  const { applyPreset } = useSound();
  const [confirming, setConfirming] = useState(false);
  const { id, name, builtin, position, tone } = preset;

  async function duplicate() {
    const copy = newId();
    if (await save({ id: copy, base_id: id, name: `${name} のコピー`, position, tone })) {
      onEdit(copy);
    }
  }

  return (
    <li aria-label={name} className="flex flex-wrap items-center gap-2">
      <span className="min-w-40 text-sm font-medium">{name}</span>
      {builtin && <Badge variant="outline">同梱（読み取り専用）</Badge>}
      <Button size="sm" onClick={() => applyPreset(preset)}>
        読み込む
      </Button>
      <Button size="sm" variant="outline" onClick={() => void duplicate()}>
        複製
      </Button>
      {!builtin && (
        <>
          <Button size="sm" variant="outline" onClick={() => onEdit(id)}>
            編集
          </Button>
          {/* 削除は元に戻せないので、2 回押して確定する。 */}
          <Button
            size="sm"
            variant="destructive"
            onClick={() => (confirming ? void remove(id) : setConfirming(true))}
            onBlur={() => setConfirming(false)}
          >
            {confirming ? "削除を確定" : "削除"}
          </Button>
        </>
      )}
    </li>
  );
}

export function PresetsScreen() {
  const { presets, error, save } = usePresets();
  const { position, applied } = useSound();
  const [editingId, setEditingId] = useState<string | null>(null);
  const [name, setName] = useState("");
  const editing = presets.find((preset) => preset.id === editingId && !preset.builtin);

  async function saveCurrent() {
    const tone = applied?.tone ?? NEUTRAL_TONE;
    if (await save({ id: newId(), base_id: null, name, position, tone })) {
      setName("");
    }
  }

  return (
    <div className="flex flex-col gap-6">
      {error && <ErrorNotice error={error} />}
      {applied && <p className="text-sm">読み込み中の preset: {applied.name}</p>}
      <ul aria-label="preset の一覧" className="flex flex-col gap-2">
        {presets.map((preset) => (
          <PresetRow key={preset.id} preset={preset} onEdit={setEditingId} />
        ))}
      </ul>
      <div className="flex flex-wrap items-end gap-2">
        <TextField label="現在の設定を保存する名前" value={name} onChange={setName} />
        <Button disabled={name.trim() === ""} onClick={() => void saveCurrent()}>
          新しい preset として保存
        </Button>
      </div>
      {editing && (
        <PresetEditor key={editing.id} preset={editing} onClose={() => setEditingId(null)} />
      )}
    </div>
  );
}
