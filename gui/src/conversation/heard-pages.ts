import type { Block, Entry } from "./model";

type Heard = Extract<Entry, { kind: "heard" }>;

/** An echo without its local acknowledgement may have taken the first
 * of several identical placeholders. A later receipt cannot consume a
 * second send that was already pending when that echo arrived. */
export class SendEchoes {
  private readonly matched = new Map<string, { key: string; through: number }>();

  byText(sent: Heard, delivery: string | undefined, through: number): void {
    if (!delivery || sent.delivery) return;
    this.matched.set(delivery, { key: sent.key, through });
    if (this.matched.size > 256) this.matched.delete(this.matched.keys().next().value!);
  }

  crossed(key: string, delivery: string): boolean {
    const echo = this.matched.get(delivery);
    if (!echo) return false;
    this.matched.delete(delivery);
    return echo.key !== key && Number(key.slice(2)) <= echo.through;
  }
}

/** A phone may show an earlier page and a live tail folded separately.
 * Join positive identities only. Two deliveries may have exactly the
 * same words, and a host item id is local to its turn. */
export class HeardPages {
  private readonly deliveries = new Set<string>();
  private readonly messages = new Map<string, string | null>();

  repeated(block: Block): boolean {
    if (block.kind !== "heard" || block.sending) return false;
    const delivery = block.delivery || null;
    let duplicate = delivery !== null && this.deliveries.has(delivery);
    if (delivery !== null) this.deliveries.add(delivery);
    if (block.messageId && block.turn) {
      const name = JSON.stringify([block.turn, block.messageId]);
      const prior = this.messages.get(name);
      if (prior !== undefined && (!prior || !delivery || prior === delivery)) duplicate = true;
      this.messages.set(name, delivery ?? prior ?? null);
    }
    return duplicate;
  }
}
