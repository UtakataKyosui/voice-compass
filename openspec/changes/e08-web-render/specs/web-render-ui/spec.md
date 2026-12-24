## ADDED Requirements

### Requirement: Tauri を含まない Web 版
システムはデスクトップ版と同じ React の画面から、Tauri を使わない Web 用のビルドを作れなければならない（SHALL）。Web 用のビルドに Tauri の API を含めてはならない（MUST NOT）。デスクトップ版の振る舞いを変えてはならない（MUST NOT）。

#### Scenario: Web 用のビルド
- **WHEN** Web 用のビルドを作って、普通のブラウザで開く
- **THEN** File 画面が表示され、出力に `@tauri-apps` のコードが含まれない

#### Scenario: デスクトップ版への影響
- **WHEN** 画面の差し替えを入れた後に、デスクトップ版の画面と IPC のテストを実行する
- **THEN** すべて変わらず合格する

### Requirement: 動かない機能を出さない
システムは Web 版で動かない機能（Live、録音、Finder での表示、preset の保存と削除）の操作を表示してはならない（MUST NOT）。

#### Scenario: Web 版の画面
- **WHEN** Web 版を開く
- **THEN** Live と録音と preset の編集の操作が出ず、同梱 preset は変換の音の設定に選べる

### Requirement: ファイルの選択と変換の指定
システムは利用者が選んだ WAV を入力にし、固定位置、軌跡 JSON、移動テンプレートのどれかと音の設定を指定して変換できなければならない（SHALL）。すべての操作にキーボードだけで到達できなければならない（SHALL）。

#### Scenario: キーボードだけの変換
- **WHEN** マウスを使わずに WAV を選び、位置を決めて変換し、結果を保存する
- **THEN** すべての操作に Tab と Enter/Space と矢印キーで到達できる

### Requirement: 試聴と保存
システムは完了した変換の結果を画面で試聴でき、48kHz stereo float32 の WAV として保存できなければならない（SHALL）。利用者の操作なしに再生を始めてはならない（MUST NOT）。

#### Scenario: 保存した WAV
- **WHEN** 完了した結果を保存する
- **THEN** 保存された WAV は変換の出力と同じ内容になる

#### Scenario: 試聴できないブラウザ
- **WHEN** ブラウザが結果の WAV を再生できない
- **THEN** 再生できないことが表示され、保存はできる

### Requirement: 音声を送らないことの表示
システムは音声をサーバーに送らずブラウザの中で変換することと、ヘッドホンで聞く必要があることを、変換を始める前に見える場所に表示しなければならない（SHALL）。

#### Scenario: 初めて開いた画面
- **WHEN** 初めて Web 版を開く
- **THEN** 操作をしなくても 2 つの説明が見える

### Requirement: 使えない環境の案内
システムは変換に必要な機能がブラウザにないとき、変換を始める前に理由を表示しなければならない（SHALL）。

#### Scenario: 必要な機能がないブラウザ
- **WHEN** WebAssembly の SIMD か Web Worker を使えないブラウザで開く
- **THEN** 使えない理由が表示され、変換の操作は無効になる
