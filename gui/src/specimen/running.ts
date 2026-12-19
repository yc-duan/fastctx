import type { Job } from "../terminal/job";

export function runningExample(now: Date, count: string | null): Job[] {
  const scripts = [
    ["desktop", "cd /srv/mark50 && cargo test -p ctrl overflow_repro"],
    ["laptop", "npm run build"],
    ["lab", "python train.py --epochs 400 --joint all"],
    ["desktop", "export DATA=/srv/samples; python analyze.py --source results.json --format summary"],
  ] as const;
  return Array.from({ length: Math.max(1, Math.min(30, Number(count) || 4)) }, (_, i) => {
    const [machine, command] = scripts[i % scripts.length]!;
    const job = `j-${(733302637 + i * 7151).toString(36)}`;
    return { job, machine, command, started_at: new Date(now.getTime() - 24000 - i * 95000).toISOString(), output: `/tmp/${job}.log` };
  });
}
