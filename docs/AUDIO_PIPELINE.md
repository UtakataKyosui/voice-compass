# オーディオパイプライン設計（PCM / API 契約）

Issue #17（Epic #7、Phase 0）の確定仕様。オフライン WAV 変換と `cpal` によるライブ処理が同じ DSP コアを使うために、PCM の表現、フレーム境界、パラメータ更新の契約を固定する。

- この文書を #8（E-01 の型設計）と #19（FFI PoC）の正本とする。
- 実装本体（FFI、cpal、WAV、ASMR プリセット、GUI）はこの文書の対象外。
- 座標系は #9 の定義に従う。ここで再定義はしない。

## 1. 用語と PCM 規約

| 項目 | 規約 |
|---|---|
| サンプルレート | 48,000 Hz 固定（MVP） |
| サンプル型 | `f32` |
| 入力 | mono（1ch） |
| 出力 | stereo（2ch）。チャンネル順は L, R |
| 値域（入力） | finite かつ `[-1.0, 1.0]` |
| 値域（DSP 中間） | 1 を超えてよい。最終段の sample-peak guard で `[-1.0, 1.0]` に制限する |
| 時間の単位 | 秒（`f32`/`f64`）、サンプル（frame 数） |
| 距離・角度の単位 | m、deg |
| 座標系 | #9 に従う。+X 右、+Y 上、-Z 正面 |

### 長さの単位

「frames」は 1 チャンネル分のサンプル数を指す。次の 3 つを混同しない。

- `frames`: 時間軸上の位置数。mono の slice 長はこれと一致する。
- bytes: メモリ上のバイト数。`frames * size_of::<f32>()`（1ch あたり）。
- interleaved 総サンプル数: stereo では `frames * 2`。

DSP の各 slice の長さは常に `frames` で数える。左右合計の sample 数や bytes を `frames` として渡さない。

### バッファレイアウト

- DSP 内部は planar に固定する。入力は `&[f32]`（mono）、出力は左右別々の `&mut [f32]`。
- interleaved は WAV と cpal の境界だけで使い、その場で planar に変換する。
- Steam Audio（SDK）へ渡すときのレイアウト変換は FFI アダプタの中に閉じる。SDK 固有の HRTF バッファ形式、`IPLAudioBuffer`、SOFA などの型を、一般 API（`AudioProcessor` とその周辺）に出さない。

## 2. 責務と所有権

```text
AudioSource ──(mono planar)──> AudioProcessor ──(stereo planar)──> AudioSink
   WAV読込 / cpal入力             DSP worker が独占所有              WAV書出 / cpal出力
```

| 役 | 責務 | 所有するもの |
|---|---|---|
| `AudioSource` | mono の PCM を供給する。WAV 読込、cpal 入力 callback から ring buffer 経由。長さは不定 | 入力 buffer、デコーダ状態 |
| `AudioProcessor` | mono → stereo の変換。HRTF とパラメータ適用、最終 guard | SDK ハンドル、内部履歴と tail |
| `AudioSink` | stereo の PCM を受けて出力する。WAV 書出、cpal 出力 callback へ ring buffer 経由 | 出力 buffer、エンコーダ状態 |

所有権の規則は次のとおり。

1. SDK のハンドルは DSP worker（1 スレッド）が独占する。UI や IO callback から SDK を直接呼ばない。
2. Tauri IPC はこの層へ直接混入させない。IPC ハンドラは `Params` のスナップショットを更新するだけで、DSP を呼ばない。
3. エラーは `Result` で返す。panic しない。SDK のエラーはコード付きのエラーに変換する。入力の検査（slice 長、finite、値域、`Params`）は `process` の先頭で SDK 呼出し前に行う。`AudioError.frame` には block 内の index を入れ、offline の renderer が block の開始位置を足して入力 timeline 上の位置にする。
4. 診断の詳細文字列は非 RT 側で組み立てる。RT スレッドでは `ErrorCode` だけを記録する。

### ライフサイクル

```text
Created ──prepare──> Prepared ──process*──> Running ──flush*──> Flushed
                        ^ ^                   │ │                  │
                        │ └───── reset ───────┘ │                  │
                        └──────── reset ────────┼──────────────────┘
                                                │ process/SDK エラー（live）
                                                v
                                             Faulted ──reset──> Prepared
```

