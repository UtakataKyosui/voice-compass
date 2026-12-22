## ADDED Requirements

### Requirement: 位置の範囲検査
システムは位置の方位角・仰角・距離がすべて有限値で、仰角が `[-90, 90]`°、距離が `[0.1, 10]` m であることを検査し、外れた値を `InvalidParameter` で拒否しなければならない（SHALL）。範囲外の値を黙って clamp してはならない（MUST NOT）。

#### Scenario: 距離 0
- **WHEN** `distance_m = 0` の位置を検査する
- **THEN** `InvalidParameter` を返し、レンダリングを始めない

#### Scenario: 距離の境界
- **WHEN** `distance_m` が 0.1 と 10 の位置を検査する
- **THEN** どちらも受け付ける

#### Scenario: 距離の範囲外
- **WHEN** `distance_m` が 0.09、10.01 の位置を検査する
- **THEN** どちらも `InvalidParameter` を返す

#### Scenario: 非有限値
- **WHEN** 方位角、仰角、距離のいずれかが NaN、+Inf、-Inf の位置を検査する
- **THEN** `InvalidParameter` を返す

#### Scenario: 仰角の範囲外
- **WHEN** `elevation_deg = 90.5` の位置を検査する
- **THEN** `InvalidParameter` を返す

### Requirement: 方位角の正規化
システムは有限の方位角を `[-180, 180)`° に正規化してから方向ベクトルを作らなければならない（SHALL）。（実装済み: `Params::normalized_azimuth_deg`）

#### Scenario: ±180 の wrap
- **WHEN** 方位角 180° と -180° の方向ベクトルを作る
- **THEN** 2 つは同じ背面方向 `(0, 0, 1)` になる

### Requirement: 基本 6 方向
システムは正面・右・左・背面・上・下の 6 方向を、それぞれ `(0,0,-1)`、`(1,0,0)`、`(-1,0,0)`、`(0,0,1)`、`(0,1,0)`、`(0,-1,0)` の単位ベクトルに変換しなければならない（SHALL）。仰角 ±90° では方位角によらず同じ上下方向にしなければならない（SHALL）。（実装済み: `coords.rs` のテスト）

#### Scenario: 極点
- **WHEN** 方位角 0° と 90° で仰角 90° の方向を作る
- **THEN** どちらも `(0, 1, 0)` になる

### Requirement: 距離ゲイン
システムは距離に応じて左右両チャネルに振幅ゲイン `min(1, 1/distance_m)` を掛けなければならない（SHALL）。近接 HRTF、伝搬遅延、Doppler を適用してはならない（MUST NOT）。

#### Scenario: 代表値
- **WHEN** 距離 0.1m、1m、2m、10m のゲインを求める
- **THEN** それぞれ 1、1、0.5、0.1 になる

#### Scenario: 増幅しない
- **WHEN** 範囲内の任意の距離でゲインを求める
- **THEN** ゲインは 0.1 以上 1 以下の有限値である

#### Scenario: tail にも同じゲイン
- **WHEN** 距離 2m で入力を処理して flush する
- **THEN** flush で出る tail も、距離 1m の出力の 0.5 倍になる

### Requirement: block ごとの位置の反映
システムは各 DSP block の先頭でスナップショットした位置を、その block 全体の方向と距離ゲインに使わなければならない（SHALL）。

#### Scenario: block 途中で位置を変える
- **WHEN** block の処理中に新しい位置が与えられる
- **THEN** その位置は次の block の先頭から適用される

#### Scenario: 6 方向のレンダリング
- **WHEN** 正面・背面・左・右・上・下の 6 方向でインパルスをレンダリングする
- **THEN** 6 つの出力はすべて有限値で、左と右の出力では左右チャネルのエネルギー比が逆転する

### Requirement: ライブ更新の ramp
システムはライブの手動位置更新に対して、方位（最短角度）、仰角、距離を 20ms（960 frames）かけて線形に変化させなければならない（SHALL）。オフラインのキーフレーム描画にはこの ramp を適用してはならない（MUST NOT）。

#### Scenario: 左から右へ手動で切り替える
- **WHEN** ライブで方位角 -90° から 90° に更新する
- **THEN** 方位は 960 frames かけて正方向（-90→0→90）に変わり、途中の block の位置は単調に変化する

#### Scenario: 同じ目標を繰り返し渡す
- **WHEN** ramp の途中で、block ごとに同じ目標をもう一度渡す
- **THEN** ramp は始め直されず、最初の更新から 960 frames で目標に到達する

#### Scenario: ramp 中の新しい目標
- **WHEN** ramp の途中で別の目標を渡す
- **THEN** 今の位置から 960 frames をかけて新しい目標に変化し、位置は飛ばない

#### Scenario: オフラインでは ramp しない
- **WHEN** 軌跡から block の位置を評価する
- **THEN** 各 block の位置は軌跡の評価値そのもので、ramp による遅れがない
