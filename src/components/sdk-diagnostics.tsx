import { useEffect, useState } from "react";
import { ErrorNotice } from "@/components/error-notice";
import { call, toIpcError } from "@/ipc/client";
import type { Diagnostics, IpcError } from "@/ipc/types";

/** `details` の SDK の番号。なければ `null`。 */
function backendCode(details: unknown): number | null {
  if (typeof details === "object" && details !== null && "backend_code" in details) {
    return typeof details.backend_code === "number" ? details.backend_code : null;
  }
  return null;
}

/** 開くたびに HRTF エンジンを確かめ、使えなければ診断コードを示す。 */
export function SdkDiagnostics() {
  const [result, setResult] = useState<Diagnostics | null>(null);
  const [error, setError] = useState<IpcError | null>(null);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const diagnostics = await call("get_diagnostics");
        if (!cancelled) {
          setResult(diagnostics);
        }
      } catch (failure) {
        if (!cancelled) {
          setError(toIpcError(failure));
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  if (error) {
    return <ErrorNotice error={error} />;
  }
  if (!result) {
    return <p>確認しています</p>;
  }
  const { hrtf } = result;
  if (!hrtf) {
    return <p>診断コードはありません（HRTF エンジンを使えます）</p>;
  }
  const code = backendCode(hrtf.details);
  return (
    <>
      <ErrorNotice error={hrtf} />
      {code !== null && <p>SDK の番号: {code}</p>}
    </>
  );
}
