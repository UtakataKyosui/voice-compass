import type { LucideIcon } from "lucide-react";
import { AudioLines, FileAudio, Library, Settings } from "lucide-react";
import type { ComponentType } from "react";
import platform from "@/platform/desktop";
import { FileScreen } from "@/screens/file";
import { LiveScreen } from "@/screens/live";
import { PresetsScreen } from "@/screens/presets";
import { SettingsScreen } from "@/screens/settings";

interface Screen {
  id: "live" | "file" | "presets" | "settings";
  label: string;
  icon: LucideIcon;
  Component: ComponentType;
  /** Live を含むビルドだけで出す。 */
  requiresLive?: boolean;
  /** Settings のある環境だけで出す。 */
  requiresSettings?: boolean;
}

export type ScreenId = Screen["id"];

const SCREENS: readonly Screen[] = [
  { id: "live", label: "Live", icon: AudioLines, Component: LiveScreen, requiresLive: true },
  { id: "file", label: "File", icon: FileAudio, Component: FileScreen },
  { id: "presets", label: "Presets", icon: Library, Component: PresetsScreen },
  {
    id: "settings",
    label: "Settings",
    icon: Settings,
    Component: SettingsScreen,
    requiresSettings: true,
  },
];

/**
 * このビルドで出す画面。ナビゲーションも本文もここだけを参照する。v1.0 の配布物には Live がない
 * （Issue #114）。Web 版には Settings もない（Issue #201）。
 */
export function availableScreens({ live }: { live: boolean }): readonly Screen[] {
  const { settings } = platform.capabilities;
  return SCREENS.filter(
    (screen) => (live || !screen.requiresLive) && (settings || !screen.requiresSettings),
  );
}

export const START_SCREEN: ScreenId = "file";
