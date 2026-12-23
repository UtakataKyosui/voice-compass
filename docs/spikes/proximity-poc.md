# 近接感の PoC（左右耳元）

Issue #76、`e04-asmr-dsp` の effect-evaluation。**試聴は未実測**である。

## 比べるもの

- 位置: 方位 -90°（左耳元）と +90°（右耳元）、仰角 0°、距離 0.2m
- 演出: 距離 gain と shelf EQ。EQ の案の既定は平坦（0,0）と Whisper（low +2dB、high -1dB）
- 音量: 全ファイルの左右をまとめた実効値を、一番小さいものに揃える。EQ が平坦でない案は tail の分だけ出力が長いので、短いファイルの末尾を無音で一番長いものに揃えてから測り、同じ長さで書き出す

## 限界

- 1m 未満の物理的な近接 HRTF は再現しない。HRTF は距離で変わらず、耳元の感じは演出である。UI と文書で、再現できると表示しない
- E-02（#9）の距離 gain は `min(1, 1/distance_m)` で、0.2m は 1m と同じ 1 倍になる。さらに音量を揃えるので、**この比較で距離 gain の差は聴こえない**。0.2m の演出として残るのは EQ だけである
- 距離 gain は E-02 が HRTF の processor に実装していて、chain を通しても 1 回だけ掛かる（`distance_gain_is_applied_once_through_the_chain`）。`proximity_poc` の出力にも、この距離 gain（0.2m なので 1 倍）が入る

## 手順

1. Steam Audio の SDK を用意する（`STEAM_AUDIO_SDK_DIR`）
2. 48kHz mono の囁きや物音の WAV を用意する
3. 次を実行する
   `cargo run -p voice-compass-cli --features steam-audio --example proximity_poc -- <入力> <出力先> [low,high ...]`
4. 有線のヘッドホンで、同じ耳の案どうしを順序を伏せて聴き比べる
5. 下の表に記録する

## 記録

| 日付 | 聴いた人 | ヘッドホン | 入力 | 案 | 近さ（どちらが近いか） | 定位 | 気になる点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 未実測 | | | | | | | |
