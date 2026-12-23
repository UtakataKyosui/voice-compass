import { type KeyboardEvent, useId, useState } from "react";
import { Label } from "@/components/ui/label";
import { arrowDirection } from "@/position";

/** 入力欄の見た目。shadcn 系の部品と揃える。 */
export const FIELD_CLASS =
  "h-8 min-w-0 rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive";

/**
 * 数値の入力欄。打っている途中の文字はそのまま見せ、数値として読める値だけを `onChange` に渡す。
 * `onStep` があれば、矢印キーの 1 回分の動きを呼び出し側が決める。
 */
export function NumberField({
  label,
  value,
  disabled,
  invalidMessage,
  onChange,
  onStep,
}: {
  label: string;
  value: number;
  disabled?: boolean;
  invalidMessage?: string;
  onChange: (value: number) => void;
  onStep?: (direction: -1 | 1, shift: boolean) => void;
}) {
  const id = useId();
  const messageId = useId();
  const [draft, setDraft] = useState<string | null>(null);

  function type(text: string) {
    setDraft(text);
    const parsed = Number(text);
    if (text.trim() !== "" && Number.isFinite(parsed)) {
      onChange(parsed);
    }
  }

  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    const direction = arrowDirection(event.key);
    // 左右の矢印は、入力欄の中のカーソル移動に残す。
    const vertical = event.key === "ArrowUp" || event.key === "ArrowDown";
    if (onStep && vertical && direction !== 0) {
      event.preventDefault();
      setDraft(null);
      onStep(direction, event.shiftKey);
    }
  }

  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center justify-between gap-3">
        <Label htmlFor={id}>{label}</Label>
        <input
          id={id}
          type="number"
          step="any"
          className={`${FIELD_CLASS} w-24 tabular-nums`}
          value={draft ?? String(value)}
          disabled={disabled}
          aria-invalid={invalidMessage ? true : undefined}
          aria-describedby={invalidMessage ? messageId : undefined}
          onChange={(event) => type(event.target.value)}
          onKeyDown={keyDown}
          onBlur={() => setDraft(null)}
        />
      </div>
      {invalidMessage && (
        <p id={messageId} className="text-sm text-destructive">
          {invalidMessage}
        </p>
      )}
    </div>
  );
}
