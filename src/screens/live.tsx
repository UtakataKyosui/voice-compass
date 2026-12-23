import { ActionBar } from "@/components/action-bar";
import { DeviceFields } from "@/components/device-fields";
import { ErrorNotice } from "@/components/error-notice";
import { LevelMeters } from "@/components/level-meters";
import { PositionControl } from "@/components/position-control";
import { RecordPanel } from "@/components/record-panel";
import { Button } from "@/components/ui/button";
import type { EngineState } from "@/ipc/types";
import { useDevices } from "@/state/devices";
import { useLive } from "@/state/live";
import { useSound } from "@/state/sound";

const STATE_TEXT: Record<EngineState, string> = {
  stopped: "停止しています",
  starting: "開始しています",
  running: "実行中です",
  reconnect_required: "停止しました。デバイスを選び直して、開始してください",
  failed: "停止しました",
};

export function LiveScreen() {
  const { position, setPosition, engineState, liveError } = useSound();
  const { input, output } = useDevices();
  const { muted, pending, error, engineError, start, stop, setMuted } = useLive();
  const active = engineState === "starting" || engineState === "running";
  const running = engineState === "running";
  const usable = Boolean(
    input?.input && !input.input.error && output?.output && !output.output.error,
  );
  const status = running && muted ? "実行中です（ミュート中）" : STATE_TEXT[engineState];

  return (
    <div className="flex flex-1 flex-col gap-6">
      <DeviceFields disabled={active} />
      <LevelMeters running={running} />
      <p className="text-sm text-muted-foreground">
        Live に反映するのは位置だけです。preset の
        EQ、reverb、音量は反映しません。位置の操作は実行中だけ使えます。
      </p>
      <PositionControl position={position} disabled={!running} onChange={setPosition} />
      {running && liveError && <ErrorNotice error={liveError} />}
      <RecordPanel running={running} />
      <ActionBar>
        <div className="flex flex-wrap items-center gap-2">
          <Button disabled={active || pending || !usable} onClick={() => void start()}>
            開始
          </Button>
          <Button variant="outline" onClick={() => void stop()}>
            停止
          </Button>
          {running && (
            <Button variant="outline" onClick={() => void setMuted(!muted)}>
              {muted ? "ミュートを解除" : "ミュート"}
            </Button>
          )}
          <p role="status" className="ml-2 text-sm font-medium">
            {status}
          </p>
        </div>
        {!(active || usable) && (
          <p className="text-sm">開始するには、使える入力と出力のデバイスを選んでください。</p>
        )}
        {error && <ErrorNotice error={error} />}
        {engineError && <ErrorNotice error={engineError} />}
      </ActionBar>
    </div>
  );
}
