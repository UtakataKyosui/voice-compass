## Context

#9 の確定仕様（2026-10-28）と、E-00（#7）で入った `audio-core`（`Params`、`AudioProcessor`、block 先頭で `Params` をスナップショットする契約）、`spatial-dsp`（`coords.rs` の方向ベクトル変換、Steam Audio adapter）、`docs/AUDIO_PIPELINE.md`（#17）を前提にする。CLI は E-01（#8、change `e01-offline-wav-render`）の `vc-render` に足す。

座標の約束（#9）:

- アプリ座標は右手系で +X 右、+Y 上、-Z 正面。方位角は正面 0°、右 +90°、左 -90°、背面 ±180°。仰角は + が上
- 方向ベクトルは `(cos(e)sin(a), sin(e), -cos(e)cos(a))`。SDK の座標への変換は adapter だけに置く（実装済み）

## Goals / Non-Goals

**Goals**
- キーフレームの JSON から、移動する音のバイノーラル WAV をオフラインで書き出す
- 不正な座標と軌跡を、黙って直さずにフィールドと理由付きで拒否する
- 方向の評価結果を数値ログで残し、聴感に頼らず検証できるようにする
- 距離 0 や非 finite で無限大や爆音を出さない

**Non-Goals**
- 頭部追跡、視線センサー、個別 HRTF 測定、複数同時音源
- 近接 HRTF（near-field）、伝搬遅延、Doppler
- HRTF の切替処理そのものの検証（#19）
- 補間方式の選択肢（v1 は線形だけ。#9 の入力に「補間方式」とあるが、確定仕様は線形と最短角度だけを定める）

## Decisions

### D1. 軌跡は新しい crate `crates/trajectory` に置く
利用者が PR #60 のレビューで承認した（2026-12-16）。

軌跡 JSON の型、serde による読み込み、検証、補間、block 先頭での評価を `trajectory` crate に置く。出力は `audio_core::Params` の列で、DSP コア（`audio-core`、`spatial-dsp`）は軌跡を知らない。CLI が軌跡を評価し、block ごとに `Params` を processor に渡す。
- 却下: `spatial-dsp` に入れる案。DSP コアが serde_json に依存し、E-03（#10）のリアルタイム処理で不要な依存が残る
- 却下: CLI に直接書く案。E-05（#12）の UI から同じ軌跡を使えなくなる

### D2. 距離の範囲は `Params::validate` で検査する
`[0.1, 10]` m を `audio-core` の `Params::validate` に入れ、範囲外は `InvalidParameter`。軌跡の検証でも同じ範囲を使い、どのキーのどのフィールドかを報告する。
- 却下: 距離を 0.1〜10 に clamp する案。#9 は「範囲外を拒否（黙って clamp しない）」と定める

### D3. 距離ゲインは processor の出力段で掛ける
`min(1, 1/distance_m)` を左右の両チャネルに同じ値で掛ける。HRTF の方向処理とは独立させ、近接モデルと混同しない。距離が範囲内なら 1/d は 0.1〜10 の有限値で、上限 1 により増幅はしない。
- 却下: Steam Audio の距離減衰モデルを使う案。エンジン依存になり、Rust FIR の代替 processor と結果がずれる

実装時の判断（要レビュー）:

- ゲインの関数は `spatial-dsp` の `distance` module に置き、Steam Audio の processor と CLI の試験用の代替の両方が使う。`voice-compass-cli` は `spatial-dsp` に常に依存する（feature `steam-audio` は SDK の有効化だけ）
- flush で出す tail には、直前の block と同じゲインを掛ける。却下: tail にゲインを掛けない案。遠い音の tail だけが大きくなる
- ゲインは block ごとの段差で切り替え、block 内の補間はしない（D5 と同じ）。却下: 前の block の値から 1 block かけて補間する案。#9 はオフラインに追加の ramp をかけないと定める

### D4. 方位の補間は最短角度、180° は正方向
区間の方位差 `d = normalize(a1 - a0)` を `[-180, 180)` で求め、`d == -180` のときは `+180` とする（同距離 180° は正方向）。補間値は `a0 + d * t` を正規化する。周回は 0→90→180→270→360 のように 180° 未満の区間に分けて書く。0→360 の 2 点は差 0 なので回転しない（仕様どおり）。

実装時の判断（要レビュー）: 補間は `audio_core::Params::interpolate` に置き、軌跡とライブの ramp（D6）が同じ規則を使う。`f32` の丸めで 180° の差が負の側に落ちないように、差が `-180 + 1e-4`° 以下なら正方向にする。仰角と距離は両端の範囲に収め、丸めで `[0.1, 10]` を外れないようにする。却下: 軌跡と ramp が別々に補間を持つ案。

### D5. 評価時刻は block 先頭のフレーム番号 / 48000
block `k` の先頭フレーム `k * block_frames` を 48000 で割った時刻で軌跡を評価し、その block 全体に同じ位置を使う。オフラインではこれ以外の ramp をかけない。block 内の切替の平滑化は HRTF エンジン側の処理（#19）に任せる。

実装時の判断（要レビュー）:

- 変換ループは位置を `PositionSource` から取る。入力のある block ごとに 1 回、`process` の直前に呼ぶ。flush では呼ばず、直前の block の位置を使う
- `docs/AUDIO_PIPELINE.md` の「前の block の値から 1 block かけて補間する」という記述は実装がなく、#9 の「オフラインに追加の ramp をかけない」と合わないので、補間しないに直した。クリックの有無は #19 の検証と #59 の試聴で確かめる
- 出力は先頭の遅延 L（Steam Audio では block の 1/4）を除くので、block の位置が効く出力の位置は L frames 前にずれる。ずれは補正しない。却下: 位置の評価時刻を L だけずらす案。#9 は時刻の基準を入力の frame 番号と定める

