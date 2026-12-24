/** Web 版の、変換を始める前の説明。使えない環境では、その理由も示す。 */
export function WebNotice({ unsupported }: { unsupported: string | null }) {
  return (
    <div className="flex flex-col gap-2 text-sm">
      <p>音声はサーバーに送らず、このブラウザの中だけで変換します。</p>
      <p>結果はヘッドホンで聞いてください。スピーカーでは方向が正しく聞こえません。</p>
      {/* 同じタブで開くと、変換中の結果を失う。 */}
      <a
        href="licenses.html"
        target="_blank"
        rel="noreferrer"
        className="w-fit rounded-sm text-muted-foreground underline underline-offset-4 hover:text-foreground"
      >
        使っているライブラリと音響データの著作権表示（新しいタブ）
      </a>
      {unsupported !== null && (
        <p role="alert" className="rounded-lg bg-destructive/10 px-3 py-2 text-destructive">
          {unsupported}
        </p>
      )}
    </div>
  );
}
