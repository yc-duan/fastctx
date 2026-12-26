// Pins are a sidebar preference, not a change of owner, project or retention.
// Only a row from the current authorized list can render a saved identity.
import type { ResidentNow } from "../world/world";

const identity = (r: ResidentNow) => JSON.stringify([r.about.id, r.about.born_at]);

export class TalkPins {
  private key = "";
  private order = new Map<string, number>();

  constructor(private readonly changed: () => void) {
    addEventListener("storage", (event) => {
      if (event.key !== null && event.key !== this.key) return;
      this.read();
      this.changed();
    });
  }

  select(network: string, logins: string[]): boolean {
    const key = "fastctx.sidebar.pins/" + JSON.stringify([network, [...logins].sort()]);
    if (this.key === key) return false;
    this.key = key;
    this.order.clear();
    this.read();
    return true;
  }

  private read(): void {
    try {
      const values: unknown = JSON.parse(localStorage.getItem(this.key) ?? "[]");
      if (Array.isArray(values)) this.order = new Map(values.filter((id): id is string => typeof id === "string").map((id, i) => [id, i]));
    } catch {
      // Keep session choices when browser storage is unavailable.
    }
  }

  has(r: ResidentNow): boolean {
    return this.order.size > 0 && this.order.has(identity(r));
  }

  rank(r: ResidentNow): number {
    return this.order.get(identity(r)) ?? Infinity;
  }

  change(r: ResidentNow, on: boolean): void {
    if (!this.key || this.has(r) === on) return;
    const id = identity(r);
    const rest = [...this.order.keys()].filter((other) => other !== id);
    if (on) rest.unshift(id);
    this.order = new Map(rest.map((value, i) => [value, i]));
    try {
      if (rest.length) localStorage.setItem(this.key, JSON.stringify(rest));
      else localStorage.removeItem(this.key);
    } catch {
      // The in-memory choice still applies until this view closes.
    }
    this.changed();
  }

  /** Delayed undo or confirmed deletion must not update a different network. */
  action(r: ResidentNow, on: boolean): () => void {
    const scope = this.key;
    return () => { if (this.key === scope) this.change(r, on); };
  }
}
