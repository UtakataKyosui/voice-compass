## ADDED Requirements

### Requirement: 計測の記録
CPU、メモリ、バッファ、リアルタイム headroom の計測は OS/CPU/RAM/機器/commit とともに `docs/benchmarks/` に記録しなければならない（SHALL）。未測定の項目を合格と書いてはならない（MUST NOT）。

#### Scenario: 記録の項目
- **WHEN** 基準機で計測する
- **THEN** 記録に端末情報と commit が書かれる

### Requirement: 60 分 soak
基準機で 60 分 soak を行い、crash = 0、warm-up 後の dropout = 0、5 分〜60 分の RSS 増加 ≤ 20MiB を目標として記録しなければならない（SHALL）。停止/開始 20 回、デバイス切断、権限拒否、スリープ復帰を試さなければならない（SHALL）。未達なら原因を直すか ADR で判定する。

#### Scenario: RSS 増加
- **WHEN** 60 分後の RSS 増加が 20MiB を超える
- **THEN** allocator の一時増加と継続リークを分けて記録し、解消か ADR まで gate を保留する
