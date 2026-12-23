## Context

#10 の確定仕様（2026-10-28）と、E-00（#7）の `audio-core`（`AudioProcessor`、`Params`、block 先頭のスナップショット）、`spatial-dsp`（Steam Audio adapter）を前提にする。E-01（#8）の出力 sample peak 制限（±0.891251）と E-02（#9）の 20ms 位置 ramp を共用する。

数値の約束（#10）:

- 内部 48kHz、DSP block 既定 256 frames（5.333ms）。比較用に 128/512
- 両 ring の容量は初期 4096 frames、出力起動前の蓄積目標は 512 frames
- クロック補正は ±1000ppm。急変を制限する
- Faulted の条件は、1 秒内に連続 10 callback の不足/超過、または 100ms 無進捗
- Unmute 後は -12dB から 20ms で ramp
- E2E 遅延の目標は有線機器で p95 30ms。測定は 100 回以上

## Goals / Non-Goals

**Goals**
- マイク → HRTF → ヘッドホンの経路を、callback をブロックせずに連続動作させる
- 入出力の独立クロックを吸収し、queue が一方向に発散しない
- 異常時はミュートして安全停止し、原因を観測できるようにする
- 遅延とドロップアウトを、条件付きの数値で報告する

**Non-Goals**
- 48kHz 以外のレート変換、Bluetooth 機器の合否判定
- OBS 仮想入力、録音、ASMR プリセット（E-04、E-06）
- GUI の完成と UI 通知の画面（E-05 #12。この change は通知に使う状態と原因の API まで）
- lookahead limiter（#11）。この change は #8 の sample peak 制限を使う

## Decisions

### D1. リアルタイム経路は新しい crate `crates/live-audio` に置く
利用者が PR #72 のレビューで承認した（2026-12-16）。

cpal の stream、ring buffer、DSP worker、リサンプラー、状態機械を `live-audio` crate に置く。DSP コアは cpal を知らず、`AudioProcessor` を block 単位で呼ばれるだけにする。#10 は crate 構成を定めていない。
- 却下: `spatial-dsp` に入れる案。DSP コアが cpal とデバイスに依存し、オフライン変換（#8）でも不要な依存が残る
- 却下: `src-tauri` に直接書く案。UI なしの試験（合成クロック差の 60 分試験、測定ツール）ができない

### D2. スレッドは入力 callback、DSP worker、出力 callback の 3 つ
入力 callback は変換と ring への書き込みだけ、出力 callback は ring からの読み出しと peak 制限・ミュート・ramp だけを行う。HRTF とリサンプリングは専用の DSP worker で行う（#10 の構成）。
- 却下: 出力 callback の中で DSP を回す案。callback サイズが変わると処理時間が読めず、入力クロックとの差を吸収する場所がない

### D3. クロック基準は出力、補正は worker 内の rubato
出力 ring の深さを目標 512 frames に保つよう、worker が rubato 非同期リサンプラーの比率を ±1000ppm の範囲で調整する。比率の変化量は 1 秒あたり 100ppm を上限にし、急変させない（±1000ppm の端まで約 10 秒）。音程の揺れを耳に分からない程度に抑えつつ、デバイス間のずれには十分追従できる。
- 却下: block ごとの上限（例: 1 回 10ppm）。block 長で 1 秒あたりの量が変わる
- 却下: 入力クロックを基準にする案。ヘッドホンへの再生の連続性を優先する（#10）

### D4. overflow は新規を捨て、underflow はゼロで埋める
ring が満杯のとき入力 callback は新規サンプルを捨ててカウントする。空のとき出力 callback は不足分をゼロで埋めてカウントする。どちらも RT 中はカウンタの更新だけを行う。1 秒の窓で連続 10 callback の不足/超過、または 100ms 無進捗で Faulted にしてミュートする。無進捗は、出力 callback が呼ばれないことと、worker が block を作らないことの両方を監視し、どちらかが 100ms 続けば成立とする。

### D5. 状態機械と安全停止
Stopped→Starting→Running→Stopping→Stopped。異常時は Faulted。権限拒否、デバイス切断、サンプルレート変更は Faulted か Stopped にし、デバイスが戻っても自動で再生しない。再開は利用者の明示的な開始だけ。Faulted から Stopped へは、利用者が原因を確認したうえでの明示的な reset でだけ戻す。通常の stop では戻さない（故障を見落とさないため）。

### D6. 開始時ミュートと Unmute の ramp
Running に入った直後はミュート。明示的な Unmute のあと、-12dB から 20ms（960 frames）でゲインを上げる。最終段で #8 の sample peak 制限（±0.891251）を掛ける。この制限は `audio-core` に移し、CLI（E-01）と `live-audio` で同じ実装を共有する。
- 却下: `live-audio` に別に実装する案。実装が 2 つになり、挙動が食い違うおそれがある

