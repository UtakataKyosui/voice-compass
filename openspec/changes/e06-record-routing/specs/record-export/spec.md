## ADDED Requirements

### Requirement: 出力先と上書き
システムは出力先に既存ファイルがあれば既定で録音を拒否しなければならない（SHALL）。上書きは明示指定のときだけ許し、元ファイルは finalize が成功するまで変えてはならない（MUST NOT）。保存形式は float32 固定とする。

#### Scenario: 既存ファイル
- **WHEN** 既存ファイルを出力先にして上書きを指定せず録音を開始する
- **THEN** `output_exists` エラーが返り、録音は始まらない

#### Scenario: 上書き中の失敗
- **WHEN** 上書きを指定した録音が途中で失敗する
- **THEN** 元のファイルは変わらない

#### Scenario: 上書きの成功
- **WHEN** 上書きを指定した録音を停止し、確定に成功する
- **THEN** 出力先は録音に置き換わる。停止するまでは元のファイルのままである

#### Scenario: 分割の後の失敗
- **WHEN** 上書きを指定した録音が 2 本目に移った後で失敗する
- **THEN** 元のファイルは変わらず、録音は `.partial.wav` に残る

#### Scenario: 上書きの対象は指定したファイルだけ
- **WHEN** 上書きを指定し、`.part.wav`、`.partial.wav`、連番の名前のどれかがある
- **THEN** `output_exists` で始まらず、どのファイルも変わらない

### Requirement: 容量の事前確認
システムは書き込む前に WAV header の容量上限を確かめ、上限に達する前に分割しなければならない（SHALL）。

#### Scenario: header 上限
- **WHEN** 次の block を書くと RIFF の上限を超える
- **THEN** 書く前に次のファイルへ切り替わる
