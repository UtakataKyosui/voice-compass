## Context

- 根拠は Issue #13 の「実装仕様・決定事項（2026-10-28）」節
- ライブ経路は e03-realtime-audio（入力 callback → SPSC → DSP worker → SPSC → 出力 callback）
- WAV の書き出しは audio_io（e01-offline-wav-render）。UI と IPC は e05-desktop-ui

## Goals / Non-Goals

**Goals:**
- ライブ処理の結果を 2ch WAV として欠落なく保存する
- 録音の失敗を隠さず、既存ファイルとアプリを安全に保つ
- macOS で OBS へ定位を保ったまま送る手順を実機で再現できる

**Non-Goals:**
- 仮想オーディオカーネルドライバの独自開発、配信サービスへの直接配信
- BlackHole の同梱・再配布・自動導入
- クラッシュからの完全復旧、Multi-Output を必須にすること

## Decisions

### D1. 録音は新 crate `crates/live-record`
録音 queue、writer thread、分割、`.part`/`.partial` の扱いを live_audio から分ける。live_audio は DSP worker で SPSC に push するだけで、IO を持たない（利用者の回答）。WAV の書式は audio_io を使う。

### D2. 収録点と時刻
master/limiter の後、monitor mute の前で収録する。48kHz stereo float32、L/R interleaved。録音開始時点を 0 frame とし、開始前の音は含めない（#13）。

### D3. queue と overrun
DSP worker → bounded SPSC（2 秒 = 96,000 stereo frames）→ writer thread。満杯なら録音を失敗として停止し、欠落を隠して続けない。ライブはディスク障害だけなら続ける（#13）。

### D4. finalize と途中ファイル
書込中は `<name>.part.wav`。停止は受領済み queue を drain → header 確定 → rename。異常時に header を確定できたものは `<name>.partial.wav` として残し、保存済み frames と原因を通知する（#13）。

### D5. 60 分分割
RIFF の容量制約のため 60 分（172,800,000 frames）ごとに分割する。1 本目は指定名のまま、2 本目から `name_002.wav` … とする（利用者の回答「name_001.wav 形式」：分割がなければ指定名だけ）。書込前に header の容量上限を確かめる。48kHz float32 stereo で約 1.38GB/時。

#### D3〜D5 の実装時の判断（要レビュー）
- `push` は block 全体を積むか、何も積まない。入りきらない分だけを捨てる案は、保存した末尾がどこで切れたか分からないので採らない。overrun の後は queue が空いても再開しない。
- producer は writer を起こさず、writer が 5ms ごとに queue を読む。起こす案は RT 側で system call になるので採らない。
- 書込中の WAV は audio_io の `StreamingWavWriter` で、書けた frame だけを数え、確定のときに切り詰めて header を書く。一時ファイルを失敗時に消す `WavWriter` を使う案は、`.partial.wav` を残せないので採らない。
- 開始時に、出力先、`.part.wav`、`.partial.wav`、`<name>_NNN` の 3 種のどれかがあれば拒否する。分割先を分割の時点で調べる案は、録音の 1 時間後に失敗するので採らない。前の録音が残した `.part.wav` や `.partial.wav` を上書きや別名で避ける案は、利用者の録音を失う恐れがあるので採らない。
- 録音中に出力先ができた場合は置き換えず、`.partial.wav` にして `output_exists` を返す。
- 拡張子が `.wav` でない出力先は拒否する。拡張子を足す案は、指定と違う名前のファイルができるので採らない。
- header を確定できないファイルは `.part.wav` のまま残し、保存済み frames に数えない。
- 上書きの指定（D6）は Issue #96 で足した（下の D6 の実装時の判断）。

### D6. 保存形式と上書き
保存形式は float32 固定（利用者の回答）。Export options は出力先と上書きの指定だけ。既存ファイルは既定で拒否し、上書き指定時も finalize 成功まで元ファイルを変えない（#13）。

