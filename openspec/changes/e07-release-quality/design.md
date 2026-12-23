## Context

- 根拠は Issue #14 の「実装仕様・決定事項（2026-10-28）」節
- `package.yml` は workflow_dispatch で ubuntu/macos/windows の matrix を回し、native HRTF などは各 OS で無効のまま
- 計測の前例は `docs/benchmarks/hrtf-dsp-benchmark.md`
- version は雛形の 0.1.0

## Goals / Non-Goals

**Goals:**
- 数値 DSP テストと主要な回帰テストが CI で動く
- macOS arm64 の再現可能な配布物と導入手順
- 第三者素材の配布条件を確認した記録
- 未実測・未署名・条件未確認の項目を「合格」で埋めない release checklist

**Non-Goals:**
- 全 OS でのバイノーラル保証、自動更新、App Store 配布、配信サーバー

## Decisions

### D1. サポート対象
初期の音声機能は macOS 14 以降の Apple Silicon。v1.0 で macOS 14 とリリース時の現行 macOS を検証する。未検証の版を対応済みと表示しない。SDK が使えない OS では音声 capability を無効にし、無音の偽成功を返さない（#14）。

### D2. 音響回帰の baseline は同梱
数秒の固定入力と baseline WAV を `tests/fixtures/regression/` に置く（利用者の回答）。同じ engine/data の baseline と比べ、frame 長、finite、無音 |x| ≤ 1e-7、peak ≤ 0.891251、左右 ch の向きを検査する。SDK 変更時は hash 一致を求めず、差分波形と聴感をレビューしてから PR で baseline を更新する（#14）。

#### D2 の実装時の判断（要レビュー）
- baseline は engine と platform ごとに持つ。いま置くのは代替 processor だけで、CI の `rust` job が比べる。platform 間の差を吸収する許容差を設ける案は、macOS を測っておらず根拠がないので採らない。
- 差分波形の許容差は `docs/AUDIO_PIPELINE.md` の「同じ環境で 1e-6 以下」を使う。完全一致（hash）の案は #14 の確定仕様に反する。
- Steam Audio の baseline はまだ置かない。入力が既知の出力から内蔵 HRTF の応答を逆算でき、公開リポジトリと CI の artifact に置く条件が未確認のため。`sdk-integration` job では波形を比べず「比べていない」と出力し、有限性、peak、無音、左右の向きだけを検査する。条件を確かめたら足す。失敗にする案は `sdk-integration` を常に赤くするので採らない。baseline の有無はディレクトリではなくテストの code で決め、消えた baseline を黙って飛ばさない。
- baseline はテストが自動で更新しない。承認はリポジトリの owner が、差分の数値と人の聴感の記録を見て行う（`tests/fixtures/regression/README.md`）。

### D3. 計測と soak
基準機は Apple Silicon Mac、有線入出力、48kHz。OS/CPU/RAM/機器/commit を記録する。60 分 soak 後の crash = 0、warm-up 後の dropout = 0、停止/開始 20 回、切断・権限拒否・スリープ復帰を試す。RSS の増加は 5 分の warm-up から 60 分までで 20MiB 以下を目標とし、allocator の一時増加と継続リークを分けて記録する。未達なら原因を直すか、根拠付きの ADR で判定する（#14）。記録は `docs/benchmarks/` に置く（利用者の回答）。

#### D3 の実装時の判断: 資源の記録（要レビュー）
- 計測は既存の example `soak` を広げ、`live_audio::resource` が使用量を `ps` で読む。DSP 単体の分布は `dsp_bench` と `effects_bench` をそのまま使う。
- CPU 使用率は process 全体（全 thread）の CPU 時間を経過時間で割り、1 core を 100% とする。headroom は `1 - 最悪 block 時間 / block の時間`。どちらにも合格基準は置かない（#14 と #103 に数値がない）。
- 実機がない環境では `soak --fake` で fake の機器を実時間の間隔で動かし、値は参考値として基準実機の欄と分ける。
- 機械の情報の取得は `dsp_bench` から `spatial_dsp::bench::env` に移して共有する。
- 却下: `getrusage` や mach の API を直接呼ぶ案。`unsafe` と依存が増える。
- 却下: 別の計測用の example を作る案。`soak` と同じ経路と引数を二重に持つことになる。