### D6. ライブ更新は 20ms ramp
ライブ（手動更新）では、新しい位置に向けて方位（最短角度）、仰角、距離を 20ms（960 frames）かけて線形に変える。ramp 中も block 先頭で評価する。この ramp はオフラインのキーフレーム描画には使わない。

実装時の判断（要レビュー）:

- ramp は `spatial_dsp::ramp::PositionRamp` に置き、E-03 #10 の DSP worker（#67）はこれを使う。時間軸だけの計算で、確保もロックもしない。却下: #10 に回す案。#57 の受け入れ条件がこの Issue で 960 frames の変化を求める
- 目標が同じ値なら ramp を始め直さない。違う値なら、今の位置から 20ms を数え直す
- 値は block 先頭で評価する。新しい目標を受けた block は元の位置を使い、block 長が 960 frames 以上なら次の block で目標に到達する

### D7. 位置ログは JSON Lines
block ごとに `block_index`、`start_frame`、`time_s`、`azimuth_deg`、`elevation_deg`、`distance_m`、`gain` を 1 行の JSON で書く。`--position-log <path>` で出力先を指定する。再現のため、入力の軌跡 JSON をそのまま残す（コピーするか、レポートに SHA-256 を書くかは Open Questions）。

実装時の判断（要レビュー）:

- `--trajectory` と `--azimuth/--elevation/--distance` の同時指定は終了コード 2。却下: 軌跡を優先して固定方向を無視する案。指定した値が黙って効かない
- 位置ログは `--trajectory` のとき常に書く。省略時の出力先は、出力の拡張子を `positions.jsonl` にしたパス。`--position-log` だけの指定は終了コード 2。却下: 指定したときだけ書く案。#9 はログを「残す」と定める。固定方向でも書く案は、この change の範囲外
- 再現用の軌跡は、読み込んだ内容そのままを、出力の拡張子を `trajectory.json` にしたパスに書く。却下: SHA-256 だけを残す案。元のファイルが変わると再現できない。stdout の JSON の 7 キーは変えない
- 位置ログと写しは一時ファイルに書き、変換が成功してから置く。WAV の確定に失敗したら元に戻す。既存のファイルは `--overwrite` がなければ拒否する。入力、軌跡、出力、ログ、写しが同じファイルを指す指定は拒否する
- ログの `gain` は距離ゲインだけで、`--gain-db` を含まない
- 変換の途中で process が強制終了された場合は、一時ファイルが残ることがある（出力の WAV と同じ）。3 つのファイルの置き換えは 1 つの不可分な操作ではない

### D8. エラーはフィールドと理由で返す
軌跡の検証エラーは `keyframes[2].time_s` のような JSON パスと理由（`not_strictly_increasing`、`out_of_range`、`not_finite` など）を持つ。並べ替えや clamp はしない。CLI は E-01 の分類に合わせて終了コード 2 を返す。

### D9. schema v1 は厳格に読む（実装時の判断、要レビュー）
- 未知の field と、同じ object 内の重複 field は拒否する。却下: 無視する案と後の値で上書きする案。綴りの誤りや二重指定に気づけず、書いた内容と違う音になる
- `schema_version` が 1 以外の整数は `unsupported_schema_version`。整数でない値は `invalid_type`。版は他の field より先に検査する
- 型へ直接 deserialize せず、JSON の値をたどって検査する。`keyframes[0].distance_m` のような位置を返すため
- `NaN`、`Infinity`、`1e999` は JSON として読めないので、位置は `$`、理由は `invalid_json` と行・列。`1e39` のように `f32` に収まらない値は、field の位置と `not_finite`
- 負の時刻は、先頭のキーでは `first_time_not_zero`、2 つ目以降では `not_strictly_increasing`
- 終端の検査は、読み込みと分けた `ensure_within(input_frames)` にする。`time_s == input_frames / 48000` は受け付ける（終端より「後」だけを拒否）。判定に使う長さは tail を含まない入力長。却下: tail を含む出力長にする案。#9 の「ファイル終端」は入力の終端と読む
- crate の依存は `audio-core`、`serde`、`serde_json` だけ

### D10. 聴感テストの固定出力と評価票（実装時の判断、要レビュー）
- 軌跡と生成手順は `fixtures/listening/`、評価票は Markdown で `docs/listening/e02-evaluation.md`。結果は評価票に記入して PR で残す。却下: CSV。試聴条件と所感を一緒に書きにくい
- 盲検は、左右 8 試行に加えて、前後と上下も 8 試行ずつにする。#9 が定める試行数は左右だけで、前後と上下の数は記録のための手順であって合格基準ではない。正解の順は script に固定し、位置ログと軌跡の写しは `key/` に分ける
- 入力は #21 の生成器の雑音（同じ seed）を 4 秒と 8 秒に長くする。却下: 1 秒の `listening_noise_f32` をそのまま使う案。軌跡の終端が入力長を超える

## Risks / Trade-offs

- block 先頭での評価は、block 長 1024 frames（約 21ms）単位の階段状の位置変化になる。HRTF エンジンの補間が弱いとクリックが出うる。#19 の検証結果によっては block 内の補間を足す必要がある
- `Params::validate` の距離範囲を狭めると、E-00 のテストやベンチの値（距離 1m 以外）が影響を受けうる。変更時に既存テストを確かめる
- 聴感テストは個人差が大きい。前後・上下の誤認は記録するだけで完了条件にしない（#9）
- 背面跨ぎや周回で方位が ±180 をまたぐとき、ログ上の値が不連続に見える。検証は正規化前の差分ではなく方向ベクトルで比べる

## Open Questions

- 軌跡 JSON のファイルサイズやキー数の上限
