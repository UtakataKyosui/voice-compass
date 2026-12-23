import { useId } from "react";
import { DeviceFields } from "@/components/device-fields";
import { SdkDiagnostics } from "@/components/sdk-diagnostics";
import { UnsupportedNotice } from "@/components/unsupported-notice";
import { useFeatures } from "@/state/features";
import { useSound } from "@/state/sound";

export function SettingsScreen() {
  const devicesHeadingId = useId();
  const diagnosticsHeadingId = useId();
  const { engineState } = useSound();
  const { live } = useFeatures();

  return (
    <div className="flex flex-col gap-8 pb-6">
      <section aria-labelledby={devicesHeadingId} className="flex flex-col gap-4">
        <h2 id={devicesHeadingId} className="text-base font-semibold">
          オーディオデバイス
        </h2>
        {!live && (
          <p className="text-sm text-muted-foreground">
            この版には Live がないため、ここで選んだデバイスは使いません。ファイルの変換はデバイスを
            使いません。
          </p>
        )}
        <DeviceFields
          prefix="既定の"
          disabled={engineState === "starting" || engineState === "running"}
        />
      </section>

      <section aria-labelledby={diagnosticsHeadingId} className="flex flex-col gap-4">
        <h2 id={diagnosticsHeadingId} className="text-base font-semibold">
          診断
        </h2>
        <dl className="flex flex-col gap-4 text-sm">
          <div className="flex flex-col gap-2">
            <dt className="font-medium">SDK の診断コード</dt>
            <dd>
              <SdkDiagnostics />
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
