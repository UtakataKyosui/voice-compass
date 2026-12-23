import type { ErrorCode, IpcError } from "@/ipc/types";

/** code ごとの、利用者が次にすること。 */
const GUIDANCE: Partial<Record<ErrorCode, string>> = {
  permission_denied:
    "OS の設定でマイクの使用を許可してください。macOS は「システム設定」の「プライバシーとセキュリティ」、「マイク」です。許可した後に、もう一度開始してください。反映されないときはアプリを再起動してください。",
  device_lost: "接続を確かめ、デバイスを選び直して「開始」を押してください。自動では再開しません。",
  output_loop:
    "入力と出力に別のデバイスを選んでください。OBS へ送る場合は、入力にマイク、出力に BlackHole 2ch を選びます。",
};

/** 録音の開始の失敗（`details.operation` が `record`）の案内。同じ code でも次の操作が違う。 */
const RECORDING_GUIDANCE: Partial<Record<ErrorCode, string>> = {
  output_exists:
    "別の名前を選ぶか、上書きを指定してください。上書きできるのは選んだファイルだけで、途中のファイル（.part.wav、.partial.wav）と連番のファイルは置き換えません。",
  permission_denied: "録音先に書き込めません。書き込める場所を選んでください。",
  io_failed: "録音先の空き容量と接続を確かめてください。",
};

function isRecording({ details }: IpcError): boolean {
  return (
    typeof details === "object" &&
    details !== null &&
    "operation" in details &&
    details.operation === "record"
  );
}

/** command の失敗を、説明と診断コードと次の操作で示す。 */
export function ErrorNotice({ error }: { error: IpcError }) {
  const guidance = (isRecording(error) ? RECORDING_GUIDANCE : GUIDANCE)[error.code];
  return (
    <div
      role="alert"
      className="flex flex-col gap-1 rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive"
    >
      <p>
        {error.message}（{error.code}）
      </p>
      {guidance && <p>{guidance}</p>}
    </div>
  );
}
