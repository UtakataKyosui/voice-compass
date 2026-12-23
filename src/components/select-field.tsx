import { useId } from "react";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";

/** ラベル付きの選択欄。選べない理由は `reason` に出し、支援技術にも欄の説明として伝える。 */
export function SelectField({
  label,
  value,
  options,
  disabled,
  reason,
  onChange,
}: {
  label: string;
  value: string;
  options: readonly { value: string; label: string }[];
  disabled?: boolean;
  reason?: string;
  onChange?: (value: string) => void;
}) {
  const id = useId();
  const reasonId = useId();
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Label htmlFor={id}>{label}</Label>
      <NativeSelect
        id={id}
        className="w-full"
        value={value}
        disabled={disabled}
        aria-describedby={reason ? reasonId : undefined}
        aria-invalid={reason ? true : undefined}
        onChange={(event) => onChange?.(event.target.value)}
      >
        {options.map((option) => (
          <NativeSelectOption key={option.value} value={option.value}>
            {option.label}
          </NativeSelectOption>
        ))}
      </NativeSelect>
      {reason && (
        <p id={reasonId} className="text-sm text-destructive">
          {reason}
        </p>
      )}
    </div>
  );
}
