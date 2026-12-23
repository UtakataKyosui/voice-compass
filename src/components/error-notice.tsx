import type { IpcError } from "@/ipc/types";

/** command の失敗を、説明と診断コードで示す。 */
export function ErrorNotice({ error }: { error: IpcError }) {
  return (
    <p role="alert" className="text-sm text-destructive">
      {error.message}（{error.code}）
    </p>
  );
}
