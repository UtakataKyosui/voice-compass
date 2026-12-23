import { save } from "@tauri-apps/plugin-dialog";
import { ErrorNotice } from "@/components/error-notice";
import { PathField } from "@/components/path-field";
import { Button } from "@/components/ui/button";
import type { RecordedFileState, RecordingStateEvent } from "@/ipc/types";
import { useRecording } from "@/state/recording";

const WAV = [{ name: "WAV", extensions: ["wav"] }];

const FILE_STATE: Record<RecordedFileState, string> = {
  complete: "保存しました",
  partial: "途中までを保存しました",
  unfinalized: "確定できませんでした。開けない可能性があります",
};

function statusText(latest: RecordingStateEvent | null, saving: boolean): string {
  if (!latest) {
    return "まだ録音していません";
  }
  if (latest.state === "recording") {
    return saving ? "録音を保存しています" : "録音中です";
  }
  return latest.result?.failure ? "録音は失敗しました" : "録音を保存しました";
}

/** 録音の結果。Rust の `RecordReport` の内容をそのまま示す。 */
function Result({ latest }: { latest: RecordingStateEvent }) {
  const result = latest.result;
  if (!result) {
    return <p className="break-all text-sm">録音先: {latest.path}</p>;
  }
  return (
    <div className="flex flex-col gap-1 text-sm">
      {result.failure && (
        <p role="alert" className="text-destructive">
          {result.failure.message}（{result.failure.cause}）
        </p>
      )}
      <p>保存できた長さ: {result.saved_frames} frames</p>
      <ul aria-label="録音したファイル">
        {result.files.map((file) => (
          <li key={file.path} className="break-all">
            {file.path}: {file.frames} frames、{FILE_STATE[file.state]}
          </li>
        ))}
      </ul>
    </div>
  );
}

/** 録音先の選択、上書きの指定、録音の開始と停止、結果。 */
export function RecordPanel({ running }: { running: boolean }) {
  const recording = useRecording();
  const { path, overwrite, latest, stopping, pending, error } = recording;
  const active = latest?.state === "recording";

  async function choose() {
    try {
      const chosen = await save({ filters: WAV });
      if (chosen !== null) {
        recording.choosePath(chosen);
      }
    } catch (failure) {
      recording.fail(failure);
    }
  }

  return (
    <section aria-label="録音" className="flex flex-col gap-2">
      <PathField
        label="録音先"
        action="録音先を選ぶ"
        path={path}
        disabled={active || pending}
        onChoose={() => void choose()}
      />
      <label className="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          checked={overwrite}
          disabled={active || pending}
          onChange={(event) => recording.setOverwrite(event.target.checked)}
        />
        録音先にファイルがあれば上書きする
      </label>
      <p className="text-sm text-muted-foreground">
        形式は 48kHz stereo の 32-bit
        float（固定）です。ミュート中も録音します。上書きする場合、元のファイルは録音を最後まで保存できたときだけ置き換えます。
      </p>
      <div className="flex flex-wrap items-center gap-2">
        {active ? (
          <Button variant="outline" disabled={stopping} onClick={() => void recording.stop()}>
            録音を停止
          </Button>
        ) : (
          <Button disabled={!(running && path) || pending} onClick={() => void recording.start()}>
            録音を開始
          </Button>
        )}
      </div>
      <p aria-live="polite" className="text-sm">
        {statusText(latest, stopping || !running)}
      </p>
      {latest && <Result latest={latest} />}
      {error && <ErrorNotice error={error} />}
    </section>
  );
}