- `prepare(sample_rate, block_frames)` で確保と初期化を行う。`Created` からだけ呼べる。`rate != 48000` は `UnsupportedFormat`、`block_frames == 0` は `InvalidParameter`。他の状態からの呼出しは `InvalidState`。
- `prepare` 前の `process` / `flush` / `reset` は `InvalidState`。
- `process` は `Prepared` / `Running` で呼べる。成功すると `Running` になる。`Flushed` と `Faulted` での `process` は `InvalidState`。
- `flush` は `Prepared` / `Running` / `Flushed` で呼べる。`Prepared` で呼ぶと `valid_frames = 0` と `Complete` を返す（`process` 前に flush しても tail はない）。最初の呼出しで `Flushed` になる。
- `flush` の完了後に再度 `flush` すると、`valid_frames = 0` と `Complete` を返す（エラーにしない）。
- `reset` で履歴と tail を消去し、`Prepared` に戻る。レートと block は維持する。`Faulted` からの復帰もこれで行う。
- 同一インスタンスの途中でレートと block は変更できない。変更するときは停止（インスタンスを破棄）して、新しいインスタンスを `prepare` する。
- `Faulted` は live で process が `Err` を返した後の状態。offline は最初の `Err` で処理全体を中止するため、`Faulted` を使わず呼出し側が破棄する。

### ブロック長

| 用途 | `block_frames` |
|---|---|
| offline（PoC） | 1024 |
| live（初期値） | 256 |

live のブロック長はレイテンシ計測の結果で見直してよい。見直しても契約は変わらない。

## 3. Rust のインターフェース例

実装者がケース分けできるように、概念を型で示す。名前は #8 で最終化してよいが、契約（長さ、エラー、状態）は変えない。

```rust
/// 標準エラー。診断詳細は非RT側で文字列化する。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    UnsupportedFormat, // rate / ch が MVP 規約外
    InvalidParameter,  // 空入力、範囲外のパラメータ、block_frames=0 など
    InvalidState,      // prepare 前、flush 開始後の process など
    BufferLength,      // slice 長が block_frames と不一致
    NonFiniteSample,   // NaN / Inf / abs > 1 の入力
    BackendFailure,    // SDK のエラー（コード付きで包む）
}

#[derive(Debug)]
pub struct AudioError {
    pub code: ErrorCode,
    /// offline の位置付きエラー用。frame 番号（入力 timeline 上）。
    pub frame: Option<u64>,
    /// SDK 由来のコード。診断用。
    pub backend_code: Option<i32>,
}

/// block 先頭でスナップショット適用されるパラメータ。
/// 全 field が finite であること。`elevation_deg` は [-90, 90]、`distance_m` は [0.1, 10] m。
/// processor は左右の両チャネルに振幅ゲイン min(1, 1/distance_m) を掛ける（#9）。
/// `azimuth_deg` は finite なら任意で、内部で正規化する。違反は `InvalidParameter`。
#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub distance_m: f32,
    // 座標は #9（+X右 / +Y上 / -Z正面）。
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlushStatus {
    Complete,
    Remaining,
}

pub struct FlushResult {
    pub valid_frames: usize, // 0..=block_frames
    pub status: FlushStatus,
}

/// 補償可能な遅延と tail を明示する。
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// 純粋遅延。出力の先頭 L frames は捨てる。
    pub latency_frames: usize,
    /// 論理入力終端の後に続く有効な応答。
    pub tail_frames: usize,
}

pub trait AudioProcessor {
    fn timing(&self) -> Timing;

    /// 確保と初期化。途中で再呼出しする場合は停止して再 prepare。
    fn prepare(&mut self, sample_rate: u32, block_frames: usize) -> Result<(), AudioError>;

    /// mono.len() == left.len() == right.len() == block_frames。
    /// 成功時は block_frames 分を left/right に書く。
    fn process(
        &mut self,
        mono: &[f32],
        left: &mut [f32],
        right: &mut [f32],
        params: &Params,
    ) -> Result<(), AudioError>;

    /// 最大 block_frames を left/right に書く（呼出側 buffer）。
    fn flush(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<FlushResult, AudioError>;

    /// 履歴と tail を消去し、Prepared に戻す。
    fn reset(&mut self) -> Result<(), AudioError>;
}

pub trait AudioSource {
    /// 最大 out.len() frames を mono で書く。戻り値は書いた frames（0 は終端）。
    fn read(&mut self, out: &mut [f32]) -> Result<usize, AudioError>;
}

pub trait AudioSink {
    /// left/right は同じ長さ。
    fn write(&mut self, left: &[f32], right: &[f32]) -> Result<(), AudioError>;
}
```

