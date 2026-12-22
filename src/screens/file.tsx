import { UnsupportedNotice } from "@/components/unsupported-notice";

export function FileScreen() {
  return (
    <UnsupportedNotice>
      WAV ファイルの選択、保存先の指定、変換の開始と取消はまだ使えません。
    </UnsupportedNotice>
  );
}
