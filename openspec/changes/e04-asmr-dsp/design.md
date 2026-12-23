## Context

- 根拠は Issue #11 の「実装仕様・決定事項（2026-10-28）」節
- 処理は 48kHz、block 256 frames（E-03）。入力は mono、HRTF の後は stereo
- `AudioProcessor` は prepare/process/flush と `latency_frames`/`tail_frames` を持つ（#17、`crates/audio-core`）
- 出力の sample peak 制限 ±0.891251 は #73 で `audio-core` に置く
- E-03 の live 経路は DSP worker で processor を block 単位に呼ぶ（e03-realtime-audio の D2）

## Goals / Non-Goals

**Goals:**
- ファイルとライブで同じ順序の DSP chain を 1 つの実装で提供する
- 極端な設定、急な切替、無音、インパルスでも finite で、sample peak が 0.891252 以下
- preset を保存して読み戻し、同じ設定と同じ出力（許容誤差 1e-6）を再現する
- 各エフェクトのコスト、音質上のトレードオフ、限界を記録する

**Non-Goals:**
- 一般の dry/wet、true-peak 制御、聴覚保護の保証
- ノイズ除去の製品機能、AI モデル、外部 SDK
- preset の保存先と UI（E-05、#12）

## Decisions

### D1. エフェクトは新しい crate `crates/effects` に置く（承認済み）
EQ、gain ramp、reverb、limiter、guard と chain の組み立てを `crates/effects` に置き、component は `dsp_core` に含める。`audio-core` の `AudioProcessor` 契約を使い、`vc-render` と `live-audio` の両方から使う。#11 は crate 構成を定めていない。
- 却下: `audio-core` に入れる案。契約と実装が同じ crate に混ざる
- 却下: `spatial-dsp` に入れる案。Steam Audio への依存がエフェクトにも及ぶ

### D2. preset は新しい crate `crates/preset` に置く（承認済み）
preset schema v1 の JSON の読み書きと検証を `crates/preset`（component `preset`）に置く。DSP コアに serde_json を持ち込まない（e02-spatial-trajectory の D1）。preset の trajectory は E-02 の軌跡 schema v1 をそのまま使い、検証は `trajectory` crate に任せる。
- 却下: `trajectory` crate に入れる案。crate の責務が広がる

### D3. chain の順序を 1 か所で固定する
input gain → mono EQ → 距離 gain → HRTF → 任意 stereo reverb → master gain → stereo-linked limiter → sample-peak guard（#11）。順序は chain の型が決め、呼び出し側（CLI、live）は並べ替えられない。HRTF は 100% wet で、wet を調整できるのは reverb だけ（0〜0.15、既定 0）。

### D4. パラメータ変更は block 境界で受け取り、20ms で移す
ゲインは 20ms（960 frames）の ramp、EQ は旧/新フィルタの 20ms crossfade（#11）。係数が NaN か不安定極になる設定は適用前に拒否し、旧設定を保つ。
shelf は Audio EQ Cookbook（RBJ）の biquad で、slope S=1 とする。
クリックの許容は、自動テストの数値基準と聴感の記録の両方で判定する。数値基準は、切替中の隣接サンプル差が、同じ信号を切替なしで処理したときの最大の隣接サンプル差を超えないこと。
実装時の判断（要レビュー）: ゲインの ramp は線形の倍率を直線で変え、途中の変更は今の値から 960 frames をかけ直す。EQ の crossfade は直線の混合で、新フィルタは旧フィルタの履歴を引き継ぐ。crossfade 中の変更は、終わってから最後の設定へ移る。reverb wet は chain の作成後に変えない（#11 と Issue に変更の要件がない）。
- 却下: crossfade 中の変更で移行をやり直す案。出力が不連続になる
- 却下: Q=0.707 での指定、1 次 shelf（傾きが緩く近接感の演出に弱い）
- 却下: 聴感だけ（CI で検証できない）、数値だけ（聴感上の違和感を見落とす）

