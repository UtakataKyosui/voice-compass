import { useId } from "react";
import { FIELD_CLASS } from "@/components/number-field";
import { Label } from "@/components/ui/label";

export function TextField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1">
      <Label htmlFor={id}>{label}</Label>
      <input
        id={id}
        type="text"
        className={`${FIELD_CLASS} w-64`}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
    </div>
  );
}
