# OBS で Voice Compass の音を受ける（BlackHole 2ch、#98）

実機の確認の結果: **未実測**。下の手順は、OBS と BlackHole の公式の資料とソースコードから組み立てたもので、macOS の実機では一度も通していません。設定画面のスクリーンショットも**未取得**です。

## いま使える範囲

v1.0 の配布物に Live と録音はありません（v1.1 の予定、[macOS の配布物](release/macos-package.md) の 4.5）。下の手順で Voice Compass の音を OBS へ送るには、**Live を含むビルド**（feature `live` と `steam-audio`）が要ります。

Live を含むビルドでは、「Live」画面で出力デバイスの選択、開始、ミュート、録音ができます。

1. 「入力デバイス」にマイク、「出力デバイス」に BlackHole 2ch を選び、「開始」を押します。
2. **開始した直後はミュートしています。** 「ミュートを解除」を押さないと、OBS に音が届きません。
3. 終えるときは「停止」を押します。

経路と OBS の設定は、アプリがなくても[左右の確認](#左右の確認)で確かめられます。この画面の操作と OBS の組み合わせは、実機で未確認です。

## 経路

```text
Voice Compass の出力 → BlackHole 2ch → OBS の「音声入力キャプチャ」→ 録画
                                            └→ OBS のモニタ → 有線ヘッドホン
```

- ヘッドホンで聞くのは OBS のモニタだけにします。Multi-Output Device は、この手順では使いません。
- マイクは Voice Compass の入力にだけ使い、OBS には足しません。

## 必要なもの

| もの | 入手先 | 参照した版（2026-12-23 に配布元で確認） |
| --- | --- | --- |
| OBS Studio（macOS 13.0 以降） | [obsproject.com/download](https://obsproject.com/download) | 33.0.3 |
| BlackHole 2ch | [existential.audio/blackhole](https://existential.audio/blackhole/) か `brew install blackhole-2ch` | 0.7.1（[releases](https://github.com/ExistentialAudio/BlackHole/releases)） |
| 有線ヘッドホン | — | — |
| ffmpeg（左右の確認で録画を WAV にする） | [ffmpeg.org](https://ffmpeg.org/download.html) | — |

「参照した版」は、手順を書くときに読んだ版です。動作を確かめた版は[検証した版](#検証した版)にあります。OBS の対応 macOS は、配布ページの 13.0 以降に合わせています（知識ベースの system requirements には 11 以降とあり、食い違っています）。

### BlackHole が入っていないとき

Voice Compass は BlackHole を同梱も自動導入もしません。`list_devices`（下）や OBS のデバイスの一覧に「BlackHole 2ch」が出ないときは、次を行います。

1. 上の配布元から BlackHole 2ch を入れ、Mac を再起動します。
2. 「Audio MIDI 設定」に BlackHole 2ch が出ることを確かめます。
3. OBS を起動し直して、デバイスを選びます。

BlackHole は GPL-3.0 のソフトウェアです（[README](https://github.com/ExistentialAudio/BlackHole#readme)）。

## 設定

画面の名称は OBS 33.0.3 の日本語の翻訳と画面定義に合わせています（[ソース](https://github.com/obsproject/obs-studio/tree/33.0.3)）。実際の画面では未確認です。

### macOS

1. 「Audio MIDI 設定」で、BlackHole 2ch のフォーマットを 48,000 Hz、2ch にします。使うマイクとヘッドホンも 48,000 Hz にします。
2. 同じ画面で、BlackHole 2ch の入力と出力の音量を最大にし、消音を外します（[BlackHole の FAQ](https://github.com/ExistentialAudio/BlackHole#why-is-nothing-playing-through-blackhole)）。
3. OBS のマイク権限を許可します。BlackHole の音を受けるのもマイクの権限の対象です（同 FAQ）。

### OBS

1. 「設定」→「音声」:
   - 「サンプルレート」を 48 kHz、「チャンネル」をステレオにします。
   - 「グローバル音声デバイス」の「デスクトップ音声」と「マイク音声」（番号の付くものを含む）を、すべて「無効」にします。
   - 「詳細設定」の「モニタリングデバイス」に、**有線ヘッドホン**を選びます。「既定」は、macOS の既定の出力が BlackHole のときにループになるので使いません。
2. 「ソース」に「音声入力キャプチャ」を追加し、「デバイス」で BlackHole 2ch を選びます。「ダウンミキシングを有効にする」は、最初の状態（有効）のままにします。33.0.3 のソースでは、無効にするとチャンネルの割り当てを自分で選ぶ必要があり、選んでいないチャンネルは音が出ません。
3. 「編集」→「オーディオの詳細プロパティ」で、そのソースを次のようにします。
   - 「モノラル」のチェックを外します。
   - 「バランス」を中央、「音量」を 0 dB にします。
   - 「音声モニタリング」を「モニタリング有効」にします。「モニターのみ (出力はミュート)」にすると、録画に音が入りません。
4. 「設定」→「出力」の「録画フォーマット」は MKV にします（[OBS の録画ガイド](https://obsproject.com/kb/standard-recording-output-guide)は、途中で止まってもファイル全体が壊れないので MKV を勧めています）。

## 二重音とループを避ける

| してはいけないこと | 起きること |
| --- | --- |
| OBS の「モニタリングデバイス」に BlackHole 2ch を選ぶ | OBS が受けた音を同じデバイスへ戻し、ループになります |
| マイクを OBS のソースにも足す | 加工前の直音と加工後の音が重なります |
| 「デスクトップ音声」や macOS の画面、音声のキャプチャを足したままにする | 同じ音が 2 つの経路で入ることがあります |
| BlackHole の「音声入力キャプチャ」を 2 つ足す | 同じ音が 2 回入ります |
| Voice Compass の入力と出力の両方に BlackHole 2ch を選ぶ | ループになります。ライブ経路は同じ ID の選択を `output_loop` で拒否します（下を参照） |
| ヘッドホンでなくスピーカーで聞く | 音をマイクが拾い、ハウリングします |

ライブ経路が拒否するのは、入力と出力が同じ BlackHole（公式のビルドの UID `BlackHole<ch>ch_UID`）のときだけです。デバイスを指定せず、macOS の既定の入力と出力がそうなる場合も含みます。入力だけ、出力だけが BlackHole の場合、Aggregate Device や Multi-Output Device を通す経路、ほかの仮想デバイス、独自にビルドした BlackHole、OBS のモニタや配線でできるループは拒否できません。この判定は macOS の実機では未確認です。アプリや OBS が、すべてのループを自動で見つけることはできません。音が大きくなり続けたら、すぐにヘッドホンを外して経路を止めます。試すときは音量を下げて始めます。

## 左右の確認

左だけの短い音を 3 回、右だけを 3 回鳴らす信号を OBS で録画し、録画を判定します。この確認は BlackHole から後の経路を確かめるもので、Voice Compass の加工は通りません。

1. 出力の ID を調べます: `cargo run -p live-audio --example list_devices`
2. 経路だけを先に確かめます（[#97 の Spike](spikes/blackhole-2ch.md)）: `cargo run -p live-audio --example loopback_check -- <BlackHole の入力の ID> <BlackHole の出力の ID>`。ほかのアプリが BlackHole へ音を書いていない状態で実行するため、OBS を起動する前に行います。
3. OBS で「録画開始」を押します。
4. 信号を鳴らします: `cargo run -p live-audio --example obs_check -- play <BlackHole の出力の ID>`
5. 再生が終わったら録画を停止します。
6. 録画の 1 本目の音声トラックを、ch 数を変えずに WAV にします: `ffmpeg -i <録画>.mkv -map 0:a:0 -vn -c:a pcm_f32le check.wav`
7. 判定します: `cargo run -p live-audio --example obs_check -- analyze check.wav`
8. 有線ヘッドホンで `check.wav` を聞き、左 3 回、右 3 回で、響きや重なりがないことを確かめます。

`analyze` が調べること:

| 症状 | 判定 |
| --- | --- |
| ch の逆転 | 左の音が右にだけ、右の音が左にだけある |
| mono 化、混合 | 1 つの音が左右の両方にある。1ch の WAV は読み込みで断る |
| 遅れた二重音 | 音が 6 個より多いか、長さが 100ms ± 30ms を超える |
| ずれのない二重音、音量の設定の違い | peak が -20 dBFS から ±3 dB を超える |

有無は -40 dBFS で分けます。次のものは見逃すことがあります: 30ms より短い遅れで重なり音量もほぼ変わらない二重音、-40 dBFS より小さい漏れや反響。このため 8 の試聴を省きません。

道具そのものは、送る信号を `write` で WAV にしたものと、それを ffmpeg 6.1.1 の AAC（96k、160k、320k）の MKV にして戻したものが合格することを、Linux で確かめました。OBS の録画では未実測です。

OBS の設定で問題が出ることも一度確かめます。「モノラル」にチェックを入れて 3〜7 を行い、両側に音があると報告されたら、チェックを外して戻します。

## 加工した音を実行例で送る（開発用）

アプリの代わりに、HRTF の SDK が要る実行例で送ることもできます。macOS の既定の入力と出力を使います。

1. macOS の「サウンド」で、入力をマイク、出力を BlackHole 2ch にします。入力は BlackHole にしません。通知音など、Mac のほかの音も BlackHole へ流れるので、止めておきます。
2. `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio --example live_monitor -- 60 -90 unmute`（左）。右は `-90` を `90` にします。
3. OBS で録画し、聞いて定位を確かめます。HRTF の音は左右の両方に出るので、`analyze` の対象にはしません。
4. 終わったら、macOS の出力をもとに戻します。

## 撮る画面（すべて未取得）

| 画面 | 写すもの | 状態 |
| --- | --- | --- |
| Audio MIDI 設定 | BlackHole 2ch の 48,000 Hz、2ch、音量 | 未取得 |
| OBS 設定 → 音声（上） | サンプルレート、チャンネル、グローバル音声デバイス | 未取得 |
| OBS 設定 → 音声 → 詳細設定 | モニタリングデバイス | 未取得 |
| 音声入力キャプチャのプロパティ | デバイス、ダウンミキシング | 未取得 |
| オーディオの詳細プロパティ | モノラル、バランス、音量、音声モニタリング | 未取得 |
| OBS 設定 → 出力 | 録画フォーマット | 未取得 |

## 検証した版

| 項目 | 値 |
| --- | --- |
| 実施日 / 実施者 | 未実測 |
| Mac の機種と CPU | 未実測 |
| macOS | 未実測 |
| OBS Studio | 未実測 |
| BlackHole | 未実測 |
| ヘッドホン | 未実測 |

## 左右の確認の記録

| 確認 | 結果 |
| --- | --- |
| `loopback_check` | 未実測 |
| `analyze` の表示（全部） | 未実測 |
| ch の逆転がない | 未実測 |
| mono 化がない | 未実測 |
| 二重音がない（`analyze` と試聴） | 未実測 |
| 「モノラル」にしたときに検出される | 未実測 |
| 加工した音の左（-90）と右（90）の聞こえ方 | 未実測 |
