# macOS arm64 の配布物

`.github/workflows/package.yml`（Package）を手動で実行して作ります（Issue #105）。対応する配布先は macOS 14 以降の Apple Silicon です。
**この文書の macOS 上の手順は未実測です**（workflow の実行も、実機へのインストールもしていません）。

## 1. 出力

artifact `voice-compass-macos-arm64-unsigned` に次が入ります。

| ファイル | 内容 |
| --- | --- |
| `voice-compass-<version>-macos-arm64-unsigned.dmg` | `.app` と `/Applications` への symlink |
| `voice-compass-<version>-macos-arm64-unsigned.app.zip` | `.app` の zip（`ditto` で作る） |
| `vc-render-<version>-macos-arm64-unsigned.tar.gz` | CLI の `vc-render`（HRTF 有効）、`libphonon.dylib`、`README.txt`、3 つの notice |
| `SHA256SUMS` | 上の 3 つの SHA-256 |
| `UNSIGNED.txt` | 未署名の開発用であることの説明 |

組み立ては `.github/scripts/package-macos.sh` が行います。arm64 以外の binary が混ざっていると失敗します。
Linux と Windows の artifact（名前に `experimental`）は、ビルドが通ることの確認用です。対応を意味しません。

## 2. libphonon.dylib（Steam Audio）

| binary | libphonon との関係 | dylib の置き場所と rpath |
| --- | --- | --- |
| `vc-render`（CLI archive） | link する（`--features steam-audio`） | 同じディレクトリ。`@executable_path` |
| `voice-compass`（アプリ本体） | **link しない**（アプリにはまだ HRTF の機能がない） | `Contents/Frameworks`。`@executable_path/../Frameworks` を用意しただけ |

- dylib は SDK の zip（版と SHA-256 を固定）の `lib/osx/libphonon.dylib` で、x86_64 と arm64 の universal binary です。削らずに入れます。
- workflow は SDK を消し、環境変数を空にして、展開した archive の `vc-render` で変換します。別の Mac での確認の代わりにはなりません。
- 利用条件には未確認の項目があります（`docs/licenses/ledger.json`）。`check --require-confirmed` は失敗します。

## 3. 未署名の配布物

Developer ID 署名と notarization をしていないので、ダウンロードしたものは Gatekeeper が止めます。開発者が自分で試すためのもので、一般の利用者には配りません。
端末全体のセキュリティ機能は無効にしないでください。試す場合は、止められた後に「システム設定」の「プライバシーとセキュリティ」で、そのアプリだけを許可します（macOS 14 以降の実機では未確認）。

## 4. 未実測

- Package workflow の実行と、artifact の中身
- 実機でのインストール、起動、アンインストール（macOS 14 と、リリース時の現行 macOS）
- 未署名（ad-hoc 署名）の `.app` と `vc-render` が、Apple Silicon で起動できるか
- macOS の `otool -L` と rpath、別の Mac へコピーした `.app` と CLI archive での読み込みと変換
- `.app` からの変換（アプリに変換の機能がないので、現状は確かめられません）
