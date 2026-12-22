# Spike: Steam Audio C API v4.8.1 の macOS arm64 ネイティブ利用可否

Issue #18（Epic #7、Phase 0）の調査記録。

## 結論（判定）

**未検証。** ただし、静的検査では arm64 slice があり、No-Go の要因は見つかっていない。

- Go / No-Go / Conditional Go のいずれも、この時点では付けない。Issue の規則「実機未利用やログなしは『未検証』であり成功扱い禁止」に従う。
- 根拠にできるのは Linux 上の静的検査だけで、macOS arm64 実機で実行した記録は 1 件もない。
- 判定を出すには、本書「6. 実機 smoke の手順」を macOS arm64 実機で実行し、ログを「3. 記録項目」に埋める。
- この PR は Issue を閉じない（`Refs #18`）。実機 smoke が残るため。

## 1. 調査の範囲と限界

- 調査環境は Linux（macOS ではない）。成果物は zip の中身とヘッダ、ソースの静的な読み取りだけである。展開したバイナリは**一度も実行していない**。
- この調査では、GitHub のリリース API とリリースページ、atom フィードが 403 で取得できなかった。そのため asset の全一覧とリリースノートは未確認である。
- 公式にサポートされているのか、ローカルでビルド・実行できただけなのかを区別する。この時点では、公式が C API の macOS arm64 を保証していると示す資料は取得できていない。確認できたのは、配布物のバイナリに arm64 slice が含まれる事実だけである。

## 2. 静的検査で確定した事実

### 2.1 SDK と asset

| 項目 | 値 |
|---|---|
| SDK タグ | v4.8.1 |
| タグの commit | `0da18255cca520771f363ee01f100572b39a308e` |
| asset 名 | `steamaudio_4.8.1.zip` |
| URL | `https://github.com/ValveSoftware/steam-audio/releases/download/v4.8.1/steamaudio_4.8.1.zip` |
| サイズ | 181171027 B（HEAD の Content-Length） |
| SHA-256 | `4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449` |
| SHA-256 の出所 | 自分でダウンロードして計算した値。公式 checksum は未確認 |

- asset 名は、asset 一覧からではなく URL を推測して HEAD が 302 から 200 になることで確認した。FMOD、Unity、Unreal、Wwise 向けなど他の asset は未確認。
- ダウンロード元は GitHub の release-assets へのリダイレクトだった。

### 2.2 zip の構成と macOS の slice

zip の最上位は `doc/`、`include/`、`lib/`、`symbols/`、`THIRDPARTY.md` である。

`lib/` のプラットフォーム別の内容は次のとおり。

- linux-x64、linux-x86: ELF の `libphonon.so`。Linux arm64 のバイナリは同梱されていない。
- windows-x64、windows-x86: `phonon.dll` と `phonon.lib`。windows-x64 は `GPUUtilities.dll` と `TrueAudioNext.dll` も含む。
- android: armv7、armv8、x86、x64 の `.so`。
- ios、wasm: `libphonon.a`。
- osx: 下表の 2 ファイル。

| ファイル | サイズ | SHA-256 |
|---|---|---|
| `lib/osx/libphonon.dylib` | 25456720 B | `7cedf26c7e1fdb378971989236c52af6723246226381f14da855a028f142f92c` |
| `lib/osx/phonon.bundle/Contents/MacOS/phonon` | 25456384 B | `31a8a485037a2a8760f746f05f57a34c2958e615bcb1dbe80f6dba8d2153db44` |

- `phonon.bundle` は Unity 向けのバンドルで、`Info.plist` と `_CodeSignature` が付く。`LSMinimumSystemVersion` は 10.13。Xcode 15C500b / macOS SDK 14.2 でビルドされている。
- どちらも universal（fat）binary で、slice は x86_64 と arm64 の 2 つ。

`file` の出力（要約）:

```
libphonon.dylib: Mach-O universal binary with 2 architectures: [x86_64: ... dynamically linked shared library ...] [arm64]
phonon:          Mach-O universal binary with 2 architectures: [x86_64: ... bundle ...] [arm64]
```

fat header を python の `struct` で読んだ結果（`libphonon.dylib`）:

