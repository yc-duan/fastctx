/** Keep a text field or keyboard-operated button stable through a background
 *  update. Only a control for the same person and action can receive focus. */
export function preserveFocus(root: HTMLElement): () => void {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || !root.contains(active)) return () => {};
  const input = active instanceof HTMLInputElement;
  if (!input && !active.matches(":focus-visible")) return () => {};
  const keys = ["data-limit-of", "data-act", "data-row", "data-person", "data-value", "data-id", "data-go", "name"];
  const attrs = keys.filter((key) => active.hasAttribute(key));
  if (!attrs.length) return () => {};
  const match = active.tagName + attrs.map((key) => `[${key}="${CSS.escape(active.getAttribute(key)!)}"]`).join("");
  const range = input ? [active.selectionStart, active.selectionEnd] as const : null;
  return () => {
    if (active.isConnected) return;
    const all = root.querySelectorAll<HTMLElement>(match);
    const fresh = all.length === 1 ? all[0] : null;
    if (!fresh || fresh.matches(":disabled") || fresh.closest("[inert]")) return;
    fresh.focus({ preventScroll: true });
    if (input && fresh instanceof HTMLInputElement && range) {
      fresh.value = active.value;
      if (range[0] !== null && range[1] !== null) fresh.setSelectionRange(...range);
    }
  };
}
