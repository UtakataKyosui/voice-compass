import { describe, expect, it } from "vite-plus/test";
import { newTemplate, TEMPLATE_KINDS, templateJson } from "@/templates";
import earRoundTrip from "../src-tauri/tests/fixtures/ipc/templates/ear_round_trip.json";
import leftToRight from "../src-tauri/tests/fixtures/ipc/templates/left_to_right.json";
import orbit from "../src-tauri/tests/fixtures/ipc/templates/orbit.json";
import rightToLeft from "../src-tauri/tests/fixtures/ipc/templates/right_to_left.json";

/** Rust のテストが軌跡として読む fixture。 */
const FIXTURES = {
  left_to_right: leftToRight,
  right_to_left: rightToLeft,
  orbit,
  ear_round_trip: earRoundTrip,
};

describe("移動テンプレート", () => {
  it.each(TEMPLATE_KINDS)("%s の既定値は fixture の軌跡になる", (kind) => {
    expect(JSON.parse(templateJson(newTemplate(kind)) ?? "null")).toEqual(FIXTURES[kind]);
  });

  it("長さ、距離、仰角、回数を反映する", () => {
    const json = templateJson({
      kind: "orbit",
      duration_s: 16,
      distance_m: 2,
      elevation_deg: 10,
      count: 2,
    });
    const { keyframes } = JSON.parse(json ?? "null");

    expect(keyframes).toHaveLength(9);
    expect(keyframes[8]).toEqual({
      time_s: 16,
      azimuth_deg: 0,
      elevation_deg: 10,
      distance_m: 2,
    });
  });

  it("範囲外の長さと回数は作らない", () => {
    const base = newTemplate("orbit");
    for (const wrong of [
      { duration_s: 0 },
      { duration_s: 3601 },
      { count: 0 },
      { count: 1.5 },
      { count: 101 },
    ]) {
      expect(templateJson({ ...base, ...wrong })).toBeNull();
    }
    // 回数のないテンプレートは回数を見ない。
    expect(templateJson({ ...newTemplate("left_to_right"), count: 0 })).not.toBeNull();
  });
});
