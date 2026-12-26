// Overview preferences belong to the device, not to a conversation. Keep
// presentation choices separate from which cards have content right now.
import type { GlyphName } from "../conversation/glyphs";
import type { SideWords } from "./words";

export const CARDS = ["goal", "plan", "files", "colleagues", "agents"] as const;
export type Card = (typeof CARDS)[number];
export type Height = "auto" | "half" | "full" | number;
export const marks: Record<Card, GlyphName> = {
  goal: "goal", plan: "steps", files: "file", colleagues: "colleague", agents: "agents",
};

export function cardNames(words: SideWords): Record<Card, string> {
  return { goal: words.pages.goal, plan: words.pages.plan, files: words.pages.files,
    colleagues: words.collab.groups.colleagues, agents: words.collab.groups.agents };
}

const HIDDEN = "side-home-hidden";
const ORDER = "side-home-order";
const FOLDED = "side-home-folded";
const HEIGHTS = "side-home-heights";

function read(key: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

function known(value: unknown): Card[] {
  if (!Array.isArray(value)) return [];
  return [...new Set(value.filter((id): id is Card => CARDS.includes(id)))];
}

function ordering(value: unknown): Card[] {
  const order = known(value);
  // Older orders omitted the goal, which always stood first.
  if (!order.includes("goal")) order.unshift("goal");
  return [...order, ...CARDS.filter((id) => !order.includes(id))];
}

export const minimum: Record<Card, number> = {
  goal: 96, plan: 144, files: 142, colleagues: 108, agents: 108,
};
export const MAX_HEIGHT = 8192;

function heights(value: unknown): Partial<Record<Card, Height>> {
  const valid: Partial<Record<Card, Height>> = {};
  if (!value || typeof value !== "object") return valid;
  for (const id of CARDS) {
    const height = (value as Record<string, unknown>)[id];
    if (height === "half" || height === "full") valid[id] = height;
    if (typeof height === "number" && Number.isFinite(height) && height > 0) {
      valid[id] = Math.max(minimum[id], Math.min(MAX_HEIGHT, Math.round(height)));
    }
  }
  return valid;
}

let order = ordering(read(ORDER));
const hidden = new Set(known(read(HIDDEN)));
const folded = new Set(known(read(FOLDED)));
let sizes = heights(read(HEIGHTS));
type Change = "order" | "show" | "fold" | "size";
const views = new Set<(change: Change, id?: Card) => void>();

function record(change: Change, key: string, value: unknown, id?: Card): void {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Storage can be disabled. All open views still share the choice.
  }
  for (const update of [...views]) update(change, id);
}

export function onCardsChosen(update: (change: Change, id?: Card) => void): () => void {
  views.add(update);
  return () => views.delete(update);
}

export function cardOrder(): readonly Card[] { return order; }
export function cardHidden(card: Card): boolean { return hidden.has(card); }
export function cardFolded(card: Card): boolean { return folded.has(card); }
export function cardHeight(card: Card): Height { return sizes[card] ?? "auto"; }

export function moveCard(card: Card, before: Card | null): void {
  if (before === card) return;
  const next = order.filter((one) => one !== card);
  const at = before === null ? -1 : next.indexOf(before);
  next.splice(at < 0 ? next.length : at, 0, card);
  if (next.every((id, index) => id === order[index])) return;
  order = next;
  record("order", ORDER, next, card);
}

export function showCard(card: Card, shown: boolean): void {
  if (shown === !hidden.has(card)) return;
  if (shown) hidden.delete(card);
  else hidden.add(card);
  record("show", HIDDEN, [...hidden], card);
}

export function foldCard(card: Card, shut: boolean): void {
  if (folded.has(card) === shut) return;
  if (shut) folded.add(card);
  else folded.delete(card);
  record("fold", FOLDED, [...folded], card);
}

export function sizeCard(card: Card, height: Height): void {
  const next = heights({ ...sizes, [card]: height });
  if (next[card] === sizes[card]) return;
  sizes = next;
  record("size", HEIGHTS, sizes, card);
}

export function resetHeights(): void {
  if (!Object.keys(sizes).length) return;
  sizes = {};
  record("size", HEIGHTS, sizes);
}
