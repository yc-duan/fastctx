// Measure content only on structural changes and when the panel or an
// intrinsic measurement changes. A drag writes one card and no preferences
// until release. Manual heights do not feed back into the auto allocator.
import { touchHandled } from "../app/press";
import { inEditor } from "../world/editor";
import { cancelHandoff } from "../scroll-handoff";
import { rememberCards, restoreCards, type CardPlace } from "./card-place";
import type { OverviewCard } from "./overview-card";
import type { CardPointer } from "./card-pointer";
import { cardHeight, minimum, sizeCard, type Card } from "./shown";

interface Room {
  card: OverviewCard;
  chrome: number;
  min: number;
  wanted: number;
  weight: number;
  automatic: number;
}

// First allow enough room to read each kind of content, scrolling the
// stack instead of compressing cards to strips. Share any spare room among
// the longer pages. Short pages return their unused portion.
function distribute(rows: Room[], available: number): void {
  let left = available - rows.reduce((sum, row) => sum + row.automatic, 0);
  let hungry = rows.filter((row) => row.wanted > row.automatic);
  while (left >= 1 && hungry.length) {
    const weight = hungry.reduce((sum, row) => sum + row.weight, 0);
    const share = left / weight;
    for (const row of hungry) {
      const more = Math.min(row.wanted - row.automatic, row.weight * share);
      row.automatic += more;
      left -= more;
    }
    hungry = hungry.filter((row) => row.wanted > row.automatic);
  }
}

// Read the natural text and row tracks, not a scrollHeight stretched to
// the user's last size. Search and directory loading keep their room.
function intrinsic(card: OverviewCard): number {
  const page = card.content;
  if (!card.issue.hidden) return Infinity;
  if (card.id === "goal") return page.firstElementChild?.getBoundingClientRect().height ?? 0;
  if (card.id === "plan") {
    const heading = page.querySelector<HTMLElement>(".pb-head");
    const text = page.querySelector<HTMLElement>(".pb-sheet");
    return heading && text ? heading.offsetHeight + text.offsetHeight + 28 : Infinity;
  }
  if (card.id === "files") {
    // A short change list is not the height of the directory browser.
    if (inEditor() && page.querySelector(".sf-folders:not([hidden])")) return Infinity;
    const rows = page.querySelector(".cf-files")?.childElementCount;
    return rows ? 52 + rows * 44 : Infinity;
  }
  if (page.querySelector(".roster-controls:not([hidden])")) return Infinity;
  return page.querySelector<HTMLElement>(".roster-track")?.offsetHeight ?? 0;
}

// Leave at least one useful row under each fixed toolbar. The same
// limit is used by pointer, keyboard and preset controls.
function lowerBound(card: OverviewCard, chrome: number): number {
  const toolbar = card.content.querySelector<HTMLElement>(".sf-head, .roster-controls:not([hidden])");
  const tools = toolbar ? toolbar.offsetHeight + parseFloat(getComputedStyle(toolbar).marginBottom) : 0;
  const line = card.id === "files" ? 44 : card.id === "goal" ? 36 : 54;
  return Math.max(minimum[card.id], chrome + tools + line);
}

const preferred: Record<Card, number> = { goal: 176, plan: 320, files: 248, colleagues: 256, agents: 256 };

export class CardSizes {
  private readonly observer: ResizeObserver;
  private readonly dimensions = new Map<Card, { chrome: number; min: number; max: number; height: number }>();
  private moving = false;
  private queued = false;
  private reserve = 0;
  private anchor: CardPlace | null = null;

