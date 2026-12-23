import type { ReactNode } from "react";

/** ラベル付きのチェックボックス。 */
export function CheckField({
  checked,
  disabled,
  children,
  onChange,
}: {
  checked: boolean;
  disabled?: boolean;
  children: ReactNode;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="flex w-fit items-center gap-2 text-sm has-disabled:text-muted-foreground">
      <input
        type="checkbox"
        className="size-4 accent-primary"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
      />
      {children}
    </label>
  );
}
