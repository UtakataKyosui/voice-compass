import type { KeyboardEvent } from "react";
import { NumberField } from "@/components/number-field";
import { arrowDirection, stepWithin } from "@/position";

/**
 * スライダーと数値入力。矢印キーは `step`、Shift を押すと `bigStep` だけ動く。数値入力の値は
 * 範囲の外でも書き換えず、理由を示す（拒否は command が行う）。
 */
export function RangeField({
  label,
  unit,
  value,
  min,
  max,
  step,
  bigStep,
  disabled,
  onChange,
}: {
  label: string;
  unit: string;
  value: number;
  min: number;
  max: number;
  step: number;
  bigStep: number;
  disabled?: boolean;
  onChange: (value: number) => void;
}) {
  const move = (direction: -1 | 1, shift: boolean) =>
    onChange(stepWithin(value, direction * (shift ? bigStep : step), min, max));

  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    const direction = arrowDirection(event.key);
    if (direction !== 0) {
      event.preventDefault();
      move(direction, event.shiftKey);
    }
  }

  return (
    <div className="flex flex-col gap-1">
      <NumberField
        label={unit ? `${label}（${unit}）` : label}
        value={value}
        disabled={disabled}
        invalidMessage={
          value < min || value > max ? `${label}の範囲は ${min}〜${max}${unit} です` : undefined
        }
        onChange={onChange}
        onStep={move}
      />
      <input
        type="range"
        className="h-5 w-full accent-primary disabled:opacity-50"
        aria-label={`${label}のスライダー`}
        aria-valuetext={`${value}${unit}`}
        min={min}
        max={max}
        step={step}
        value={value}
        disabled={disabled}
        onChange={(event) => onChange(Number(event.target.value))}
        onKeyDown={keyDown}
      />
    </div>
  );
}
