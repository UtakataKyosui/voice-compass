import type { Position } from "@/ipc/types";

export const FRONT: Position = { azimuth_deg: 0, elevation_deg: 0, distance_m: 1 };

/** 方位角を `[-180, 180)` にする（Rust の `Params::normalized_azimuth_deg` と同じ）。 */
export function normalizeAzimuth(deg: number): number {
  const turned = ((deg % 360) + 360) % 360;
  return turned >= 180 ? turned - 360 : turned;
}

/** 上面図の中心から見た点の方位角。画面の上が正面、右が +90。 */
export function azimuthOfPoint(dx: number, dy: number): number {
  return normalizeAzimuth(Math.round((Math.atan2(dx, -dy) * 180) / Math.PI));
}

/** 読み上げる方向の名前。 */
export function describeAzimuth(deg: number): string {
  const azimuth = normalizeAzimuth(deg);
  if (azimuth === 0) {
    return "正面";
  }
  if (azimuth === -180) {
    return "背後";
  }
  const side = azimuth > 0 ? "右" : "左";
  return `${side} ${Math.abs(azimuth)}度`;
}

/** 矢印キーが値を動かす向き。右と上が増える。 */
export function arrowDirection(key: string): -1 | 0 | 1 {
  if (key === "ArrowRight" || key === "ArrowUp") {
    return 1;
  }
  return key === "ArrowLeft" || key === "ArrowDown" ? -1 : 0;
}
