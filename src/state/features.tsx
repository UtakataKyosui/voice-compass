import { createContext, type ReactNode, use, useEffect, useState } from "react";
import { call } from "@/ipc/client";
import type { AppFeatures } from "@/ipc/types";

/** このビルドで有効な機能。Cargo の feature を command `app_features` で読む（Issue #114）。 */
type Features = Pick<AppFeatures, "live">;

/** 分かるまでと、取得できないときは、機能がないものとして扱う。 */
const NONE: Features = { live: false };

const FeaturesContext = createContext<Features>(NONE);

export function FeaturesProvider({ children }: { children: ReactNode }) {
  const [features, setFeatures] = useState<Features>(NONE);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const result = await call("app_features");
        if (!cancelled) {
          setFeatures({ live: result?.live === true });
        }
      } catch {
        // Tauri の外（ブラウザー）では呼べない。機能を出さないままにする。
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  return <FeaturesContext value={features}>{children}</FeaturesContext>;
}

export function useFeatures(): Features {
  return use(FeaturesContext);
}
