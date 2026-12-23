# CPU・メモリ・headroom の計測（#103）

`e07-release-quality` の resource-soak と design D3。基準実機は Apple Silicon Mac、有線入出力、48kHz。**基準実機の値は未実測**で、下の参考値は開発用の container のものである。

## 道具

| 測るもの | 道具 |
| --- | --- |
| ライブ経路全体の CPU、RSS、queue 深さ、ドロップアウト、最悪 block 時間 | `live-audio` の example `soak`（この文書） |
| HRTF だけの block 時間の分布 | `spatial-dsp` の example `dsp_bench`（`hrtf-dsp-benchmark.md`） |
| HRTF を除く chain の block 時間の分布 | `effects` の example `effects_bench`（`e04-effects-cost.md`） |
| 60 分 soak の合否と RSS の推移 | `live-audio` の example `soak`（`soak.md`） |
| vc-render の最大常駐メモリ | `offline-render-memory.md` |

## 手順（基準実機）

1. 有線のマイクとヘッドホンをつなぎ、マイクを離して OS の音量を下げる。他の重いアプリを閉じる。
2. 作業 tree を commit 済みの状態にする（記録に commit が書かれる）。
3. `cargo run -p live-audio --example list_devices` で id を調べる。
4. `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio --example soak -- <入力id> <出力id> 10 60`
5. 終了時に出る表を「結果」に貼る。機器の型番と接続は手で書き足す。

記録の項目の意味:

- **CPU 使用率**: warm-up の後の process の CPU 時間（全 thread）を経過時間で割った値。`ps` で読む。Linux の `ps` の CPU 時間は 1 秒単位なので、短い実行では粗い。
- **RSS**: `ps` の常駐メモリ。5 秒ごとに読む。
- **queue 深さ**: ring の実際の深さの範囲。容量（4096 frames）とは別。
- **最悪 block 時間 / headroom**: DSP worker が測る、1 block のリサンプリングから出力側の ring への書き込みまでの時間の、開始からの最大値。headroom は `1 - 最悪値 / block の時間`。warm-up の中の値も含む。block の分布は上の 2 つの example で見る。

## 自動の確認

`cargo test -p live-audio --test resource`: `ps` の出力の読み取り、warm-up の後だけの集計、headroom、記録の項目。性能の値は CI の合否に使わない。

## 結果

### 基準実機

| 項目 | 値 |
| --- | --- |
| 実施日 | 未実測 |
| 機器（型番、接続） | 未実測 |
| OS / CPU / RAM | 未実測 |
| commit | 未実測 |
| CPU 使用率 | 未実測 |
| RSS（最初 / 最後 / 最大） | 未実測 |
| 入力 / 出力の queue 深さ | 未実測 |
| 区間の overflow + underflow | 未実測 |
| 最悪 block 時間 / headroom | 未実測 |

### 参考値: 開発用の container（基準実機ではない）

`soak --fake 6 60`（2026-12-23）。fake の機器を 10ms ごとに呼び、本物の worker の thread と Steam Audio 4.8.1 の HRTF、reverb OFF の chain を通した。実際のマイク、ヘッドホン、OS の音声 API は通っていない。ほかの作業が同じ 4 CPU で動いていた（load average は開始時 2.10、終了時 1.20）。

| 項目 | 値 |
| --- | --- |
| OS | Ubuntu 24.04.5 LTS（container、Linux 6.18） |
| CPU | Intel Xeon Processor @ 2.30GHz、論理 4 core |
| RAM | 16087 MiB |
| 機器 | fake（実機なし） |
| commit | `acff87e` に #74 と #103 の未 commit の変更を加えた tree |
| block | 256 frames |
| 集計した区間 | 300 秒 |
| CPU 使用率（1 core = 100%） | 3.3%（fake の機器を動かす周回を含む） |
| RSS（最初 / 最後 / 最大） | 25720 / 25756 / 25756 KiB |
| 入力 / 出力の queue 深さ | 31-735 / 384-1088 frames |
| 区間の overflow + underflow | 0 |
| 最悪 block 時間 / headroom | 3.017 ms / 43.4% |

最悪 block 時間は 1 回だけの最大値で、実行ごとに変わる。同じ条件の別の実行では 4.419ms（block の時間 5.333ms の 8 割超、headroom 17.1%）だった。原因は調べていない（共有の環境で、worker の優先度も上げていない）。p99.9 などの分布はこの道具では取らない。

## 限界

- macOS の `ps` での読み取りと、実機の CPU 使用率は確かめていない。
- GUI（Tauri と WebView）の CPU とメモリは含まない。アプリは、まだライブ経路を起動しない（E-05）。
- 電力と発熱は測らない。