#### D3 の実装時の判断: soak の判定（要レビュー）
- `soak` が停止、ドロップアウト、RSS を判定する。クラッシュは process の外からしか分からないので、人が終了コードと OS の記録で確かめる。
- RSS は 5 分以後の最初の読み取りと終了時の読み取りの差（残った増加）を 20MiB と比べる。最大と終了時の差は一時的な増加として別に記録する。継続するリークの自動の判定は置かず、5 分ごとの推移を残して人が見る（#14 に基準がない）。
- ドロップアウトを数え始める時点は、E-03 の手順の 60 秒を保つ。RSS の起点の 5 分とは別にする（5 分にすると、数える区間が狭くなる）。
- 60 分に満たない実行は合格にしない。
- スリープ復帰: 時刻が飛んで callback がなければ無進捗で Faulted になる。callback が周回より先に再開する場合と、時刻がスリープの時間を含まない場合は検知しない。実機の挙動が未確認なので、停止の条件は足していない。
- 却下: RSS の傾きの閾値でリークを判定する案。根拠になる数値がない。
- 却下: 壁時計の飛びでスリープを検知する案（今回は）。時刻合わせでも飛ぶので、実機で必要と分かってから決める。

### D4. 配布物
`package.yml` の matrix に macOS arm64 を明示し、arm64 の .app/.dmg と CLI の arm64 archive を作る。Linux/Windows の matrix は experimental として残し、削除しない（利用者の回答、#14）。v0.x は未署名の開発用として明示して配布してよい。v1.0 は Developer ID 署名と notarization の成功を必須とし、資格情報がなければ v1.0 gate を保留する。秘密情報を Issue やログに書かない。

#### D4 の実装時の判断（要レビュー）
- macOS では Tauri に `.app` だけを作らせ、zip と `.dmg` と CLI archive は `.github/scripts/package-macos.sh` が作る。`.app` に手を加えてから署名して `.dmg` にするためで、Tauri の `.dmg` をそのまま使う案は、後から加えた変更が `.dmg` に入らないので採らない。
- `.app` の `minimumSystemVersion` と CLI の deployment target を 14.0 にする（D1）。
- Linux/Windows の artifact は名前に `experimental` を付ける。
- `libphonon.dylib` は Tauri の `bundle.macOS.frameworks` ではなく `package-macos.sh` が入れる。`frameworks` に書く案は、SDK のない手元と Linux の build が失敗するので採らない。
- macOS の CLI は `steam-audio` を有効にして作り、`voice-compass-cli/build.rs` が rpath `@executable_path` を入れる。アプリ本体も `tauri build --features steam-audio` で作り、`src-tauri/build.rs` が実行ファイルに rpath `@executable_path/../Frameworks` を入れる。`package-macos.sh` はどちらの binary も link していなければ失敗する。
- アプリでの変換は CI で実行しない。アプリに画面なしの入口がないためで、`otool` の検査に留めて未実測とする。検査のためだけの起動引数を足す案は、配布物に試験用の入口が増えるので採らない。GUI を起動して止める案は、読み込みはわかっても変換を確かめられないので採らない。
- src-tauri の `steam-audio` のビルドと HRTF の変換テストは `sdk-integration` job（macOS arm64 と Linux x64）に置き、Linux ではその job に Tauri 用のシステムライブラリを入れる。SDK のない `rust` job に SDK を取得させる案は、core の検査と実エンジンの検査を分ける方針に反するので採らない。
- Developer ID がない間も、dylib、`vc-render`、`.app` は ad-hoc 署名する。台帳の hash は署名前の値なので、照合は署名の前に行う。