  constructor(
    private readonly stack: HTMLElement,
    private readonly cards: ReadonlyMap<Card, OverviewCard>,
    private readonly pointer: CardPointer,
    private readonly adjust: (id: Card) => void,
  ) {
    this.observer = new ResizeObserver(() => this.layout());
    this.observer.observe(stack);
    for (const card of cards.values()) {
      this.observer.observe(card.top);
      const folders = inEditor() && card.content.querySelector(".sf-folders");
      if (folders) this.observer.observe(folders);
      for (const measure of card.body.querySelectorAll(".sh-open, .pb-sheet, .pb-head, .roster-track, .roster-controls")) {
        this.observer.observe(measure);
      }
      const grip = card.grip!;
      grip.addEventListener("pointerdown", (e) => this.start(card, e));
      grip.addEventListener("dblclick", () => sizeCard(card.id, "auto"));
      grip.addEventListener("keydown", (e) => this.key(card, e));
    }
    stack.addEventListener("pointerdown", () => cancelHandoff(stack), { capture: true, passive: true });
    stack.addEventListener("wheel", (event) => {
      if (!event.defaultPrevented) cancelHandoff(stack);
    }, { passive: true });
    stack.addEventListener("scroll", () => {
      if (this.reserve && !this.moving) this.fill(0);
    }, { passive: true });
  }

  dispose(): void { this.observer.disconnect(); }

  before(): void {
    if (!this.moving && !this.queued) this.anchor = rememberCards(this.stack);
  }

  // Several changes can arrive in the same notification (for example
  // a group, its count and the first rows). Lay them out together.
  refresh(): void {
    if (this.queued) return;
    this.queued = true;
    queueMicrotask(() => {
      this.queued = false;
      this.layout();
    });
  }

