import { RangeField } from "@/components/range-field";
import type { Tone } from "@/ipc/types";

/** 範囲は `crates/effects` の型に合わせた表示用。検証は command が行う。 */
const FIELDS = [
  { key: "low_db", label: "低域の EQ", unit: "dB", min: -6, max: 6, step: 0.5, bigStep: 2 },
  { key: "high_db", label: "高域の EQ", unit: "dB", min: -6, max: 6, step: 0.5, bigStep: 2 },
  {
    key: "reverb_wet",
    label: "reverb の量",
    unit: "",
    min: 0,
    max: 0.15,
    step: 0.01,
    bigStep: 0.05,
  },
  { key: "master_gain_db", label: "音量", unit: "dB", min: -60, max: 0, step: 1, bigStep: 6 },
] as const;

export function ToneControl({ tone, onChange }: { tone: Tone; onChange: (tone: Tone) => void }) {
  return (
    <div className="grid grid-cols-2 gap-x-6 gap-y-4">
      {FIELDS.map(({ key, ...field }) => (
        <RangeField
          key={key}
          {...field}
          value={tone[key]}
          onChange={(value) => onChange({ ...tone, [key]: value })}
        />
      ))}
    </div>
  );
}
