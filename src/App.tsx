import { cn } from "cn";
import { useId, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { PresetWarnings } from "@/components/preset-warnings";
import { Button } from "@/components/ui/button";
import { availableScreens, type ScreenId, START_SCREEN } from "@/screens";
import { DevicesProvider } from "@/state/devices";
import { FeaturesProvider, useFeatures } from "@/state/features";
import { LiveProvider } from "@/state/live";
import { PresetsProvider } from "@/state/presets";
import { RecordingProvider } from "@/state/recording";
import { RenderProvider } from "@/state/render";
import { SoundProvider } from "@/state/sound";
import "./App.css";

// キーボードだけで使えるように、フォーカス中の要素を背景と十分に区別できる線で示す。
const FOCUS_OUTLINE =
  "focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-solid focus-visible:outline-foreground";

function Shell() {
  const [currentId, setCurrentId] = useState<ScreenId>(START_SCREEN);
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);
  const screens = availableScreens(useFeatures());
  const current = screens.find((screen) => screen.id === currentId);

  function open(id: ScreenId) {
    // 見出しの文言が入れ替わってからフォーカスを移し、移った先の画面名が読み上げられるようにする。
    flushSync(() => setCurrentId(id));
    headingRef.current?.focus();
  }

  return (
    <div className="flex h-screen">
      <nav aria-label="画面の切り替え" className="w-36 shrink-0 border-r bg-sidebar px-2 py-4">
        <ul className="flex flex-col gap-1">
          {screens.map(({ id, label, icon: Icon }) => (
            <li key={id}>
              <Button
                variant="ghost"
                size="lg"
                className={cn(
                  "w-full justify-start text-sidebar-foreground hover:bg-sidebar-accent/60 aria-[current]:bg-sidebar-accent aria-[current]:font-semibold aria-[current]:text-sidebar-accent-foreground",
                  FOCUS_OUTLINE,
                )}
                aria-current={id === currentId ? "page" : undefined}
                onClick={() => open(id)}
              >
                <Icon data-icon="inline-start" />
                {label}
              </Button>
            </li>
          ))}
        </ul>
      </nav>
      <main
        aria-labelledby={headingId}
        className="flex min-w-0 flex-1 scroll-pb-28 flex-col overflow-y-auto px-6 pt-5"
      >
        <h1
          id={headingId}
          ref={headingRef}
          tabIndex={-1}
          className={cn(
            "mb-4 w-fit shrink-0 rounded-sm text-xl font-semibold outline-none",
            FOCUS_OUTLINE,
          )}
        >
          {current?.label}
        </h1>
        <PresetWarnings />
        {current && <current.Component />}
      </main>
    </div>
  );
}

function App() {
  return (
    <FeaturesProvider>
      <SoundProvider>
        <DevicesProvider>
          <LiveProvider>
            <RecordingProvider>
              <PresetsProvider>
                <RenderProvider>
                  <Shell />
                </RenderProvider>
              </PresetsProvider>
            </RecordingProvider>
          </LiveProvider>
        </DevicesProvider>
      </SoundProvider>
    </FeaturesProvider>
  );
}

export default App;