- 署名は Tauri の環境変数ではなく `macos-signing.sh` で行う。Tauri に任せる案は、CLI archive と同梱した dylib を含めた順序を扱えず、certificate の password をコマンドの引数に渡すので採らない。
- notarization は App Store Connect の API key だけに対応する。Apple ID と app 用 password の案は、password が `notarytool` の引数になるので採らない。
- 資格情報が一部だけのときは失敗にする。未署名で続行する案は、設定の誤りに気づけないので採らない。
- `.app` は notarization と staple をしてから zip と `.dmg` に入れ、`.dmg` も署名、notarization、staple する。CLI は staple できないので notarization だけにする。

### D5. 公開と version
GitHub Releases へ手動承認付きで公開する。アプリと CLI の version を揃え、雛形の 0.1.0 を機能完成の証拠にしない（#14）。

#### D5 の実装時の判断（要レビュー）
- 検査は `.github/scripts/release-check.mjs` に置き、CI の `license-notices` job で `check` を実行する。`vp test` だけに置く案は、docs だけの変更で動かないので採らない。
- `check` は未実測があっても通し、`gate` は全項目の合格を求める。CI で `gate` を実行する案は、実機の確認が済むまで全 PR を止めるので採らない。
- 「合格」の判定は、証拠のリンクと、リンク先の節に未実測などの語がないことまでにする。証拠の内容と URL の先は人が確かめる。
- 公開の workflow は作らず、手順を checklist に書いて人が行う。承認の仕組み（GitHub の environment など）は公開の実績ができてから決める。
- `soak` と `e2e` は Live の経路の計測で、v1.0 の配布物に Live はないが、#14 の確定仕様が求めるので必須の項目にする。外す案は、確定仕様を変えるので採らない。

### D6. license 台帳
SDK 本体、内蔵 HRTF、追加 HRIR、音源、アイコンごとに URL/tag/hash/利用条件/同梱 notice を記録する。SDK のライセンスだけで全素材を確認済みとしない（#14）。

#### D6 の実装時の判断（要レビュー）
- 素材は `docs/licenses/ledger.json` に記録し、`THIRD_PARTY_NOTICES` を台帳から生成して commit する。配布対象の素材は SHA-256 で厳密に照合する。
- ライブラリの notice は配布時に lockfile から生成し、commit しない。代替の「生成物を commit して差分を検査する」案は、依存を足す PR を毎回失敗させ、OS ごとに内容も違うので採らない。
- 依存の notice は `package.yml` のときだけ tauri の resource に足す（`tauri.notices.conf.json`）。`tauri.conf.json` に直接書く案は、生成していない手元と CI のビルドが失敗するので採らない。
- 通常の CI の検査は「未確認」の素材があっても通し、`check --require-confirmed` を release checklist（07-08）の条件にする。CI で常に失敗させる案は、雛形の素材を差し替えるまで全 PR を止めるので採らない。
- AppImage、rpm、msi、nsis の中身の検査は含めず、未確認として `docs/licenses/README.md` に記録する。

### D7. docs
初回変換 1 例、ライブ設定、権限、限界、録音の復旧、OBS、アンインストールを必須とする。端末全体のセキュリティ無効化を標準手順にしない（#14）。

#### D7 の実装時の判断（要レビュー）
- 利用者向けは `docs/USER_GUIDE.md` の 1 つにまとめ、OBS の詳しい手順は `docs/OBS.md` に置く。節ごとに分ける案は、初回の利用者が読む場所を探すことになるので採らない。
- Live、録音、OBS は v1.0 の配布物にないが、節は残し、Live を含むビルドの説明と書く。v1.1 まで書かない案は、必須の項目（#14）を欠くので採らない。
- 「独力で変換できる」は人が `docs/release/first-run-check.md` で確かめる。自動テストで代える案は、docs が読めるかを確かめられないので採らない。

## Risks / Trade-offs

- Apple の資格情報が未用意 → v1.0 gate を保留にでき、v0.x は未署名で出せる
- 実機の計測は CI で再現できない → 手順と記録の書式を固定し、端末と commit を必ず書く

## Open Questions

なし
