# 60 分 soak と停止・切断・スリープ復帰（#104）

`e07-release-quality` の resource-soak と design D3。基準実機は Apple Silicon Mac、有線入出力、48kHz。**基準実機の結果はすべて未実測**。

## 合格の条件

| 条件 | 判定 |
| --- | --- |
| crash = 0 | 終了コードと OS のクラッシュの記録で人が確かめる。`soak` が表を出さずに終わったら失敗 |
| warm-up（既定 60 秒）後のドロップアウト = 0 | `soak` が判定する（両 ring の overflow と underflow の回数） |
| 終了時の状態が Running | `soak` が判定する |
| 5 分から 60 分までの RSS の増加 ≦ 20MiB | `soak` が、5 分の読み取りと終了時の読み取りの差で判定する |

60 分に満たない実行は、失敗がなければ「未判定」になる（終了コード 0 だが合格ではない）。不合格は終了コード 1。

RSS は、終了時に残った増加と、途中で増えて戻った分（最大と終了時の差）を分けて出す。残った増加が上限を超えたら、5 分ごとの推移で増え続けているかを見て、原因を直すか ADR で判定する。それまで gate は保留する。継続するリークかどうかの自動の判定はしない。

## 手順（基準実機）

1. `resource-usage.md` の手順の 1〜3 を行う。自動のスリープを切る。
2. bash で実行する: `STEAM_AUDIO_SDK_DIR=... cargo run --release -p live-audio --features steam-audio --example soak -- <入力id> <出力id> 60 60 2>&1 | tee soak.log; echo "exit=${PIPESTATUS[0]}"`
3. 表（判定、RSS の推移、CPU と headroom）と終了コードを「結果」に貼る。
4. 「コンソール」のクラッシュレポートに `soak` がないことを確かめる。

## 停止/開始、切断、権限拒否、スリープ復帰

自動の確認は fake の機器と仮想時間で行う（`cargo test -p live-audio --test safety`）。実機の OS の挙動は確かめられない。

| 項目 | 自動の確認 |
| --- | --- |
| 停止/開始 20 回 | `twenty_stop_start_cycles_go_through_every_state`、`twenty_stop_start_cycles_with_a_real_worker_thread` |
| 切断と再接続 | `a_disconnected_output_stops_muted_and_does_not_resume_on_reconnect`、`rate_change_route_change_and_permission_loss_stop_the_session` |
| 権限拒否 | `denied_permission_never_reaches_running` |
| スリープ復帰（時刻が飛び、callback がない） | `a_gap_without_callbacks_stops_muted_and_does_not_resume` |

実機では `live_monitor`（`e03-live-device-checks.md` の実行例）を使う。

| 項目 | 操作 | 期待 |
| --- | --- | --- |
| 停止/開始 20 回 | `soak -- <入力id> <出力id> 1 10` を 20 回続けて実行する | 20 回とも終了コード 0 で、クラッシュがない |
| 切断 | `live_monitor` の実行中にヘッドホン、次の実行でマイクを抜き、挿し直す | Faulted になって原因が出る。挿し直しても再生しない |
| 権限拒否 | OS の設定でマイクの権限を外して開始する | Running にならない。無音の入力で Running になるなら、そのとおり記録する |
| スリープ復帰 | `live_monitor` を `unmute` で実行中に Mac をスリープし、30 秒後に復帰する | 音が自動で戻らない。戻ったら不合格として記録する |

20 回を 1 つの process で行う実機の手順はない。同じ process での繰り返しは自動の確認だけが扱い、アプリからの操作は E-05 の後に行う。

### スリープ復帰で未確認のこと

無進捗の監視は、呼び出し側が渡す時刻と callback の回数を比べる。仮想時間で確かめると、時刻が飛んでも、次の周回の前に callback が再開していれば Running のままで、Unmute した音は鳴り続ける。また、Rust の `Instant` がスリープの時間を含むかは規定されておらず（標準ライブラリの文書）、含まなければ時刻は飛ばない。実機の OS が stream のエラーを返さない場合、復帰後に自動で音が戻る可能性がある。上の実機の確認で確かめる。