```
magic 0xcafebabe
slice cputype 0x1000007 (x86_64) cpusubtype 0x3 offset 16384    size 18645744
slice cputype 0x100000c (arm64)  cpusubtype 0x0 offset 18677760 size 6778960
```

`phonon` も同じ構成（arm64 の size は 6778624）。

`llvm-objdump --macho` で見た slice ごとの違い:

| 項目 | x86_64 | arm64 |
|---|---|---|
| 最小 OS | `LC_VERSION_MIN_MACOSX`（SDK 14.2。minos の値は出力に出ていない） | `LC_BUILD_VERSION`（platform macos、minos 11.0、SDK 14.2） |
| install name | `@rpath/libphonon.dylib` | `@rpath/libphonon.dylib` |
| 依存 | Accelerate、libc++、libSystem | 同じ |
| コード署名 | `LC_CODE_SIGNATURE` あり | あり |

- arm64 slice の export に、`_iplBinauralEffectCreate`、`_iplBinauralEffectApply`、`_iplBinauralEffectRelease`、`_iplBinauralEffectGetTail`、`_iplBinauralEffectGetTailSize` があることを確認した。
- 動的ライブラリの install name が `@rpath/...` なので、実行ファイル側に rpath を設定する必要がある（実機で未確認）。

### 2.3 binaural effect の tail API

`phonon.h`（`STEAMAUDIO_VERSION` 4.8.1）に tail API がある。

```c
IPLerror IPLCALL iplBinauralEffectCreate(IPLContext context, IPLAudioSettings* audioSettings, IPLBinauralEffectSettings* effectSettings, IPLBinauralEffect* effect);
IPLBinauralEffect IPLCALL iplBinauralEffectRetain(IPLBinauralEffect effect);
void IPLCALL iplBinauralEffectRelease(IPLBinauralEffect* effect);
void IPLCALL iplBinauralEffectReset(IPLBinauralEffect effect);
IPLAudioEffectState IPLCALL iplBinauralEffectApply(IPLBinauralEffect effect, IPLBinauralEffectParams* params, IPLAudioBuffer* in, IPLAudioBuffer* out);
IPLint32 IPLCALL iplBinauralEffectGetTailSize(IPLBinauralEffect effect);
IPLAudioEffectState IPLCALL iplBinauralEffectGetTail(IPLBinauralEffect effect, IPLAudioBuffer* out);
```

ヘッダの doc コメントから読み取れる挙動:

- `Apply` は in-place 不可。入力は 1ch または 2ch、出力は 2ch。
- 戻り値 `IPLAudioEffectState` は `IPL_AUDIOEFFECTSTATE_TAILREMAINING`（0）か `IPL_AUDIOEFFECTSTATE_TAILCOMPLETE`（1）。
- 入力停止後は `Apply` の代わりに `GetTail` を、`TAILCOMPLETE` が返るまで呼ぶ。`GetTail` の出力も 2ch。
- `GetTailSize` は残りの tail の sample 数を返す。

構造体:

- `IPLBinauralEffectSettings`: `hrtf`（`IPLHRTF`）だけ。
- `IPLBinauralEffectParams`: `direction`、`interpolation`（`IPL_HRTFINTERPOLATION_NEAREST` か `BILINEAR`）、`spatialBlend`、`hrtf`、`peakDelays`（NULL 可）。
- `IPLAudioSettings`: `samplingRate` と `frameSize`。
- `IPLAudioBuffer`: `numChannels`、`numSamples`、`IPLfloat32** data`。deinterleaved。

これらは `docs/AUDIO_PIPELINE.md` の「planar を内部表現とし、SDK 固有の型は FFI アダプタ内に閉じる」方針と矛盾しない。

### 2.4 ライセンスと同梱物

zip には LICENSE ファイルがなく、ライセンス関連で同梱されているのは `THIRDPARTY.md` だけである。

SDK 本体:

