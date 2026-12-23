## Context

#8 の確定仕様（2026-10-28）と、E-00（#7）で入った `audio-core`（`AudioProcessor` の prepare/process/flush/reset、`AudioError`）、`spatial-dsp`（HRTF PoC、Steam Audio は feature）、`docs/AUDIO_PIPELINE.md`（#17）、`docs/adr/0001-hrtf-engine.md`（#20）を前提にする。

## Goals / Non-Goals

**Goals**
- 48kHz mono WAV → 48kHz 2ch float32 バイノーラル WAV の CLI
- 構造化エラーと終了コード、既存出力の保護
- 入力長に比例しないメモリ使用
- DSP コアを IO/GUI から分離したまま再利用できること

**Non-Goals**
- リサンプリング、MP3、多チャンネル、ライブ入力、UI、軌跡（#9）

## Decisions

### D1. crate の分け方
`audio-io`（WAV の読み書きと検証）、`voice-compass-cli`（バイナリ `vc-render`、引数とレポート、レンダリングのループ）、DSP は既存の `spatial-dsp` と `audio-core` を使う。アプリ本体 `voice-compass` とバイナリ名を分ける。
- 却下: `audio-core` に WAV を入れる案。DSP コアが hound に依存し、#8 の受け入れ条件「DSP コアは File IO に依存しない」に反する。

### D1a. buffer の型
`audio-core` の `PlanarBuffer<CH>` と `InterleavedBuffer<CH>` で、チャンネル数を const 引数、並び方を型で区別する（#41）。エラーは `AudioError` を使う。WAV の frame 上限の検査は持たず、長さの整合だけを保証する。
- 却下: チャンネル数を実行時の値にする 1 つの型。mono と stereo の取り違えがコンパイル時に見つからない。

### D2. WAV ライブラリは hound
#8 の確定仕様どおり。RF64 と 24bit は hound の header を読んだ時点で拒否する。RF64 は先頭 4 バイトを先に確かめて判定する（`BW64` も同じ扱い）。
- hound は「データが途中で終わる」ことも `io::Error` で返すため、OS の読み出しエラーを記録する reader を挟んで区別する。
- 既知の制約（要レビュー）: hound 3.5.1 は奇数長の不明チャンクの後の padding を読み飛ばさない。data の前にそうしたチャンクがある WAV は、誤読ではなく header の誤りとして拒否される。

### D3. ブロック長 1024 frames と tail
読み出しは 1024 frames ずつ。最後のブロックは 0 で埋め、`flush` で tail を取り出す。trim は入力長で切る。長さの数え方は #17 の契約に合わせ、レンダリングのループ側でだけ計算する。
- 変換ループは `voice-compass-cli` の lib target の `convert` module に置き、CLI の引数とレポートから分ける（#91 で `crates/offline-render` へ移す）。lib target は試験と整理のためで、他の crate からは使わない。
- 実装時の判断（要レビュー）: `flush` の上限は #17 の 2 秒（96,000 frames）とする。後の DSP chain（#74）で長い tail が要るときは見直す。

### D4. 出力は一時ファイル → rename
同じディレクトリに一時ファイルを作り、`WavWriter::finalize` 成功後に rename する。失敗時は一時ファイルを消す。同一パスは正規化したパスと、unix では device と inode で比べる。
- 一時ファイルは `tempfile` で作る。`--overwrite` がないときの rename は、既存ファイルを置き換えない `persist_noclobber` を使う。
- 親ディレクトリがなければ作る（README の `out/right.wav` の例が成り立つようにする）。
- 出力は hound が書く `WAVE_FORMAT_EXTENSIBLE`（SubFormat は IEEE float）になる。
- 実装時の判断（要レビュー）: 信号などで process が強制終了された場合は、一時ファイル（`.vc-render-*.wav.tmp`）が残ることがある。既存の出力は変わらない。却下: 信号 handler の追加。依存とコードが増え、SIGKILL には効かない。

