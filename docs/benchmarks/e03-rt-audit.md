# E-03 RT 安全性の監査（#69）

callback と DSP worker の処理ループで、確保、lock、I/O、ログ、再入呼び出しをしないことの監査の記録。

## 使うスレッド

| スレッド | 作る側 | 行うこと | RT の制約 |
| --- | --- | --- | --- |
| 入力 callback | cpal（OS の音声 API） | 選んだ ch の変換、レベルの観測、入力側の ring への書き込み | 対象 |
| 出力 callback | cpal | 出力側の ring の読み出し、ミュート、ramp、peak 制限、形式の変換 | 対象 |
| DSP worker（`vc-dsp-worker`） | `ThreadRunner` | processor の作成と prepare（開始時）、以後はリサンプリング、設定の適用、HRTF、音量、出力側の ring への書き込み | 処理ループが対象 |
| error callback | cpal（スレッドは backend による） | 異常の種類を atomic に記録 | 対象 |
| 制御 | 呼び出し側（`LiveSession::poll`） | stream の開閉、状態機械、監視、設定の送信 | 対象外 |

## 自動の検査

| 検査 | 内容 | 実行 |
| --- | --- | --- |
| `tests/rt_audit.rs` | Rust の global allocator を差し替え、実際の worker の thread の処理ループと、入力、出力、error の callback の確保と解放が 0 回。わざと確保する processor で、監視が worker に効くことも確かめる | `cargo test -p live-audio --test rt_audit`（CI の `rust` job） |
| `tests/rt_audit_sdk.rs` | `malloc` の一群と `pthread_mutex_lock` を横取りし、本物の HRTF を含む処理ループの確保、解放、mutex の取得が 0 回 | `cargo test -p live-audio --features steam-audio --test rt_audit_sdk`（Linux の `sdk-integration` job） |

検出できないもの:

- macOS の SDK 内の確保と lock（横取りは glibc の Linux だけ）
- Rust の `std::sync::Mutex` のように futex を直接使う lock
- backend（cpal、OS）の中の確保と lock。fake backend は実機の backend を通らない
- I/O とログの system call（下のコードの確認だけ）

## コードの確認

- `live-audio` の `src/` で RT の経路にあるのは `input.rs`、`output.rs`、`live_output.rs`、`ring.rs`、`backend.rs`（`StreamErrors::record`）、`worker.rs`（`run_available`）、`stage.rs`、`control.rs`（受け側）、`convert.rs`。
- この経路に `Mutex`、ファイルと標準入出力、ログのマクロはない（`fake.rs` は試験用で対象外）。
- ring は SPSC の `ringbuf` で、待たない。共有する値は atomic だけ。
- callback は `FnMut` で、自分や別の callback を呼ばないので、こちらから再入は起こさない。
- DSP worker は `Instant::now`（単調時計の読み出し）で block の時間を測り、入力がないときは `park_timeout`（1ms）で待つ。待つのは処理する block がないときだけ。

## 最悪 block 処理時間

1 block（256 frames = 5.333ms）の、リサンプリング、HRTF、音量、出力側の ring への書き込みまでの最大値。以下の値は共通 chain を配線する前（#74 より前）の測定で、chain 込みの基準実機の値は未実測。`tests/rt_audit_sdk.rs` を release で 5 回実行し、各回 2000 block を測った。

- 環境: Linux 6.18（x86_64、4 vCPU の開発用 container、Intel Xeon 2.30GHz）、Steam Audio 4.8.1。他の作業で負荷がある状態（load average 4〜6）で、基準実機ではない
- 各回の最大値: 0.102ms、0.302ms、0.052ms、5.588ms、0.089ms
- 1 回は block の長さ（5.333ms）を超えた。原因は調べていない（負荷のある共有環境で、thread の優先度も上げていない）

| 項目 | 実施日 | 機器 / OS | 結果 |
| --- | --- | --- | --- |
| 基準実機の最悪 block 処理時間（`live_monitor` の観測値） | 未実測 | 未実測 | 未実測 |
| 実機の backend を含む確保の確認（Instruments の Allocations） | 未実測 | 未実測 | 未実測 |
