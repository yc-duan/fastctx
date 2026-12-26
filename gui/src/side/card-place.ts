// Use the card the reader can identify, not a distance from the start
// of a stack whose earlier entries can appear, disappear or resize.
export interface CardPlace {
  top: number;
  anchors: { element: HTMLElement; at: number }[];
}

export function rememberCards(stack: HTMLElement): CardPlace | null {
  if (!stack.isConnected || stack.classList.contains("sh-focused") || !stack.clientHeight) return null;
  const top = stack.scrollTop;
  if (top < 1) return null;
  const height = stack.clientHeight;
  const visible = [...stack.querySelectorAll<HTMLElement>(":scope > .sh-card:not([hidden])")]
    .map((element) => ({ element, at: element.offsetTop - top }))
    .filter(({ element, at }) => at < height && at + element.offsetHeight > 0);
  // A title near the top is more stable than the last lines of a preceding
  // card. If a single long page fills the view, stay with that page.
  const first = visible.findIndex(({ at }) => at >= 0 && at < height * 0.6);
  if (first > 0) visible.unshift(...visible.splice(first, 1));
  return { top, anchors: visible };
}

export function restoreCards(stack: HTMLElement, place: CardPlace | null): void {
  if (!place || !stack.clientHeight || stack.classList.contains("sh-focused")) return;
  const kept = place.anchors.find(({ element }) => !element.hidden && element.parentElement === stack);
  const top = kept ? kept.element.offsetTop - kept.at : place.top;
  if (Math.abs(stack.scrollTop - top) >= 0.5) stack.scrollTop = top;
}
