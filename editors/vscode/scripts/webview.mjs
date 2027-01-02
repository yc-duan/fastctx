import { fileURLToPath, pathToFileURL } from "node:url";
import { join } from "node:path";
import { access, copyFile, rename } from "node:fs/promises";
import { createRequire } from "node:module";
import { frontendLicenses } from "../../../gui/scripts/licenses.mjs";
import { hoverOnly } from "../../../gui/scripts/hover-only.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const gui = join(root, "../../gui");
const web = join(root, "out/web");
const resolve = createRequire(join(gui, "package.json")).resolve;
const { build } = await import(pathToFileURL(resolve("vite")).href);

await build({
  root: gui,
  base: "./",
  configFile: false,
  plugins: [frontendLicenses()],
  resolve: {
    alias: [
      { find: /^\.\/app\/reader$/, replacement: join(gui, "src/studio/reader.ts") },
      { find: /^@tauri-apps\/(?:api\/(?:core|window|webview|app|event)|plugin-opener)$/, replacement: join(gui, "src/studio/transport.ts") },
    ],
  },
  css: { postcss: { plugins: [hoverOnly()] } },
  build: {
    target: "es2022",
    outDir: web,
    emptyOutDir: true,
    cssCodeSplit: false,
    sourcemap: false,
    rollupOptions: {
      input: { studio: join(gui, "src/studio/index.ts") },
      output: {
        entryFileNames: "[name].js",
        chunkFileNames: "chunks/[name]-[hash].js",
        assetFileNames: (asset) =>
          asset.names.some((n) => n.endsWith(".css")) ? "studio.css" : "assets/[name]-[hash][extname]",
      },
    },
  },
});
await Promise.all([
  access(join(web, "studio.js")),
  access(join(web, "studio.css")),
  copyFile(join(gui, "src-tauri/icons/128x128.png"), join(root, "media/icon.png")),
  copyFile(join(root, "../../LICENSE-APACHE"), join(root, "LICENSE.txt")),
  copyFile(join(root, "../../NOTICE"), join(root, "NOTICE")),
  rename(join(web, "THIRD_PARTY_FRONTEND.md"), join(root, "THIRD_PARTY_FRONTEND.md")),
]);
