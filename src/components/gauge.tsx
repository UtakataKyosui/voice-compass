/**
 * 割合の棒。`<meter>` と `<progress>` の見た目はブラウザーごとに違うので、棒は自前で描き、
 * 支援技術には呼び出し側の見えない要素で伝える。
 */
export function Gauge({ percent }: { percent: number }) {
  return (
    <div aria-hidden="true" className="h-2 w-full overflow-hidden rounded-full bg-accent">
      <div className="h-full rounded-full bg-primary" style={{ width: `${percent}%` }} />
    </div>
  );
}
