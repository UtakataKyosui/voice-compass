## ADDED Requirements

### Requirement: 録音の失敗の扱い
システムはディスク満杯、書込権限の拒否、queue overrun、デバイス切断で録音を止め、可能なら `.partial.wav` として確定し、原因と保存済み frames を UI に通知しなければならない（SHALL）。ディスク障害だけならライブ処理を続けなければならない（SHALL）。

#### Scenario: ディスク満杯
- **WHEN** 録音中にディスクが満杯になる
- **THEN** UI の表示と残った `.partial.wav` の frames が一致し、ライブ処理は続く

#### Scenario: 書込権限の拒否
- **WHEN** 書き込めない場所を出力先にする
- **THEN** `permission_denied` が返り、ファイルは作られない

#### Scenario: queue overrun の通知
- **WHEN** writer が追いつかず queue が満杯になる
- **THEN** 原因 overrun と `.partial.wav` の名前と frames が表示され、残ったファイルと一致し、ライブ処理は続く

#### Scenario: 切断
- **WHEN** 録音中にデバイスが切断される
- **THEN** 中断の原因とともに、ライブ経路の原因（`device_lost` など）と `.partial.wav` の frames が表示される

#### Scenario: header を確定できない
- **WHEN** 停止のときに header を確定できない
- **THEN** `.part.wav` の名前と、確定できなかったことが表示され、保存できた frames に数えない
