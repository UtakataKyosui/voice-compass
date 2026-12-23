import { usePresets } from "@/state/presets";

/** 読めなかった preset ファイルの警告。起動直後の画面にも出す。 */
export function PresetWarnings() {
  const { warnings } = usePresets();
  if (warnings.length === 0) {
    return null;
  }
  return (
    <ul
      aria-label="preset の警告"
      className="mb-4 flex flex-col gap-1 rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive"
    >
      {warnings.map(({ file, code, message }) => (
        <li key={`${file}:${code}`}>
          {file}: {message}
        </li>
      ))}
    </ul>
  );
}
