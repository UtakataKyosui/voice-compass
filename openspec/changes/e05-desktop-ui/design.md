## Context

- 根拠は Issue #12 の「実装仕様・決定事項（2026-10-28）」節
- 現在の UI は `src/App.tsx` の greet の雛形。Rust 側は `src-tauri/src/lib.rs` の `greet` command だけ
- `src-tauri/capabilities/default.json` は core/opener/dialog/process/shell/notification を許可している
- ライブ経路の状態は desktop_shell が Tauri event で UI に送る（e03-realtime-audio の D10）
- preset schema v1 と同梱 preset は `crates/preset`（e04-asmr-dsp の D2、D8）。保存先と UI はこの change の範囲
- `.ael/system.k` は web_ui から desktop_shell への直接参照を禁じ、境界を tauri_commands の IPC だけにしている

## Goals / Non-Goals

**Goals:**
- UI からオフライン変換とライブ処理を開始・停止・設定変更できる
- 60 分の WAV の変換中も UI が操作でき、取消後にファイルと状態が整合する
- 位置・仰角・距離の UI と DSP の座標系が一致し、検証が #9 と同じになる
- すべての操作にキーボードだけで到達できる
- IPC の契約を Rust の DTO と共有 fixture で検査する

**Non-Goals:**
- Electron や Web サーバーへの移植、DAW タイムライン、ヘッドトラッキング
- 型生成ツールの導入（#12 で初期必須にしない）
- 新しい状態管理フレームワーク

## Decisions

### D1. 画面は 4 つ、起動画面は File
Live / File / Presets / Settings（v1.0 の配布物は Live を外した 3 つ。D35）。既存の React、Tauri 2、Vite+、shadcn 系の部品を使い、新しい Web サーバーや状態管理フレームワークは足さない（#12）。

### D2. 音声とファイルの処理は Rust、React は制御と表示だけ
IPC で PCM を送らない。重い処理は desktop_shell が起こす worker で行い、command は待たずに返る。render は job_id を即返す。同時 render は 1 件で、live 中の render は v0.4 では拒否する（CPU の競合を避ける、#12）。

### D3. command と event
- Commands: list_devices / start_live / stop_live / set_parameters / start_render / cancel_render / list_presets / save_preset / delete_preset（後で足した command は D25、D26、D28）
- Events: engine_state / render_progress / levels / engine_error
- 全変更 command は検証済み DTO を受け取り、`Result<T, {code, message, retryable, details}>` を返す
- 送信頻度: render_progress は最大 10Hz（完了・取消・失敗は即時）、levels は最大 20Hz、UI からの set_parameters は最大 30Hz で最新値に集約する
- 間引きは desktop_shell 側で行い、音声 callback から event を直接出さない

### D4. Rust の serde DTO を契約の正本にする
TypeScript の型は手で書き、Rust と TS の両方が同じ JSON fixture を読む契約テストで一致を確かめる。fixture には正常系、error、未知の schema、不正な位置を含める。型生成ツールは足さない（#12）。

### D5. 位置の UI と検証
上面図と角度の数値入力、仰角と距離のスライダー。矢印キーで 1°、Shift で 10°、距離は 0.1m 刻み。値の検証は Rust の `Params::validate`（#9）で行い、UI は同じ範囲を表示に使うだけにする。範囲外は command がエラーで拒否する。

### D6. render ジョブの状態と取消
状態は Idle/Running/Completed/Cancelled/Failed。取消は次の処理 block 境界で受け付け、writer の終了後に Cancelled を通知する。一時ファイルを破棄し、既存の出力ファイルは変えない（#12、E-01 の一時ファイル経由の書き出し）。アプリ終了時は処理中の render と live を止める。

### D7. preset の保存
Tauri の app-data 配下の JSON に、一時ファイルへ書いて rename で置き換える。同梱 preset は読み取り専用で、編集するには複製する。読めない JSON は隔離ディレクトリへ移し、黙って上書きしない（#12）。読み書きと検証は `crates/preset` の API を使う。

