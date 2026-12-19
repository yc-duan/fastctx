import { invoke } from "@tauri-apps/api/core";

export type CheckStage = "node" | "start" | "initialize" | "tools" | "run" | "verified";

export interface RunCheck {
  stage: CheckStage;
  from: string | null;
  target: string | null;
  server: string | null;
  elapsed_ms: number;
  problem: string | null;
}

export function checkRun(target: string): Promise<RunCheck> {
  return invoke("check_run", { target });
}
