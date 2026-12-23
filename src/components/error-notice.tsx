import type { ErrorCode, IpcError } from "@/ipc/types";

/** code ごとの、利用者が次にすること。 */
const GUIDANCE: Partial<Record<ErrorCode, string>> = {
  permission_denied:
    "OS の設定でマイクの使用を許可してください。macOS は「システム設定」の「プライバシーとセキュリティ」、「マイク」です。許可した後に、もう一度開始してください。反映されないときはアプリを再起動してください。",
  device_lost: "接続を確かめ、デバイスを選び直して「開始」を押してください。自動では再開しません。",
  output_loop:
    "入力と出力に別のデバイスを選んでください。OBS へ送る場合は、入力にマイク、出力に BlackHole 2ch を選びます。",
};

/** command の失敗を、説明と診断コードと次の操作で示す。 */
export function ErrorNotice({ error }: { error: IpcError }) {
  const guidance = GUIDANCE[error.code];
  return (
    <div role="alert" className="text-sm text-destructive">
      <p>
        {error.message}（{error.code}）
      </p>
      {guidance && <p>{guidance}</p>}
    </div>
  );
}