### D8. ファイルアクセスと capability の最小化
ファイルは dialog で選んだパスだけを Rust に渡す。汎用の shell コマンド実行と任意 URL のロードは公開しない。`shell:default` を capability から外し、使わないプラグインの許可を外す（#12）。

### D9. エラー UX
エラーは `{code, message, retryable, details}` を UI 向けの文言に変える。マイク拒否は OS 設定の案内、デバイス切断は再選択と明示的な Start、SDK 欠如は診断コードを表示する。メーターは無信号を -∞dBFS と表示し、NaN を出さない（#12）。

### D10. オフライン変換は別 crate に切り出す（承認済み）
vc-render の変換ループを新しいライブラリ crate `crates/offline-render`（component `offline_render`）に移し、vc-render と desktop_shell の両方が使う。進捗の通知と block 境界での取消の口を持たせる。
- 却下: voice-compass-cli に lib target を足す案。CLI と UI が結びつく
- 却下: vc-render を子プロセスで起動する案。shell 実行を公開しない方針（D8）とぶつかり、進捗が stdout 経由になる

### D11. Settings はデバイスと診断だけ（承認済み）
入出力デバイスの既定、SDK の診断コード、ログの場所を置く。デバイスの値は Live 画面の選択と共有する。

### D12. File 画面の方向は固定方向と軌跡 JSON の読み込み（承認済み）
位置 UI で固定方向を指定するか、E-02 の軌跡 JSON（または preset の trajectory）を選ぶ。キーフレームの編集は作らない（DAW タイムラインは Out of Scope）。

### D13. capability、エラーコード、fixture（承認済み）
- capability から `shell:default` と `opener:default` を外し、shell と opener のプラグインを削除する。process（終了時の停止）と notification（変換完了の通知）は残す
- エラーコードは snake_case（例: render_busy、live_running、invalid_dto）。全一覧は 05-02 の DTO と fixture で確定する
- 契約 fixture は `src-tauri/tests/fixtures/ipc/` に置き、TS のテストは相対パスで読む

### D14. 画面の切り替えはボタンの並び（実装時の判断（要レビュー））
ナビゲーションは `aria-current="page"` を付けたボタンの並びにする。画面を移ったら移動先の見出しへフォーカスを移す。画面の一覧は `src/screens.ts` の 1 か所に置き、#114 は Live のないビルドでこの一覧を絞る（D35）。画面名は Live / File / Presets / Settings の表記のままにし、説明は日本語で書く。
- 却下: タブ（tablist）にする案。項目間の移動が矢印キーになり、「Tab と Enter/Space で到達できる」というシナリオと合わない
- 却下: ルーティングのライブラリを足す案。4 画面の切り替えに URL は要らない
- 却下: 移動後もナビゲーションにフォーカスを残す案。画面が変わったことが読み上げで分からない

### D15. 値を得られない Settings の項目は「未対応」と示す（実装時の判断（要レビュー））
05-01 の時点ではデバイスの列挙、診断コードの取得、ログのファイル出力がない（デバイスは 05-03 の D31、診断コードは 05-09 の D34 で作った）。項目だけを置き、値の代わりに「未対応」と示す。Live 画面とのデバイスの共有（D11）は、一覧を取得できる 05-03（#86）で作る。
- 却下: `appLogDir()` の結果をログの場所として出す案。そのディレクトリにログを書く処理がなく、ログがあるように見える

### D16. 進捗と取消の口（実装時の判断（要レビュー））
`offline_render::job::render_file_observed` が途中経過（処理を終えた入力 frame 数と総数）を受け取る関数を取り、入力の block を処理する前に毎回と、出力を確定する直前に 1 回呼ぶ。関数が中止を返すと変換は失敗（`Cancelled`）になり、一時ファイルは消える。確定を始めた後の取消は受け付けない。flush の block の間では呼ばず、確定の直前の確認でまとめて扱う（flush は tail の長さだけで終わる）。
- 却下: 別スレッドから立てるフラグを変換ループが読む形にする案。通知と取消で口が 2 つになる

