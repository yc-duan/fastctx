/** Keep unchanged groups attached while another machine's book arrives.
 *  A selection or an expanded diff inside such a group survives a refresh. */
export function updateGroups(list: HTMLElement, html: string): void {
  const next = document.createElement("template");
  next.innerHTML = html;
  const groups = new Map(Array.from(list.querySelectorAll<HTMLElement>(":scope > [data-group-key]"),
    (item) => [item.dataset.groupKey!, item]));
  let before = list.firstElementChild;
  for (const item of Array.from(next.content.children)) {
    const key = item.getAttribute("data-group-key");
    const old = key === null ? null : groups.get(key);
    const keep = old?.isEqualNode(item) ? old : item;
    if (keep !== before) list.insertBefore(keep, before);
    before = keep.nextElementSibling;
  }
  while (before) {
    const rest = before.nextElementSibling;
    before.remove();
    before = rest;
  }
}
