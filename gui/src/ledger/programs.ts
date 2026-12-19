// Version and program labels shared by the connected and discovered logins.
import type { FoundProgram, Login } from "../world/logins";
import type { AgentLoginsWords } from "../app/agent-logins-words";

type Agent = "codex" | "claude";

/** The oldest Claude Code the World starts conversations in
 *  (`fastctx_hosts::claude::OLDEST`). */
export const CLAUDE_OLDEST = "2.1.300";

/** The newest version among the Claude Code programs a login uses, where
 *  every one whose version is known is older than the World works with. */
export function claudeTooOld(agent: Agent, programs: FoundProgram[], login: Login): string | null {
  if (agent !== "claude") return null;
  const versions = login.programs.map((index) => programs[index]?.version).filter((version): version is string => !!version);
  if (!versions.length) return null;
  const newest = versions.reduce((best, version) => (newer(version, best) ? version : best));
  return newer(CLAUDE_OLDEST, newest) ? newest : null;
}

/** Whether version `a` is later than `b`, by their dotted numbers. */
function newer(a: string, b: string): boolean {
  const parts = (version: string) => (/^\D*(\d+(?:\.\d+)*)/.exec(version)?.[1] ?? "0").split(".").map(Number);
  const [x, y] = [parts(a), parts(b)];
  for (let index = 0; index < Math.max(x.length, y.length); index += 1) {
    const difference = (x[index] ?? 0) - (y[index] ?? 0);
    if (difference) return difference > 0;
  }
  return false;
}

export function dirName(dir: string): string {
  return dir.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? dir;
}

export function programLine(program: FoundProgram, words: AgentLoginsWords): string {
  const what = program.within ? words.within(program.within.name, program.within.version ?? null) : words.how[program.how];
  return [program.path ?? program.within?.path ?? "", program.version ?? "", what, program.on_path ? words.onPath : ""].filter(Boolean).join("\n");
}