### D5. limiter は stereo-linked、最後に guard
左右共通の gain で、ceiling -1dBFS、lookahead 240 frames、release 50ms（#11）。その後に ±0.891251 の guard を掛け、NaN/Inf などの異常値は出力をミュートしてエラーを返す。limiter は true-peak や聴覚保護を保証する機能として扱わない。
attack は lookahead 240 frames 全体を使い、ピークの 240 frames 前から gain を滑らかに下げ、ピークの時点で ceiling に収める。
実装時の判断（要レビュー）: 「release 50ms」は指数で戻る時定数とする（下げた量が 2400 frames で 1/e）。attack は、区間 241 frames の必要 gain の最小値を同じ長さで平均して作る。
- 却下: 50ms で完全に戻る直線の release。直後の小さい音への影響が段階的でなくなる
- 却下: ピーク直前で gain を一気に下げる brickwall（歪みとクリックが出やすい）

### D6. 遅延と tail は chain 全体で合算する
chain の `latency_frames` は各段の和（limiter の 240 を含む）、`tail_frames` は HRTF と reverb（上限 2 秒）の tail と lookahead から決める。offline は出力時間軸から latency を差し引いて補償し、live は E2E 測定（#10）に加える。#17 の契約を拡張する。

EQ の tail（実装時の判断、要レビュー）: #11 は EQ の tail に触れないが、shelf は入力の後も応答が残るので、EQ が平坦でなければ `tail_frames` に 1,044 frames を足し、flush はその間の EQ の出力を HRTF に通す。長さは係数から計算した固定値で、全設定の範囲で、打ち切る応答の絶対値の和が 1e-7（音声の回帰テストの無音の基準）以下になる最短の長さ。#17 の「tail は振幅 threshold で打ち切らない」に従い、実行時には出力の大きさを見ない。平坦な EQ は入力をそのまま返すので 0 で、出力は変わらない。一度平坦でない EQ を使ったら、`reset` まで足したままにする。
- 却下: 設定ごとに長さを計算する案。切替中の 2 組の filter と出力長の扱いが増え、縮むのは最大でも 1,044 frames（約 22ms）
- 却下: 出力が閾値を下回るまで流す案。長さを `timing` で先に報告できない

### D7. reverb は軽量なアルゴリズムで、tail を打ち切る
静的な初期反射パターン 1 種と残響 tail を分け、tail は上限 2 秒、最後の 200ms を fade して打ち切る（#11）。初期 OFF。IR の追加配布はしない。
残響 tail は 4〜8 本の FDN（Feedback Delay Network）、初期反射は別の tap delay で作る。
実装時の判断（要レビュー。値は試聴していない）:
- 出力は dry に wet の量を足す。dry は下げない
- 初期反射は左右 4 本ずつの tap（約 7〜42ms）。FDN は 4 本（1433、1601、1867、2053 frames）を Hadamard 行列で混ぜる。60dB の減衰は 1.2 秒
- 打ち切りは「reverb への入力が完全な 0 になってから 2 秒」で、最後の 200ms を直線で fade する。offline の tail は 2 秒ちょうど。live でマイクの雑音がある間は、打ち切らずに減衰を続ける
- 却下: 応答を常に 2 秒で打ち切る案。IIR の FDN では入力ごとの応答を分けて切れず、FIR の畳み込みは費用が大きい
- 却下: Schroeder/Freeverb 型（金属的な響きが出やすい）

### D8. preset schema v1
フィールドは id/name/schema_version/position/trajectory/eq/reverb/master_gain_db（#11）。未知の version、非 finite、範囲外は拒否する。録音パスとデバイス ID は含めない。同梱 preset の値を聴感評価で変えるときは version を上げる。
trajectory は E-02 の軌跡 schema v1 を preset JSON の中に埋め込む。preset 1 ファイルで再現できるようにする。
Orbit の軌跡は、仰角 0°、距離 1m で、正面→右→後ろ→左の時計回りに 8 秒で 1 周する。
- 却下: 別ファイルの軌跡を参照する案（preset が単体で再現できない）

