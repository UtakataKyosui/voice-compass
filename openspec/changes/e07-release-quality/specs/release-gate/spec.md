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
