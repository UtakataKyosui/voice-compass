# Voice Compass

普通のマイクで録った mono WAV を、ヘッドホンで立体的に聞こえるステレオ WAV にします。声や音を置く方向（右、左、後ろ、上下）と距離を指定できます。

- **対象環境**: macOS 14 以降の Apple Silicon。**実機での確認はまだ終わっていません。** Linux と Windows の版は experimental で、HRTF がなく、変換できません。
- **定位には個人差があります。** 特に前後と上下は取り違えることがあります。個人の耳や頭には合わせません。
- **再生は小さい音量から始めてください。** ヘッドホンを使います。スピーカーでは定位しません。
- **配布物はまだ公開していません。** 今はソースからビルドして使います（[開発者向けの手順](docs/DEVELOPMENT.md)）。
- v1.0 にはマイクからの実時間の処理（Live）と録音はありません（v1.1 の予定）。

## 最初の 1 本を変換する

### 入力の WAV を用意する

48,000Hz、1ch（mono）、PCM 16bit か float32 の WAV を使います。ほかの形式は [ffmpeg](https://ffmpeg.org/download.html) で変換できます（同梱していません）。

```sh
ffmpeg -i 録音.m4a -ac 1 -ar 48000 -c:a pcm_s16le voice.wav
```

### アプリ

macOS の画面では未確認です。

1. アプリを起動すると「File」画面が出ます。
2. 「入力を選ぶ」で `voice.wav` を選び、「保存先を選ぶ」で出力の名前を決めます。
3. 「方向」は「固定の位置」のまま、「方位角（度、右が正）」に `90`（右）を入れます。
4. 「変換を開始」を押します。「変換が終わりました」と出たら、「Finder で表示」で出力を開いて、ヘッドホンで聞きます。

### CLI（vc-render）

```sh
./vc-render render --input voice.wav --output right.wav --azimuth 90
```

`--azimuth` は正面が 0、右が +90、左が -90 です。成功すると結果を JSON で表示します。

上の `./vc-render` は配布物の CLI を展開したフォルダーで実行する形です。ソースから動かす場合は [開発者向けの手順](docs/DEVELOPMENT.md#vc-renderオフライン変換) を使います。

## 詳しい使い方

- [利用ガイド](docs/USER_GUIDE.md): インストール、移動する音、preset、限界、アンインストール、FAQ。Live を含むビルドの設定、マイクの権限、録音の復旧、OBS
- [定位の強みと限界](docs/spatial-localization.md)
- [vc-render の引数と終了コード](docs/vc-render.md)

## license

[LICENSE](LICENSE)。第三者の素材は [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) にあります。

## 開発者向け

ビルド、検査、CI、workspace の構成は [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) にあります。
