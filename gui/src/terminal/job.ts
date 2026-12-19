import { t } from "../labels";
import { look } from "../world/bridge";
import type { RunningJob } from "../world/world";
import type { OpenedLines } from "../conversation/run-output";
import { Terminal, type Transcript } from "./dialog";

export type Job = Pick<RunningJob, "job" | "machine" | "started_at" | "command" | "output" | "stderr">;

/** The live list carries the first line. Resolve a multiline script only
 * on demand, and never attach a reused job number to an earlier run. */
export function showJob(job: Job, open: () => Promise<OpenedLines>, live: boolean): Terminal {
  const partial = live && job.command.endsWith(" …");
  const frame: Transcript = {
    machine: job.machine, job: job.job, command: job.command,
    running: true, status: t("运行中", "Running"),
    stream: { key: job.output, open },
    ...(partial ? { inputNote: t("正在读取完整脚本…", "Loading script…") } : {}),
  };
  const window = new Terminal(frame);
  if (partial) {
    const unavailable = () => window.update({ ...frame, inputNote: t("仅有首行", "First line only") });
    void look([job.job]).then(([answer]) => {
      if (!window.open) return;
      const found = answer?.found.find((one) => one.kind === "job" && one.record.id === job.job
        && one.record.started_at === job.started_at && one.record.output === job.output
        && (one.record.machine === job.machine || job.machine.startsWith(one.record.machine + ".")));
      if (found?.kind !== "job") return unavailable();
      window.update({ ...frame, command: found.record.script, cwd: found.record.cwd, inputNote: "" });
    }, unavailable);
  }
  return window;
}
