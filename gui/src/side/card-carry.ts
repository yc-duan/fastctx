// Reorder by a title without moving its page during the drag. A release
// outside the panel may detach it; an unchanged slot is always a no-op.
import type { CardPointer } from "./card-pointer";
import type { OverviewCard } from "./overview-card";
import { moveCard, type Card } from "./shown";

export interface Bounds { left: number; top: number; width: number; height: number }

export function carryCard(
  event: PointerEvent, pointer: CardPointer, stack: HTMLElement, card: OverviewCard,
  detach?: (id: Card, from: Bounds) => void,
): void {
  if (pointer.held || event.pointerType === "touch" || stack.closest(".sp-over")) return;
  const from = card.element.getBoundingClientRect();
  const surface = stack.closest(".sp-panel") ?? stack;
  const x = event.clientX - from.left;
  const y = event.clientY - from.top;
  let ghost: HTMLElement | undefined;
  let line: HTMLElement | undefined;
  let frame = 0;
  let slot: Card | null | undefined;
  let left = 0;
  let top = 0;

  function guide(at: PointerEvent): void {
    if (!ghost || !line) return;
    const panel = surface.getBoundingClientRect();
    const box = stack.getBoundingClientRect();
    const outside = at.clientX < panel.left || at.clientX > panel.right || at.clientY < panel.top || at.clientY > panel.bottom;
    ghost.classList.toggle("leaving", !!detach && outside);
    slot = undefined;
    line.hidden = true;
    if (outside) return;
    const speed = at.clientY < box.top + 26 ? -9 : at.clientY > box.bottom - 26 ? 9 : 0;
    if (speed && (speed < 0 ? stack.scrollTop > 0 : stack.scrollTop + stack.clientHeight < stack.scrollHeight)) {
      frame = requestAnimationFrame(() => {
        stack.scrollTop += speed;
        guide(at);
      });
    }
    const others = [...stack.querySelectorAll<HTMLElement>(":scope > .sh-card:not([hidden])")];
    const next = others.find((one) => {
      const rect = one.getBoundingClientRect();
      return at.clientY < rect.top + rect.height / 2;
    });
    const index = others.indexOf(card.element);
    if (index < 0 || next === card.element || next === others[index + 1]) return;
    slot = (next?.dataset.of as Card | undefined) ?? null;
    const edge = next ? next.getBoundingClientRect().top - 4 : others[others.length - 1]!.getBoundingClientRect().bottom + 4;
    line.hidden = false;
    line.style.cssText = `left:${from.left}px;width:${from.width}px;top:${Math.min(box.bottom - 2, Math.max(box.top, edge - 1))}px`;
  }

  pointer.start(event, card.top, 6, (at) => {
    if (!ghost) {
      ghost = card.top.cloneNode(true) as HTMLElement;
      ghost.className = "sh-ghost";
      ghost.inert = true;
      ghost.style.width = `${from.width}px`;
      line = document.createElement("div");
      line.className = "sh-drop";
      document.body.append(ghost, line);
      card.element.classList.add("lifted");
      document.documentElement.classList.add("sh-carrying");
    }
    left = at.clientX - x;
    top = at.clientY - y;
    ghost.style.transform = `translate(${left}px, ${top}px)`;
    cancelAnimationFrame(frame);
    guide(at);
  }, (commit, moved) => {
    if (!moved) return;
    cancelAnimationFrame(frame);
    const outside = ghost?.classList.contains("leaving");
    ghost?.remove();
    line?.remove();
    card.element.classList.remove("lifted");
    document.documentElement.classList.remove("sh-carrying");
    if (!commit) return;
    if (slot !== undefined) moveCard(card.id, slot);
    else if (outside) detach?.(card.id, { left, top, width: from.width, height: from.height });
  });
}
