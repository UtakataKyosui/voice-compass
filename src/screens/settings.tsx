import { useId } from "react";
import { UnsupportedNotice } from "@/components/unsupported-notice";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";

/** デバイスの一覧を取得できるまで、選べない状態で項目だけを示す。 */
function DeviceSelect({ label, describedBy }: { label: string; describedBy: string }) {
  const id = useId();
  return (
    <div className="flex flex-col gap-2">
      <Label htmlFor={id}>{label}</Label>
      <NativeSelect id={id} aria-describedby={describedBy} disabled>
        <NativeSelectOption>未対応</NativeSelectOption>
      </NativeSelect>
    </div>
  );
}

export function SettingsScreen() {
  const devicesHeadingId = useId();
  const devicesNoteId = useId();
  const diagnosticsHeadingId = useId();

  return (
    <div className="flex flex-col gap-8">
      <section aria-labelledby={devicesHeadingId} className="flex flex-col gap-4">
        <h2 id={devicesHeadingId} className="text-base font-medium">
          オーディオデバイス
        </h2>
        <div id={devicesNoteId}>
          <UnsupportedNotice>
            デバイスの一覧をまだ取得できないため、既定のデバイスは選べません。
          </UnsupportedNotice>
        </div>
        <DeviceSelect label="既定の入力デバイス" describedBy={devicesNoteId} />
        <DeviceSelect label="既定の出力デバイス" describedBy={devicesNoteId} />
      </section>

      <section aria-labelledby={diagnosticsHeadingId} className="flex flex-col gap-4">
        <h2 id={diagnosticsHeadingId} className="text-base font-medium">
          診断
        </h2>
        <dl className="flex flex-col gap-4 text-sm">
          <div className="flex flex-col gap-2">
            <dt className="font-medium">SDK の診断コード</dt>
            <dd>
              <UnsupportedNotice>診断コードはまだ取得できません。</UnsupportedNotice>
            </dd>
          </div>
          <div className="flex flex-col gap-2">
            <dt className="font-medium">ログの場所</dt>
            <dd>
              <UnsupportedNotice>アプリはまだログをファイルに書いていません。</UnsupportedNotice>
            </dd>
          </div>
        </dl>
      </section>
    </div>
  );
}
