## ADDED Requirements

### Requirement: 共通の処理順序
システムは input gain → mono EQ → 距離 gain → HRTF → 任意 stereo reverb → master gain → stereo-linked limiter → sample-peak guard の順で処理しなければならない（SHALL）。ファイル変換とライブ処理は同じ chain の実装を使わなければならない（SHALL）。

#### Scenario: ファイルとライブで同じ順序
- **WHEN** 同じ設定で、オフライン変換とライブ経路の chain を組み立てる
- **THEN** どちらも同じ段を同じ順序で持つ

#### Scenario: 同じ入力から同じ出力
- **WHEN** 同じ設定と同じ入力を、オフラインと block 単位のライブ経路で処理する
- **THEN** 同じ環境での出力の差は 1e-6 以内

### Requirement: ライブ経路の設定の適用
ライブ経路は input gain、EQ、master gain を位置と同じ一括 snapshot で受け取り、block の先頭で chain に適用しなければならない（SHALL）。音量は chain の master gain の 1 か所だけで掛けなければならない（SHALL）。reverb の wet は開始時に決め、実行中に変えてはならない（MUST NOT）。録音の分岐点になる DSP worker の出力は、master gain と limiter の後で、モニタのミュートの前でなければならない（SHALL）。

#### Scenario: EQ とゲインの同時変更
- **WHEN** block の処理中に input gain、EQ、master gain を変えた snapshot が届く（EQ の crossfade 中ではない）
- **THEN** 次の block の先頭から 3 つがそろって移り始める

#### Scenario: 出力 callback の前の値
- **WHEN** limiter が働く大きさの入力をライブ経路に通す
- **THEN** 出力側の ring の値は 0.891251 以下で、先頭の 240 frames は無音である

### Requirement: HRTF は 100% wet
システムは HRTF の出力を dry と混ぜてはならない（MUST NOT）。wet を調整できるのは reverb だけで、範囲は 0〜0.15、既定は 0 でなければならない（SHALL）。

#### Scenario: reverb wet の範囲外
- **WHEN** reverb wet に 0.2 を指定する
- **THEN** 設定は拒否され、範囲外の理由が返る

### Requirement: chain の遅延と tail
システムは chain の `latency_frames` を各段の遅延の和として報告しなければならない（SHALL）。limiter の lookahead 240 frames を含めなければならない（SHALL）。オフライン変換では出力の時間軸から latency を補償しなければならない（SHALL）。EQ が平坦でない場合、`tail_frames` に EQ の tail（1,044 frames）を含め、flush は EQ の残りの応答を HRTF に通して出力しなければならない（SHALL）。EQ が平坦な場合は足してはならない（MUST NOT）。

#### Scenario: limiter の遅延の報告
- **WHEN** chain を prepare する
- **THEN** `latency_frames` は、中の HRTF の processor の `latency_frames` より 240（limiter の lookahead）大きい

#### Scenario: オフラインの補償
- **WHEN** インパルスをオフライン変換する
- **THEN** 出力のインパルス位置は、chain（limiter を持つ）を通さない変換と変わらない

#### Scenario: EQ の応答を捨てない
- **WHEN** EQ が平坦でない chain で、入力の最後の frame まで音がある状態から flush する
- **THEN** flush の出力は、無音を続けて処理した場合との差が 1e-6 以内で、長さは `latency_frames` と `tail_frames` の報告に一致する
