# Web 版の対応ブラウザの確認（Issue #202）

Web 版の変換、試聴、保存を、本物のブラウザで人が確かめて記録します。
仕様は `openspec/changes/e08-web-render/` の web-release「対応ブラウザの証拠」です。

**状態: 人による確認は未実施。** 自動テストの結果で、人の確認の欄を埋めないでください。

## 対応表

全項目の記録があり、判定が「合格」のブラウザだけを「対応」にします。それまでは「未確認」のままにします。

| ブラウザ | 状態 | 記録 |
| --- | --- | --- |
| Chrome（macOS） | 未確認 | [記録](#ブラウザごとの記録) |
| Safari（macOS） | 未確認 | 同上 |
| Firefox（macOS） | 未確認 | 同上 |
| Safari（iPhone、iPad） | 未確認 | 同上。対応に含めるかは[未決定](#決めること) |
| Chrome（Android） | 未確認 | 同上 |

CI の `web-render` job は、Linux のヘッドレスの Chromium で変換、保存、再生の開始を確かめます。聞こえ方は確かめないので、
この表の Chrome を「対応」にする証拠にはしません。

## 準備

Mac 1 台で配信し、同じ Mac と、同じ LAN のスマートフォンから開きます。

wasm と変換後の WAV には内蔵 HRTF が入っています。配布の条件が未確認なので（Issue #203）、
**自分の機械だけで使い、インターネットに公開したり、ほかの人に渡したりしないでください。**

次のものを用意します。この手順は Linux で確かめたもので、**macOS では未確認です。** 途中で止まったら、
コマンドとエラーを記録してください。

- このリポジトリ（`vp install` を済ませる）、rustup、CMake
- 展開した [Steam Audio SDK 4.8.1](https://github.com/ValveSoftware/steam-audio/releases/tag/v4.8.1)
- [Emscripten 4.0.10](https://emscripten.org/docs/getting_started/downloads.html)（`./emsdk install 4.0.10` と `./emsdk activate 4.0.10` の後に `source ./emsdk_env.sh`）

リポジトリのルートで実行します。`out/` は git の対象外です。

```sh
export STEAM_AUDIO_SDK_DIR=/path/to/steamaudio
rustup target add wasm32-unknown-emscripten
tests/wasm-spike/build-deps.sh out/web/deps
vp run build:web
crates/web-render/build-wasm.sh dist-web/wasm out/web/deps

# 比べる相手になる、ネイティブ版の出力
export DYLD_LIBRARY_PATH="$STEAM_AUDIO_SDK_DIR/lib/osx"
cargo build --locked --release -p voice-compass-cli --features steam-audio
target/release/vc-render render --input tests/fixtures/regression/input.wav --azimuth 90 --output out/web/native.wav

# 長い入力（分）。3 つで約 1.5 GB
for minutes in 20 60 180; do node tests/web-render/wav.mjs long $minutes out/web/$minutes.wav; done
```

配信します。

```sh
vp preview --outDir dist-web          # 同じ Mac だけで開く
vp preview --outDir dist-web --host   # スマートフォンからも開く
```

`--host` を付けると、同じ LAN のどの機械からも開けます。信頼できる LAN だけで使い、終わったら Ctrl+C で止めます。
スマートフォンでは、表示された `Network:` の URL（IP アドレス）を開きます。`.local` の名前では開けません。

## 手順

ブラウザごとに行います。入力は `tests/fixtures/regression/input.wav`（2 秒）です。スマートフォンには、先に
AirDrop などで送っておきます。

1. **説明:** 開いた直後に、音声を送らないこととヘッドホンの説明が見える。変換できない理由が出たら、その文を記録して終える。
2. **変換:** 入力を選び、方位角を `90` にして「変換を開始」を押す。「変換が終わりました」と表示される。
3. **試聴:** ひとりでに再生が始まらない。ヘッドホンで再生し、どちらから聞こえるかを答える（正解は右）。
4. **保存:** 「WAV を保存」を押す。保存したファイルを開いて再生できる。
5. **ネイティブ版との比較:** 保存した WAV を Mac に置いて実行する。

   ```sh
   node tests/web-render/wav.mjs compare out/web/native.wav <保存した WAV>
   ```

   `frames` の 2 つの値が同じで、`finite` が `true` なら合格。`difference` は記録だけする（許容差は決めていない）。
6. **取消:** `out/web/20.wav` の変換を始め、すぐに「取消」を押す。「WAV を保存」が出ない。その後に、2 秒の入力を変換できる。
7. **キーボード（パソコンだけ）:** マウスを使わずに、手順 2 から 4 までをもう一度行う。Safari では、設定の「詳細」で
   Tab キーによる移動を有効にするか、Option+Tab を使う。
8. **閉じるときの確認（パソコンだけ）:** 変換が終わった後、保存しないでページを読み直す。確認が出て、取りやめると結果が残る。
   保存した後に読み直すと、確認は出ない。

iPhone と iPad の Safari は、閉じるときの確認に対応していません。保存する前に閉じると、結果は失われます。

合格は、手順 1 から 6（パソコンでは 7 と 8 も）がすべてできることです。手順 3 で右以外と答えたら、不合格にせず、答えを記録して相談します。

### 長い入力

入力の上限を決めるための計測です。20 分、60 分、180 分の順に行い、失敗したらそのブラウザでは終えます。
スマートフォンでは、20 分から始めて、できたところまでにします。

- **時間:** 「変換を開始」から「変換が終わりました」までを計る。
- **メモリ:** 変換中のページのメモリの最大を読む。Chrome は「タスク マネージャ」、Firefox は `about:processes`、
  Safari は「アクティビティモニタ」でページの URL が付いた項目を見る。スマートフォンでは省く。
- **保存:** 保存して、再生時間が入力と同じ長さになる。
- 途中でページが読み直されたり、エラーが出たりしたら、表示された文を記録する。

これらの長さは計測の点で、対応する長さの約束ではありません。WAV の形式の上限（4 GiB）のため、約 186 分を超える入力は
どのブラウザでも変換できず、始めた直後に失敗します。

## ブラウザごとの記録

| 項目 | Chrome（macOS） | Safari（macOS） | Firefox（macOS） | Safari（iPhone、iPad） | Chrome（Android） |
| --- | --- | --- | --- | --- | --- |
| 実施日、commit | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 機種と OS の版 | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| ブラウザの版 | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 1. 説明 | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 2. 変換 | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 3. 試聴（聞こえた方向、ヘッドホンの種類） | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 4. 保存 | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 5. 比較（`frames`、`finite`、`difference`） | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 6. 取消 | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 7. キーボード | 未確認 | 未確認 | 未確認 | 対象外 | 対象外 |
| 8. 閉じるときの確認 | 未確認 | 未確認 | 未確認 | 対象外 | 対象外 |
| 判定（合格 / 不合格） | 未確認 | 未確認 | 未確認 | 未確認 | 未確認 |
| 気づいたこと | | | | | |

確かめた人は、名前でなく識別子で書きます。

## 長い入力の記録

| 環境 | 入力 | 結果 | 時間 | メモリの最大 | 保存 |
| --- | --- | --- | --- | --- | --- |
| Chrome（macOS） | 20 / 60 / 180 分 | 未確認 | 未確認 | 未確認 | 未確認 |
| Safari（macOS） | 20 / 60 / 180 分 | 未確認 | 未確認 | 未確認 | 未確認 |
| Firefox（macOS） | 20 / 60 / 180 分 | 未確認 | 未確認 | 未確認 | 未確認 |
| Safari（iPhone、iPad） | 20 分から | 未確認 | 未確認 | 省く | 未確認 |
| Chrome（Android） | 20 分から | 未確認 | 未確認 | 省く | 未確認 |

### 参考: Linux の Chromium での自動計測

2026-12-24 に、ヘッドレスの Chromium 159（Linux x86_64 の仮想マシン、メモリ 15 GiB）で画面を自動操作して 1 回ずつ測りました。
上の表の代わりにはしません。

| 入力 | 結果 | 時間 | ページの process の常駐メモリの最大 | 保存した WAV |
| --- | --- | --- | --- | --- |
| 60 分 | 完了 | 9.4 秒 | 232 MiB | 1,382,406,212 bytes |
| 180 分 | 完了 | 26.0 秒 | 281 MiB | 4,147,206,212 bytes |
| 190 分 | 4 GiB の上限で失敗（`io_failed`） | 0.2 秒 | — | なし |

出力の中身はブラウザが別に管理するので、上のメモリには含まれないものがあります。

## 決めること

記録がそろってから決めます。

- 対応と表示するブラウザと版。スマートフォンを含めるか
- 入力の長さの上限と、超えたときの表示。決まるまで画面に上限を出さない
