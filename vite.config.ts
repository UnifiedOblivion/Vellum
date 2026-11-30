import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { resolve } from "node:path";

export default defineConfig({
  plugins: [svelte()],
  // ASCII output: a script with even one character outside Latin-1 is held by the WebView as a
  // two-byte string, which doubled the memory of the main bundle (776 KB for 388 KB of code).
  // Escaping the few such characters keeps every bundle one byte a character.
  esbuild: { charset: "ascii" },
  clearScreen: false,
  server: { port: 1427, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/docs/**", "**/.impeccable/**"] } },
  build: {
    target: "es2022",
    cssMinify: true,
    rollupOptions: {
      input: {
        main: resolve(__dirname, "index.html"),
        overlay: resolve(__dirname, "overlay.html"),
        ink: resolve(__dirname, "ink.html"),
      },
    },
  },
});
