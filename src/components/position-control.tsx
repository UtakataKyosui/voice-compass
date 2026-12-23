import { NumberField } from "@/components/number-field";
import { TopView } from "@/components/top-view";
import type { Position } from "@/ipc/types";
import { normalizeAzimuth } from "@/position";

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
    <div className="flex flex-wrap items-start gap-6">
      <TopView azimuth={position.azimuth_deg} disabled={disabled} onChange={setAzimuth} />
      <div className="flex flex-col gap-4">
        <NumberField
          label="方位角（度、右が正）"
          value={position.azimuth_deg}
          disabled={disabled}
          onChange={setAzimuth}
          onStep={(direction, shift) =>
            setAzimuth(position.azimuth_deg + direction * (shift ? 10 : 1))
          }
        />
      </div>
    </div>
  );
}
