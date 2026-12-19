// The World program each machine of the specimen runs, so that its page, its
// readings and its updates tell one story: this device a test release, the
// server and the studio earlier ones, the GPU box at the minimum.

export const SPECIMEN_VERSION = "1.0.1-beta.33";

const RUNNING: Record<string, string> = {
  server: "1.0.1-beta.32",
  studio: "1.0.1-beta.31",
  gpu: "1.0.1-beta.31",
};

export function runningOn(machine: string): string {
  return RUNNING[machine] ?? SPECIMEN_VERSION;
}
