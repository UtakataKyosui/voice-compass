## ADDED Requirements

### Requirement: preset schema v1
システムは id/name/schema_version/position/trajectory/eq/reverb/master_gain_db を持つ preset を JSON で保存し、読み込めなければならない（SHALL）。未知の schema_version、非 finite の値、範囲外の値を拒否しなければならない（SHALL）。録音パスとデバイス ID を含めてはならない（MUST NOT）。trajectory は E-02 の軌跡 schema v1 を preset の中に埋め込まなければならない（SHALL）。

#### Scenario: 往復
- **WHEN** 同梱の全 preset を serialize して deserialize する
- **THEN** 設定値は元と同じで、同じ入力からの出力の差は同じ環境で 1e-6 以内

#### Scenario: 未知の version
- **WHEN** schema_version が 2 の preset を読む
- **THEN** 読み込みは拒否され、schema_version と理由が返る

#### Scenario: 範囲外
- **WHEN** EQ のゲインが +7dB の preset を読む
- **THEN** 読み込みは拒否され、該当フィールドと理由が返る

### Requirement: 同梱 preset
システムは Whisper（low +2dB/high -1dB、reverb 0）、Tapping（EQ 0、reverb 0）、Brushing（low 0/high -2dB、reverb 0.05）、Orbit（EQ 0、reverb 0、仰角 0°・距離 1m で正面→右→後ろ→左の時計回りに 8 秒で 1 周）を同梱しなければならない（SHALL）。すべて master -12dB で limiter を有効にしなければならない（SHALL）。聴感評価を踏まえて値を変えるときは version を上げなければならない（SHALL）。

#### Scenario: 同梱 preset の再現
- **WHEN** 各同梱 preset でサンプル WAV を変換する
- **THEN** preset のパラメータと出力が再現でき、sample peak は 0.891252 以下
