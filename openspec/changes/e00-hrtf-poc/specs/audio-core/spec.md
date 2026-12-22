# Spec Delta

## Purpose

Tauri や UI に依存せず、48kHz の mono f32 PCM を HRTF によって stereo のバイノーラル PCM に変換する DSP 基盤を提供する。Epic #7 の Gate A 判定の根拠になる。

## ADDED Requirements

### Requirement: PCM 形式
audio-core SHALL 48kHz・32bit float の PCM だけを受け付ける。入力は mono、出力は左右 2ch とする。

#### Scenario: 対応形式の入力
- **WHEN** 48kHz の mono f32 PCM を渡す
- **THEN** 同じサンプルレートの 2ch f32 PCM が返る

#### Scenario: 非対応のサンプルレート
- **WHEN** 48kHz 以外のサンプルレートで準備を求める
- **THEN** 処理を始めずにサンプルレート非対応のエラーを返す

### Requirement: 処理のライフサイクル
audio-core SHALL prepare・process・flush・reset の順序を持つ処理契約を提供する。prepare の前の process はエラーにする。

#### Scenario: 準備前の処理
- **WHEN** prepare を呼ばずに process を呼ぶ
- **THEN** 未準備を示すエラーを返し、出力バッファは変更しない

#### Scenario: reset 後の再利用
- **WHEN** 処理途中で reset を呼び、同じ入力をもう一度処理する
- **THEN** 1回目と同じ出力が得られる

### Requirement: ブロック長
audio-core SHALL offline 用に 1024 frames、live 用に 256 frames のブロック長に対応する。設定より長いブロックはエラーにする。

#### Scenario: 設定を超えるブロック
- **WHEN** 256 frames で準備したあとに 1024 frames のブロックを渡す
- **THEN** ブロック長超過のエラーを返す

### Requirement: latency と tail
audio-core SHALL 処理の latency L と tail T を frames 単位で公開し、flush で tail 分の出力を最後まで返す。

#### Scenario: インパルスの tail
- **WHEN** インパルスを処理したあと flush を呼ぶ
- **THEN** 出力の合計長は入力長 + T frames になり、末尾まで有限値である

### Requirement: 出力の有限性
audio-core MUST NaN や Inf を出力しない。入力に NaN や Inf が含まれる場合はエラーにする。

#### Scenario: 無音の入力
- **WHEN** 無音を処理する
- **THEN** 出力はすべて有限値で、ほぼ 0 である

#### Scenario: 非有限値の入力
- **WHEN** NaN を含む入力を渡す
- **THEN** 不正入力のエラーを返す

### Requirement: 方向による左右差
audio-core SHALL 正面・左・右の 3 方向を指定でき、方向に応じて左右で異なる HRTF を適用する。左右の音量差だけで代用してはならない。

#### Scenario: 左方向
- **WHEN** 左方向を指定してインパルスを処理する
- **THEN** 左 ch のエネルギーが右 ch より大きく、右 ch は左 ch より遅れて立ち上がる

#### Scenario: 正面方向
- **WHEN** 正面を指定してインパルスを処理する
- **THEN** 左右のエネルギー差は左方向のときより小さい

#### Scenario: 耳間時間差が失われない
- **WHEN** 対応するどの OS/arch でも、左または右を指定してインパルスを処理する
- **THEN** 左右の応答の peak は別の frame にあり、音源に近い耳の peak が先にある

### Requirement: 再現可能な fixtures
fixtures は生成手順と manifest から再生成でき、同じ manifest からは同じ内容（SHA-256 が一致）が得られなければならない (MUST)。

#### Scenario: 再生成
- **WHEN** 同じ manifest と seed で fixtures を2回生成する
- **THEN** 各ファイルの SHA-256 が一致する

### Requirement: ベンチマーク
audio-core SHALL 固定 fixtures でブロック処理時間の p50/p95/p99、RTF、headroom を出力するベンチマークを提供する。

#### Scenario: live 予算の判定
- **WHEN** 256 frames でベンチマークを実行する
- **THEN** p99 がブロック予算（約 5.33ms）に対する比率と合否（50% 以下で合格）が出力される

### Requirement: UI からの分離
audio-core MUST Tauri と UI に依存せず、単体でビルドとテストができる。外部 SDK の unsafe な呼び出しは FFI 境界の内側に閉じる。

#### Scenario: 単体テスト
- **WHEN** Tauri 用のシステムライブラリがない環境で audio-core のテストを実行する
- **THEN** ビルドとテストが成功する

### Requirement: 実 SDK での統合検査
CI は、固定した版と SHA-256 の Steam Audio SDK を取得し、macOS arm64 と Linux x64 で smoke、実エンジンのテスト、ベンチマークを実行しなければならない (MUST)。mock だけの検査や runner の結果を、基準実機の合格や主観評価の代わりにしてはならない (MUST NOT)。

#### Scenario: hash が一致しない SDK
- **WHEN** 取得した SDK の SHA-256 が固定した値と違う
- **THEN** 別の版に切り替えずに失敗し、smoke とテストを実行しない

#### Scenario: arch が違う環境
- **WHEN** macOS の x86_64（Rosetta を含む）で smoke を実行する
- **THEN** 失敗を返し、arm64 の結果として記録しない

#### Scenario: ログを残す
- **WHEN** 統合検査が成功または失敗で終わる
- **THEN** OS、CPU、commit、SDK の版と hash、stdout、stderr、機械判定がログに残る。機械判定は Go / No-Go の判断ではないと書く
