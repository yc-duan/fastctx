import type { Popover } from "../conversation/popover";

/** Keep the menu inside the visible scroll pane, including the second card
 *  on a wide page. Its position is relative to the original button. */
export function alignChoices(element: HTMLElement, anchor: HTMLElement, panel?: Popover): void {
  if (panel) {
    element.addEventListener("keydown", (event) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        panel.hide();
        anchor.focus({ preventScroll: true });
        return;
      }
      const keys = ["ArrowDown", "ArrowUp", "Home", "End"];
      if (!keys.includes(event.key)) return;
      const items = [...element.querySelectorAll<HTMLElement>('[role="menuitemradio"]:not(:disabled)')];
      if (!items.length) return;
      event.preventDefault();
      const at = items.indexOf(document.activeElement as HTMLElement);
      const index = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 :
        (at + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
      items[index]!.focus();
    });
  }
  const clip = anchor.closest(".scroller")?.getBoundingClientRect();
  const left = Math.max(0, clip?.left ?? 0) + 10;
  const right = Math.min(innerWidth, clip?.right ?? innerWidth) - 10;
  const top = Math.max(0, clip?.top ?? 0) + 10;
  const bottom = Math.min(innerHeight, clip?.bottom ?? innerHeight) - 10;
  const rect = anchor.getBoundingClientRect();
  element.style.left = "0";
  element.style.top = "";
  element.style.bottom = "";
  element.style.maxHeight = "";
  const width = element.offsetWidth;
  const x = Math.min(Math.max(rect.left, left), right - width);
  element.style.left = `${Math.round(x - rect.left)}px`;
  const below = bottom - rect.bottom - 6;
  const above = rect.top - top - 6;
  const lift = below < Math.min(element.offsetHeight, 200) && above > below;
  if (lift) {
    element.style.top = "auto";
    element.style.bottom = "calc(100% + 6px)";
  }
  element.style.maxHeight = `${Math.max(40, Math.min(520, lift ? above : below))}px`;
}
