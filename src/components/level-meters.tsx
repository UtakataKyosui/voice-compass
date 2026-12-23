import { useEffect, useState } from "react";
import { Gauge } from "@/components/gauge";
import { Button } from "@/components/ui/button";
import { subscribe } from "@/ipc/client";
import type { Events, Meter } from "@/ipc/types";

/** 棒の表示範囲の下端。これより小さい値は空になる。数値の表示は切り詰めない。 */
const METER_FLOOR_DBFS = -60;

/** dBFS の表示。`null`（無信号）は -∞ にする。有限でない値が届いても NaN を出さない。 */
function format(value: number | null): string {
  return value === null || !Number.isFinite(value) ? "-∞ dBFS" : `${value.toFixed(1)} dBFS`;
}

function position(value: number | null): number {
  return value === null || !Number.isFinite(value)
    ? METER_FLOOR_DBFS
    : Math.min(0, Math.max(METER_FLOOR_DBFS, value));
}

function LevelMeter({
  label,
  meter,
  clipped,
}: {
  label: string;
  meter: Meter | undefined;
  clipped: boolean;
}) {
  const rms = meter?.rms_dbfs ?? null;
  const peak = meter?.peak_dbfs ?? null;
  return (
    <fieldset className="relative flex min-w-0 flex-col gap-1 text-sm">
      <legend className="mb-1 font-medium">{label}</legend>
      <meter
        aria-label={`${label}の RMS`}
        aria-valuetext={format(rms)}
        className="sr-only"
        min={METER_FLOOR_DBFS}
        max={0}
        value={position(rms)}
      />
      <Gauge percent={(1 - position(rms) / METER_FLOOR_DBFS) * 100} />
      <p className="text-muted-foreground tabular-nums">
        RMS {format(rms)} / peak {format(peak)}
      </p>
      {clipped && (
        <p role="alert" className="font-medium text-destructive">
          {label}がクリップしました
        </p>
      )}
    </fieldset>
  );
}

/**
 * 入力と出力のレベル（`levels`、最大 20Hz）。クリップの警告は、消すまで残す。
 * `running` でなければ無信号を表示する。
 */
export function LevelMeters({ running }: { running: boolean }) {
  const [levels, setLevels] = useState<Events["levels"] | null>(null);
  const [clipped, setClipped] = useState({ input: false, output: false });
  // この開始から、入力に 0 でない値が届いたか。
  const [heard, setHeard] = useState(false);

  useEffect(
    () =>
      subscribe("levels", (event) => {
        setLevels(event);
        if (event.input.peak_dbfs !== null) {
          setHeard(true);
        }
        setClipped((current) => ({
          input: current.input || event.input.clipped,
          output: current.output || event.output.clipped,
        }));
      }),
    [],
  );
  useEffect(() => {
    if (running) {
      setClipped({ input: false, output: false });
      setHeard(false);
    } else {
      setLevels(null);
    }
  }, [running]);

  return (
    <div className="grid grid-cols-2 items-start gap-x-6 gap-y-2">
      <LevelMeter label="入力レベル" meter={levels?.input} clipped={clipped.input} />
      {running && levels && !heard && (
        <p className="order-1 col-span-full text-sm">
          開始してから入力が無音です。マイクの音が届かないときは、OS
          の設定でマイクの使用が許可されているか確かめてください。許可がないと、エラーが出ずに無音になる可能性があります。
        </p>
      )}
      <LevelMeter label="出力レベル" meter={levels?.output} clipped={clipped.output} />
      {(clipped.input || clipped.output) && (
        <div className="order-1 col-span-full">
          <Button
            size="sm"
            variant="outline"
            onClick={() => setClipped({ input: false, output: false })}
          >
            クリップ警告を消す
          </Button>
        </div>
      )}
    </div>
  );
}
