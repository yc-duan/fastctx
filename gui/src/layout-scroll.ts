// Native scroll events are delivered later and multiple writes may share
// one event. A write to preserve layout must not look like a reader gesture.
// Record the position the browser accepted (including rounding and clamps),
// so a subsequent wheel or touch in the same frame still has its own delta.
const positions = new WeakMap<HTMLElement, number>();

export function atLayoutPosition(box: HTMLElement): boolean {
  return positions.get(box) === box.scrollTop;
}

export function recordScroll(box: HTMLElement): number {
  const at = box.scrollTop;
  const from = positions.get(box) ?? at;
  positions.set(box, at);
  return at - from;
}

export function layoutScroll(box: HTMLElement, top: number): void {
  box.scrollTop = top;
  recordScroll(box);
}
