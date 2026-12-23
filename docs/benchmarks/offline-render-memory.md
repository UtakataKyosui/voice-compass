# vc-render のメモリ使用量（オフライン変換）

長い入力でも最大常駐メモリが入力長に比例して増えないことの実測（e01-offline-wav-render の wav-io、Issue #8、#47）。

## 条件

| 項目 | 値 |
| --- | --- |
| 測定日 | 2026-12-22 |
| OS | Ubuntu 24.04.5 LTS（x86_64、仮想環境） |
| CPU | Intel Xeon Processor @ 2.30GHz、4 vCPU（他の作業と共有） |
| ビルド | rustc 1.97.0、release、feature `steam-audio` |
| HRTF | Steam Audio 4.8.1（`lib/linux-x64`） |
| 引数 | `--azimuth 90 --overwrite`（ほかは既定） |
| 入力 | 48kHz mono、1kHz の矩形波（振幅 0.25） |
| 測り方 | 子 process の `/proc/<pid>/status` の `VmHWM` を 1ms 間隔で読み、最大値を採る |

## 結果

| 入力形式 | 長さ | 入力の大きさ（bytes） | 出力の大きさ（bytes） | 最大常駐（KiB） |
| --- | --- | --- | --- | --- |
| float32 | 10 秒 | 1,920,044 | 3,846,212 | 34,932 |
| float32 | 60 分 | 691,200,044 | 1,382,406,212 | 34,984 |
| PCM16 | 10 秒 | 960,044 | 3,846,212 | 34,948 |
| PCM16 | 60 分 | 345,600,044 | 1,382,406,212 | 34,900 |

60 分と 10 秒の差は、float32 で +52KiB、PCM16 で -48KiB だった。各条件の測定は 1 回である。
60 分の変換時間は float32 が 6.5 秒、PCM16 が 7.0 秒だった（CPU を他の作業と共有した状態の参考値）。

macOS arm64 では**未実測**。
