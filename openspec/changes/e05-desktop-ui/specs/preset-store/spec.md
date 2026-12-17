## ADDED Requirements

### Requirement: preset の保存と復元
システムは preset を Tauri の app-data 配下の JSON に、一時ファイルへ書いて rename で保存しなければならない（SHALL）。再起動後に保存した preset を読み込めなければならない（SHALL）。

#### Scenario: 再起動後の復元
- **WHEN** preset を保存してアプリを再起動する
- **THEN** 同じ設定値の preset が一覧に出る

### Requirement: 同梱 preset と破損 JSON
システムは同梱 preset を読み取り専用とし、編集には複製を求めなければならない（SHALL）。読めない JSON は隔離し、黙って上書きしてはならない（MUST NOT）。未知の schema version は警告を表示しなければならない（SHALL）。

#### Scenario: 破損 JSON
- **WHEN** 保存先に壊れた JSON がある状態で起動する
- **THEN** そのファイルは隔離され、他の preset は読み込まれ、警告が表示される

#### Scenario: 同梱 preset の削除
- **WHEN** 同梱 preset に delete_preset を呼ぶ
- **THEN** エラーが返り、preset は残る