### D17. 引数は `request` に入れた JSON で受ける（実装時の判断（要レビュー））
command の引数は `request` の 1 つで、Rust は `serde_json::Value` で受けてから `schema_version`、型、範囲の順に検査する。引数の型に直接すると、失敗が Tauri の文字列になり `{code, message, retryable, details}` で返せない。`schema_version` は整数の 1 で、違えば `unsupported_schema_version`。欠落と未知の field は `invalid_dto`。
- 却下: DTO を引数の型にする案。上の理由

### D18. 動かない command は `not_implemented`（実装時の判断（要レビュー））
処理がまだない command は、引数を検証した後に `not_implemented` を返す。成功や空の一覧を返さない。まだ発生源がない event は型、fixture、購読だけを置き、送らない。05-03（#86）で Live の command と engine_state、engine_error を実装したので、まだ送らない event は levels だけになる。05-06（#89）で levels も送るようにした。
- 却下: `list_devices` が空の一覧を返す案。デバイスがないのと区別できない

### D19. 無信号のレベルは null（実装時の判断（要レビュー））
JSON は -∞ を表せないので、`levels` の `rms_dbfs` と `peak_dbfs` は無信号を `null` にする。表示の -∞dBFS への変換は UI が行う。

### D20. fixture の変更は Rust とフロントの両方の job を動かす
`.github/scripts/classify-changes.sh` は `src-tauri/tests/fixtures/ipc/**` を両方に分類する。fixture だけを変える PR で TypeScript の契約テストが走らないのを防ぐ。

### D21. 位置の操作の置き場所と部品（実装時の判断（要レビュー））
位置の操作は File 画面（固定方向の指定、D12）と Live 画面に置き、同じ値を App の state で持つ。Live 画面では `engine_state` が `running` の間だけ操作でき、変更は最大 30Hz で `set_parameters` に送る。上面図は図の上のドラッグと、見えない `input type=range`（-180〜180）で作る。支援技術とキーボードはこのスライダーを操作する。方位角は `[-180, 180)` に正規化して持つ。数値入力の左右の矢印はカーソル移動に残し、上下の矢印で 1°（Shift で 10°）動かす。
- 却下: SVG に `role="slider"` を付ける案。標準の部品があり、lint（useSemanticElements）にも合わない
- 却下: Live が停止中でも位置の操作を有効にする案。音に反映されないのに動くように見える

### D22. 仰角と距離の刻みと範囲外の値（実装時の判断（要レビュー））
仰角は 1° 刻み（Shift で 10°）、距離は 0.1m 刻み（Shift で 1m）。スライダーと矢印キーは範囲の端で止まる。数値入力に打った範囲外の値は書き換えず、範囲を示して、command のエラー（`invalid_position`）で拒否する（D5）。
- 却下: 数値入力の値を範囲に clamp する案。黙って別の値になる

### D23. preset の保存の扱い（実装時の判断（要レビュー））
- 保存先は app-data の `presets/`。1 件 1 ファイルで、新しい preset は `<ID>.json`
- 隔離先は `presets/quarantine/`。同じ名前があれば番号を前に付け、先のファイルを上書きしない
- 知らない `schema_version`、ID の重複、使えない文字の ID は、ファイルを触らずに警告する
- 保存先に読めていない別のファイルがある場合は `preset_conflict` にして上書きしない
- 隔離の警告はアプリを起動している間は一覧に含める。一覧は起動時に読むので、警告は最初の画面にも出る
- 画面にない項目（軌跡など）は、置き換える preset か複製元（`base_id`）の値を残す。ID は UI が `user.<UUID>` を作る
- 「読み込む」は位置と音の設定（EQ、reverb、音量）を現在の設定にする。削除は 2 回押して確定する
- 却下: 読めないファイルをすべて隔離する案。新しい版が書いた preset を古い版が移してしまう
- 却下: 複製を UI の DTO だけで作る案。画面にない項目が落ちる