- ソースの `LICENSE.md`（v4.8.1 タグ）は Apache License 2.0。全文だけが置かれ、末尾は雛形の `[yyyy] [name]` のまま。
- Apache-2.0 なので、アプリへの同梱と再配布はできる。主な義務は、ライセンス文のコピーを添えること、変更箇所を明示すること、NOTICE があればそれを引き継ぐことである。NOTICE ファイルは zip にもリポジトリ直下にも見当たらなかった。
- 商標は `TRADEMARK_RIGHTS.md` で別扱い。中身は未確認。
- zip 内にライセンス文がないため、同梱時はリポジトリ側の LICENSE を添える必要があると考えている（推測）。

`THIRDPARTY.md` の一覧:

| コンポーネント | ライセンス等 |
|---|---|
| Intel IPP | Intel Simplified Software License。バイナリでの再配布は可。著作権表示と利用条件の再掲、Intel 名での宣伝の禁止、リバースエンジニアリングと改変の禁止が条件 |
| FFTS | BSD 3-clause |
| PFFFT | BSD 系（UCAR 条項） |
| MySOFA | BSD 3-clause |
| Intel Embree | Apache-2.0 |
| AMD RadeonRays | 見出しのみ確認 |
| AMD TrueAudio Next | MIT |
| CIPIC HRTF Database | 謝辞（NSF の助成） |
| Google Spherical Harmonics Library | 見出しのみ確認 |

- バイナリ配布なので、これらの著作権表示と許諾文を、アプリのライセンス表示画面か同梱ファイルに載せる義務があると見るのが安全である。
- 法務の確認を経た結論ではない。

### 2.5 ソースから arm64 を build するルート（v4.8.1 の `core/`）

- `core/CMakeLists.txt:172-173`: `CMAKE_OSX_ARCHITECTURES "x86_64;arm64"` と `CMAKE_OSX_DEPLOYMENT_TARGET "10.13"`。macOS のビルドは既定で universal になる。
- `core/build/build.py` の osx 分岐（121-122 行）は `pass` で、arm64 や universal の指定は CMake 側に任せている。
- `core/doc/build-instructions.rst` は arm64 を「Android と iOS で利用可」と書いている。macOS arm64 は書かれていない。
- 依存の IPP と Embree は `core/build/dependencies.json` で、対象 platform に `osx` が 1 種あるだけ。arm64 の内訳は分からない。
- 実際に build するには macOS 環境が要る。この調査では build していない。

### 2.6 使ったコマンド（Linux 上の静的検査）

実行コマンドの完全なログは保存していない。使った手段は次のとおり（操作の種類と目的のみ。引数の厳密な再現は保証しない）。

| 目的 | 手段 |
|---|---|
| asset の存在確認 | `curl` による HEAD（302 から 200、Content-Length を確認） |
| SHA-256 の計算 | ダウンロードした zip と展開物に `sha256sum` |
| 種別の確認 | `file` |
| fat header の読み取り | python の `struct`（補助スクリプトで cputype、offset、size を取得） |
| slice ごとの load command | `llvm-objdump --macho` |
| ヘッダ、ライセンス、CMake の確認 | zip の展開物と v4.8.1 タグの clone を読む |

再実行の際は、実機側の手順（6 章）で取得するログを正とする。

## 3. 記録項目（Issue が求める項目）

| 項目 | 状態 | 値・メモ |
|---|---|---|
| macOS のバージョン | 未取得（macOS arm64 実機が必要） | |
| `uname -m` | 未取得（macOS arm64 実機が必要） | |
| clang | 未取得（macOS arm64 実機が必要） | `clang --version` |
| cmake | 未取得（macOS arm64 実機が必要） | `cmake --version` |
| Rust | 未取得（macOS arm64 実機が必要） | `rustc -vV` |
| target | 未取得（macOS arm64 実機が必要） | 期待値は `aarch64-apple-darwin` |
| 実行コマンド | 未取得（macOS arm64 実機が必要） | 静的検査の手段のみ 2.6 に記録 |
| stdout | 未取得（macOS arm64 実機が必要） | |
| stderr | 未取得（macOS arm64 実機が必要） | |
| SDK hash | 取得済み（静的検査） | zip と dylib の SHA-256 を 2.1、2.2 に記録。SDK タグ v4.8.1、commit `0da18255cca520771f363ee01f100572b39a308e` |
| 同梱物一覧 | 取得済み（静的検査） | zip の構成と third-party を 2.2、2.4 に記録。アプリ配布時の同梱物の最終構成は未決 |
| arm64 プロセスとして起動した証拠 | 未取得（macOS arm64 実機が必要） | |
| smoke の結果 | 未実行 | |

