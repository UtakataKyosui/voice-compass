import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { Platform } from "@/platform/types";

/** Tauri のデスクトップ版。Tauri の API を使うのはこのファイルだけにする。 */
const platform: Platform = {
  capabilities: { output: "path", presetEditing: true, settings: true },
  invoke,
  listen: (event, handler) => listen(event, ({ payload }) => handler(payload)),
  openFile: (filters) => open({ filters }),
  saveFile: (filters) => save({ filters }),
  unsupportedReason: () => null,
  renderedFile: () => null,
};

export default platform;
