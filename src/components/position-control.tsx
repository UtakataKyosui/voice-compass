import { NumberField } from "@/components/number-field";
import { RangeField } from "@/components/range-field";
import { TopView } from "@/components/top-view";
import type { Position } from "@/ipc/types";
import { DISTANCE_RANGE, ELEVATION_RANGE, normalizeAzimuth } from "@/position";

/** 位置の操作。上面図と数値入力は同じ値を変える。 */
export function PositionControl({
  position,
  disabled,
  onChange,
}: {
  position: Position;
  disabled?: boolean;
  onChange: (position: Position) => void;
}) {
  const setAzimuth = (azimuth: number) =>
    onChange({ ...position, azimuth_deg: normalizeAzimuth(azimuth) });

  return (
    <div className="flex flex-wrap items-center gap-6">
      <TopView azimuth={position.azimuth_deg} disabled={disabled} onChange={setAzimuth} />
      <div className="flex min-w-56 flex-1 flex-col gap-4">
        <NumberField
          label="方位角（度、右が正）"
          value={position.azimuth_deg}
          disabled={disabled}
          onChange={setAzimuth}
          onStep={(direction, shift) =>
            setAzimuth(position.azimuth_deg + direction * (shift ? 10 : 1))
          }
        />
        <RangeField
          label="仰角"
          unit="度"
          value={position.elevation_deg}
          {...ELEVATION_RANGE}
          step={1}
          bigStep={10}
          disabled={disabled}
          onChange={(elevation_deg) => onChange({ ...position, elevation_deg })}
        />
        <RangeField
          label="距離"
          unit="m"
          value={position.distance_m}
          {...DISTANCE_RANGE}
          step={0.1}
          bigStep={1}
          disabled={disabled}
          onChange={(distance_m) => onChange({ ...position, distance_m })}
        />
      </div>
    </div>
  );
}
