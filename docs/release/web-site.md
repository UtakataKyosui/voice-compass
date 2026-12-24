# Web 版の配信（Cloudflare Workers）

Web 版の公開先は Cloudflare Workers の静的ファイルの配信にします（Issue #203、OpenSpec `e08-web-render` の D11）。

**まだ公開していません。** Cloudflare への配置も試していません。確かめたのは、手元の `wrangler dev` での配信だけです。

## 設定

- [`wrangler.jsonc`](../../wrangler.jsonc): `dist-web/` を配信します。Worker のコードはありません。配置しても外から開けないように、`workers_dev` と `preview_urls` を切り、route も書いていません。
- `dist-web/_headers`: `vp run build:web` が作ります。通信先を配信元だけにする Content Security Policy を、全部のファイルに付けます。値は `vite.config.ts` の `WEB_CSP` が元です。

HTML に書いた Content Security Policy は、変換をする Worker には効きません。そのため、同じ内容を HTTP ヘッダでも返します。

## 手元で確かめる

[対応ブラウザの確認の準備](web-browsers.md#準備)で、`dist-web/` と `dist-web/wasm/` を作っておきます。Node.js 22.19 以上が要ります。
wrangler と Playwright はリポジトリの依存に入れていません。

```sh
npx wrangler@4.177.0 dev --port 8787
```

別の端末で実行します。

```sh
vp run check:web-site http://127.0.0.1:8787
```

Chromium で変換と著作権表示を開き、次を確かめます。

- 取得したファイルに、通信の制限のヘッダが付いている
- ページと Worker のどちらから試しても、配信元のほかへの通信をブラウザが止める
- 変換の間に、配信元のほかと通信しない

`npx wrangler@4.177.0 deploy --dry-run` は、設定を読むだけで配置しません。

## 公開するとき

公開は人が決めて行います。公開の workflow はありません。公開の前に、次を済ませます。

1. [対応ブラウザの確認](web-browsers.md)をして、対応するブラウザを決める。
2. [利用条件の「決めること」](../licenses/web-distribution.md#6-決めること)を決める。
3. 公開する URL を決め、`wrangler.jsonc` に書く。

配置した後は、公開した URL で `vp run check:web-site <URL>` を実行します。Cloudflare の側で広告や解析の script を足す設定があると、この制限で止まるので、切っておきます。
