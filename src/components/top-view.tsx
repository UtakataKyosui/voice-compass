import type { KeyboardEvent, PointerEvent } from "react";
import { arrowDirection, azimuthOfPoint, describeAzimuth, normalizeAzimuth } from "@/position";

/** 上面図の円の半径（viewBox の単位）。 */
const RADIUS = 72;

/** 頭を中心にした上面図。ドラッグと矢印キー（1°、Shift で 10°）で方位角を選ぶ。 */
export function TopView({
  azimuth,
  disabled,
  onChange,
}: {
  azimuth: number;
  disabled?: boolean;
  onChange: (azimuth: number) => void;
}) {
  const radians = (azimuth * Math.PI) / 180;

  function pick(event: PointerEvent<HTMLDivElement>) {
    const box = event.currentTarget.getBoundingClientRect();
    const dx = event.clientX - (box.left + box.width / 2);
    const dy = event.clientY - (box.top + box.height / 2);
    // 中心の真上には方向がない。
    if (dx !== 0 || dy !== 0) {
      onChange(azimuthOfPoint(dx, dy));
    }
  }

  function keyDown(event: KeyboardEvent<HTMLInputElement>) {
    const direction = arrowDirection(event.key);
    if (direction !== 0) {
      // ブラウザの 1 刻みの代わりに、1° と 10° で動かして 180° で回り込ませる。
      event.preventDefault();
      onChange(normalizeAzimuth(azimuth + direction * (event.shiftKey ? 10 : 1)));
    }
  }

  return (
    <div
      className="size-52 touch-none rounded-full text-foreground select-none focus-within:outline-2 focus-within:outline-solid focus-within:outline-foreground has-disabled:opacity-50"
      onPointerDown={(event) => {
        if (!disabled) {
          event.currentTarget.setPointerCapture?.(event.pointerId);
          pick(event);
        }
      }}
      onPointerMove={(event) => {
        // 主ボタンを押している間だけ追従する。
        if (!disabled && event.buttons % 2 === 1) {
          pick(event);
        }
      }}
    >
      {/* 支援技術とキーボードには、見えないスライダーとして示す。図は飾りにする。 */}
      <input
        type="range"
        className="sr-only"
        aria-label="方位角（上面図）"
        aria-valuetext={describeAzimuth(azimuth)}
        min={-180}
        max={180}
        step="any"
        value={azimuth}
        disabled={disabled}
        onChange={(event) => onChange(normalizeAzimuth(Number(event.target.value)))}
        onKeyDown={keyDown}
      />
      <svg viewBox="-100 -100 200 200" aria-hidden="true" className="size-full">
        <g fill="none" stroke="currentColor">
          <circle r={RADIUS} strokeOpacity={0.3} />
          <circle r={18} />
          <path d="M -6 -17 L 0 -27 L 6 -17" />
        </g>
        <g fill="currentColor" fontSize={12} textAnchor="middle" dominantBaseline="middle">
          <text y={-90}>前</text>
          <text y={90}>後</text>
          <text x={-90}>左</text>
          <text x={90}>右</text>
          <circle cx={RADIUS * Math.sin(radians)} cy={-RADIUS * Math.cos(radians)} r={9} />
        </g>
      </svg>
    </div>
  );
}
