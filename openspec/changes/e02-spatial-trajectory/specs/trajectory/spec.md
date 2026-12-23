## ADDED Requirements

### Requirement: 軌跡 JSON schema v1
システムは `{"schema_version":1,"keyframes":[{"time_s":…,"azimuth_deg":…,"elevation_deg":…,"distance_m":…}, …]}` の形の軌跡 JSON を読まなければならない（SHALL）。

#### Scenario: #9 の例
- **WHEN** `{"schema_version":1,"keyframes":[{"time_s":0,"azimuth_deg":-90,"elevation_deg":0,"distance_m":1},{"time_s":4,"azimuth_deg":90,"elevation_deg":0,"distance_m":1}]}` を読む
- **THEN** 2 つのキーフレームを持つ軌跡になる

#### Scenario: 対応外の schema_version
- **WHEN** `schema_version` が 2 の JSON を読む
- **THEN** `schema_version` フィールドと理由付きのエラーを返す

### Requirement: キーフレームの検証
システムはキーフレームが 1 つ以上あり、先頭の `time_s` が 0 で、すべての時刻が有限値かつ厳密に昇順であることを検査しなければならない（SHALL）。各キーの位置は spatial-position の範囲検査に従わなければならない（SHALL）。

#### Scenario: 空のキーフレーム
- **WHEN** `keyframes` が空の JSON を読む
- **THEN** `keyframes` フィールドと理由付きのエラーを返す

#### Scenario: 先頭が 0 でない
- **WHEN** 先頭の `time_s` が 0.5 の JSON を読む
- **THEN** `keyframes[0].time_s` と理由付きのエラーを返す

#### Scenario: 負の時刻
- **WHEN** `time_s` が -1 のキーを含む JSON を読む
- **THEN** そのキーの `time_s` と理由付きのエラーを返す

#### Scenario: 重複時刻
- **WHEN** 2 つのキーが同じ `time_s` を持つ JSON を読む
- **THEN** 2 つ目のキーの `time_s` と理由付きのエラーを返す

#### Scenario: 範囲外の距離
- **WHEN** `distance_m` が 0 のキーを含む JSON を読む
- **THEN** そのキーの `distance_m` と理由付きのエラーを返す

#### Scenario: 非有限値
- **WHEN** `f32` に収まらない `distance_m`（1e39）のキーを含む JSON を読む
- **THEN** そのキーの `distance_m` と `not_finite` のエラーを返す

### Requirement: schema v1 にない内容の拒否
システムは未知の field、同じ object 内の重複 field、型の違う値を、JSON の中の位置と理由を付けて拒否しなければならない（SHALL）。無視や上書きをしてはならない（MUST NOT）。

#### Scenario: 未知の field
- **WHEN** キーに `ease` という field がある JSON を読む
- **THEN** `keyframes[0].ease` と `unknown_field` のエラーを返す

#### Scenario: 重複 field
- **WHEN** 1 つのキーに `distance_m` が 2 回ある JSON を読む
- **THEN** `keyframes[0].distance_m` と `duplicate_field` のエラーを返す

### Requirement: 順不同を並べ替えない
システムは時刻が昇順でない軌跡を並べ替えて受け付けてはならない（MUST NOT）。最初に順序が崩れたキーのフィールドと理由を返さなければならない（SHALL）。

#### Scenario: 順不同
- **WHEN** 時刻が 0、4、2 の順のキーを持つ JSON を読む
- **THEN** `keyframes[2].time_s` と「厳密昇順でない」理由のエラーを返し、軌跡を作らない

### Requirement: ファイル終端後のキーの拒否
システムは入力ファイルの長さ（入力フレーム数 / 48000 秒）より後の時刻を持つキーを拒否しなければならない（SHALL）。

#### Scenario: 終端ちょうどのキー
- **WHEN** 4 秒の入力に、`time_s` が 4 のキーを含む軌跡を指定する
- **THEN** 受け付ける

#### Scenario: 終端を越えるキー
- **WHEN** 3 秒の入力に、`time_s` が 4 のキーを含む軌跡を指定する
- **THEN** そのキーの `time_s` と理由付きのエラーで終了コード 2 を返し、出力ファイルを作らない

### Requirement: 方位の最短角度補間
システムは隣り合うキーの間で、方位を最短角度の向きに線形補間しなければならない（SHALL）。差がちょうど 180° のときは正方向（右回り、方位角が増える向き）を選ばなければならない（SHALL）。

#### Scenario: 背面跨ぎ
- **WHEN** 方位 170° から -170° へ補間する
- **THEN** 方位は +20° の向きに 170→180→-170 と変わり、逆回り（-340°）にならない

#### Scenario: 同距離 180°
- **WHEN** 方位 0° から 180° へ補間する
- **THEN** 中間点は 90° になる

#### Scenario: 周回
- **WHEN** 方位 0、90、180、270、360° のキーを順に持つ 8 秒の軌跡を評価する
- **THEN** 方位は時間とともに正方向に 1 周する

#### Scenario: 0→360 の 2 点
- **WHEN** 方位 0° と 360° の 2 キーだけの軌跡を評価する
- **THEN** 方位は 0° のまま変わらない

### Requirement: 仰角と距離の線形補間
システムは仰角と距離を、隣り合うキーの間で時刻に対して線形に補間しなければならない（SHALL）。

#### Scenario: 距離の変化
- **WHEN** 時刻 0 で 1m、時刻 2 で 3m の軌跡を時刻 1 で評価する
- **THEN** 距離は 2m になる

### Requirement: 区間外の保持
システムは最終キーより後の時刻では、最後のキーの位置を保持しなければならない（SHALL）。

#### Scenario: 最終キーの後
- **WHEN** 最終キーが時刻 4 の軌跡を時刻 6 で評価する
- **THEN** 最後のキーの位置を返す

#### Scenario: キーが 1 つ
- **WHEN** 時刻 0 のキーだけの軌跡を任意の時刻で評価する
- **THEN** そのキーの位置を返す（静止音）

### Requirement: block 先頭での評価
システムは block の位置を、その block の先頭の入力フレーム番号を 48000 で割った時刻で評価しなければならない（SHALL）。

#### Scenario: 2 番目の block
- **WHEN** block 長 1024 frames で 2 番目の block（index 1）の位置を求める
- **THEN** 時刻 1024 / 48000 秒の評価値を使う
