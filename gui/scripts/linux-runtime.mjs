// Use the reviewed runtime even for the intermediate AppImage. The
// deployment plugin otherwise downloads a moving build before sealing.
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { gunzipSync } from "node:zlib";
import { mediaInputs } from "./linux-media.mjs";

export function bundleWithRuntime(gui, env, bundle) {
  const source = join(gui, "licenses", "linux-runtime");
  const { runtime } = JSON.parse(readFileSync(join(source, "sources.json"), "utf8"));
  const bytes = gunzipSync(readFileSync(join(source, "runtime-x86_64.gz")));
  if (createHash("sha256").update(bytes).digest("hex") !== runtime.sha256) {
    throw new Error("AppImage runtime differs from the reviewed upstream binary");
  }

  const directory = mkdtempSync(join(tmpdir(), "fastctx-appimage-"));
  try {
    const file = join(directory, "runtime-x86_64");
    writeFileSync(file, bytes, { flag: "wx" });
    return bundle({ ...env, ...mediaInputs(directory), LDAI_RUNTIME_FILE: file });
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}