## 4. 未確認事項

| 項目 | 状態 |
|---|---|
| v4.6.0 のリリースノート（Apple Silicon 関連の記述） | 確認済み（4.1） |
| v4.8.1 のリリースノート | 確認済み（4.1） |
| asset の全一覧 | 未確認 |
| 公式 checksum の有無 | 未確認。2.1 の SHA-256 は自分で計算した値 |
| dylib のコード署名の中身（ad-hoc か Developer ID か）と notarization | 未確認。Linux 上では判定できない |
| arm64 slice での Embree と IPP の有無と動作 | 有無は symbol 名で確認（4.2）。実機での動作は未確認 |
| `dlopen` の成否（Gatekeeper、`@rpath`、Accelerate のリンクを含む） | 未検証 |
| `iplContextCreate`、`iplHRTFCreate`、`iplBinauralEffectCreate` の成功 | 未検証 |
| 無音入力、インパルス入力、tail、解放の挙動 | 未検証 |
| `TRADEMARK_RIGHTS.md` の中身 | 未確認 |
| source build（arm64）の成否 | 未検証。公式 dylib が arm64 を含むため、現時点では必要としていない |

### 4.1 公式ページの記述（2026-12-22 取得）

取得にはページの内容を要約して返す取得ツールを使った。下の引用は短い抜粋で、ページ全文は保存していない。判定に使う前にページ本体を確認する。

