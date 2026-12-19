import type { MenuAct } from "../app/acts-menu";
import { Sheet } from "../app/confirm";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Context } from "./context";
import { choose, searchBox, type Words } from "./shared";

/** Keep the search field in place as long lists are narrowed. */
export function filterRows(root: HTMLElement, selector: string, t: Words): void {
  const field = root.querySelector<HTMLInputElement>("[data-find]");
  if (!field) return;
  const rows = Array.from(root.querySelectorAll<HTMLElement>(selector));
  const empty = document.createElement("p");
  empty.className = "stg-empty-line";
  empty.textContent = t("没有匹配项", "No matches");
  empty.hidden = true;
  rows[0]?.parentElement?.append(empty);
  field.oninput = () => {
    const query = field.value.trim().toLocaleLowerCase();
    let matches = 0;
    for (const row of rows) {
      row.hidden = !!query && !row.textContent?.toLocaleLowerCase().includes(query);
      if (!row.hidden) matches++;
    }
    empty.hidden = !!matches;
  };
  field.onkeydown = (e) => {
    if (e.key === "Enter") e.preventDefault();
  };
}

export function selectOption(
  ctx: Context,
  anchor: HTMLElement,
  title: string,
  items: MenuAct[],
  apply: (key: string) => void
): Sheet | null {
  if (items.length <= 8) {
    choose(anchor, title, items, apply);
    return null;
  }
  const { t } = ctx;
  const sheet = new Sheet("stg-sheet stg-chooser");
  sheet.body.classList.add("stg-edit");
  sheet.body.innerHTML = `${sheet.head(title, t("关闭", "Close"))}
    <div class="stg-edit-main">
    ${searchBox(t("查找", "Search"), "")}
    <div class="stg-choose scroller">${items
      .map(
        (item, i) => `<button type="button" data-option="${i}" aria-pressed="${!!item.checked}">
      ${item.icon ? glyph(item.icon, 18) : ""}<span dir="auto">${escape(item.label)}</span>
      ${item.checked ? glyph("check", 16) : ""}
    </button>`
      )
      .join("")}</div></div>`;
  filterRows(sheet.body, "[data-option]", t);
  sheet.body.onclick = (e) => {
    const row = (e.target as Element).closest<HTMLElement>("[data-option]");
    if (!row || !ctx.current()) return;
    const item = items[Number(row.dataset.option)];
    if (item) {
      sheet.close();
      apply(item.act);
    }
  };
  sheet.show();
  const selected = sheet.body.querySelector<HTMLElement>('[aria-pressed="true"]');
  selected?.scrollIntoView({ block: "nearest" });
  return sheet;
}
