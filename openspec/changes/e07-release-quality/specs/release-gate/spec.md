## ADDED Requirements

### Requirement: release checklist
`docs/release/CHECKLIST.md` から CI 結果、60 分ログ、E2E p50/p95/max、聴感評価票、対応 OS 表、署名/公証結果を辿れなければならない（SHALL）。未実測・未署名・条件未確認の項目を合格としてはならない（MUST NOT）。

#### Scenario: 未署名
- **WHEN** notarization が未実施
- **THEN** checklist の該当項目は保留で、v1.0 は公開しない

### Requirement: version と公開
アプリと CLI の version を揃え、GitHub Releases へ手動承認付きで公開しなければならない（SHALL）。自動更新と App Store 配布は行わない。

#### Scenario: version の不一致
- **WHEN** tauri.conf.json と CLI の version が違う
- **THEN** リリース判定は通らない

### Requirement: checklist の機械検査
CI は差分によらず、アプリと CLI の version の一致と、checklist の項目、状態、証拠のリンクを検査しなければならない（SHALL）。「合格」の項目は証拠のリンクを持ち、リンク先のリポジトリの節に未実測、未署名、未確認、未取得、未実施が残っていてはならない（MUST NOT）。リリース判定の検査は、全項目が合格でなく、または配布する素材に未確認があるとき失敗しなければならない（SHALL）。

#### Scenario: 未実測を合格にする
- **WHEN** 証拠の節に「未実測」が残る項目を合格にする
- **THEN** 検査が失敗する

#### Scenario: 項目の削除
- **WHEN** checklist から必須の項目の行を消す
- **THEN** 検査が失敗する

#### Scenario: docs だけの変更
- **WHEN** checklist だけを変える pull request を作る
- **THEN** CI が checklist を検査する
