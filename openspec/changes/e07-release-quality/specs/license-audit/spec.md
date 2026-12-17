## ADDED Requirements

### Requirement: license 台帳
SDK 本体、内蔵 HRTF、追加 HRIR、音源、アイコン、ライブラリごとに URL/tag/hash/利用条件/同梱 notice を台帳に記録しなければならない（SHALL）。`THIRD_PARTY_NOTICES` は配布する実ファイルと一致しなければならない（SHALL）。

#### Scenario: 素材の追加
- **WHEN** 配布物に新しい素材を入れる
- **THEN** 台帳と notice に同じ素材が載る
