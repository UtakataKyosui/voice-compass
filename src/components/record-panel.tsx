import { save } from "@tauri-apps/plugin-dialog";
import { CheckField } from "@/components/check-field";
import { ErrorNotice } from "@/components/error-notice";
import { PathField } from "@/components/path-field";
import { Button } from "@/components/ui/button";
import type {
  RecordedFileState,
  RecordingFailure,
  RecordingFailureCause,
  RecordingStateEvent,
} from "@/ipc/types";
import { useRecording } from "@/state/recording";

const WAV = [{ name: "WAV", extensions: ["wav"] }];

const FILE_STATE: Record<RecordedFileState, string> = {
  complete: "保存しました",
  partial: "途中までを保存しました",
  unfinalized: "確定できませんでした。開けない可能性があります",
};

/** 録音が失敗した原因ごとの、次の操作。中断は、ライブ経路の原因の案内を出す。 */
const NEXT_STEP: Record<RecordingFailureCause, string | null> = {
  queue_overrun: "ほかの処理を減らすか、別の保存先を選んで、録音し直してください。",
  disk_full: "保存先の空き容量を増やすか、別の保存先を選んで、録音し直してください。",
  permission_denied: "書き込める場所を選んで、録音し直してください。",
  interrupted: null,
  output_exists: "別の名前を選んで、録音し直してください。",
  io: "保存先の接続を確かめて、録音し直してください。",
  writer_panicked:
    "録音先のファイルを確かめてください。アプリを再起動してから録音し直してください。",
};

/** 失敗の原因と次の操作。`running` は Live がいま実行中か。 */
function Failure({ failure, running }: { failure: RecordingFailure; running: boolean }) {
  const next = NEXT_STEP[failure.cause];
  return (
    <div className="flex flex-col gap-1">
      <p role="alert" className="text-destructive">
        {failure.message}（{failure.cause}）
      </p>
      {failure.live_error && <ErrorNotice error={failure.live_error} />}
      {next && <p>{next}</p>}
      {running && <p>Live は実行中です。</p>}
    </div>
  );
}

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
function Result({ latest, running }: { latest: RecordingStateEvent; running: boolean }) {
  const result = latest.result;
  if (!result) {
    return <p className="break-all text-sm">録音先: {latest.path}</p>;
  }
  return (
    <div className="flex flex-col gap-1 text-sm">
      {result.failure && <Failure failure={result.failure} running={running} />}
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
    <section aria-label="録音" className="flex flex-col gap-2 border-t pt-5">
      <PathField
        label="録音先"
        action="録音先を選ぶ"
        path={path}
        disabled={active || pending}
        onChoose={() => void choose()}
      />
      <div className="pl-37">
        <CheckField
          checked={overwrite}
          disabled={active || pending}
          onChange={recording.setOverwrite}
        >
          録音先にファイルがあれば上書きする
        </CheckField>
      </div>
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
      {latest && <Result latest={latest} running={running} />}
      {error && <ErrorNotice error={error} />}
    </section>
  );
}