## 4. ブロックと不定長入力

Source が返す長さは不定でも、DSP は固定の `block_frames` だけを受け取る。

```text
Source chunk(不定)    : |--300--|-----1500-----|--40--| ...
                              │ 蓄積（FIFO）
                              v
固定 block 切出し      : |   1024   |   1024   |  残り  |
                              │         │         └ 最終 block のみゼロ padding
                              v         v
process(mono[1024]) → left[1024], right[1024]
                              │
                              v 論理 timeline に戻して L / T で切り出す
```

- 入力 FIFO は block が満ちるまで蓄積する。不足分のゼロ埋めは最終 block だけに限る。
- 論理入力フレーム数 N を必ず保持する。出力 timeline の切り出しに使う。

### サンプル数の契約

| 操作 | 入力 | 出力 |
|---|---|---|
| `AudioSource::read(out)` | `out.len()` frames | 0..=`out.len()` frames を書く。戻り値が `out.len()` 未満でも終端とは限らない（0 だけが終端）。`out.len()` を超えて書かない |
| `AudioProcessor::process` | mono / left / right の長さがすべて `block_frames` | 成功時に left / right へちょうど `block_frames` frames |
| `AudioProcessor::flush` | left / right の長さがともに `block_frames` | 先頭 `valid_frames`（0..=`block_frames`）だけが有効。残りは未定義なので読まない |
| `AudioSink::write` | left / right の長さが等しい | 長さ不一致は `BufferLength` |
| offline 全体 | 論理入力 N frames | preserve は `N + T`、trim は `N` frames |

### 総処理遅延

- offline: 出力 timeline の先頭 L frames を除くので、入力と出力の時間軸は揃う。遅延は残らない。
- live: 入力から出力までの総遅延は `L + block_frames`（block が満ちるまでの蓄積）＋ ring buffer の滞留 ＋ cpal の入出力 buffer。live は L を捨てられないので遅延としてそのまま残る。
- 例（live、`block_frames = 256`、`L = 128`）: `128 + 256 = 384 frames`（8.0 ms）に ring と cpal の分が加わる。ring の滞留は 1〜2 block（5.3〜10.7 ms）を目安にする。実測は #19 以降で行い、見直してよい。

## 5. L / T / padding の定義

| 記号 | 意味 |
|---|---|
| N | 論理入力フレーム数（padding を含まない） |
| B | `block_frames` |
| P | padding 後に process へ渡した総フレーム数。`P = ceil(N / B) * B` |
| L | `latency_frames`。補償可能な純粋遅延 |
| T | `tail_frames`。論理入力終端後の有効応答 |

出力の扱いは次のとおり。

