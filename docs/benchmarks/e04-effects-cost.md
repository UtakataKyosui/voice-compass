# E-04 の effect の費用と限界

Issue #79、`e04-asmr-dsp` の effect-evaluation。基準実機の測定は未実測で、以下はクラウドの VM の値である。

## 測り方

`cargo run --release -p effects --example effects_bench`

- HRTF の代わりに、入力を左右にそのまま写す processor を使う。HRTF を除く chain の処理時間である
- block は 256 frames（5.333ms）。warm-up 1,000 block の後の 50,000 block
- 入力は limiter が働く大きさの 2 つの正弦波。reverb ON は wet 0.15

## 結果（2026-12-22）

環境: Intel Xeon 2.30GHz の VM（4 vCPU）、Linux 6.18、rustc 1.100.1、release。ほかの build が同時に動き、load average は約 4 だった。

| 設定 | latency (frames) | tail (frames) | p50 (µs) | p99.9 (µs) | 最悪 (µs) |
| --- | --- | --- | --- | --- | --- |
| reverb OFF | 240 | 0 | 4.3 | 52.9 | 187.3 |
| reverb ON | 240 | 96000 | 7.6 | 50.1 | 1022.9 |
| reverb OFF + EQ crossfade | 240 | 1044 | 4.5 | 70.8 | 953.7 |
| reverb ON + EQ crossfade | 240 | 97044 | 11.1 | 77.2 | 832.5 |

最悪値は 1 回の測定の最大で、VM の割り込みやほかの負荷を含む。

## #10 の条件との比較

- 目標（design の D9）: HRTF を除く effect の 1 block の最悪値が block 時間の 25%（約 1,333µs）以下。上の 4 設定はいずれも下回った
- reverb の追加費用は p50 で約 3µs
- limiter の lookahead は live の E2E 遅延に 240 frames（5ms）を足す（#74 でライブ経路に配線した。内訳は `e03-live-latency.md`）。#10 の E2E p95 30ms の目標に対する影響は未実測
- HRTF の費用は `hrtf-dsp-benchmark.md` にあり、ここには含まない。reverb ON の HRTF を含む chain 全体は未実測

## effect ごとの費用、トレードオフ、限界

EQ、gain、limiter、guard は常に動くので、費用は分けて測っていない（上の reverb OFF の行がその合計）。

| effect | 追加の遅延 | 追加の tail | トレードオフと限界 |
| --- | --- | --- | --- |
| input / master gain | 0 | 0 | -60〜0dB で増幅はしない。変更は 20ms |
| shelf EQ | 0 | 平坦なら 0、ほかは 1,044 frames（約 22ms） | 200Hz と 4kHz の 2 つだけで ±6dB。近接感は演出で、1m 未満の物理的な近接 HRTF は再現しない |
| reverb | 0 | 2 秒 | 静的な反射 1 種で、部屋や方向に追従しない。入力が完全な無音でなければ打ち切らずに減衰を続ける。音質は未試聴 |
| limiter | 240 frames | 0 | sample peak の制限で、true-peak と聴覚保護は保証しない。大きい音が続くと小さい音も下がる |
| guard | 0 | 0 | 丸め誤差の保険。効くと歪む |

## 未実測

- 基準実機（macOS arm64）の処理時間
- 聴感（reverb の響き、limiter の圧縮感）
