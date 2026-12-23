import { Badge } from "@/components/ui/badge";

/** まだ動かない機能を、動くように見せずに示す。 */
export function UnsupportedNotice({ children }: { children: string }) {
  return (
    <p className="flex items-start gap-2 text-sm text-muted-foreground">
      <Badge variant="outline">未対応</Badge>
      <span>{children}</span>
    </p>
  );
}
