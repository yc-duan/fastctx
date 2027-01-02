import { rm } from "node:fs/promises";

// TypeScript does not remove obsolete modules. Never ship a previous host.
await rm(new URL("../out/", import.meta.url), { recursive: true, force: true });
