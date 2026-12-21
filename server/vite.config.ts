import vue from "@vitejs/plugin-vue";
import UnoCSS from "unocss/vite";
import { defineConfig } from "vite";

// The web app, built into dist/ and served by the Worker as static assets
export default defineConfig({
  plugins: [vue(), UnoCSS()],
  build: { outDir: "dist", emptyOutDir: true },
});
