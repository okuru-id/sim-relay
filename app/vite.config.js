import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// UI source lives in ui/, Tauri loads the build from dist/.
export default defineConfig({
  root: "ui",
  plugins: [vue()],
  build: { outDir: "../dist", emptyOutDir: true },
  server: { port: 5180, strictPort: true, host: process.env.TAURI_DEV_HOST || "127.0.0.1" },
});
