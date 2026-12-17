## ADDED Requirements

### Requirement: 近接感の評価
システムの評価は、距離 gain と EQ による近接感の演出を、左右耳元（方位 ±90°、距離 0.2m）で聴感比較しなければならない（SHALL）。1m 未満で物理的な近接 HRTF が再現できると表示してはならない（MUST NOT）。

#### Scenario: 耳元の比較記録
- **WHEN** 左右耳元の設定で試聴比較を行う
- **THEN** 音量を揃えた比較の結果と限界が記録に残る

### Requirement: ノイズ除去の Spike
システムの評価は、ゲートの自前 PoC と無処理を比較し、アーティファクトと CPU コストを記録しなければならない（SHALL）。ノイズ除去を製品の chain に入れてはならない（MUST NOT）。AI モデルや外部のノイズ除去 SDK を追加してはならない（MUST NOT）。

#### Scenario: 比較の記録
- **WHEN** Spike を終える
- **THEN** 採否とその根拠が記録に残り、製品の依存は増えていない

### Requirement: コストと限界の記録
システムの評価は、reverb OFF/ON の tail 長と処理費用、各エフェクトの CPU と追加遅延を測り、#10 の性能条件と比べて記録しなければならない（SHALL）。HRTF を除くエフェクト全体の 1 block の処理時間は、最悪値で block 時間（256 frames、5.333ms）の 25% 以下を目標とする。

#### Scenario: reverb の費用
- **WHEN** reverb OFF と ON で同じ入力を処理して測る
- **THEN** tail 長、block あたりの処理時間、#10 の条件との比較が記録に残る
