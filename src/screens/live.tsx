import { UnsupportedNotice } from "@/components/unsupported-notice";

export function LiveScreen() {
  return (
    <UnsupportedNotice>
      Live の開始と停止、入出力デバイスの選択、位置の操作、レベル表示はまだ使えません。
    </UnsupportedNotice>
  );
}