### D5. エラーの分類
`audio-io` は入力仕様の誤り（2）と IO（3）を区別するエラー型を返し、DSP の `AudioError` は 4 に写す。分類は CLI の 1 か所で終了コードに変換する。

### D6. ピーク制限
ゲイン適用後に ±0.891251 で clamp し、clamp した数を数える。true-peak 処理やリミッタは入れない。実装は `audio-core` の `peak::limit_sample_peak` に置き、CLI と `live-audio` で共有する（#73、e03 の D6）。
- 実装時の判断（要レビュー）: 非有限値は 0 にして制限数に含める。ライブ経路で大きな音を出さないため。オフライン変換は、この関数より前に非有限の出力を DSP エラーにする。
- 却下: NaN を素通しする案（`f32::clamp` の挙動）。出力が ±0.891251 に収まらない。±Inf を上限値にする案は、異常値が最大音量になる。

### D7. HRTF エンジンと代替 processor
HRTF は ADR 0001 の第一候補の Steam Audio（feature `steam-audio`）だけを使う。`engine` は `steam-audio-4.8.1`。
- 実装時の判断（要レビュー）: feature なしのビルドは、`--allow-test-engine` がなければ終了コード 4 で失敗する。指定した場合は左右の音量差と遅れだけの代替（`engine` は `test-pan-not-hrtf`）を使い、stderr に警告する。CI が SDK なしで入出力と長さを検証できるようにするため。
- 却下: 代替を黙って使う案。HRTF の結果と取り違える（#14 の「偽の成功を返さない」）。
- 却下: 代替を持たず常に失敗する案。SDK のない CI で CLI の受け入れ条件を検証できない。
- 影響: #8 のコマンド例で実際の変換をするには、`--features steam-audio` と `STEAM_AUDIO_SDK_DIR` が必要になる。

### D8. CLI の引数とレポート
引数は標準ライブラリで解析し、レポートは `serde_json` で作る。`-h`/`--help` は終了コード 0。同じ引数の重複と未知の引数は終了コード 2。
- 実装時の判断（要レビュー）: 引数解析の crate は足さない。オプションは 10 個で、依存を増やすほどではない。却下: clap（依存が大きい）。`--flag=value` の形式は受け付けない。
- 実装時の判断（要レビュー）: 音声例の WAV はリポジトリに置かない。自作の fixture 生成器から再現する手順と、入力の SHA-256、実測値を `docs/vc-render.md` に記録する。却下: WAV の同梱（容量と #21 の台帳の扱いが増える）。
- コマンド例の入力は、生成器の実際のファイル名の `impulse_f32.wav` にする（#8 の例の `impulse.wav` は存在しない）。

### D9. 回帰テストとメモリの測り方
回帰テストは `crates/voice-compass-cli/tests/regression.rs` に置き、CI の Rust job で走らせる。出力の header は hound を使わずに読む。
- 実装時の判断（要レビュー）: CI は Linux で、10 秒と 5 分の PCM16 を変換し、子 process の `VmHWM` の差が 16MiB 未満であることを確かめる。全体を保持する実装なら 55MiB 以上増えるので退行を見つけられる。16MiB は検出用の閾値で、製品の目標値ではない。60 分は手元の Linux で測り、`docs/benchmarks/offline-render-memory.md` に記録する。
- 却下: CI で 60 分を毎回変換する案（出力が約 1.4GB になる）。却下: 計数する global allocator（unsafe の追加が要り、常駐量は測れない）。

## Risks / Trade-offs

- HRTF エンジンが Steam Audio の場合、CI ではリンクできない。CI のテストは feature なしで動く代替 processor で長さと IO を検証し、実エンジンの検証は手元または macOS ジョブで行う
- 60 分入力のメモリ検証は時間とディスクを使うため、CI では短い比較にする（D9）
- RIFF 上限の検査は実ファイルで再現しにくいため、上限値を注入できる形にしてテストする

## Open Questions

なし（実装時の判断は Decisions に記録した）。
