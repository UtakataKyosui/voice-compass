# macOS arm64 の配布物

`.github/workflows/package.yml`（Package）を手動で実行して作ります（Issue #105）。対応する配布先は macOS 14 以降の Apple Silicon です。
**この文書の macOS 上の手順は未実測です**（workflow の実行も、実機へのインストールもしていません）。

## 1. 出力

artifact `voice-compass-macos-arm64-unsigned` に次が入ります。

| ファイル | 内容 |
| --- | --- |
| `voice-compass-<version>-macos-arm64-unsigned.dmg` | `.app` と `/Applications` への symlink |
| `voice-compass-<version>-macos-arm64-unsigned.app.zip` | `.app` の zip（`ditto` で作る） |
| `vc-render-<version>-macos-arm64-unsigned.tar.gz` | CLI の `vc-render`、`README.txt`、3 つの notice |
| `SHA256SUMS` | 上の 3 つの SHA-256 |
| `UNSIGNED.txt` | 未署名の開発用であることの説明 |

組み立ては `.github/scripts/package-macos.sh` が行います。arm64 以外の binary が混ざっていると失敗します。
Linux と Windows の artifact（名前に `experimental`）は、ビルドが通ることの確認用です。対応を意味しません。

## 2. 未署名の配布物

Developer ID 署名と notarization をしていないので、ダウンロードしたものは Gatekeeper が止めます。開発者が自分で試すためのもので、一般の利用者には配りません。
端末全体のセキュリティ機能は無効にしないでください。試す場合は、止められた後に「システム設定」の「プライバシーとセキュリティ」で、そのアプリだけを許可します（macOS 14 以降の実機では未確認）。

## 3. 未実測

- Package workflow の実行と、artifact の中身
- 実機でのインストール、起動、アンインストール（macOS 14 と、リリース時の現行 macOS）
- 未署名の `.app` と `vc-render` が、Apple Silicon で起動できるか
