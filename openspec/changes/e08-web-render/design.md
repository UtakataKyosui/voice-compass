## Context

- 根拠は Issue #198 の「方針」と `docs/spikes/steam-audio-wasm.md`
- `crates/offline-render` の `convert` は `FrameSource` と `FrameSink` を受け取り、ファイルを知らない。ファイルのパスに縛られているのは `render_file` と、`audio-io` の `WavReader` と `WavWriter`
- `audio-io` の `StreamingWavWriter` は `Write + Seek` に書ける。読み取りの側に同じものはない
- 画面で Tauri の API を直接使うのは `src/ipc/client.ts` のほかに、ファイルの選択と保存の `src/screens/file.tsx`、`src/components/record-panel.tsx`、`src/components/template-control.tsx`
- e05-desktop-ui は Web への移植を範囲外にしている。この change はデスクトップ版の仕様を変えず、別の capability として足す

## Goals / Non-Goals

**Goals:**
- デスクトップ版と同じコードで、ブラウザの中だけで変換する
- 音声を外に送らないことを検査で守る
- 長い入力でも wasm のメモリが入力の長さに比例して増えない

**Non-Goals:**
- リアルタイム処理、録音、OBS への送出、サーバー側での変換
- preset のブラウザへの保存
- 公開の作業そのもの（条件を決めるところまで）

## Decisions

### D1. wasm の入口は新しい crate `crates/web-render` に置く
`offline-render` の変換を呼び、JavaScript とのやり取りだけを受け持つ。Tauri、CLI、ライブ経路、録音に依存しない。
- 却下: 試作のように `vc-render` をそのまま使う。仮想ファイルシステムに入出力の全体が載り、ハードリンクがないために上書きしない保存も失敗する
- 却下: `offline-render` に直接書く。CLI とデスクトップ版が使う crate に、JavaScript との境界と `unsafe` が入る

### D2. target は `wasm32-unknown-emscripten`
SDK の `libphonon.a` は Emscripten でビルドされていて、C++ の標準ライブラリを必要とする。Emscripten の版は固定し、変えるときは比較をやり直す。

### D3. スレッドを使わない
試作はスレッドなしで動いた。`SharedArrayBuffer` のための HTTP ヘッダ（COOP と COEP）が要らず、置ける場所の制約が減る。

### D4. 変換は Web Worker、取消は Worker の終了
変換のループは同期的に走るので、Worker は変換中にメッセージを受け取れない。取消では Worker を終了して作り直す。途中の出力は Worker と一緒に捨てられ、完了の通知が届いた出力だけを画面に渡す。試作での wasm の読み込みは約 29 ms だった（同じ機械の中からの配信で、回線の時間を含まない）。
- 却下: 共有メモリの旗で取り消す。`SharedArrayBuffer` が要り、D3 に反する

### D5. 入出力は区切って受け渡す
入力は Worker の中で `File` を区切って同期的に読む（`FileReaderSync`）。出力は区切って JavaScript に渡し、`Blob` にまとめる。WAV の header は長さが決まった後に先頭へ置く。`audio-io` に `Read + Seek` から読む口を足し、`offline-render` にパスを使わない変換を足す。
- 却下: 全体を wasm のメモリに載せる。60 分の float32 stereo は約 1.4 GB になり、入力と合わせると 32bit のメモリ空間に余裕がない

### D6. 画面は同じものを使い、環境に依存する部分をビルド時に差し替える
変換の開始と取消、ファイルの選択、保存を 1 つの型にまとめ、Tauri の実装と Web の実装を用意する。Web 用のビルドは Tauri の実装を含まない。動かない機能は無効の表示ではなく、出さない。

### D7. HRTF がなければ失敗
E-01 の D7 と e05-desktop-ui と同じく、代替の処理に切り替えない。

### D8. 一致の判定
長さと有限値は CI で合否にする。差分の大きさは記録する。合否にする許容差は、e07-release-quality と同じく、根拠となる計測（macOS のネイティブ版との比較を含む）がそろうまで決めない。

### D9. 外部への通信の禁止
ページの Content Security Policy で通信先を配信元だけにし、変換の間に通信が起きないことをブラウザのテストで確かめる。アクセス解析や外部のフォントを入れない。

### D10. 公開は利用条件の確認の後
Web ページに wasm を置くと内蔵 HRTF を配布することになる。#106 の確認の結果を使い、記録ができるまで公開の workflow を作らない。

確認の結果、内蔵 HRTF のまま、著作権表示を付けて公開すると決めた（2026-12-24、`docs/licenses/web-distribution.md`）。著作権表示は Web 用のビルドで静的なページにし、変換中の結果を失わないように別のタブで開く。公開の workflow は公開先を決めてから作る。

### D11. 公開先は Cloudflare Workers の静的ファイル
Worker には HTML の CSP が効かないので、CSP を HTTP ヘッダで返せる公開先が要る。Cloudflare Workers は `_headers` で返せる。GitHub Pages は設定できないという報告があるので選ばない。

`_headers` は HTML と同じ値から Web 用のビルドで作り、2 つの内容がずれないようにする。公開を決めるまで、配置しても外から開けない設定にしておく。

## Risks / Trade-offs

- [Safari と Firefox で動かない、または遅い] → 08-05 で確かめる。記録がないものは「未確認」と表示する
- [出力の `Blob` を持ちきれない長さがある] → 08-05 で上限を測り、上限を決める。それまで上限を表示しない
- [結果の float32 WAV を再生できないブラウザがある] → 再生できないことを表示し、保存は残す
- [変換中にページを閉じると結果が失われる] → 変換中と保存前だけ、ブラウザの確認を出す。iPhone と iPad の Safari は確認に対応していないので、結果は失われる。保存を始めた後は、書き終わったかをページから知れないので出さない
- [最初の読み込みが約 5.4 MB（gzip）] → 画面を先に表示し、wasm は後から読み込む

## Open Questions

- 対応と表示するブラウザの範囲。スマートフォンを含めるか
- 入力の長さの上限。08-05 で測ってから決める
- 公開する URL
