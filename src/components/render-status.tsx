import { ErrorNotice } from "@/components/error-notice";
import { Gauge } from "@/components/gauge";
import { RenderResult } from "@/components/render-result";
import { Button } from "@/components/ui/button";
import type { RenderState } from "@/ipc/types";
import platform from "@/platform/desktop";
import { useRender } from "@/state/render";

const choosesOutput = platform.capabilities.output === "path";

const STATE_TEXT: Record<RenderState, string> = {
  running: "変換しています",
  completed: "変換が終わりました",
  cancelled: choosesOutput
    ? "取り消しました。出力は変えていません"
    : "取り消しました。途中の結果は残っていません",
  failed: "変換できませんでした",
};

/** 変換の状態、進捗、取消。 */
export function RenderStatus() {
  const { job, error, cancel, reveal } = useRender();
  const file = job?.state === "completed" ? platform.renderedFile(job.job_id) : null;
  const percent =
    job && job.total_frames > 0 ? Math.floor((job.processed_frames / job.total_frames) * 100) : 0;

  return (
    <div className="flex flex-col gap-2">
      <div className="relative flex min-h-9 flex-wrap items-center gap-x-4 gap-y-2 text-sm">
        <p role="status">{job ? STATE_TEXT[job.state] : "まだ変換していません"}</p>
        {job?.state === "running" && (
          <>
            <progress aria-label="変換の進捗" className="sr-only" max={100} value={percent} />
            <div className="min-w-24 flex-1">
              <Gauge percent={percent} />
            </div>
            <span className="w-10 tabular-nums">{percent}%</span>
            <Button variant="outline" onClick={() => void cancel()}>
              取消
            </Button>
          </>
        )}
        {choosesOutput && job?.state === "completed" && (
          <Button variant="outline" onClick={() => void reveal()}>
            Finder で表示
          </Button>
        )}
      </div>
      {file && <RenderResult key={file.url} file={file} />}
      {error && <ErrorNotice error={error} />}
      {job?.error && <ErrorNotice error={job.error} />}
    </div>
  );
}