| ページ | 記述 |
|---|---|
| [v4.6.0 のリリースノート](https://github.com/ValveSoftware/steam-audio/releases/tag/v4.6.0) | Wwise plugin の対応 platform に「macOS (Intel, Apple Silicon)」がある。SDK に「Fix build with IPP disabled on macOS.」がある |
| [v4.8.1 のリリースノート](https://github.com/ValveSoftware/steam-audio/releases/tag/v4.8.1) | macOS、Apple Silicon、arm64 への言及はない |
| [C API の Getting Started](https://valvesoftware.github.io/steam-audio/doc/capi/getting-started.html)（公開中の版） | macOS は「macOS 10.7 or later (64-bit Intel)」で、Apple Silicon の記載はない |

v4.6.0 の Apple Silicon の記述は Wwise plugin についてのもので、C API の配布物の保証としては扱わない。C API の文書が挙げる macOS は Intel だけなので、公式の保証は確認できていない。

### 4.2 arm64 slice の IPP と Embree（Linux での静的検査）

`llvm-nm --arch=<slice> lib/osx/libphonon.dylib` で symbol 名を数えた。

| slice | ` _ipps` で始まる symbol | ` _rtc` + 大文字で始まる symbol（Embree の API） |
|---|---|---|
| arm64 | 0 | 0 |
| x86_64 | 26 | 148 |

arm64 slice には、IPP と Embree の実体が名前の上では見当たらない（`iplEmbreeDeviceCreate` などの C API の wrapper はある）。symbol 名だけの確認で、動作は確かめていない。本アプリが使う binaural effect は Embree を使わない。

## 5. 現時点の評価

- No-Go の要因は見つかっていない。配布物に arm64 slice があり、必要な binaural effect と tail の export とヘッダが揃っている。
- ただし、arm64 slice が実際に動くことは、実機で動かすまで分からない。前項の未検証事項が 1 つでも失敗すれば、評価は変わる。
- ライセンス面では、SDK 本体の Apache-2.0 と third-party の表示義務があり、配布成立を妨げる要因は見ていない（法務確認は未実施）。
- 「未確認素材の公開配布は不可」という Issue の規則に従い、署名と notarization の確認が済むまで、公開配布は行わない。開発用 PoC（#19）は進められる。

## 6. 実機 smoke の手順（macOS arm64 実機で実行する）

6.1〜6.4 の手順は、`crates/steam-audio-sys/smoke/run-smoke.sh`（C の smoke は同じ場所の `smoke.c`）でそのまま実行できる。

```sh
# SDK の取得と zip の hash の照合
.github/scripts/fetch-sdk-asset.sh \
  https://github.com/ValveSoftware/steam-audio/releases/download/v4.8.1/steamaudio_4.8.1.zip \
  4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449 /path/to/steamaudio.zip
unzip -q /path/to/steamaudio.zip -d /path/to/sdk
# smoke だけ（出力先は空か未作成のディレクトリ）
crates/steam-audio-sys/smoke/run-smoke.sh /path/to/sdk/steamaudio /path/to/logs /path/to/steamaudio.zip
# smoke、`cargo test -p spatial-dsp --features steam-audio`、dsp_bench をまとめて実行
.github/scripts/sdk-integration.sh /path/to/sdk/steamaudio /path/to/logs /path/to/steamaudio.zip
```

- 対応は macOS arm64 と Linux x86_64。それ以外（Rosetta の `x86_64` を含む macOS）は失敗にする。
- ログは `environment.txt`（OS、CPU、commit、SDK の版と hash、toolchain）、`slices.txt`（macOS は `lipo -info`、`otool -L`、`codesign -dv`、`spctl --assess`、quarantine 属性、IPP と Embree の symbol 数）、`smoke.stdout`、`smoke.stderr`、`verdict.txt` に分かれる。
- `verdict.txt` は機械検査の合否だけで、Go / No-Go ではない。
- Linux x86_64（仮想環境、4.8.1）では、この script が PASS することを確かめた。これは macOS arm64 の結果ではない。

以下は、script が実行する内容の説明。

### 6.1 環境の記録

```sh
sw_vers
uname -m                # 期待: arm64
rustc -vV               # host が aarch64-apple-darwin であること
clang --version
cmake --version
```

`uname -m` が `x86_64` を示す場合は、Rosetta の端末の可能性がある。その場合は結果を無効とし、arm64 のシェルで取り直す（Rosetta 経由の実行をネイティブ対応と判定しない）。

### 6.2 SDK の取得と hash の照合

```sh
curl -L -o steamaudio_4.8.1.zip \
  https://github.com/ValveSoftware/steam-audio/releases/download/v4.8.1/steamaudio_4.8.1.zip
shasum -a 256 steamaudio_4.8.1.zip
# 期待: 4a0aa5ec1176f38f0b0993a37c2259d9e86f27e22d5e24f83ec4c3cb9a1d5449
unzip -q steamaudio_4.8.1.zip -d steamaudio
shasum -a 256 steamaudio/steamaudio/lib/osx/libphonon.dylib
# 期待: 7cedf26c7e1fdb378971989236c52af6723246226381f14da855a028f142f92c
```

hash が一致しなければ、以降の結果を採用せず、差分を記録する。

### 6.3 slice の確認

```sh
LIB=steamaudio/steamaudio/lib/osx/libphonon.dylib
file "$LIB"
lipo -info "$LIB"       # 期待: x86_64 arm64 の 2 つ
otool -L "$LIB"         # 依存: Accelerate、libc++、libSystem
otool -arch arm64 -l "$LIB" | grep -A4 LC_BUILD_VERSION   # 期待: minos 11.0
nm -arch arm64 -gU "$LIB" | grep iplBinauralEffect          # 期待: Create/Apply/Release/GetTail/GetTailSize
codesign -dv --verbose=4 "$LIB"                             # 署名の種別を記録
```

署名と Gatekeeper の状態（`spctl --assess`、ダウンロード由来の quarantine 属性の有無）も記録する。

### 6.4 smoke の内容

`smoke.c` を arm64 でビルドし、次を順に実行する。`iplEmbreeDeviceCreate` の戻り値も参考情報として記録する（本アプリは Embree を使わないので判定に使わない）。

1. `iplContextCreate`（`STEAMAUDIO_VERSION` を渡す）。
2. `iplHRTFCreate` で内蔵 HRTF を作る。サンプルレート 48000、frameSize 1024。
3. `iplBinauralEffectCreate`。
4. 無音の mono 1024 frames を `iplBinauralEffectApply` し、2ch の出力が無音であることを確認する。
5. インパルス（先頭 1 sample が 1.0）の mono 1024 frames を `Apply` し、2ch の出力に非ゼロの値があることを確認する。方向は右（座標は #9 に従う）。補間はアプリと同じ NEAREST で、右耳の peak が左耳より先にあること（ITD の符号）も判定する。BILINEAR の peak 位置は `info itd bilinear` の行に記録するだけで、判定に使わない（6.8）。
6. 入力を止めて `iplBinauralEffectGetTailSize` を呼び、0 より大きいことを確認する。`iplBinauralEffectGetTail` を、`IPL_AUDIOEFFECTSTATE_TAILCOMPLETE` が返るまで繰り返す。
7. 逆順に `iplBinauralEffectRelease`、`iplHRTFRelease`、`iplContextRelease`。

ビルドとリンクの例（パスは実機に合わせる）:

```sh
clang -arch arm64 smoke.c -I steamaudio/steamaudio/include \
  -L steamaudio/steamaudio/lib/osx -lphonon \
  -Wl,-rpath,@executable_path -o smoke
cp steamaudio/steamaudio/lib/osx/libphonon.dylib .
file smoke              # 期待: Mach-O 64-bit executable arm64
./smoke > smoke.stdout 2> smoke.stderr; echo "exit=$?"
```

期待する出力（形式は任意。次の項目が読み取れること）:

- `uname -m` が `arm64` で、実行ファイルが arm64 であること。
- 各 API の戻り値（`IPL_STATUS_SUCCESS`）。
- 無音入力に対する出力 peak が 0 であること。
- インパルス入力に対する L と R の peak と、非ゼロであること。
- `GetTailSize` の値と、`TAILCOMPLETE` に達するまでの `GetTail` の呼び出し回数。
- 終了コードが 0 で、解放後にクラッシュしないこと。

### 6.5 記録すべき項目

- 3 章の表の各項目（macOS、`uname -m`、clang、cmake、rustc、target、コマンド、stdout、stderr、hash、同梱物）。
- `dlopen` に失敗した場合は、エラーメッセージ全文（`@rpath`、署名、quarantine のどれが原因か）。
- 失敗を再試行する場合は、条件を変えた点だけを記録する（Issue の規則）。

### 6.6 判定の基準（Issue の規則）

| 判定 | 条件 |
|---|---|
| Go | arm64 のネイティブ実行、再現手順、必要な依存の同梱の見通しが成立 |
| Conditional Go | 動作するが、配布や性能などに限定された追跡課題がある（署名と notarization が残る場合など。開発 PoC は可、未確認素材の公開配布は不可） |
| No-Go | native の生成ができない、処理が失敗する、配布が成立しない |

2 開発日で Go に達しなければ、#20 の代替 PoC に進める。公式 dylib が使えない場合は、同 tag の source build を 1 ルート検証する（2.5）。

### 6.7 CI の結果を書き込む場所

`.github/workflows/ci.yml` の `sdk-integration` job が、GitHub Actions の `macos-15`（arm64）と `ubuntu-latest`（x86_64）で `sdk-integration.sh` を実行する。ログは artifact `sdk-integration-<OS>-<arch>`（保持 30 日）と step summary に残る。artifact は消えるので、判定に使う値は下の表に転記する。

runner は仮想環境で、基準実機ではない。runner で通っても、基準実機のベンチ（`docs/benchmarks/hrtf-dsp-benchmark.md`）と、ヘッドホンでの主観評価（`docs/spikes/hrtf-poc.md`）は残る。

次は GitHub Actions macos-15 での実測（2026-12-22、image `macos-15-arm64` 20261215.0602）。補間は BILINEAR のときの実行で、NEAREST の結果と ITD の判定は未実測。

| 項目 | 値（macOS arm64 runner） |
|---|---|
| 実行日、run の URL、commit | 2026-12-22、PR #121 の head `509a15a`。run の URL は転記していない |
| OS、CPU | runner image は上記。CPU は転記していない |
| zip と dylib の SHA-256 の照合 | 一致（`run-smoke.sh` は不一致なら smoke を実行せずに失敗する） |
| smoke（初期化、無音、インパルス、tail、解放） | 通った（`smoke: PASS`。script はその後、bash 3.2 の変数展開の不具合で失敗。修正済み） |
| `cargo test -p spatial-dsp --features steam-audio` | ITD の 1 件が 0 frames で失敗（6.8） |
| `lipo -info`、`otool -L`、`codesign -dv`、`spctl --assess` | 未実測 |
| IPP と Embree の symbol 数、`iplEmbreeDeviceCreate` | symbol 数は未実測。`iplEmbreeDeviceCreate` は status=1（失敗。本アプリは Embree を使わない） |

### 6.8 arm64 で BILINEAR の ITD が失われる

4.8.1 の `core/src/core/neon_float4.h` の `round` は ±0.5 を足すだけで丸めない。`HRTFDatabase::wrapPhase` がこれを使うので、arm64 では BILINEAR で補間した位相が 0 になり、両耳のインパルス応答の peak が同じ frame になる（上流 Issue: [ValveSoftware/steam-audio #581](https://github.com/ValveSoftware/steam-audio/issues/581)）。GitHub Actions macos-15 での実測でも、ITD は正面・左・右とも 0 frames だった。smoke は当時 ITD を見ていなかったので PASS した。

アプリは全プラットフォームで NEAREST を使う。NEAREST は `spatialBlend = 1.0` ならこの経路を通らない。SDK を上げたときは、smoke の `info itd bilinear` の行と、BILINEAR にした実エンジンのテストで修正を確かめる。

## 7. Issue のチェックリストとの対応

### 対象/実装手順

| 項目 | この PR | 残り |
|---|---|---|
| 1. 公式 C API/SDK の対応環境、ヘッダとライブラリ、ビルド手順、LICENSE、URL とタグ | 一部を満たす。URL、タグ、commit、ヘッダ、ライセンス、ビルドルートを記録（2 章） | リリースノート、asset の全一覧、公式 checksum |
| 2. 実機で `uname -m`、`rustc -vV`、`clang --version`、`cmake --version` | 満たさない（手順は 6.1） | 実機での取得 |
| 3. `file`/`lipo -info` で arm64 slice を確認 | 静的検査として満たす（Linux 上で fat header と `llvm-objdump` で確認。2.2）。`file`/`lipo -info` 自体は実機で再取得する | 実機での `file`、`lipo -info`、`otool -L` |
| 4. 必要ならソースを arm64 向けに build | 対象外（公式 dylib に arm64 slice があるため、現時点では不要）。ルートは 2.5 に記録 | 公式 dylib が実機で動かない場合のみ |
| 5. 初期化と HRTF の作成と解放の smoke | 満たさない（未実行。手順は 6.4） | 実機での実行とログ |
| 6. 最小配布構成の成立性 | 一部を満たす。ライセンスと同梱物は整理（2.4）。静的/動的、rpath の実測は未 | 実機での dlopen、署名、notarization |
| 7. Go / No-Go の判定 | 満たさない。「未検証」と明記（結論） | 実機 smoke 後に判定 |

### 受け入れ条件

| 項目 | この PR | 残り |
|---|---|---|
| SDK バージョン、CPU/OS、コマンド、結果ログが揃う | SDK バージョンと静的検査の手段は記録。CPU/OS とログは未 | 実機のログ |
| 公式の Apple Silicon 保証か、ローカル build 成功かの区別 | 区別の枠組みは記載（1 章）。公式保証の資料は未確認で、build も未実施 | リリースノートの確認 |
| Go / No-Go / Conditional Go を明記し、理由と残リスクを残す | 判定は「未検証」。理由と残リスクは 4 章と 5 章 | 実機 smoke 後に判定 |
| No-Go でも #20 に回す具体的な阻害点が記録される | 現時点では No-Go 要因なし。阻害が出た場合の確認点は 6.3 と 6.5 | 実機結果による |
| 既存 Tauri の実装へ不要な SDK 依存を導入しない | 満たす（この PR は docs のみ） | |

### 成果物

- `docs/spikes/steam-audio-arm64.md`（本書）。
- `docs/adr/0001-hrtf-engine.md` は「必要に応じて」であり、判定が未確定のため、この PR では作らない。
