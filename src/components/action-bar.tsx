import type { ReactNode } from "react";

/** 画面の主な操作と状態。内容をスクロールしても、画面の下端に残す。 */
export function ActionBar({ children }: { children: ReactNode }) {
  return (
    <div className="sticky bottom-0 z-10 -mx-6 mt-auto flex max-h-[50vh] flex-col gap-2 overflow-y-auto border-t bg-card px-6 py-3">
      {children}
    </div>
  );
}