- process と flush を合わせた出力ストリームを 1 本に連結し、論理出力 `y[k] = stream[k + L]` とする（先頭 L frames を除く）。
- `preserve`: `y[0 .. N + T]` を返す（長さ N + T）。
- `trim`: `y[0 .. N]` を返す（長さ N）。
- processor は N を知らない（最終 block の有効長も渡されない）。そのため flush の完了は P を基準に定義する。processor は process と flush を合わせたストリームが `L + P + T` frames に達した時点で `Complete` を返す。
- renderer は N を保持し、ストリームの必要長 `L + N + T`（preserve）または `L + N`（trim）を自分で計算する。process が出した P frames で足りなければ flush を呼び、必要長に達した時点で flush を打ち切って残りを捨てる。`Complete` を待つ必要はない。必要長は常に `L + P + T` 以下なので、`Complete` より先に足りなくなることはない。
- padding 由来の余分な無音は出力しない。切り出しは P ではなく N を基準にする。
- SDK の padding 分を丸ごと捨てると、本来の tail を失う。tail は padding 区間に重なって出力されるため、P 基準ではなく N 基準で切る。tail の二重計上もしない。
- tail は振幅 threshold で打ち切らない。SDK の状態、または定義済みの長さ T を使う。
- 空入力（N = 0）は tail として出力しない。renderer が `InvalidParameter` にする。
- HRTF のみの構成では、flush 上限を 2 秒（96,000 frames）とする。この範囲で `Complete` にならなければ `BackendFailure` として DSP エラーにする。
- 共通 DSP chain（`crates/effects` の `Chain`、E-04）は、`latency_frames` を HRTF の L に limiter の lookahead 240 を足した値、`tail_frames` を HRTF の T に、EQ が平坦でなければ 1,044 frames、reverb が ON なら 2 秒（96,000 frames）を足した値にする。offline の flush の上限は 200,000 frames。
- ライブの DSP worker も同じ `Chain` を通す。live は L（limiter の 240 を含む）を捨てられないので、そのまま遅延になる。出力側の ring の値は master gain と limiter の後、出力 callback のミュートの前である。
- 録音はこの位置で分岐する。DSP worker は block ごとに同じ値を出力の受け口（`live_audio::OutputTap`）にも渡し、`live-capture` が録音専用の queue（`live-record`、96,000 frames）へ積む。ミュートと Unmute の ramp は録音に掛からない。受け口の付け外しは bounded SPSC で行い、worker は受け口を破棄せず制御側へ返す（e06-record-routing の D10、#99）。
- 録音の操作はデスクトップシェル（`src-tauri`、feature `live`）が受ける。Live の制御 thread が `live-capture` の `Recorder` を持ち、command `start_recording` と `stop_recording` で始めて止め、結果を event `recording_state` で UI に返す。ファイル名と分割は `live-record` が決める（[アーキテクチャ](ARCHITECTURE.md#デスクトップシェルと-ui-の境界)、e06-record-routing の D11）。

### 具体例

`B = 1024`、`L = 128`、`T = 2000` とする。

| N | P | preserve の出力長 | trim の出力長 | 必要ストリーム長 `L+N+T`（preserve） | flush で足す frames（preserve） |
|---|---|---|---|---|---|
| 1 | 1024 | 2001 | 1 | 2129 | 1105 |
| 1023 | 1024 | 3023 | 1023 | 3151 | 2127 |
| 1024 | 1024 | 3024 | 1024 | 3152 | 2128 |
| 1025 | 2048 | 3025 | 1025 | 3153 | 1105 |

N = 1025 の流れを詳しく書く。

1. block 1 に入力 1〜1024 を、block 2 に入力 1025 と 1023 frames のゼロを渡す（P = 2048）。
2. process が出したストリームは 2048 frames（index 0〜2047）。
3. 必要長は 3153 frames なので、不足は 1105 frames。renderer は flush を 2 回呼ぶ。1 回目も 2 回目も 1024 frames で `Remaining` を返し、ストリームは 4096 frames になって必要長を超える。renderer はここで flush を打ち切る。processor 側の完了点は `L + P + T = 128 + 2048 + 2000 = 4176` frames なので、最後まで呼べば 3 回目が 80 frames で `Complete` になる。N = 2048 で末尾 1023 frames が本物の無音の入力でも processor への呼出しは同じになり、違いは renderer が N から計算する必要長（`128 + 2048 + 2000 = 4176` frames）にだけ現れる。
4. ストリーム index `128 .. 128 + 1025 + 2000 = 3153` を切り出す。preserve の出力長は 3025。
5. trim なら index `128 .. 1153` で 1025 frames。flush は不要（ストリームは 2048 frames 出ており、1153 以下で足りる）。

flush は「足りないとき」だけ呼ぶ。足りているときは呼ばないか、呼んでも結果を捨てる。必要長に達したら `Complete` 前でも打ち切ってよく、そのインスタンスは次に使う前に `reset` する。`Complete` の後の再 flush は `0 / Complete`。

## 6. パラメータ更新の境界

- パラメータは block 先頭で 1 回だけスナップショットして適用する。block の途中では変わらない。
- 静的な音源方向（オフライン）は、全 block で同じ `Params` を渡す。
- 時間変化するパラメータは `Params` を block ごとに差し替える。processor は渡された値を block 全体に適用し、前の block の値との補間はしない。オフラインのキーフレームには追加の ramp をかけない（#9）。ライブの手動更新は 20ms の ramp を block 先頭で評価する（`spatial_dsp::ramp::PositionRamp`）。方向の切替の平滑化は HRTF エンジン側の処理で、検証は #19。
- offline の renderer は、入力の block `k` の位置を時刻 `k * block_frames / 48000` で評価する。出力は先頭の遅延 L を除くので、その block の位置が効くのは出力の frame `k * block_frames - L` からになる。
- 不正な `Params`: offline は `InvalidParameter` で中止する。live は不正なスナップショットを捨てて直前の値を使い、counter を増やす（`Faulted` にはしない）。
- 所有権: 設定の書き手は UI 側（IPC ハンドラ）、読み手は DSP worker だけ。受け渡しは lock-free な単一スロット（最新値上書き）を使い、DSP 側は mutex を待たない。

## 7. リアルタイム制約

ライブの IO callback と DSP worker では、次を行わない。

- allocation（`Vec` の伸長、`Box`、`String` の生成）
- mutex の待ち
- ファイル IO
- ログ出力（`println!`、`log!`）

```text
cpal 入力 callback ──push(mono)──> [SPSC ring A] ──pop──> DSP worker
                                                              │ process
cpal 出力 callback <──pop(stereo L/R)── [SPSC ring B] <──push──┘
        │
        └ underrun: 無音を出して counter++（ログは非RT側が counter を読んで出す）
```

- ring buffer の容量は `prepare` 時に確保し、frames で数える。初期値は `block_frames * 8`（256 frames なら 2,048 frames、約 42.7 ms）。ring A は mono の `f32`、ring B は planar の L / R を持つ。interleave は cpal の出力 callback が pop しながら行う（固定サイズのコピーだけで、確保しない）。
- cpal の callback が渡す frames は不定で、`block_frames` の倍数とは限らない。ring が境界を吸収し、DSP worker は常に `block_frames` ぶんだけ pop / push する。
- IO callback は ring buffer の push/pop と固定サイズのコピーだけを行う。
- DSP worker は `prepare` 時に確保した buffer だけを使う。
- 入力 ring が不足したら block を埋めない（待たない）。出力 ring が足りなければ無音を出す。
- 異常は `AtomicU32` のコード（`ErrorCode`）で記録し、非 RT スレッドが文字列化する。

## 8. シーケンス図

### 8.1 オフライン（WAV）

```mermaid
sequenceDiagram
    participant R as OfflineRenderer
    participant S as WavSource
    participant P as AudioProcessor
    participant K as WavSink

    R->>S: open / N を確定
    alt N == 0
        R-->>R: InvalidParameter
    end
    R->>P: prepare(48000, 1024)
    loop 各 block (最終 block だけゼロ padding)
        R->>S: read(1024 以下)
        R->>R: 非finite / abs>1 を検査(位置付きエラー)
        R->>P: process(mono, left, right, params)
        P-->>R: block 分の stereo
    end
    loop 足りない間
        R->>P: flush(left, right)
        P-->>R: valid_frames, Complete / Remaining
    end
    R->>R: 先頭 L を除き preserve=N+T / trim=N に切出し
    R->>K: write(left, right)  ※ここで interleave
    R->>P: reset()
```

### 8.2 ライブ（cpal）

```mermaid
sequenceDiagram
    participant CI as cpal 入力 callback
    participant RA as ring A
    participant W as DSP worker
    participant RB as ring B
    participant CO as cpal 出力 callback
    participant UI as UI / IPC

    UI->>W: Params スナップショット更新 (lock-free)
    W->>W: prepare(48000, 256)
    loop 毎 callback
        CI->>RA: push(mono)
    end
    loop 毎 block
        W->>RA: pop(256)
        W->>W: 検査(非finiteなら当該 block 無音化)
        W->>W: block 先頭で Params を snapshot
        W->>W: process(...)
        W->>RB: push(L, R)
    end
    loop 毎 callback
        CO->>RB: pop(L, R)
        Note over CO: 不足なら無音 + counter++
    end
    UI->>W: stop
    W->>W: reset (live は flush しない)
```

live で非 finite（NaN/Inf/abs > 1）を検出したら、該当 block を無音にして `Faulted` へ遷移し、以降の block も無音を出す。復帰は停止 → 再 `prepare` で行う。

## 9. 異常時の挙動

| 事象 | offline | live |
|---|---|---|
| サンプルレートが 48,000 でない | `UnsupportedFormat`（SDK 呼出し前） | 同左（開始前に拒否） |
| チャンネル数が mono/stereo の規約外 | `UnsupportedFormat`（SDK 呼出し前） | 同左 |
| 入力ファイルが mono でない | `UnsupportedFormat`（MVP は downmix しない） | 該当なし（デバイスは mono で開く。開けなければ開始前に拒否） |
| slice 長が `block_frames` と不一致 | `BufferLength`（SDK 呼出し前） | 同左。該当 block を無音にして `Faulted` |
| sink の left / right の長さが不一致 | `BufferLength` | 同左 |
| Source が `out.len()` を超えて返す（余剰） | 契約違反。renderer が `BufferLength` | 該当なし |
| Source が `out.len()` 未満を返す（不足） | 正常。FIFO に蓄積して block を満たす。0 が終端 | 該当なし |
| `Params` が不正 | `InvalidParameter` | 捨てて直前値を使い counter++ |
| 入力 ring A が満杯（overrun） | 該当なし | 入力 callback は新しい frames を捨てて counter++ |
| NaN / Inf | `NonFiniteSample`（frame 位置付き） | 該当 block を無音化し `Faulted` |
| abs > 1 | `NonFiniteSample`（frame 位置付き）で拒否 | 同上 |
| 空入力（0 frames） | renderer が `InvalidParameter` | 該当なし（入力は継続ストリーム） |
| prepare 前の呼出し | `InvalidState` | `InvalidState` |
| flush 開始後の `process` | `InvalidState` | 該当なし（live は flush しない） |
| 入力不足（live の ring A が空） | 該当なし | block を処理しない。出力側は無音 |
| 出力 ring B が満杯 | 該当なし | 新しい block を捨て、counter++ |
| SDK のエラー | `BackendFailure`（SDK コード付き） | 同左。`Faulted` |
| flush が 2 秒で完了しない（HRTF のみ） | `BackendFailure` | 該当なし |

## 10. 境界テストケース（仕様）

実装者が実装前にケース分けできるよう、仕様としてここに列挙する。テストコードは #8 / #19 以降で書く。

| # | 入力 | 期待 |
|---|---|---|
| 1 | 0 frames | renderer が `InvalidParameter` |
| 2 | 1 frame | preserve = `1 + T`、trim = 1、padding 由来の余分な無音なし |
| 3 | 1023 frames | preserve = `1023 + T`、trim = 1023 |
| 4 | 1024 frames | preserve = `1024 + T`、trim = 1024（padding なし） |
| 5 | 1025 frames | preserve = `1025 + T`、trim = 1025（block 2 だけゼロ padding） |
| 6 | 無音入力 | reset 後の出力で abs <= 1e-7 |
| 7 | 最大音量（abs = 1.0） | 受理。最終 peak guard で abs <= 1.0 |
| 8 | NaN / Inf / abs > 1 | offline は拒否（位置付き）、live は無音化して `Faulted` |
| 9 | ch / rate / 長さの不一致 | SDK 呼出し前にエラー |
| 10 | flush 完了後に再 flush | `valid_frames = 0` / `Complete` |
| 11 | reset 後に同じ入力 | 同じ環境で abs 誤差 <= 1e-6 |
| 12 | インパルスを block 先頭 / 末尾に置く | adapter の L / T が実測と一致する（#19 の PoC で検証） |
| 13 | 可変長 chunk（例 300 / 1500 / 40） | FIFO で固定 block に整形され、結果が 1024 一括入力と一致 |
| 14 | prepare 前 / flush 開始後の `process` | `InvalidState` |
| 15 | `process` 前の `flush`（`Prepared`） | `valid_frames = 0` / `Complete` |
| 16 | 不正な `Params`（NaN、`distance_m` が [0.1, 10] の外） | offline は `InvalidParameter`、live は直前値を維持 |
| 17 | live の出力 ring B が不足 / ring A が満杯 | 無音を出す / 入力を捨てる。どちらも counter++ で、待たない |

## 11. #8 と #19 への引き継ぎ

- #8（E-01 型設計）は、この文書の trait、`ErrorCode`、`Timing`、`FlushResult` を出発点にする。
- #19（FFI PoC）は、ケース 12 の方法で adapter の L / T を実測し、この文書の定義に合わせる。HRTF の形式は FFI アダプタの中に閉じ込める。
- block 長の見直し（live）は #8 以降で行ってよいが、契約は変えない。
- 座標と角度の定義は #9 を正本とする。
