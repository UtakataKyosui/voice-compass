# Spike: Steam Audio 4.8.1 を WebAssembly で動かせるか

Web 版の前提を確かめる調査の記録（Epic #198）。計測日は 2026-12-24。

## 結論（判定）

**Chromium では動く。** 製品と同じ `vc-render` を Steam Audio つきの wasm にし、Web Worker の中で変換できた。ネイティブ版（Linux x86_64）との差は、試した 5 条件で最大 1.8e-7 だった。

次は確かめていない。Web 版を公開できると判断する材料にはしない。

- Safari と Firefox、macOS とスマートフォンのブラウザでの動作
- 試聴（数値の比較だけを行った）
- リアルタイム処理（ファイルの変換だけを行った）
- 長い入力でのメモリの上限
- 内蔵 HRTF を Web で配ってよいか（下の「公開の前に決めること」）

## 構成

| 項目 | 値 |
|---|---|
| Steam Audio | 4.8.1 の配布物の `lib/wasm/libphonon.a`（SHA-256 `a3811b5da2bc5000449148b994c95285f53ba3a3470d2bb6f5f1e8cafbb0634d`） |
| PFFFT | `e0bf595c98ded55cc457a371c1b29c8cab552628` |
| libmysofa | `dd315a8ec1fee7193d40e4a59b12c5590a4a918c` |
| Emscripten | 4.0.10 |
| Rust | 1.100.1、target `wasm32-unknown-emscripten` |
| ブラウザ | Chromium 159.0.8154.112（ヘッドレス、Linux x86_64、Intel Xeon 2.30GHz の仮想マシン） |

PFFFT と libmysofa の commit は、Steam Audio v4.8.1 の `core/build/dependencies.json` が固定しているもの。

## わかったこと

- SDK の `libphonon.a` だけではリンクできない。PFFFT と libmysofa（zlib に依存）が別に要る。
- `libphonon.a` は `pthread_create` を参照しているが、スレッドなしの構成でリンクと変換ができた。そのため、この使い方では `SharedArrayBuffer` 用の HTTP ヘッダ（COOP と COEP）が要らない。
- Emscripten の仮想ファイルシステムにはハードリンクがない。上書きしない保存と、位置ログの保存は `Too many links (os error 34)` で失敗する。試作では `linkat.c` で写しに代えた。製品にするなら、ファイルを通さずメモリ上で受け渡す入口を作るほうがよい。
- 製品コードの変更は、`crates/steam-audio-sys/build.rs` で wasm の静的ライブラリを選べるようにしたことだけ。

## 結果

入力は `tests/fixtures/regression/input.wav`。「差」は、ネイティブ版の出力と比べた全サンプルの差の絶対値の最大。どの条件も長さが一致し、NaN と無限大はなかった。

| 条件 | ピーク | 差 |
|---|---|---|
| 正面 | 0.2327 | 1.34e-7 |
| 右 90° | 0.4978 | 1.79e-7 |
| 左 90° | 0.4956 | 1.79e-7 |
| 方位 135°、仰角 30° | 0.2428 | 1.19e-7 |
| 移動（`move.json`） | 0.4124 | 1.79e-7 |

60 秒の入力を変換した時間（Web Worker の中、3 回）は 304、309、312 ms だった。モジュールの読み込みは約 29 ms で、同じ機械の中から配信したため、回線の時間を含まない。

wasm の大きさは 6,307,457 B、gzip（`-9`）で 5,354,006 B。ほかに JavaScript が 64,939 B。

## 再現の手順

SDK、Emscripten、Playwright（Chromium）を用意してから実行する。ネイティブ版は `cargo build --release -p voice-compass-cli --features steam-audio` で作り、`libphonon` を見つけられるようにしておく（Linux では `LD_LIBRARY_PATH`）。

```sh
rustup target add wasm32-unknown-emscripten
tests/wasm-spike/build-deps.sh <作業ディレクトリ>
STEAM_AUDIO_SDK_DIR=<SDK> tests/wasm-spike/build.sh <作業ディレクトリ> <出力先>
node_modules/.bin/vp run spike:wasm <出力先> <ネイティブの vc-render>
```

CI では実行しない。wasm と変換後の WAV には内蔵 HRTF が含まれるので、リポジトリにも artifact にも置かない。

## 公開の前に決めること

- Web ページに wasm を置くと、内蔵 HRTF を配布することになる。配布の条件が確認できるまで公開しない。
- PFFFT と libmysofa、zlib の著作権表示を、配布物に付ける必要がある。
