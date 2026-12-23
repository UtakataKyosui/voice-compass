import type { KeyboardEvent, PointerEvent } from "react";
import { arrowDirection, azimuthOfPoint, describeAzimuth, normalizeAzimuth } from "@/position";

/** 上面図の円の半径（viewBox の単位）。 */
const RADIUS = 73;

/** 目盛りの方位（30° ごと）。 */
const TICKS = Array.from({ length: 12 }, (_, index) => index * 30);

/** 方向だけを示す小さな盤。操作はできない。 */
export function MiniDial({ azimuth }: { azimuth: number }) {
  return (
    <svg viewBox="-20 -20 40 40" aria-hidden="true" className="size-8 shrink-0">
      <circle r={15} className="fill-card stroke-input" />
      <g transform={`rotate(${azimuth})`} className="fill-voice stroke-voice">
        <line y2={-15} strokeWidth={1.5} strokeOpacity={0.6} />
        <circle cy={-15} r={4} stroke="none" />
      </g>
      <circle r={3} fill="currentColor" />
    </svg>
  );
}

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
      className="relative size-56 shrink-0 cursor-pointer has-disabled:cursor-not-allowed touch-none rounded-full text-foreground select-none focus-within:outline-2 focus-within:outline-solid focus-within:outline-foreground has-disabled:opacity-50"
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
      {/* 支援技術とキーボードには、見えないスライダーとして示す。図は飾りにする。盤と同じ大きさにして、
          フォーカスしたときに盤全体が見える位置まで画面を動かす。 */}
      <input
        type="range"
        className="pointer-events-none absolute inset-0 size-full opacity-0"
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
        <circle r={RADIUS} className="fill-card stroke-input" />
        <g stroke="currentColor" strokeOpacity={0.45}>
          {TICKS.map((tick) => (
            <line
              key={tick}
              y1={-RADIUS}
              y2={-RADIUS + (tick % 90 === 0 ? 9 : 5)}
              transform={`rotate(${tick})`}
            />
          ))}
        </g>
        {/* 声の位置と、頭からの方向。 */}
        <g transform={`rotate(${azimuth})`} className="fill-voice stroke-voice">
          <line y2={-RADIUS} strokeWidth={2} strokeOpacity={0.6} />
          <circle cy={-RADIUS} r={9} stroke="none" />
        </g>
        {/* 聞き手の頭。鼻の向きが前。 */}
        <g className="fill-background" stroke="currentColor" strokeWidth={1.5}>
          <path d="M -6 -17 L 0 -27 L 6 -17" />
          <circle r={18} />
          <rect x={-23} y={-8} width={7} height={16} rx={3} fill="currentColor" />
          <rect x={16} y={-8} width={7} height={16} rx={3} fill="currentColor" />
        </g>
        <g
          fill="currentColor"
          fontSize={11}
          fontWeight={500}
          textAnchor="middle"
          dominantBaseline="central"
        >
          <text y={-91}>前</text>
          <text y={91}>後</text>
          <text x={-91}>左</text>
          <text x={91}>右</text>
        </g>
      </svg>
    </div>
  );
}
