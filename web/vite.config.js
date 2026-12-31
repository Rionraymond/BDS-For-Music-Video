import { defineConfig } from "vite";
import { fileURLToPath } from "node:url";

export default defineConfig({
  base: "./",
  worker: { format: "es" },
  build: {
    target: "es2022",
    rollupOptions: {
      input: {
        studio: fileURLToPath(new URL("./index.html", import.meta.url)),
        player: fileURLToPath(new URL("./player.html", import.meta.url)),
        converter: fileURLToPath(new URL("./converter.html", import.meta.url)),
        video: fileURLToPath(new URL("./video.html", import.meta.url)),
      },
    },
  },
});
