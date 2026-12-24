import { useState } from "react";
import { Button } from "@/components/ui/button";
import type { RenderedFile } from "@/platform/types";

/** 完了した変換の試聴と保存。再生は利用者が始める。 */
export function RenderResult({ file: { url, name, onSave } }: { file: RenderedFile }) {
  const [playable, setPlayable] = useState(true);
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
      {playable ? (
        // biome-ignore lint/a11y/useMediaCaption: 利用者が選んだ音声を変換した結果で、字幕の元になるデータがない
        <audio
          aria-label="変換の結果"
          className="h-10 min-w-64 flex-1"
          controls
          preload="metadata"
          src={url}
          onError={() => setPlayable(false)}
        />
      ) : (
        <p role="alert">
          このブラウザでは結果を再生できません。保存して、ほかのアプリで聞いてください。
        </p>
      )}
      <Button
        variant="outline"
        nativeButton={false}
        render={<a href={url} download={name} onClick={onSave} />}
      >
        WAV を保存
      </Button>
    </div>
  );
}
