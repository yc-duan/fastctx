import type { Entry } from "./model";

type Heard = Extract<Entry, { kind: "heard" }>;

const normalized = (text: string) => text.replace(/\r\n/g, "\n").trim();

/** A host preview can omit files. Where both sides identify the original
 * bytes, identical captions do not make two different uploads the same. */
export function sameSend(local: Heard, text: string, files: Heard["attached"]): boolean {
  if (normalized(local.text) !== normalized(text)) return false;
  if (!local.attached?.length || !files?.length) return true;
  const digests = (items: NonNullable<Heard["attached"]>) => items.flatMap((file) => file.digest ?? file.kept?.sha256 ?? []);
  const a = digests(local.attached);
  const b = digests(files);
  return !a.length || !b.length || (a.length === b.length && a.every((digest, index) => digest === b[index]));
}

/** A reread and a partial revision must claim exactly the same bubbles.
 * Reserve identified deliveries before matching any unnamed copies, and
 * never let two identical sends disappear on a single receipt. */
export function stillSending(previous: readonly Entry[], current: readonly Entry[], claimed: (sent: Heard, echo: Heard) => void): Heard[] {
  const pending = previous.filter((entry): entry is Heard => entry.kind === "heard" && !!entry.sending);
  if (!pending.length) return [];
  const known = new Set(previous.filter((entry) => entry.kind === "heard").map((entry) => entry.key));
  const receipts = new Map<string, Heard>();
  const byText = new Map<string, Heard[]>();
  for (const entry of current) {
    if (entry.kind !== "heard" || entry.sending) continue;
    if (entry.delivery) receipts.set(entry.delivery, entry);
    if (known.has(entry.key) || (entry.from && entry.from.kind !== "user")) continue;
    const text = normalized(entry.text);
    const group = byText.get(text);
    if (group) group.push(entry);
    else byText.set(text, [entry]);
  }
  const used = new Set<Heard>();
  const unnamed = pending.filter((entry) => {
    const match = entry.delivery && receipts.get(entry.delivery);
    if (!match || used.has(match)) return true;
    used.add(match);
    return false;
  });
  return unnamed.filter((entry) => {
    const group = byText.get(normalized(entry.text));
    const match = group?.find((one) => !used.has(one) && !(entry.delivery && one.delivery) && sameSend(entry, one.text, one.attached));
    if (!match) return true;
    claimed(entry, match);
    used.add(match);
    return false;
  });
}

/** Preserve the insertion point of a local send across a fresh read. Use
 * shared entry keys, since the sender and the host have different clocks.
 * Once the delivery is recorded, its timeline position wins. */
export function restoreInFlight(previous: readonly Entry[], current: Entry[]): Entry[] {
  const pending = (e: Entry) => e.kind === "heard" && e.intoTurn && e.sending;
  if (!current.some(pending)) return current;
  const positions = new Map<string, number>();
  const retained: Entry[] = [];
  const outgoing = new Map<string, Entry>();
  for (const entry of current) {
    if (pending(entry)) outgoing.set(entry.key, entry);
    else positions.set(entry.key, retained.push(entry));
  }
  const ordered: Entry[] = [];
  let copied = 0;
  let boundary = 0;
  for (const entry of previous) {
    const sent = outgoing.get(entry.key);
    if (sent) {
      while (copied < boundary) ordered.push(retained[copied++]!);
      ordered.push(sent);
      outgoing.delete(entry.key);
    } else {
      boundary = Math.max(boundary, positions.get(entry.key) ?? 0);
    }
  }
  return ordered.concat(retained.slice(copied), [...outgoing.values()]);
}