## 結果

### 基準実機

| 項目 | 実施日 | 機器 / OS / commit | 結果 |
| --- | --- | --- | --- |
| 60 分 soak（crash、dropout、状態） | 未実測 | 未実測 | 未実測 |
| 5 分からの RSS の増加 | 未実測 | 未実測 | 未実測 |
| 停止/開始 20 回 | 未実測 | 未実測 | 未実測 |
| ヘッドホンの切断と再接続 | 未実測 | 未実測 | 未実測 |
| マイクの切断 | 未実測 | 未実測 | 未実測 |
| 権限拒否 | 未実測 | 未実測 | 未実測 |
| スリープ復帰 | 未実測 | 未実測 | 未実測 |

### 参考値: 開発用の container（基準実機ではない）

`soak --fake 60 60`（2026-12-23）。fake の機器を 10ms ごとに呼び、本物の worker の thread と Steam Audio 4.8.1 の HRTF、reverb OFF の chain を通した。実際の音声機器と OS の音声 API は通っていない。ほかの作業が同じ 4 CPU で動いていた（load average は開始時 5.26、終了時 3.51）。

**判定は不合格（ドロップアウト 4 回）**で、終了コードは 1 だった。クラッシュはなく、終了時の状態は Running。

| 項目 | 値 |
| --- | --- |
| OS / CPU / RAM | Ubuntu 24.04.5 LTS（container） / Intel Xeon @ 2.30GHz、論理 4 core / 16087 MiB |
| commit | `acff87e` に #74、#103、#104 の未 commit の変更を加えた tree |
| 実行した時間 | 3600 秒 |
| 60 秒より後のドロップアウト | 4 回（出力側の underflow。1080〜1140 秒と 1920〜1980 秒の間に 2 回ずつ） |
| 5 分からの RSS | 起点 25712 / 終了 25856 / 最大 25856 KiB（残った増加 144 KiB、戻った増加 0 KiB） |
| CPU 使用率（1 core = 100%） | 3.0% |
| 入力 / 出力の queue 深さ | 160-735 / 96-1440 frames |
| 最悪 block 時間 / headroom | 6.232 ms / -16.8% |

5 分ごとの RSS（KiB）: 25712、25728、25740、25764、25776、25792、25796、25804、25824、25824、25856、25856（300 秒から 3600 秒）。増加は小さいが、1 時間の中で単調に増えている。継続するリークかどうかは、この長さでは判断していない。

同じ区間で最悪 block 時間が block の時間（5.333ms）を超えていた。この実行では thread の待ち時間を記録していない。

#### 切り分け（同じ container、2026-12-23）

CPU の取り合いの影響を見るため、OS が thread を待たせた時間（`/proc/<pid>/task/*/schedstat`）を 1 秒ごとに記録しながら、条件を変えて実行した。コードは #104 の PR の内容。

| 項目 | ほかの作業なし、60 分 | 計算だけの process 8 個と同時、5 分 |
| --- | --- | --- |
| 判定 | 合格 | 不合格 |
| 60 秒より後のドロップアウト | 0 | 1 |
| 5 分からの RSS の増加 | 108 KiB | 未測定 |
| 最悪 block 時間 / headroom | 3.651 ms / 31.5% | 0.662 ms / 87.6% |
| DSP worker の実行待ち（1 秒あたりの中央値 / 最大） | 0.3 / 8.3 ms | 33.5 / 55.5 ms |

CPU の取り合いがあると、block の処理が短くてもドロップアウトが起き、取り合いがなければ 60 分で 0 回だった。最初の実行の不合格も同じ原因と考えられるが、その実行の待ち時間は記録がないので断定しない。worker の優先度は上げていないので、基準実機でもほかのアプリの負荷で起きる可能性がある。基準実機で起きれば、原因を直すか ADR で判定する。
