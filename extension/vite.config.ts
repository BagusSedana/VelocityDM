import { defineConfig } from "vite";
import path from "node:path";
import fs from "node:fs";

function copyStaticAssets() {
  return {
    name: "copy-extension-static",
    closeBundle() {
      const dist = path.resolve(__dirname, "dist");
      fs.mkdirSync(path.join(dist, "icons"), { recursive: true });
      fs.copyFileSync(
        path.resolve(__dirname, "manifest.json"),
        path.join(dist, "manifest.json"),
      );
      for (const icon of ["32x32.png", "128x128.png"]) {
        const src = path.resolve(__dirname, "../src-tauri/icons", icon);
        if (fs.existsSync(src)) {
          fs.copyFileSync(src, path.join(dist, "icons", icon));
        }
      }
      fs.copyFileSync(
        path.resolve(__dirname, "src/popup/popup.html"),
        path.join(dist, "popup.html"),
      );
      fs.copyFileSync(
        path.resolve(__dirname, "src/popup/popup.css"),
        path.join(dist, "popup.css"),
      );
    },
  };
}

export default defineConfig({
  plugins: [copyStaticAssets()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    rollupOptions: {
      input: {
        "service-worker": path.resolve(__dirname, "src/background/service-worker.ts"),
        "video-overlay": path.resolve(__dirname, "src/content/video-overlay.ts"),
        popup: path.resolve(__dirname, "src/popup/popup.ts"),
      },
      output: {
        entryFileNames: "[name].js",
        chunkFileNames: "chunks/[name].js",
        format: "es",
      },
    },
  },
});
