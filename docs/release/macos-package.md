# macOS arm64 の配布物

`.github/workflows/package.yml`（Package）を手動で実行して作ります（Issue #105）。対応する配布先は macOS 14 以降の Apple Silicon です。
**この文書の macOS 上の手順は未実測です**（workflow の実行も、実機へのインストールもしていません）。

## 1. 出力

artifact `voice-compass-macos-arm64-unsigned`（署名した run では `…-signed`）に次が入ります。表は未署名の名前で、署名した run の名前には `-unsigned` が付かず、`UNSIGNED.txt` もありません。

| ファイル | 内容 |
| --- | --- |
| `voice-compass-<version>-macos-arm64-unsigned.dmg` | `.app` と `/Applications` への symlink |
| `voice-compass-<version>-macos-arm64-unsigned.app.zip` | `.app` の zip（`ditto` で作る） |
| `vc-render-<version>-macos-arm64-unsigned.tar.gz` | CLI の `vc-render`（HRTF 有効）、`libphonon.dylib`、`README.txt`、3 つの notice |
| `SHA256SUMS` | 上の 3 つの SHA-256 |
| `UNSIGNED.txt` | 未署名の開発用であることの説明 |

組み立ては `.github/scripts/package-macos.sh` が行います。arm64 以外の binary が混ざっていると失敗します。
Linux と Windows の artifact（名前に `experimental`）は、ビルドが通ることの確認用です。対応を意味しません。
**Linux と Windows のアプリには HRTF がありません。** ファイルの変換は必ず `hrtf_unavailable`（「このビルドには HRTF エンジンがないため、変換できません」）で失敗し、出力は作りません。これらの artifact には `vc-render` も入りません。

## 2. libphonon.dylib（Steam Audio）

| binary | libphonon との関係 | dylib の置き場所と rpath |
| --- | --- | --- |
| `vc-render`（CLI archive） | link する（`--features steam-audio`） | 同じディレクトリ。`@executable_path` |
| `voice-compass`（アプリ本体） | link する（`tauri build --features steam-audio`） | `Contents/Frameworks`。`@executable_path/../Frameworks` |

- どちらかの binary が link していないか、参照が `@rpath` でないか、rpath がないと、配布物を作りません。
- dylib は SDK の zip（版と SHA-256 を固定）の `lib/osx/libphonon.dylib` で、x86_64 と arm64 の universal binary です。削らずに入れます。
- workflow は SDK を消し、環境変数を空にして、展開した archive の `vc-render` で変換します。別の Mac での確認の代わりにはなりません。
- アプリ本体には画面なしで変換する入口がないので、workflow では `otool` による参照と rpath の検査だけをします。`.app` の中の dylib を読み込んで起動し、変換できることは未実測です。
- 利用条件には未確認の項目があります（`docs/licenses/ledger.json`）。`check --require-confirmed` は失敗します。

## 3. 未署名の配布物

署名の資格情報がない run は、未署名（ad-hoc 署名）と表示して続行します。ダウンロードしたものは Gatekeeper が止めます。開発者が自分で試すためのもので、一般の利用者には配りません。
端末全体のセキュリティ機能は無効にしないでください。試す場合は、止められた後に「システム設定」の「プライバシーとセキュリティ」で、そのアプリだけを許可します（macOS 14 以降の実機では未確認）。

## 4. Developer ID 署名と notarization

### 4.1 登録する secret

Apple Developer Program への登録が必要です。リポジトリの Settings → Secrets and variables → Actions に次の 5 つを登録します。**値を Issue、PR、commit、チャットに書かないでください。**

| secret | 内容 | 作り方 |
| --- | --- | --- |
| `MACOS_CERTIFICATE_P12_BASE64` | 「Developer ID Application」の証明書と秘密鍵（`.p12`）の base64 | Keychain Access で秘密鍵ごと書き出し、`base64 -i certificate.p12` |
| `MACOS_CERTIFICATE_PASSWORD` | 書き出すときに付けた password（空にしない） | |
| `APPLE_API_KEY_P8_BASE64` | App Store Connect の Team API key（`AuthKey_<ID>.p8`）の base64 | Users and Access → Integrations で作り、`base64 -i AuthKey_<ID>.p8` |
| `APPLE_API_KEY_ID` | 上の key の Key ID | |
| `APPLE_API_ISSUER_ID` | Issuer ID | 同じ画面に表示される |

`gh secret set <名前>` は値を標準入力から読むので、shell の履歴に値が残りません（例: `base64 -i certificate.p12 | gh secret set MACOS_CERTIFICATE_P12_BASE64`）。
書き出した `.p12` と `.p8` はリポジトリの中に置かないでください。