### D24. 変換ジョブの扱い（実装時の判断（要レビュー））
- アプリの変換は出力の WAV だけを作る。軌跡を指定しても位置ログと軌跡の写しは書かない（`Placement::TrajectoryWithoutLog`）。vc-render の挙動は変えない
- 尾部は残し（Preserve）、出力の gain は 0 dB。音量は preset の音の設定（`tone`）で変える
- アプリは試験用の代替エンジンを許可しない。`steam-audio` feature なしでビルドしたアプリの変換は `hrtf_unavailable` で失敗する。SDK の同梱と配布は E-07
- `render_progress` は 100 ms に 1 回まで。終わりの event は間引かない。アプリの終了中は取り消して待ち、event を送らない
- Live との排他は D29（`RenderJobs::live_gate`）
- 完了の通知（notification plugin）は、この変更の受け入れ条件にないので送らない
- 却下: CLI と同じく位置ログを常に書く案。利用者が選んでいないファイルが増え、上書きの確認が 3 ファイルになる

### D25. 移動テンプレート（実装時の判断（要レビュー））
- UI が軌跡 schema v1 の JSON を作り、`trajectory_json` で変換ジョブに渡す。Rust が読む fixture を TypeScript のテストと共有する
- 4 種: 左→右（-90, 0, 90）、右→左（90, 0, -90）、周回（正面から右回りに 90 度ごと）、耳元の往復（-90, 0, 90, 0, -90、距離の既定は 0.2 m）。耳の間は正面側を通る
- 変えられる値は長さ（既定 10 秒、1〜3600）、距離、仰角、回数（周回と往復、1〜100）。キーは等間隔
- 長さが入力より長いと `invalid_trajectory` になる（軌跡の規則のまま）。入力の長さに自動では合わせない
- 書き出しは command `export_trajectory` を足して行う（D3 の 9 command の外）。保存先は拡張子 `.json` に限り、軌跡を Rust で検証する。既存のファイルは「上書きする」を選んだときだけ置き換える
- 却下: fs プラグインで WebView から直接書く案。WebView に任意のファイルを書く権限を与えることになる

### D26. Finder で表示（実装時の判断（要レビュー））
- command `reveal_output` を足す（D3 の 9 command の外）。引数は job の番号だけで、パスは Rust が完了した job から引く
- macOS は `/usr/bin/open -R` を呼ぶ。プラグインと依存は足さない。他の OS は `not_supported` を返す
- ボタンは完了の表示に常に出す。v1 の配布対象は macOS なので、OS を知らせる field は event に足さない
- 保持する出力はアプリを起動している間だけ
- 却下: opener プラグインを戻す案。WebView から任意のパスを渡せる権限が増える

### D27. Live は 1 本の制御 thread が持つ（実装時の判断（要レビュー））
`live_audio::LiveSession` は専用の thread が作成から停止まで持ち、command は channel で操作を送って結果を待つ。thread は操作の合間に約 20 ms ごとに `poll` し、状態の変化を `engine_state` と `engine_error` にする。Live の command は UI の thread を止めないように async にする。アプリの終了では stream を閉じて thread の終了を待つ。
- 開始できなかった理由は `start_live` の戻り値で返し、`engine_error` は送らない。起動中と実行中の異常は `engine_error` を送る
- 切断は `reconnect_required`、他の異常は `failed`。どちらからも自動で再開しない。次の Start は利用者が押したものとして状態を戻してから開始し、Stop は `stopped` に戻す
- エラーコードに `live_not_running`、`unsupported_device`、`permission_denied`、`device_lost`、`device_busy`、`stream_stalled`、`audio_backend` を足す
- 却下: session を `Mutex` に入れて command から直接呼ぶ案。`poll` を呼ぶ thread が別に要り、session が `Send` であることにも依存する

### D28. ミュートの解除は command `set_live_muted`（実装時の判断（要レビュー））
Live の出力はミュートで始まり、明示の操作で解除する（e03-realtime-audio の live-safety）。D3 の 9 command には解除の口がないので `set_live_muted` を足し、Live 画面に「ミュートを解除」「ミュート」のボタンを置く。解除は実行中だけ受け付ける。
- 却下: `start_live` の後に自動で解除する案。ハウリングを防ぐ開始時のミュートが意味を持たなくなる

