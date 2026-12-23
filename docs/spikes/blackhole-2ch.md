# BlackHole 2ch の相互運用（Spike、#97）

結果: **未実測**。この文書の時点では、macOS の実機で一度も確かめていません。下の手順を実施した人が、結果の表を埋めます。

BlackHole は利用者が公式の配布元から別に入れます。Voice Compass は同梱、再配布、自動導入をしません。

## 公式の資料で確かめたこと（2026-12-23 に取得）

実機の結果ではなく、配布元の記述です。

| 事実 | 出典 |
| --- | --- |
| macOS 用の仮想ループバックドライバで、2ch 版がある。macOS 10.10 以降、Intel と Apple Silicon に対応。48kHz を含むレートに対応 | [README](https://github.com/ExistentialAudio/BlackHole#readme) |
| 導入は公式の installer か `brew install blackhole-2ch`。再起動が要る | [README](https://github.com/ExistentialAudio/BlackHole#installation-instructions)、[配布ページ](https://existential.audio/blackhole/) |
| 取得時点の最新版は 0.7.1 | [releases](https://github.com/ExistentialAudio/BlackHole/releases)、[Homebrew cask](https://formulae.brew.sh/cask/blackhole-2ch) |
| GPL-3.0。同じ GPL-3.0 でないアプリへの組み込みは、配布元への相談が要る | [README の FAQ](https://github.com/ExistentialAudio/BlackHole#can-i-integrate-blackhole-into-my-app) |
| 音が通らないときは、受ける側のアプリのマイク権限と、Audio MIDI 設定の BlackHole の入力と出力の音量が最大かを確かめる | [README の FAQ](https://github.com/ExistentialAudio/BlackHole#why-is-nothing-playing-through-blackhole) |

対応する macOS の版の上限と、特定の macOS の版での動作は、**未確認**です。

## 確かめる道具

```sh
cargo run -p live-audio --example list_devices
cargo run -p live-audio --example loopback_check -- <入力の device-id> <出力の device-id>
```

`loopback_check` は、指定した ID の入力と出力を 48kHz、2ch で開き、無音、左だけ、右だけを順に送って、同じデバイスの入力で観測します。デバイスの名前は見ません。次をすべて満たしたときだけ成功します。

- 入力と出力の callback が、3 つの区間のすべてで進んだ
- 無音の区間で、どちらの ch にも -60 dBFS 以上の音がない
- 左へ送った音が左に、右へ送った音が右に届き、反対側には -60 dBFS 以上が出ない
- stream の異常がない

-60 dBFS は信号の有無を分ける値で、音質の合格基準ではありません。音量の減衰は、表示される peak を送った値（-20 dBFS）と比べて確かめます。

この道具が確かめないもの: 音の途切れ、遅延、長時間の動作、OBS での見え方（[docs/OBS.md](../OBS.md)）。

注意:

- 出力には BlackHole 2ch の ID を指定します。スピーカーを指定すると試験信号が鳴ります。
- stream を開くと、音声ライブラリ（cpal）がデバイスのサンプルレートを 48kHz に変えることがあります。開く前の Audio MIDI 設定の値は、実行の前に書き留めます。

## 手順

1. 版を記録する: macOS（`sw_vers`）、Mac の機種と CPU、BlackHole（`brew list --cask --versions blackhole-2ch`、installer で入れた場合は installer の版）。
2. 未導入の状態で `list_devices` を実行し、BlackHole が出ないことを記録する（導入済みの Mac では省き、理由を書く）。
3. 公式の手順で BlackHole 2ch を入れ、再起動する。
4. 「Audio MIDI 設定」で BlackHole 2ch のフォーマット（レート、ch 数）と入力、出力の音量を記録する。
5. `list_devices` で BlackHole 2ch の入力と出力の ID と、対応する設定を記録する。
6. `loopback_check` を入力、出力とも BlackHole 2ch の ID で実行し、表示を全部記録する。macOS がマイクの権限を求めたら、求められた対象（ターミナルなど）と選んだ内容を記録する。
7. 下の「使えない設定の候補」を 1 つずつ試し、表示と終了の成否を記録する。試した後は設定を戻し、6 をもう一度実行して成功に戻ることを確かめる。

## 結果

実施日: 未実測 / 実施者: 未実測

| 項目 | 値 |
| --- | --- |
| Mac の機種と CPU | 未実測 |
| macOS の版 | 未実測 |
| BlackHole の版と導入方法 | 未実測 |
| 入力と出力の device-id | 未実測 |
| 開く前の BlackHole のレート | 未実測 |
| 標準の設定での `loopback_check` の表示 | 未実測 |

### 使えない設定の候補

「予想」はコードと公式の記述から考えたもので、確認した結果ではありません。

| 設定 | 予想 | 結果 |
| --- | --- | --- |
| 未導入 | 一覧に出ないので ID を指定できない | 未実測 |
| 開く前のレートが 44.1kHz | 開くときに 48kHz へ変えられるか、開けない | 未実測 |
| 実行中に Audio MIDI 設定でレートを変える | stream の異常が出る | 未実測 |
| BlackHole の入力か出力の音量を 0、または消音 | 左右とも届かない | 未実測 |
| BlackHole の音量を途中の値 | 届くが peak が下がる | 未実測 |
| マイクの権限を拒否 | 開けないか、左右とも届かない | 未実測 |
| 別のアプリが BlackHole へ再生中 | 無音の区間で音が届く | 未実測 |
| BlackHole 16ch を指定 | 2ch で開けず、理由を表示する | 未実測 |

確かめた「使えない設定」は、[docs/OBS.md](../OBS.md) の注意にも反映します。
