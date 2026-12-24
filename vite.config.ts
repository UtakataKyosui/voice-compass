import { defineConfig, lazyPlugins, type Plugin } from "vite-plus";
import react from "@vitejs/plugin-react";
import process from "node:process";
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

/**
 * Web 版のページの通信先を配信元だけにする（e08-web-render の D9）。Worker には、公開先が同じ内容を
 * HTTP ヘッダで返したときだけ効く。
 */
const WEB_CSP = [
  "default-src 'none'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "worker-src 'self'",
  "connect-src 'self'",
  "style-src 'self'",
  "font-src 'self'",
  "img-src 'self' data:",
  "media-src blob:",
  "base-uri 'none'",
  "form-action 'none'",
].join("; ");

const webCsp: Plugin = {
  name: "web-csp",
  apply: "build",
  transformIndexHtml: () => [
    {
      tag: "meta",
      attrs: { "http-equiv": "Content-Security-Policy", content: WEB_CSP },
      injectTo: "head-prepend",
    },
  ],
};

// https://vite.dev/config/
export default defineConfig(({ mode }) => ({
  plugins: lazyPlugins(() => [react(), tailwindcss(), mode === "web" && webCsp]),

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri`
      ignored: ["**/src-tauri/**"],
    },
  },
  resolve: {
    alias: {
      // Web 版（`--mode web`）は Tauri の実装を差し替え、Tauri の API を含めない。先に書いた方が優先される。
      ...(mode === "web" && {
        "@/platform/desktop": fileURLToPath(new URL("./src/platform/web.ts", import.meta.url)),
      }),
      "@": fileURLToPath(new URL("./src", import.meta.url)),
    },
  },
}));