#### D6 の実装時の判断（要レビュー、#96）
- 上書きできるのは、指定した `<name>.wav` のうち開始の時点にあったものだけにする。`.part.wav`、`.partial.wav`、連番は、指定があっても拒否する。dialog で利用者が確認したのは選んだ 1 ファイルで、前の録音の残りを消すと戻せない。連番もまとめて置き換える案は、短い録音で古い続きが混ざって残るので採らない。
- 「finalize の成功」は録音全体の成功とする。分割で閉じた 1 本目は `.part.wav` のまま持ち、最後まで失敗がなければ `<name>.wav` に rename する。失敗したら `.partial.wav` にし、元のファイルは残す。分割の時点で置き換える案は、後の失敗で元のファイルが失われるので採らない。
- 置き換えは同じディレクトリの rename で行う。先に元のファイルを消すか退避する案は、途中で終了すると元の名前にファイルがない時間ができるので採らない。
- 開始の時点で出力先がなければ、上書きの指定があっても、録音中にできたファイルは置き換えない。
- 上書きの指定は録音先を選び直すたびに外す。前の指定を残す案は、別のファイルを意図せず置き換えるので採らない。

### D7. monitor と録音の分離
monitor mute と record start/stop は別の制御。グローバル Stop/Faulted では全経路を止め、録音を finalize する。出力デバイスは 1 系統に限る（#13）。

### D8. 仮想デバイスと OBS
BlackHole 2ch を採用し、利用者が公式配布から入れる。名前だけで正常動作を断定しない。推奨経路は Voice Compass output → BlackHole 2ch → OBS Audio Input Capture。OBS のモニタは有線ヘッドホンへ出し、モニタ先に BlackHole を指定しない。マイク直音の別ソースと二重モニタは OFF。Audio MIDI/OBS/アプリを 48kHz に揃え、OBS で stereo を保つ（#13）。

#### D8 の実装時の判断（要レビュー、#97）
- 往復の確認は `live_audio` の `loopback` と example `loopback_check` にする。アプリの画面や command に組み込む案は、画面がまだなく、#99 の範囲と重なるので採らない。
- ID は必ず指定する。名前に `BlackHole` を含むデバイスを自動で選ぶ案は、名前で判断することになるので採らない。
- 信号の有無は sample peak -60 dBFS（送る信号は -20 dBFS）で分ける。これは有無の判定で、品質の合格基準ではない。測った peak は毎回表示する。
- 2ch より多い入力の先頭 2ch を使う案は、本体の出力が 2ch を要求するので採らない。
- cpal は macOS で stream を開くときにデバイスのサンプルレートを 48kHz に変えようとする。このため「48kHz で開けた」は、開く前の Audio MIDI 設定が 48kHz だったことを意味しない。手順では開く前の値を別に記録する。

#### D8 の実装時の判断（要レビュー、#98）
- 左右の確認は、左だけ 3 回、右だけ 3 回の 100ms の音を 1 秒おきに鳴らし、録画を WAV にして `obs_check analyze` で判定する。鳴らし続ける正弦波は、遅れて重なる二重音が見えないので採らない。
- 有無は -40 dBFS、長さは 100ms ± 30ms、音量は送った値の ±3 dB で分ける。非可逆の圧縮を通した録画を想定した道具の判定値で、製品の品質の合格基準ではない。30ms より短い遅れの二重音は見逃すことがあるので、試聴を併用する。
- 録画の WAV への変換は ffmpeg を使う。動画の容器を読む機能をアプリに足す案は、確認のためだけの依存が増えるので採らない。

### D9. ループの拒否
既知の仮想ループバックデバイスを入力に選んだとき、同じ ID への出力を拒否する。物理の全二重インターフェースは拒否しない。任意の外部ループを自動検知できるとは保証しない（#13）。

#### D7、D9 の実装時の判断（要レビュー、#99）
- ライブ経路の異常で止まった録音は `.partial.wav` にし、原因を中断（`Interrupted`）にする。利用者の停止は `<name>.wav`。Faulted でも `.wav` にする案は、D4 の「異常時は `.partial.wav`」と、routing-failures の切断の扱いに合わないので採らない。
- 録音は Running の間だけ始められる。Starting で受け付ける案は、始まらずに終わる Live の空のファイルができるので採らない。
- ミュートを解いた直後の monitor には ramp が掛かるが、録音には掛からない。monitor の出力側の ring があふれて捨てた frame も、録音には入る。
- 録音の 0 frame は、開始の指示の後に DSP worker が処理した最初の block。出力側の ring に積み済みでまだ鳴っていない分は含まない。monitor で聞こえた時点に合わせる案は、ring の深さの分だけ過去の音を持つ buffer が要るので採らない。
- 停止の指示の後に処理した block は入れない。
- 録音の開始、停止、失敗は、monitor の mute と Live の状態を変えない。
- ループの判定は、cpal の ID（`coreaudio:BlackHole<ch>ch_UID`、ch は 2、16、64、128、256）が入力と出力で一致することで行う。UID は BlackHole v0.7.1 の `BlackHole.c` と `create_installer.sh` で確かめた。実機の macOS が返す ID は未確認。
- 名前に `BlackHole` を含むかで判定する案は、名前で判断することになるので採らない。ID が同じならすべて拒否する案は、物理の全二重インターフェースを拒否するので採らない。
- 一覧にない仮想デバイス、独自にビルドした BlackHole、Aggregate Device と Multi-Output Device を通す経路、別の ID の組でできるループは検知できない。