### D9. エフェクトの CPU 予算は block 時間の 25%
HRTF を除いたエフェクト全体の 1 block の処理時間は、最悪値で block 時間（256 frames = 5.333ms）の 25%（約 1.33ms）以下とする。#10 にエフェクトの CPU の数値がないため、この change で定める。reverb ON を含めて測り、超えたら記録して ADR で目標を変えるか改善する。
- 却下: HRTF を含む chain 全体で 50%、測ってから決める案

### D10. input gain と master gain は -60〜0dB（実装時の判断、要レビュー）
#11 は input gain と master gain の範囲を定めていない。増幅をしない保守的な範囲として、`vc-render` の出力ゲイン（E-01）と同じ -60〜0dB にし、同じ型 `GainDb` を使う。chain の既定はどちらも 0dB。
- 却下: 正のゲインを許す案。入力が 1 を超え、HRTF に渡す前の制限が要る

### D11. 距離 gain は HRTF の processor が掛ける（実装時の判断、要レビュー）
距離 gain は E-02（#9）が HRTF の processor に実装していて、空間化の出力に掛ける（Steam Audio と試験用の代替の両方）。chain には段を足さず、位置（`Params`）をそのまま processor に渡すので、1 回だけ掛かる（`distance_gain_is_applied_once_through_the_chain` が 1m と 2m の比で確かめる）。D3 の「HRTF の前」とは掛ける場所が違う。距離が一定の間は線形なので同じ結果になるが、距離が変わる block の境界では、HRTF に残った前の block の応答にも新しい gain が掛かる。
- 却下: chain に距離 gain の段を作る案。E-02 の実装と重複し、二重に掛かる

### D12. chain の配線（実装時の判断、要レビュー）
ファイル変換は `render_file_with_chain` が chain を使う。`vc-render` の引数からの指定は、どの Issue にもないので足さない（引数のない `render_file` は E-01 のまま）。ライブは `live-audio` の DSP worker が chain を `AudioProcessor` として block ごとに呼ぶ（D17）。limiter を外す設定は持たない。
- 却下: `vc-render` の既定の経路を chain に置き換える案。E-01 の出力と `limited_samples` の意味が変わる

### D13. HRTF の前の余裕（実装時の判断、要レビュー）
`AudioProcessor` の入力は `[-1, 1]` で、EQ のブーストで mono はこれを超える。chain は HRTF に渡す前に 1/8 にして、後で 8 倍に戻す。EQ のインパルス応答の絶対値の和は 4 未満（テストで確認）なので、収まる。HRTF は線形で、8 は 2 の冪なので、結果は変わらない。
- 却下: HRTF の前で clip する案。EQ を上げるほど歪む
- 却下: processor の入力の範囲を広げる案。#17 の契約を変える

### D14. 近接感の比較（実装時の判断、要レビュー）
比較用の WAV は `proximity_poc` で作り、左右をまとめた実効値で音量を揃える。平坦でない EQ は tail の分だけ出力が長いので、短い出力の末尾を無音で一番長いものに揃えてから測り、同じ長さで書き出す。E-02 の距離 gain は 0.2m と 1m がどちらも 1 倍で、音量も揃えるので、比較で残る差は EQ だけである。試聴の記録は `docs/spikes/proximity-poc.md`（未実測）。
- 却下: 0.2m で増幅する距離 gain を足す案。E-02 の確定仕様（増幅しない）を変える

