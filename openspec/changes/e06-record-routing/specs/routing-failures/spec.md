## ADDED Requirements

### Requirement: 録音の失敗の扱い
システムはディスク満杯、書込権限の拒否、queue overrun、デバイス切断で録音を止め、可能なら `.partial.wav` として確定し、原因と保存済み frames を UI に通知しなければならない（SHALL）。ディスク障害だけならライブ処理を続けなければならない（SHALL）。

#### Scenario: ディスク満杯
- **WHEN** 録音中にディスクが満杯になる
- **THEN** UI の表示と残った `.partial.wav` の frames が一致し、ライブ処理は続く

#### Scenario: 書込権限の拒否
- **WHEN** 書き込めない場所を出力先にする
- **THEN** `permission_denied` が返り、ファイルは作られない
