## 1. 録音（live-record、record-export）

- [x] 1.1 `crates/live-record` に録音 queue、writer thread、`.part`/`.partial` の finalize を作る（06-01、#95）
- [x] 1.2 60 分分割と連番名、header 容量の事前確認を作る（06-01、#95）
- [x] 1.3 出力先と上書きの規則、録音の command・event・UI を作る（06-02、#96）

## 2. 経路（audio-routing）

- [x] 2.1 monitor mute と record の分離、Stop/Faulted での finalize、ループの拒否を作る（06-05、#99）
- [ ] 2.2 BlackHole 2ch の実機検証と使えない設定を記録する（06-03、#97）
- [ ] 2.3 `docs/OBS.md` を書き、左右定位の録画で確かめる（06-04、#98）

## 3. 失敗（routing-failures）

- [x] 3.1 ディスク満杯・権限拒否・overrun・切断の扱いと UI 表示を作る（06-06、#100）
