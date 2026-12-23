/**
 * 移動テンプレート（Issue #113）。軌跡 JSON schema v1（`crates/trajectory`）を作る。
 *
 * キーの間の方位は最短の向きで補間される。差がちょうど 180 度だと向きが決まってしまうので、
 * 通る側のキーを必ず間に置く。
 */

export const TEMPLATE_KINDS = [
  "left_to_right",
  "right_to_left",
  "orbit",
  "ear_round_trip",
] as const;

export type TemplateKind = (typeof TEMPLATE_KINDS)[number];

export interface Template {
  kind: TemplateKind;
  duration_s: number;
  distance_m: number;
  elevation_deg: number;
  /** 周回と往復の回数。 */
  count: number;
}

export const DURATION_RANGE = { min: 1, max: 3600 } as const;
export const COUNT_RANGE = { min: 1, max: 100 } as const;

interface Shape {
  label: string;
  distance_m: number;
  /** 回数の名前。`null` は回数がない。 */
  countLabel: string | null;
  /** 通る方位角を順に並べる。 */
  azimuths: (count: number) => number[];
}

const repeat = (start: number, cycle: number[], count: number) => [
  start,
  ...Array.from({ length: count }, () => cycle).flat(),
];

export const SHAPES: Record<TemplateKind, Shape> = {
  left_to_right: {
    label: "左から右へ",
    distance_m: 1,
    countLabel: null,
    azimuths: () => [-90, 0, 90],
  },
  right_to_left: {
    label: "右から左へ",
    distance_m: 1,
    countLabel: null,
    azimuths: () => [90, 0, -90],
  },
  orbit: {
    label: "頭の周りを周回",
    distance_m: 1,
    countLabel: "周回数",
    // 正面から右回り。
    azimuths: (count) => repeat(0, [90, -180, -90, 0], count),
  },
  ear_round_trip: {
    label: "耳元の往復",
    distance_m: 0.2,
    countLabel: "往復数",
    // 左耳から正面側を通って右耳へ行き、戻る。
    azimuths: (count) => repeat(-90, [0, 90, 0, -90], count),
  },
};

export function newTemplate(kind: TemplateKind): Template {
  return {
    kind,
    duration_s: 10,
    distance_m: SHAPES[kind].distance_m,
    elevation_deg: 0,
    count: 1,
  };
}

const within = (value: number, { min, max }: { min: number; max: number }) =>
  value >= min && value <= max;

/**
 * 軌跡 JSON。長さか回数が範囲外なら `null`。距離と仰角の範囲は Rust が検証する。
 */
export function templateJson(template: Template): string | null {
  const { kind, duration_s, distance_m, elevation_deg, count } = template;
  const shape = SHAPES[kind];
  const counted = shape.countLabel !== null;
  if (
    !within(duration_s, DURATION_RANGE) ||
    (counted && !(Number.isInteger(count) && within(count, COUNT_RANGE)))
  ) {
    return null;
  }
  const azimuths = shape.azimuths(count);
  const keyframes = azimuths.map((azimuth_deg, index) => ({
    time_s: (duration_s * index) / (azimuths.length - 1),
    azimuth_deg,
    elevation_deg,
    distance_m,
  }));
  return JSON.stringify({ schema_version: 1, keyframes });
}