### D29. Live と変換の排他は 1 つのロックで取る（実装時の判断（要レビュー））
`RenderJobs::live_gate().acquire()` は、変換がないことの確認と「Live の実行中」の記録を、変換の開始と同じロックの中で行う。Live は stream を開く前に取り、停止、開始の失敗、異常で返す。変換の実行中の `start_live` は `render_busy`、Live の実行中の `start_render` は `live_running`。
- 却下: flag を別に立てる案（`set_live_running`）。変換の確認と flag の設定の間に変換が始まる

### D30. HRTF と音の設定（実装時の判断（要レビュー））
- `steam-audio` feature なしのアプリの `start_live` は `hrtf_unavailable` で失敗し、stream を開かない。パン等の代替では動かさない
- Live に反映するのは位置だけで、入力 gain、EQ、master gain は 0 dB、reverb は 0 のままにする。preset の音の設定を Live に反映する受け入れ条件はこの change にない
- 音声の block は `PipelineConfig` の既定（256 frame）。選ぶ欄は作らない

### D31. デバイスの一覧と選択（実装時の判断（要レビュー））
- 対応外の理由は、開始前の判定と同じ `live_audio` の関数で出し、選んだデバイスの欄の下に表示する。理由があるデバイスは開始できない。入力は ch1 で判定し、出力は 2ch だけに対応する
- 一覧の設定は、開始前の判定が受け付けるもの（48 kHz かつ f32/i16/u16）だけを返し、画面は入力の ch 数をそこから出す。選んだ ch が後で範囲外になったときは値を変えず、開始の失敗が理由を示す
- sample rate は 48 kHz の固定の 1 項目、出力の ch 数は 2ch の固定として示す
- 選択は Live 画面と Settings で共有し、アプリを起動している間だけ保持する。選んでいなければ host の既定を使う。開始したデバイスは選択として残し、一覧から消えたら「選び直してください」にして、別の既定へ黙って移らない
- 一覧は画面を開いたとき、更新ボタン、切断の後に取り直す。接続の変化の監視はしない
- 却下: 選択をファイルに保存する案。受け入れ条件になく、保存先の形式が増える

### D32. マイクの権限は配布のときだけ足す（実装時の判断（要レビュー））
`NSMicrophoneUsageDescription`（`src-tauri/Info.live.plist`）と `com.apple.security.device.audio-input`（`src-tauri/Entitlements.live.plist`）は `src-tauri/tauri.live.conf.json` を `--config` で足したビルドにだけ入れる。`package-macos.sh` は署名し直すので `APP_ENTITLEMENTS` で同じ entitlement を付け、用途の説明と片方だけの `.app` は配布物にしない。
Live を含まない配布物（v1.0、05-12）には付けない。使わないマイクの権限を持つアプリは、利用者の確認と審査の対象が増えるだけになる。
- 却下: `src-tauri/Info.plist` に書く案。Tauri が自動で取り込み、Live を外したビルドにも入る
- 実機の権限の画面、署名と notarization は未実測

### D33. レベルの測り方と表示（実装時の判断（要レビュー））
- 音声 callback が atomic に書き、制御 thread が読む。callback と DSP worker に確保、ロック、待ちは足さない。`levels` は実行中だけ、50 ms に 1 回まで送る（poll の間隔が 20 ms なので、実際は約 60 ms ごと）
- 入力は選んだ ch、出力は 2ch をまとめた、ミュートと peak 制限の後の値。ミュート中の出力は無信号になる
- peak は前の event からの最大、RMS は直近の callback の値
- クリップ警告の条件は、入力が 16-bit の正の最大値（32767/32768）以上、出力が sample peak の上限（-1 dBFS。limiter が抑えた）に達したとき
- 警告は「クリップ警告を消す」か次の開始まで残す。画面を離れている間の event は表示しない
- 棒の表示範囲は -60〜0 dBFS。数値は切り詰めない
- 却下: DSP worker で出力を測る案。callback のミュートと ramp の前の値になる

