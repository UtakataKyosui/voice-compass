import { Button } from "@/components/ui/button";

/** dialog で選んだパスの表示。パスは手で書き換えられない。 */
export function PathField({
  label,
  path,
  action,
  disabled,
  onChoose,
}: {
  label: string;
  path: string;
  action: string;
  disabled: boolean;
  onChoose: () => void;
}) {
  return (
    <fieldset className="flex flex-col gap-1 text-sm">
      <legend className="mb-1 font-medium">{label}</legend>
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" variant="outline" disabled={disabled} onClick={onChoose}>
          {action}
        </Button>
        <span className="break-all">{path || "未選択"}</span>
      </div>
    </fieldset>
  );
}
