# Web 版で配布するものの利用条件

Web 版の配布の条件を調べた資料です（Issue #203、OpenSpec `e08-web-render` の D10）。確認日は 2026-12-24 です。

**4 節の A（内蔵 HRTF のまま、著作権表示を付けて公開する）に決めました（2026-12-24）。** 2 節の「確かめられなかったこと」は残っていて、法務の確認も受けていません。公開するまで、wasm と、内蔵 HRTF で変換した WAV は、公開の場所にも CI の artifact にも置きません。

## 1. わかったこと

1. Steam Audio 4.8.1 の内蔵 HRTF は、CIPIC HRTF Database の subject 124 から作られている。
2. 元データには、教育、研究、商用を問わず複製と利用を認める文がある。条件は、複製に著作権表示を含めること。
3. Web 版の wasm には、Steam Audio の `THIRDPARTY.md` に載っていない FlatBuffers と zlib も入る。公開するときは、これらの表示も要る。

1 は、これまで台帳で「未確認」としていた点です。

## 2. 内蔵 HRTF

### 出所

| 確かめたこと | 根拠 |
|---|---|
| Steam Audio は `cipic_124.inl` を既定の HRTF として組み込む | タグ v4.8.1（commit `0da18255cca520771f363ee01f100572b39a308e`）の `core/src/core/hrtf.cpp`。「This is the default HRTF used by Phonon.」とある |
| 配布されている SDK にも、同じデータが入っている | `cipic_124.inl` の 5,347,532 bytes（SHA-256 `444035380cb459d8cd3da87aedf923653139f59d3563c0055a6d8d77b8bbd5b2`）が、SDK の wasm、macOS、Linux x64 の libphonon の中にそのまま見つかった |
| 中身は CIPIC の subject 124 の測定値である | 同じタグの `core/data/hrtf/cipic_124.sofa`（SHA-256 `c28ff4a874ac889ec0c5885ca524762a70d56984232ff7aadcd9c15d32e1cfb6`）の HRIR 2,500 本のうち 2,499 本が、float32 にすると byte 単位で一致した。残る 1 本の差は最大 1.8e-12 |

`cipic_124.inl` には、元の測定値のほかに、Steam Audio が計算した Ambisonics 用のデータなども入っています。

### 利用条件

`cipic_124.sofa` の `License` 属性の文です。

> This is a copy of the original license: The Regents of the University of California hereby grant users permission to reproduce and/or use materials available therein for any purpose- educational, research or commercial. However, each reproduction of any part of the materials must include the copyright notice, if it is present. In addition, as a courtesy, if these materials are used in published research, this use should be acknowledged in the publication. If these materials are used in the development of commercial products, the Regents of the University of California request that written acknowledgment of such use be sent to: CIPIC- Center for Image Processing and Integrated Computing University of California 1 Shields Avenue Davis, CA 95616-8553

同じ内容が、Steam Audio の `THIRDPARTY.md` の「CIPIC HRTF Database」にもあります。著作権表示は「Copyright (c) 2001 The Regents of the University of California. All Rights Reserved」です。全文は [`texts/steam-audio-THIRDPARTY.md`](texts/steam-audio-THIRDPARTY.md) にあります。

| 文にあること | 必須か | Web 版ですること |
|---|---|---|
| 複製に著作権表示を含める | 必須（must） | CIPIC の表示を同梱し、画面から読めるようにする |
| 論文などで使ったら謝辞を書く | 礼儀として（as a courtesy） | 論文を出さないなら、することはない |
| 商用の製品に使ったら書面で知らせる | 依頼（request） | 商用にあたるか、知らせるかを決める |

### 確かめられなかったこと

