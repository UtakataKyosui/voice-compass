import brushing from "../../crates/preset/presets/brushing.json";
import orbit from "../../crates/preset/presets/orbit.json";
import tapping from "../../crates/preset/presets/tapping.json";
import whisper from "../../crates/preset/presets/whisper.json";
import {
  type AppFeatures,
  type IpcError,
  type Preset,
  type PresetList,
  SCHEMA_VERSION,
} from "@/ipc/types";
import type { Platform } from "@/platform/types";

/** 同梱 preset。並びは `crates/preset` と同じ。 */
const PRESETS: Preset[] = [whisper, tapping, brushing, orbit].map((preset) => ({
  id: preset.id,
  name: preset.name,
  builtin: true,
  position: preset.position,
  tone: { ...preset.eq, reverb_wet: preset.reverb.wet, master_gain_db: preset.master_gain_db },
}));

/** Web 版が答えられる command。ほかは `not_implemented` で失敗させ、成功に見せない。 */
const ANSWERS = new Map<string, () => AppFeatures | PresetList>([
  ["app_features", () => ({ schema_version: SCHEMA_VERSION, live: false })],
  ["list_presets", () => ({ schema_version: SCHEMA_VERSION, presets: PRESETS, warnings: [] })],
]);

async function unavailable(name: string): Promise<never> {
  const error: IpcError = {
    code: "not_implemented",
    message: `Web 版では使えません（${name}）`,
    retryable: false,
    details: null,
  };
  throw error;
}

/** ブラウザで動く Web 版。変換はまだない（Issue #204、#206）。 */
const platform: Platform = {
  capabilities: { files: false, presetEditing: false, settings: false },
  invoke: async (command) => ANSWERS.get(command)?.() ?? unavailable(command),
  listen: async () => () => undefined,
  openFile: () => unavailable("openFile"),
  saveFile: () => unavailable("saveFile"),
};

export default platform;
