# E-03 実機でのデバイス確認（#61、#62、#63）

CI と開発用の container には実際のマイクとヘッドホンがないため、次の確認は実機で行う。結果欄は、実施するまで「未実測」のままにする。

## 準備

- Linux では `libasound2-dev` を入れてからビルドする。
- 再生の前に OS の音量を下げる。ハウリングを避けるため、スピーカーではなく有線ヘッドホンを使う。
- macOS ではマイクの権限を求められたら許可する（拒否した場合の挙動は #70 で確認する）。

## 手順

1. 一覧: `cargo run -p live-audio --example list_devices`
   - マイクとヘッドホンが入力と出力に出て、対応する sample 型、レート、ch 数、既定の印が OS の設定と合うことを確かめる。
   - OS の既定出力を切り替えてもう一度実行し、既定の印が移ることを確かめる。
2. 入力レベル: `cargo run -p live-audio --example input_level -- 10 1`
   - 無音と発声で peak と rms が変わること、frames が 1 秒あたりおよそ 48000 増えることを確かめる。
   - 2ch のマイクでは `-- 10 2` も実行し、ch ごとの違いを確かめる。
3. 無音の再生: `cargo run -p live-audio --example play_test_signal -- silence 5`
4. 試験信号: `cargo run -p live-audio --example play_test_signal -- sine 5`
   - 両耳から 440Hz が途切れずに聞こえ、「異常の累計」が 0 であることを確かめる。

## 結果

| 項目 | 実施日 | 機器 / OS | 結果 |
| --- | --- | --- | --- |
| 一覧の対応形式・レート・ch | 未実測 | 未実測 | 未実測 |
| 既定デバイスの変化の反映 | 未実測 | 未実測 | 未実測 |
| 実マイクの入力レベル | 未実測 | 未実測 | 未実測 |
| ヘッドホンでの無音の再生 | 未実測 | 未実測 | 未実測 |
| ヘッドホンでの試験信号の再生 | 未実測 | 未実測 | 未実測 |

## DSP worker と HRTF（#66）

自動の確認は fake のデバイスと仮想時間で行う（`cargo test -p live-audio`。本物の HRTF は `--features steam-audio` の `tests/hrtf.rs`）。実機のマイクとヘッドホンでの確認は、次の実行例で行う。

1. 有線ヘッドホンをつなぎ、OS の音量を下げる。マイクはヘッドホンから離す。
2. まず `unmute` なしで実行し、状態が Starting、Running と進み、音が出ないことを確かめる:
   `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio --example live_monitor -- 10 90`
3. `unmute` を付けて実行し、声が右から聞こえること、途切れがないこと、開始の段差がないことを確かめる:
   同じコマンドの末尾を `-- 30 90 unmute` にする。
4. 終了時の観測値（overflow、underflow、補正量）を記録する。

| 項目 | 実施日 | 機器 / OS | 結果 |
| --- | --- | --- | --- |
| マイク→HRTF→ヘッドホンの連続動作 | 未実測 | 未実測 | 未実測 |
