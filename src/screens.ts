import type { LucideIcon } from "lucide-react";
import { AudioLines, FileAudio, Library, Settings } from "lucide-react";
import type { ComponentType } from "react";
import { FileScreen } from "@/screens/file";
import { LiveScreen } from "@/screens/live";
import { PresetsScreen } from "@/screens/presets";
import { SettingsScreen } from "@/screens/settings";

interface Screen {
  id: "live" | "file" | "presets" | "settings";
  label: string;
  icon: LucideIcon;
  Component: ComponentType;
}

export type ScreenId = Screen["id"];

/**
 * 画面の一覧。ナビゲーションも本文もここだけを参照する。
 * 配布物から画面を外すとき（Issue #114 の Live）は、この配列を絞る。
 */
export const SCREENS: readonly Screen[] = [
  { id: "live", label: "Live", icon: AudioLines, Component: LiveScreen },
  { id: "file", label: "File", icon: FileAudio, Component: FileScreen },
  { id: "presets", label: "Presets", icon: Library, Component: PresetsScreen },
  { id: "settings", label: "Settings", icon: Settings, Component: SettingsScreen },
];

export const START_SCREEN: ScreenId = "file";