  private layout(): void {
    const stack = this.stack;
    if (this.pointer.held || !stack.isConnected || stack.classList.contains("sh-focused") || !stack.clientHeight) return;
    const anchor = this.anchor ?? rememberCards(stack);
    this.anchor = null;
    const style = getComputedStyle(stack);
    const capacity = Math.round(stack.clientHeight - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom) + this.reserve);
    let available = capacity;
    let count = 0;
    const rows: Room[] = [];
    for (const card of this.cards.values()) {
      if (card.element.hidden) continue;
      if (count++) available -= parseFloat(style.rowGap) || 0;
      const head = card.top.offsetHeight;
      if (card.away || card.element.classList.contains("shut")) {
        available -= head;
        continue;
      }
      const chrome = head + card.grip!.parentElement!.offsetHeight;
      const min = lowerBound(card, chrome);
      const wanted = Math.max(min, Math.min(capacity, Math.ceil(chrome + intrinsic(card))));
      const weight = card.id === "plan" ? 2 : 1;
      const reading = preferred[card.id];
      rows.push({ card, chrome, min, wanted, weight, automatic: Math.min(wanted, reading) });
    }
    distribute(rows, available);
    for (const { card, chrome, min, automatic } of rows) {
      const value = cardHeight(card.id);
      const max = Math.max(min, capacity);
      const chosen = value === "full" ? max : value === "half" ? max / 2 : value;
      const height = chosen === "auto" ? Math.max(min, Math.floor(automatic))
        : Math.round(Math.max(min, Math.min(max, chosen)));
      this.set(card, height, chrome, min, max);
    }
    restoreCards(stack, anchor);
    if (this.reserve) this.fill(0);
  }

  private set(card: OverviewCard, height: number, chrome: number, min: number, max: number): void {
    const old = this.dimensions.get(card.id);
    if (old?.height === height && old.chrome === chrome && old.min === min && old.max === max) return;
    this.dimensions.set(card.id, { chrome, min, max, height });
    card.body.style.setProperty("--reading", `${height - chrome}px`);
    const handle = card.grip!;
    handle.setAttribute("aria-valuemin", String(min));
    handle.setAttribute("aria-valuemax", String(max));
    handle.setAttribute("aria-valuenow", String(height));
    handle.firstElementChild!.textContent = `${height} px`;
  }

  // Shrinking the last card must not push its header down to keep the
  // bottom flush. Keep just the lost scroll range, releasing it on return.
  private fill(extra: number): void {
    const room = this.stack.scrollHeight - this.stack.clientHeight - this.stack.scrollTop;
    const next = Math.max(0, Math.round(this.reserve + extra - room));
    if (next === this.reserve) return;
    this.reserve = next;
    this.stack.style.setProperty("--sh-room", `${next}px`);
  }

  clear(): void {
    this.anchor = null;
    this.reserve = 0;
    this.stack.style.removeProperty("--sh-room");
    cancelHandoff(this.stack);
  }

  private start(card: OverviewCard, event: PointerEvent): void {
    const start = this.dimensions.get(card.id);
    if (!start || this.pointer.held || !event.isPrimary || event.button !== 0) return;
    event.preventDefault();
    cancelHandoff(this.stack);
    const touch = event.pointerType === "touch";
    const top = this.stack.scrollTop;
    this.moving = true;
    let height = start.height;
    let frame = 0;
    const resize = (wanted: number) => {
      const next = Math.min(start.max, Math.max(start.min, Math.round(wanted)));
      if (height === next) return;
      card.element.classList.add("sh-sizing");
      document.documentElement.classList.add("gripping-y");
      if (height > next || this.reserve) this.fill(height - next);
      height = next;
      this.set(card, height, start.chrome, start.min, start.max);
    };
    // A last card can start with its handle flush against the bottom.
    // Continue growing it at the edge, keeping the handle within reach.
    const edge = () => {
      if (!card.grip?.offsetHeight) return this.pointer.cancel();
      const add = Math.min(6, start.max - height);
      if (!add) return;
      resize(height + add);
      this.stack.scrollTop += add;
      frame = requestAnimationFrame(edge);
    };
    this.pointer.start(event, card.grip!, touch ? 5 : 2, (at) => {
      cancelAnimationFrame(frame);
      const dy = at.clientY - event.clientY;
      const bottom = this.stack.getBoundingClientRect().bottom;
      resize(start.height + dy + this.stack.scrollTop - top);
      if (dy > 2 && at.clientY >= bottom - 18) frame = requestAnimationFrame(edge);
    }, (commit, moved) => {
      cancelAnimationFrame(frame);
      this.moving = false;
      if (!commit) {
        this.set(card, start.height, start.chrome, start.min, start.max);
        this.stack.scrollTop = top;
      }
      card.element.classList.remove("sh-sizing");
      document.documentElement.classList.remove("gripping-y");
      // The grip, not the stack's usual reading anchor, owns this reflow.
      // Even at scrollTop zero a new card may have arrived above it.
      const topNow = this.stack.scrollTop;
      this.anchor = { top: topNow, anchors: [{ element: card.element, at: card.element.offsetTop - topNow }] };
      // The release can open a sheet directly under the finger.
      if (commit && touch) touchHandled();
      if (commit && moved && height !== start.height) sizeCard(card.id, height);
      else if (commit && !moved && touch) this.adjust(card.id);
      this.refresh();
    });
  }

  private key(card: OverviewCard, event: KeyboardEvent): void {
    const size = this.dimensions.get(card.id);
    if (!size || this.moving) return;
    const step = event.shiftKey ? 4 : 16;
    switch (event.key) {
      case "ArrowDown": sizeCard(card.id, Math.min(size.max, size.height + step)); break;
      case "ArrowUp": sizeCard(card.id, Math.max(size.min, size.height - step)); break;
      case "Home": sizeCard(card.id, size.min); break;
      case "End": sizeCard(card.id, "full"); break;
      case "Delete": case "Backspace": sizeCard(card.id, "auto"); break;
      case "Enter": case " ": this.adjust(card.id); break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
    queueMicrotask(() => {
      if (document.activeElement !== card.grip) return;
      const box = this.stack.getBoundingClientRect();
      const handle = card.grip!.getBoundingClientRect();
      if (handle.bottom > box.bottom) this.stack.scrollTop += handle.bottom - box.bottom;
      if (handle.top < box.top) this.stack.scrollTop -= box.top - handle.top;
    });
  }
}
