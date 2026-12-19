// Keep historical hours in memory across visits by the same reader.
// The login machine computes the digest after applying the reader's rights.
// A digest never authorizes a read and never replaces the rolling week.
import type { UsageHour, UsageReport } from "../world/usage";

interface Prefix {
  digest: string;
  hours: UsageHour[];
}

const ROWS = 24_000;
const LOGINS = 6;

export class UsageHistory {
  private readonly recent = new Map<string, Prefix>();

  async read(id: string, ask: (known: string) => Promise<UsageReport>): Promise<UsageReport> {
    const previous = this.recent.get(id);
    if (previous) {
      this.recent.delete(id);
      this.recent.set(id, previous);
    }
    let answer = await ask(previous?.digest ?? "");
    const header = answer.history;
    if (header?.reused) {
      if (previous && previous.digest === header.digest && previous.hours.length === header.rows) {
        return { ...answer, hours: previous.hours.concat(answer.hours) };
      }
      answer = await ask("");
      if (answer.history?.reused) throw new Error("Incomplete usage history");
    }
    const fresh = answer.history;
    this.recent.delete(id);
    if (fresh && fresh.rows > 0 && fresh.rows <= Math.min(answer.hours.length, ROWS)) {
      this.recent.set(id, { digest: fresh.digest, hours: answer.hours.slice(0, fresh.rows) });
      let rows = 0;
      for (const prefix of this.recent.values()) rows += prefix.hours.length;
      for (const [key, prefix] of this.recent) {
        if (this.recent.size <= LOGINS && rows <= ROWS) break;
        this.recent.delete(key);
        rows -= prefix.hours.length;
      }
    }
    return answer;
  }
}