### D15. preset の読み込みの細部（実装時の判断、要レビュー）
- schema にないフィールドは拒否する（録音パスやデバイス ID が紛れ込まないように）
- `id` と `name` は空を拒否する
- `master_gain_db` の範囲は D10 の -60〜0dB
- `trajectory` は `null`、省略、または軌跡 schema v1 の object。object は元の文字列のまま `trajectory` crate の `Trajectory::parse` に渡し、エラーの位置は `trajectory.keyframes[1].time_s` のように preset の中の位置にする
- 軌跡がある preset の音源の位置は軌跡に従う。`position` は schema の必須のフィールドとして検査して保つが、再生には使わない
- 書いて読み直したときにキーの時刻（f64）が変わらないように、`serde_json` の `float_roundtrip` を使う。feature は統合されるので、preset を含むビルドでは軌跡 JSON の読み込みも同じ丸めになる
- 却下: 軌跡を読み捨てる案。保存した preset の動きが黙って失われる

### D16. 同梱 preset の位置と版（実装時の判断、要レビュー）
- Whisper、Tapping、Brushing の位置は #11 と Issue にないので、`vc-render` の既定の正面（方位 0°、仰角 0°、距離 1m）にする
- #11 の「聴感評価を踏まえた変更は version 更新」は、schema に preset の版のフィールドがないので、`id` の末尾（`builtin.whisper.v1`）を上げる
- Orbit は、0、2、4、6、8 秒に方位 0、90、180、270、360°（仰角 0°、距離 1m）のキーを持つ。方位は右が正なので、増える向きが時計回りになる。`position` は正面にする
- Orbit は全キーが入力の終端以下という E-02 の検査を受けるので、8 秒より短い入力は拒否される。入力に合わせた繰り返しや伸縮はしない
- サンプル WAV はリポジトリに置かず、`render_presets` で固定 seed の雑音（8 秒）から作る
- 却下: schema に版のフィールドを足す案。#11 の確定したフィールドにない

### D17. ライブ経路の配線と音量の整理（実装時の判断、要レビュー）
- worker の factory は HRTF の processor を作り、worker がそれを必ず `Chain` に入れる。ライブ経路は chain を迂回できない
- input gain、EQ、master gain は E-03 の一括 snapshot（`Settings`）に載せ、worker が block の先頭で chain の `set_*` を呼ぶ。範囲は `GainDb` と `EqSettings` の型が制御側で保証する
- 従来の `Settings.gain`（線形 0〜1、HRTF の後）は廃止し、chain の master gain（-60〜0dB、limiter の直前）に一本化する。無音にする手段はミュート。音量を下げると limiter の働きも減る
- reverb の wet は開始時の設定（`PipelineConfig::reverb`）で、変えるにはライブ経路を開始し直す（D4）
- EQ の crossfade（20ms）の途中で届いた EQ は、D4 のとおり crossfade の終了後に移り始める。このときだけ、同じ snapshot の位置とゲインより EQ の開始が最大 20ms 遅れる
- 却下: `gain` を残して master gain を 0dB に固定する案。chain の master gain が使われず、preset の `master_gain_db` をそのまま渡せない
- 却下: `gain` を limiter の後の monitor 音量として残す案。同じ役目の音量が 2 つになる。monitor の音量を求める Issue はない
- 却下: `gain` の線形値を dB に換算して master gain にする案。0 を表せず、範囲の扱いが 2 通りになる
- 却下: factory が `Chain` を作る案。chain でない processor も渡せて、順序の固定を型で保てない

## Risks / Trade-offs

- limiter の lookahead 240 frames（5ms）が live の E2E 遅延に加わる。E-03 の目標 p95 30ms に収まらない可能性がある
- reverb ON で処理費用が増える。#10 の性能条件を再評価する
- 過度なコンプレッションは ASMR の小音量ディテールを潰す。limiter は ceiling 付近だけで働くよう保守的にする
- 近接感は距離 gain と EQ の演出で、1m 未満の物理的な近接 HRTF は再現しない。UI と文書でそう示さない

## Open Questions

なし（すべて Decisions に反映した）。