### D7. 設定はバージョン付きの一括 snapshot
位置・音量などは 1 つの snapshot 構造にまとめ、バージョン番号を付けて bounded SPSC で worker に送る。制御側は最新値に coalesce し、worker は block 境界で最新の snapshot を適用する。複数の atomic を個別に更新する案は、途中の組み合わせが見えるため却下する。
位置の 20ms ramp（E-02 #57）は worker が snapshot 適用時に行う。snapshot は目標値だけを運び、worker が block ごとに補間する。
- 却下: 制御側が中間値の snapshot を細かく送る案。送信の頻度とタイミングに依存する

### D8. 測定は DSP 単体と E2E を分ける
E2E 遅延は loopback で 100 回以上測り、p50/p95/max と、機器・OS・rate・実 queue 深さ・補正比を記録する。DSP 単体の計測（#22）とは別のレポートにする。30ms 未達は値と原因を記録し、ADR で目標を変えるか改善するまで Gate C を保留する。

### D9. SPSC ring には ringbuf を採用する
#10 は bounded SPSC とだけ定めている。候補は次の 2 つで、**ringbuf を採用する**。

| | rtrb | ringbuf |
|---|---|---|
| 狙い | リアルタイム音声向けに絞った SPSC | 汎用の SPSC |
| 機能 | SPSC だけ。chunk 単位の読み書き | SPSC に加え、固定長配列版（`no_std`）、上書き版、async 版（別 crate） |
| RT 安全性 | 作成後に確保しない、待たない | SPSC として使えば同じく確保しない、待たない |

採用理由: この crate の ring は cpal callback と worker の間だけでなく、設定 snapshot（D7）や状態通知など、リアルタイムでない経路にも使う可能性がある。用途の広い ringbuf に揃え、ring の実装を 1 つにする。callback 内では確保やブロッキングを伴う API を使わない。

却下理由（rtrb）: RT 経路には十分だが、非 RT の経路で別の仕組みが要り、ring の実装が 2 種類になる。

### D10. 状態と原因は Tauri イベントで UI へ push する
`live-audio` は状態と原因を非 RT のチャネル（D9 の ringbuf）で出す。`desktop_shell` がそれを受けて Tauri イベントに変え、UI（#12）へ送る。`live-audio` は Tauri を知らない。
- 却下: UI からのポーリング。反映が遅れる
- 却下: `live-audio` へのコールバック登録。RT 側から呼ばない注意が要る

### D11. デバイスは trait で抽象化し、cpal は薄い adapter にする（実装時の判断（要レビュー））
列挙（後続で stream の開始も）を `AudioBackend` trait にし、cpal への変換は `cpal_backend` だけに置く。対応判定（48kHz、sample 型、ch）は backend に依存しない関数にする。CI と実機のない環境では fake backend で列挙と開始前の拒否を試験する。
- 却下: 判定のロジックから cpal の型を直接使う案。cpal のデバイスは試験で作れず、拒否の条件を試験できない

### D12. 開く構成の選び方（実装時の判断（要レビュー））
sample 型は変換の少ない順（f32、i16、u16）に選ぶ。入力のチャネル数は、選んだ ch を含むなら OS の既定のチャネル数、含まないなら候補の最大にする。出力は 2ch の構成がなければ拒否し、他のチャネル数へ展開しない。
- 却下: 入力で ch を含む最小のチャネル数を選ぶ案。OS が 2ch を 1ch に混ぜる構成を選ぶ可能性があり、「平均化しない」に反する
- 却下: 8ch などの出力の先頭 2ch を使う案。#10 の確定仕様は出力 2ch で、対応を広げる根拠がない

### D13. 範囲外の入力は丸める（実装時の判断（要レビュー））
f32 の入力が `[-1, 1]` を超えれば丸め、NaN は 0 にする。`AudioProcessor` は範囲外と非有限の入力をエラーにするので、デバイス境界で範囲に収める。異常を数えて Faulted にすることはしない（#10 に条件がない）。
- 却下: そのまま渡して DSP のエラーにする案。マイクの一瞬の超過で経路全体が止まる

### D14. stream の異常は種類の集合として残す（実装時の判断（要レビュー））
error callback は種類ごとの bit と累計回数を atomic に記録し、制御側が取り出して消す。確保もロックもしない。同じ種類が続いても 1 件にまとめる。
- 却下: queue で 1 件ずつ送る案。queue が満杯のときの扱いが要り、#70、#71 の判定には種類と回数で足りる

