import { PositionControl } from "@/components/position-control";
import { UnsupportedNotice } from "@/components/unsupported-notice";
import { useSound } from "@/state/sound";

export function FileScreen() {
  const { position, setPosition } = useSound();

  return (
    <div className="flex flex-col gap-6">
      <UnsupportedNotice>
        WAV ファイルの選択、保存先の指定、変換の開始と取消はまだ使えません。
      </UnsupportedNotice>
      <PositionControl position={position} onChange={setPosition} />
    </div>
  );
}