| 登録の状態 | 結果 |
| --- | --- |
| 5 つともない | 未署名で続行する |
| 一部だけある | 失敗する（ない secret の名前を表示する） |
| 5 つともある | 署名と notarization をする。失敗したら run が失敗し、未署名の配布物に落とさない |

### 4.2 何をするか

| 対象 | 署名 | notarization | staple | 確認 |
| --- | --- | --- | --- | --- |
| `.app`（中の `libphonon.dylib` を先に） | hardened runtime | する | する | `codesign --verify --deep --strict`、`spctl --assess --type execute`、`stapler validate` |
| `.dmg` | する | する | する | `spctl --assess --type open`、`stapler validate` |
| `vc-render` と `libphonon.dylib`（CLI archive） | hardened runtime | する | **できない** | `codesign --verify --strict --check-notarization` |

単体の実行ファイルと tar.gz には ticket を埋め込めないので、CLI は初回の起動で Gatekeeper がオンラインで確かめます。`spctl --assess` は `.app` と `.dmg` にだけ使います。

### 4.3 秘密の扱い

- workflow は `workflow_dispatch` だけで動きます。fork の PR には secret が渡りません。
- secret は packaging の 1 step の環境変数にだけ渡し、script は読んだ直後に環境変数から外します。build の step には渡りません。
- 秘密鍵は権限 600 の一時ファイルに置き、password は `security -i` の標準入力で渡し、keychain は終了時に消します。
- Key ID と Issuer ID は `notarytool` の引数になります。秘密鍵と password は引数にしません。
- 書き込み権限のある人は、任意の branch で workflow を実行して、その branch の script に secret を渡せます。制限するには GitHub の environment（承認者の指定）を使います。今は設定していません。

### 4.4 制限

- v1.0 の `.app` は entitlement なしの hardened runtime です。Live を入れるときは 4.5 の entitlement を付けます。
- 署名に成功しても、v1.0 のほかの条件（license の未確認の解消、実機の確認など）を満たしたことにはなりません。

### 4.5 Live とマイクの権限（v1.0 は無効、v1.1 で戻す）

v1.0 の配布物には Live を入れません（Issue #114）。アプリの feature `live` が無効のビルドは、Live 画面を出さず、`start_live`、`stop_live`、`set_parameters`、`set_live_muted` を登録せず、`levels` などの Live の event を送りません。使わないマイクの権限も付けません。

v1.1 で戻すときは、`package.yml` の次の 3 か所を同時に変えます。`.github/scripts/package-workflow.test.mjs` は 3 つが揃わないと失敗し、「v1.0 の配布物は Live を入れない」の項目は v1.1 で期待値を変えます。

| 変える場所 | 追加する内容 |
| --- | --- |
| `tauri build` の feature | `--features steam-audio,live` |
| `tauri build` の設定 | `--config src-tauri/tauri.live.conf.json` |
| packaging の環境変数 | `APP_ENTITLEMENTS: src-tauri/Entitlements.live.plist` |

| 付く項目 | ファイル | 内容 |
| --- | --- | --- |
| `NSMicrophoneUsageDescription` | `src-tauri/Info.live.plist` | 権限を求める画面に出る説明。ないと、マイクの要求でアプリが終了する |
| `com.apple.security.device.audio-input` | `src-tauri/Entitlements.live.plist` | hardened runtime のアプリがマイクを使うための entitlement |

`package-macos.sh` は `.app` を署名し直すので、entitlement をここで付けます。片方だけがある `.app` は配布物にしません。
`tauri dev` の実行ファイルは、起動した terminal の権限で動くと見込んでいます（未確認）。
権限を拒否したときの macOS の挙動（エラーになるか、無音になるか）は未実測です（`docs/benchmarks/e03-live-device-checks.md`）。

## 5. 未実測

- Package workflow の実行と、artifact の中身
- 実機でのインストール、起動、アンインストール（macOS 14 と、リリース時の現行 macOS）
- 資格情報を使う署名、notarization、staple、`spctl`、`codesign` の実行すべて（Linux では代役のコマンドで分岐と失敗の扱いだけを確かめています）
- 未署名（ad-hoc 署名）の `.app` と `vc-render` が、Apple Silicon で起動できるか
- macOS の `otool -L` と rpath、別の Mac へコピーした `.app` と CLI archive での読み込みと変換
- Live のない配布物で Settings がデバイスを列挙しても、マイクの権限を要求しないこと
- （v1.1）マイクの権限を求める画面、entitlement を付けた署名と notarization、Live の実行
- `.app` の起動と、File 画面からの変換（`.app` の中の `libphonon.dylib` の読み込みを含む）