### D15. 出力 stream の段階では peak 制限とミュートを持たない（実装時の判断（要レビュー））
出力 stream はデバイスの型への変換と `[-1, 1]` への丸めだけをする。±0.891251 の制限、開始時ミュート、Unmute の ramp（D6）は状態機械（#71）で DSP 出力の最終段に入れる。試験信号は振幅の指定を 0.891251 以下に限る。
- 却下: ここで丸めの上限を 0.891251 にする案。#8 と共有する制限の実装（D6）と別の実装が 2 つになる

### D16. ring は frame 単位で、回数と frames の両方を数える（実装時の判断（要レビュー））
入力側は mono の frame、出力側は stereo の frame を要素にする。overflow と underflow は callback（書き込みまたは読み出し）の回数と frames の両方を数える。回数は連続異常の判定（#71）に、frames は報告に使う。出力を始める判定（512 frames）は callback の外の制御側で行う。
- 却下: sample 単位の ring。2ch の片側だけが入る状態が起こりうる
- 却下: 回数だけを数える案。失った長さが分からない

### D17. 深さの測り方と制御（実装時の判断（要レビュー））
D3 の「出力 ring の深さ」は、worker がまとまって届いた入力の最初の block を足す直前の値で測る。出力側が最も浅い時点なので、入力 callback と block の長さに左右されず、目標 512 frames が出力の余裕になる。制御は、時定数 5 秒で平滑化した深さの差に対する比例・積分（固有角周波数 0.05 rad/s、減衰比 1）で、時間は出力した frames で数える。block 長への組み直しは、出力長を固定した非同期リサンプラーが入力 ring から必要な分だけ読むことで行う。
- 却下: block を足した直後の深さを 512 にする案。block 512 では余裕が 0 になる。採用案より遅延が 1 block 分小さいので、#68 の実測で 30ms に届かない場合は見直す
- 却下: block ごとに深さを測る案。入力 callback が block より大きいと、まとまって作る block の後ろほど深く見え、実際の余裕が目標より小さくなる

入出力の callback の長さが同じだと、位相がゆっくりずれて測定値が鋸歯状に揺れる。±200ppm の仮想時間試験の条件では、平均の補正量はクロック差を打ち消すが、瞬間値は数百 ppm 揺れる（変化は 100ppm/秒以下）。出力 callback が蓄積 512 frames と block の差より大きいと（例: 480 frames）、起動の数秒で underflow が起こりうる。

### D18. リサンプラーは sinc 補間（実装時の判断（要レビュー））
rubato の `Async` を sinc 長 64、oversampling 256、線形補間、BlackmanHarris2 で使う。追加の遅延は 32 frames（約 0.67ms）。
- 却下: 多項式補間。反エイリアスのフィルタがなく、高域の誤差が補間の位相で揺れる
- 却下: sinc 長 128 以上。遅延が増える。音質の差は実測していない

長時間の仮想時間試験が resampler を実行するので、`live-audio` と `rubato` は dev profile でも最適化する（debug-assertions は有効のまま）。

### D19. DSP worker の起動と待ち方（実装時の判断（要レビュー））
processor は SDK のハンドルを持ち `Send` でないので、worker の thread の上で作って prepare する。準備ができてから入力を始め、出力側に 512 frames たまってから出力を始める。入力が足りない worker は `park_timeout`（1ms）で待つ。停止は終了の通知を待ち、戻らない worker は切り離して制御側を止めない。thread の優先度は変えない（OS ごとの API が要る。dropout は #68 の実測で確かめる）。
- 却下: 入力 callback から `unpark` する案。callback が worker の thread を知る必要があり、1ms の待ちは block（5.3ms）より短い
- 却下: 制御側で processor を作って worker へ渡す案。`Send` でない processor を渡せない

### D20. リサンプリング後の値も丸める（実装時の判断（要レビュー））
sinc 補間は full scale の入力で 1 をわずかに超える。`AudioProcessor` は範囲外をエラーにするので、worker で `[-1, 1]` に丸めてから渡す（D13 と同じ扱い）。
- 却下: 超過を DSP の失敗にする案。大きな声の一瞬で経路が止まる

### D21. snapshot の中身と queue（実装時の判断（要レビュー））
snapshot は位置（`Params`）、input gain、EQ、master gain（-60〜0dB）。増幅はしない。（#74 で線形ゲイン `[0, 1]` から変更。e04-asmr-dsp の D17）queue の容量は 4 で、満杯の間は制御側が最新の 1 件だけを持ち、次の制御の周回で送り直す。不正な値は制御側でエラーにして送らない。ゲインも位置と同じ 960 frames の ramp で変える（位置は block の先頭の値、ゲインは sample ごと。block の先頭の値の差は 1 sample 分）。
- 却下: 増幅を許す案。#10 はハウリングと過大音量を避けることを求め、上限の根拠がない
- 却下: triple buffer で最新値だけを渡す案。#10 は bounded SPSC を指定している