- **配布元の原文。** 大学のページは公開を終えていて（HTTP 410）、Internet Archive にはこの環境から接続できなかった。確かめたのは、SOFA ファイルの属性、`THIRDPARTY.md`、[第三者が GitHub に置いた 2001 年版の `read_me.txt`](https://github.com/amini-allight/cipic-hrtf-database/blob/master/read_me.txt) の 3 つ。
- **変更したデータの扱い。** 文は「reproduce and/or use」を認めているが、変更や、変更したものの再配布には直接触れていない。Steam Audio のデータは、形式を変え、計算した値を足したもの。
- **変換後の WAV の扱い。** 利用者が作った WAV に著作権表示が要るかは、文からは読み取れない。
- **Valve による説明。** 内蔵 HRTF の条件を Valve が直接説明した文は見つからなかった。

## 3. wasm に入るもの

| もの | 版 | 条件 | 表示の本文 |
|---|---|---|---|
| Steam Audio | v4.8.1 | Apache-2.0（タグの `LICENSE.md`） | リポジトリにある |
| 内蔵 HRTF（CIPIC） | subject 124 | 上の 2 節 | リポジトリにある（`texts/cipic-hrtf-database.txt`） |
| Google Spherical Harmonics Library | Steam Audio に同梱 | Apache-2.0 | リポジトリにある（`THIRDPARTY.md`） |
| PFFFT | `e0bf595c98ded55cc457a371c1b29c8cab552628` | BSD 系（`LICENSE.txt`） | リポジトリにある（`texts/pffft.txt`） |
| libmysofa | `dd315a8ec1fee7193d40e4a59b12c5590a4a918c` | BSD 3 条項（`LICENSE`） | リポジトリにある（`texts/libmysofa.txt`） |
| FlatBuffers | Steam Audio の指定は `6df40a2471737b27271bdd9b900ab5f3aec746c7` | Apache-2.0 | リポジトリにある。`THIRDPARTY.md` には項目がない |
| zlib | 1.3.1（Emscripten の port） | zlib License | リポジトリにある（`texts/zlib.txt`） |
| Emscripten の runtime と標準ライブラリ | 4.0.10 | Emscripten は MIT または NCSA。musl、libc++、libc++abi、compiler-rt などは、それぞれのライセンス文書による | リポジトリにある（`texts/` の `emscripten.txt`、`musl.txt`、`llvm-*.txt`） |
| Rust の crate と標準ライブラリ | `Cargo.lock` | crate は MIT、Apache-2.0 など | ビルドのときに集める。標準ライブラリは toolchain に付属する文書を使う |

- FlatBuffers と zlib は、手元で作った wasm の中の文字列で確かめました。
- 表示は `vp run build:web` が `licenses.html` にまとめ、「ファイル」画面からリンクします。元の記録は [`web.json`](web.json) です。
- 使っていないコードはビルドで除かれるので、Emscripten の標準ライブラリのうち何が wasm に残るかは確かめていません。
- libmysofa に付属する SOFA ファイルは、wasm に入れていません。
- `THIRDPARTY.md` にある Intel IPP、FFTS、Embree、RadeonRays、TrueAudio Next は、Steam Audio のビルド設定（`core/CMakeLists.txt`、`core/build/dependencies.json`）では wasm の対象外です。
- 商標は Apache-2.0 の対象外です。タグの `TRADEMARK_RIGHTS.md` は、出所を説明するために「Steam Audio」の名を使うことは認め、Valve の推奨や提携を思わせる使い方を禁じています。
- 画面に入るフォントと JavaScript の package は、デスクトップ版と同じ [台帳](README.md) で扱います。

## 4. 選べる方法

| 方法 | 良い点 | 残る問題、手間 |
|---|---|---|
| A. 内蔵 HRTF のまま、著作権表示を付けて公開する | 音も処理も今のまま | 2 節の「確かめられなかったこと」を残したまま決めることになる |
| B. 権利者か Valve に問い合わせ、返事の後に決める | 残る疑問を直接確かめられる | CIPIC の元のページはなく、今の窓口は未確認。返事の時期もわからない |
| C. 条件がより明確な HRTF に替える | 標準の license なので、変更と再配布の条件がはっきりしている | 音が変わる。SOFA を読む処理、デスクトップ版との比較、試聴のやり直しが要る。別の change にする |
| D. 公開しない | 配布の問題は起きない | Web 版は、手元でビルドした人だけが使える |

C の候補は SADIE II（ヨーク大学）です。Steam Audio のタグには `sadie_d1.sofa` と `sadie_h12.sofa` があり、`sadie_d1.sofa` の `License` 属性と[公式ページ](https://www.york.ac.uk/sadie-project/database.html)で Apache-2.0 と確かめました。音は試していません。

内蔵 HRTF は macOS の配布物にも入ります。A から D のどれを選ぶかは、デスクトップ版の配布にも関わります。

## 5. 公開先

**Cloudflare Workers に決めました（2026-12-24）。** 設定と手元での確認は[配信の手順](../release/web-site.md)にあります。

通信先を配信元だけにするには、CSP を HTTP ヘッダで送れる公開先が要ります。HTML の meta で書いた CSP は、変換をする Worker には効かないからです。

| 公開先 | HTTP ヘッダの設定 | 大きさの上限 |
|---|---|---|
| Cloudflare Workers の static assets | [`_headers` ファイルでできる](https://developers.cloudflare.com/workers/static-assets/headers/) | [1 ファイル 25 MiB](https://developers.cloudflare.com/workers/platform/limits/) |
| GitHub Pages | [設定できないという利用者の報告](https://github.com/orgs/community/discussions/54257)がある（検索結果の要約で見ただけ）。公式の資料では未確認 | [サイト全体で 1 GB、通信量は月 100 GB が目安](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits) |

手元の wasm は約 6.3 MB で、どちらの上限にも収まります。Cloudflare に実際に置いて確かめてはいません。ほかの公開先は調べていません。

## 6. 決めること

1. 公開する URL をどうするか。
2. 商用にあたるか、大学に書面で知らせるか。

決まった後に、次を行います。

- 公開した URL でも、Worker から配信元以外へ通信できないことを確かめる（手元の配信では確認済み）。
- `tasks.md` の 3.2 と、AEL の仮定 `e08_builtin_hrtf_may_be_served_on_the_web` を、決めた内容に合わせる。
