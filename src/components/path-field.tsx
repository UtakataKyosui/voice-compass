import { cn } from "cn";
import { Button } from "@/components/ui/button";

/** dialog で選んだパスの表示。パスは手で書き換えられない。 */
export function PathField({
  label,
  note,
  path,
  action,
  disabled,
  onChoose,
}: {
  label: string;
  note?: string;
  path: string;
  action: string;
  disabled: boolean;
  onChoose: () => void;
}) {
  return (
    <fieldset className="flex items-center gap-3 text-sm">
      {/* float にすると、legend も横に並べられる。 */}
      <legend className="float-left w-34 shrink-0 font-medium">
        {label}
        {note && (
          <span className="block text-xs whitespace-nowrap font-normal text-muted-foreground">
            {note}
          </span>
        )}
      </legend>
      <span
        className={cn(
          "flex min-h-8 min-w-0 flex-1 items-center rounded-lg bg-muted px-2.5 py-1 break-all",
          !path && "text-muted-foreground",
        )}
      >
        {path || "未選択"}
      </span>
      <Button variant="outline" className="min-w-28" disabled={disabled} onClick={onChoose}>
        {action}
      </Button>
    </fieldset>
  );
}