### D22. 連続異常と無進捗の測り方（実装時の判断（要レビュー））
不足と超過は ring の操作（callback 1 回）の中で数え、直近 10 回がすべて失敗で、その frames の合計が 48000 以下なら成立とする。入力側の超過と出力側の不足を使う。無進捗は制御側が、出力 callback の回数と worker の block の数が 100ms 変わらないことで判定する。制御側の周回は 20ms 程度を想定し、時刻は呼び出し側が渡す。判定は Running の間だけで、Starting には時間の上限を置かない（ミュートで何も出ないので、利用者が停止できる）。
- 却下: 制御側がカウンタの差で「連続」を推定する案。周回の間の成否の順序が分からない
- 却下: Starting にも 100ms を適用する案。デバイスの最初の callback が 100ms より遅いと開始できない

### D23. 状態機械の扱い（実装時の判断（要レビュー））
開始の失敗（開けない、worker の準備の失敗、出力を始める前の DSP かリサンプラーの失敗）は Faulted ではなく Stopped に戻し、原因を残す。何も再生していないため。実行中の異常は Faulted にし、stream を止めて worker の終了を待たずに切り離す（戻らない worker で制御側が止まらないようにする）。状態の変化は容量 64 の ringbuf で通知し、満杯なら捨てる（現在の状態は `state()` が正）。
- 却下: 開始の失敗も Faulted にする案。対応外の機器を選び直すだけで reset が要る

### D24. ミュートと Unmute の ramp（実装時の判断（要レビュー））
ミュートは次の callback から即座に無音にする。Unmute の ramp は振幅の線形で、worker が掛けた音量の -12dB から 960 frames で 1 倍にする。音量が 1 なら -12dB から 0dB で、音量が小さいときも目標より大きい音から始まらない。
- 却下: 絶対値の -12dB から始める案。音量が -12dB 未満だと目標より大きい音から始まる
- 却下: ミュートにも ramp を付ける案。安全停止を遅らせる

### D25. デバイス異常の扱い（実装時の判断（要レビュー））
backend の error callback の切断、経路の切り替え、構成の変更（サンプルレート）、権限拒否は、起動中でも実行中でも次の制御の周回で Faulted にする。D23 の「開始の失敗は Stopped」は、開く操作や開始の呼び出しが返したエラーに適用する。デバイスの再列挙による監視はしない。backend が通知しない変化は、callback が止まれば無進捗で検知する。
- 却下: error callback で直接ミュートする案。制御の周回（20ms）の遅れは小さく、callback に状態を持たせる必要が増える
- 却下: 定期的な列挙でレートを比べる案。対応レートの一覧は現在のレートを示さない

### D26. RT 安全性の検査の方法（実装時の判断（要レビュー））
Rust の確保は試験の global allocator で、SDK の確保と mutex は Linux（glibc）の試験で `malloc` の一群と `pthread_mutex_lock` を横取りして数える。最悪 block 時間はリサンプリングから出力側の ring への書き込みまでを worker が測る。I/O、ログ、再入はコードの確認で扱う。
- 却下: `assert_no_alloc` などの crate を足す案。依存が増え、SDK の確保は数えられない

### D27. 遅延と長時間試験の測り方（実装時の判断（要レビュー））
出力をケーブルで入力へ戻し、出力の callback の後にクリックを足す。入力に届いた 1 回目と、ライブ経路とケーブルを一周した 2 回目の間隔を E2E 遅延とする。backend を包んで観測と注入をし、経路の RT の処理は変えない。百分位は nearest-rank。長時間試験の warm-up は指定できるようにし、既定は 60 秒（仮想時間の試験と同じ）。ドロップアウトは両 ring の overflow と underflow の回数の合計。
- 却下: 出力の ring に書いた時刻と入力の時刻を比べる案。機器の遅延が入らない
- 却下: 外部の録音機器で測る案。機器と手順が増え、100 回の自動測定ができない

## Risks / Trade-offs

- block 256 frames と蓄積 512 frames だけで約 16ms になる。共通 chain の limiter の先読み 240 frames（5ms、#74）が加わる。デバイスの callback と変換を足すと 30ms に収まらない可能性がある
- Steam Audio の `process` は Linux x64 の 4.8.1 で確保と mutex の取得が 0 回だった（`tests/rt_audit_sdk.rs`、03-09）。macOS arm64 は未確認
- 実機の 60 分試験とハウリング対策は手作業になり、CI では検証できない
- macOS 以外の OS での挙動は、#10 の検証計画にない
- 実機の backend が切断、レート変更、権限拒否をどう報告するかは未確認。macOS の権限拒否がエラーでなく無音になる場合は検知できない（#70 の実機確認で調べる）

## Open Questions

なし（すべて Decisions に反映した）。
