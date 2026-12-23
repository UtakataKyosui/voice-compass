import { ErrorNotice } from "@/components/error-notice";
import { Button } from "@/components/ui/button";
import type { RenderState } from "@/ipc/types";
import { useRender } from "@/state/render";

const STATE_TEXT: Record<RenderState, string> = {
  running: "変換しています",
  completed: "変換が終わりました",
  cancelled: "取り消しました。出力は変えていません",
  failed: "変換できませんでした",
};

/** 変換の状態、進捗、取消。 */
export function RenderStatus() {
  const { job, error, cancel, reveal } = useRender();
  const percent =
    job && job.total_frames > 0 ? Math.floor((job.processed_frames / job.total_frames) * 100) : 0;

  return (
    <div className="flex flex-col gap-2">
      <p role="status" className="text-sm">
        {job ? STATE_TEXT[job.state] : "まだ変換していません"}
      </p>
      {job?.state === "running" && (
        <div className="flex flex-wrap items-center gap-2">
          <progress aria-label="変換の進捗" max={100} value={percent} />
          <span className="text-sm">{percent}%</span>
          <Button size="sm" variant="outline" onClick={() => void cancel()}>
            取消
          </Button>
        </div>
      )}
      {job?.state === "completed" && (
        <div>
          <Button size="sm" variant="outline" onClick={() => void reveal()}>
            Finder で表示
          </Button>
        </div>
      )}
      {error && <ErrorNotice error={error} />}
      {job?.error && <ErrorNotice error={job.error} />}
    </div>
  );
}