### D34. エラーの案内と診断コード（実装時の判断（要レビュー））
- 案内は code で決め、どの画面のエラー表示にも付ける。`permission_denied` は OS の設定（macOS の「プライバシーとセキュリティ」の「マイク」）、`device_lost` は再選択と明示の開始
- macOS はマイクの権限を拒否してもエラーにならず、無音になる可能性がある（未実測。e03-realtime-audio の design と `docs/benchmarks/e03-live-device-checks.md`）。拒否とは断定できないので、開始してから入力がずっと 0（`levels` の入力が null）の間だけ、確認を促す文を出す。時間のしきい値は置かない
- SDK の診断は command `get_diagnostics` を足す（D3 の 9 command の外）。Settings を開くと、変換と同じ方法で HRTF エンジンを 1 つ用意して捨てる。使えなければ `hrtf_unavailable` と、初期化の失敗は `details` に SDK の番号を出す
- `libphonon` は link 時に読み込むので、dylib が欠けたアプリは起動できず、この画面では扱えない
- 却下: 無音が何秒か続いたら拒否とみなす案。根拠のある秒数がなく、静かな入力と区別できない

### D35. v1.0 は Live を無効にする（実装時の判断（要レビュー））
- src-tauri の Cargo feature `live`（既定は無効）が唯一の指定。無効のビルドは `start_live`、`stop_live`、`set_parameters`、`set_live_muted` を登録せず、制御 thread も起こさないので、`levels`、`engine_state`、`engine_error` は送られない
- 画面は command `app_features`（常に登録）でこの指定を読み、Live の画面を出すかを決める。分かるまでと失敗したときは出さない。フロントのビルドに別の指定はないので、2 つはずれない
- Settings は残し、`list_devices` と `get_diagnostics` は両方のビルドで使える。Live のないビルドは、選んだデバイスを使わないと示す。変換はデバイスを使わない
- 配布は `package.yml` が `live` を指定せず、マイクの権限も付けない（D32）。戻し方は `docs/release/macos-package.md` の 4.5
- CI は無効の側を workspace の clippy と test で、有効の側を `-p voice-compass --features live` で検査する（MSRV と SDK 統合も同じ）
- DTO、エラーコード、fixture は両方のビルドで同じにする
- 却下: フロントに Vite の環境変数を足す案。指定が 2 つになり、片方だけが有効になる
- 却下: command を登録したまま失敗を返す案。v1.0 で公開しないという受け入れ条件に合わない
- 未実測: Live のないアプリでデバイスを列挙して、macOS がマイクの権限を要求しないこと

### D36. 画面の見た目と配置（実装時の判断（要レビュー））

- 主な操作と状態（変換、Live の開始と停止）は、画面の下端に固定する。800x600 の窓では、設定を見ている間にボタンと状態が画面の外へ出ていたため。
- Live の並びは、デバイス、レベル、位置、録音の順にする。実行中に触る位置をレベルの隣に置く。
- 色は OS の明暗に従う。橙は声の位置にだけ使い、操作と選択には青緑を使う。
- preset の一覧には、方向を示す小さな盤を出す。飾りとして扱い、支援技術には伝えない。
- レベルと進捗の棒は自前で描く。`<meter>` と `<progress>` は、支援技術のために見えない形で残す。
- 文言とアクセシブル名は変えない。ただし、単位のない「reverb の量」に付いていた空の括弧は消す。

## Risks / Trade-offs

- [UI の state 更新が音声 callback を詰まらせる] → levels は DSP 側で集計し、desktop_shell が 20Hz に間引いて送る
- [TS の型と Rust の DTO のずれ] → 共有 fixture の契約テストを CI の Rust と フロントの両方で走らせる
- [`tauri.conf.json` の beforeDev/BuildCommand が pnpm 前提] → 05-01 で確かめた結果、変更は不要。`pnpm dev` と `pnpm build` は `package.json` の `dev`（`vp dev`）と `build`（`tsc && vp build`）を実行し、pnpm の版は `devEngines` が固定する。Linux x64 で `pnpm dev`、`pnpm build`、`pnpm tauri build --debug --no-bundle` を実行した。macOS と Windows では未確認

## Open Questions

なし
