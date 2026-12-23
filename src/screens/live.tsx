import { ErrorNotice } from "@/components/error-notice";
import { PositionControl } from "@/components/position-control";
import { UnsupportedNotice } from "@/components/unsupported-notice";
import { useSound } from "@/state/sound";

export function LiveScreen() {
  const { position, setPosition, engineState, liveError } = useSound();

  return (
    <div className="flex flex-col gap-6">
      <UnsupportedNotice>
        Live の開始と停止、入出力デバイスの選択、レベル表示はまだ使えません。位置の操作は Live
        の実行中だけ使えます。
      </UnsupportedNotice>
      <PositionControl
        position={position}
        disabled={engineState !== "running"}
        onChange={setPosition}
      />
      {liveError && <ErrorNotice error={liveError} />}
    </div>
  );
}