### D10. 録音の分岐と組み合わせる場所（実装時の判断（要レビュー、#99））
live_audio と live_record は互いに依存しない。live_audio は PCM の受け口（`OutputTap`）だけを持ち、DSP worker が master/limiter の後の block を渡す。組み合わせは新しい crate `crates/live-capture`（`Recorder`）で行い、desktop_shell はこれを使う。
- 受け口は bounded SPSC で worker へ送り、worker は使い終えたら返す。破棄は制御側で行う。
- 停止と Faulted は、session が制御側で終わりの理由を知らせる。worker の応答を待たないので、worker や writer が止まっていても録音の確定が始まる。
- live_audio が live_record に直接依存する案と、その逆は、既存の依存の決まりに反するので採らない。
- 組み合わせを src-tauri に置く案は、試験に Tauri のビルドが要り、画面なしで確かめられないので採らない。
- producer の破棄で録音の終わりを伝える案は、Faulted と停止を区別できず、止まった worker では終わらないので採らない。

### D11. 録音の command と event（実装時の判断（要レビュー、#96））
- Live の制御 thread が `LiveSession` と `Recorder` を持つ。command は `start_recording {path, overwrite}` と `stop_recording` で、結果は event `recording_state`（`recording`、`finished`）で送る。停止は待たない（`request_stop`）。録音の結果を command の戻り値にする案は、Live の停止と Faulted で終わる録音を届けられないので採らない。
- 録音中と、直前の録音の保存が終わらない間の開始は `recording_busy` で拒否する。新しい録音を並行して始める案は、同時に付けられる受け口が 1 つなので採らない。
- `finished` は録音ごとに 1 回だけ送る。Live を止めて始め直しても、前の録音の結果は writer が終わった周回で送る。
- アプリの終了では event を送らず、writer が確定するまで待つ。時間で打ち切る案は、途中のファイルが残るので採らない。
- 画面は録音先を dialog の `save` で選び、拡張子は `.wav` に限る（`export_trajectory` と同じく、画面の指定と Rust の検証の両方）。
- feature `live` のないビルドは、録音の command を登録せず、録音の crate を組み込まない。

### D12. 録音の失敗の通知（実装時の判断（要レビュー、#100））
- `finished` の結果は `RecordReport` の内容（ファイルの path、frames、状態、保存できた frames の合計、最初の原因）をそのまま運ぶ。画面は原因や frames を推測しない。原因ごとに error code を足す案は、command の失敗ではないので採らない。
- 中断（`interrupted`）には、Faulted になった周回で読んだ `LiveSession::cause` を `live_error` として付ける。結果を送る時点で読む案は、先に Live を始め直すと原因が消えるので採らない。
- 「Live は実行中です」は、結果ではなく `engine_state` が実行中のときだけ表示する。
- 書き込みに失敗した塊の frames は保存に数えず、ファイルからも切り詰める（`audio_io` の `StreamingWavWriter`）。このため満杯の直前に書けたはずの frames が、最大で writer の 1 回分（4,096 frames）残らないことがある。塊を分けて書き直す案は、失敗の後の書き込みを増やすので採らない。
- queue の overrun は、writer が戻って確定した時点で通知する。writer が書き込みから戻らない間は録音中のままになる。時間で打ち切る値は仕様にないので作らない。

## Risks / Trade-offs

- OS 標準だけではアプリ間の仮想デバイスを作れない → 外部の BlackHole を使い、ライセンス（GPL-3.0）と導入が利用者の責任であることを docs に書く
- writer が遅いと queue overrun で録音が止まる → 2 秒の余裕と、失敗の即時通知で隠さない

## Open Questions

なし
