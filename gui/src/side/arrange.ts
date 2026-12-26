// Keyboard and touch alternatives to carrying a card by its title or
// dragging its bottom edge. The list includes cards with no data yet.
import { Sheet } from "../app/confirm";
import { checkBox } from "../plan/render";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import {
  cardHeight, cardHidden, cardNames, cardOrder, MAX_HEIGHT, minimum, moveCard, onCardsChosen,
  resetHeights, showCard, sizeCard, type Card, type Height,
} from "./shown";
import type { SideWords } from "./words";
import "./arrange.css";

export function arrangeCards(words: SideWords, initial?: Card): void {
  const sheet = new Sheet("card-layout", true);
  const text = words.home;
  const names = cardNames(words);
  const body = sheet.body;
  body.innerHTML = sheet.head(text.layout, words.close) +
    `<div class="cl-scroll"><p class="cl-hint">${escape(text.hint)}</p><div class="cl-list"></div></div>
    <div class="sheet-foot"><button class="text-button cl-reset" type="button">${escape(text.restore)}</button>
    <button class="sheet-go" type="button">${escape(text.done)}</button></div>`;
  const list = body.querySelector<HTMLElement>(".cl-list")!;
  const reset = body.querySelector<HTMLButtonElement>(".cl-reset")!;
  const rows = new Map<Card, HTMLElement>();
  let open = initial;

  for (const id of cardOrder()) {
    const row = document.createElement("section");
    row.className = "cl-row";
    row.dataset.row = id;
    const name = names[id];
    const action = (dir: string, label: string) =>
      `<button type="button" class="icon-button cl-${dir}" title="${escape(label)}" aria-label="${escape(label)}">${glyph("send", 18)}</button>`;
    row.innerHTML = `<div class="cl-line">
      <button type="button" class="cl-show" role="checkbox"><span>${checkBox(true, id)}${checkBox(false, id)}</span><bdi>${escape(name)}</bdi></button>
      <button type="button" class="cl-size"><span></span>${glyph("chevron", 14)}</button>
      ${action("up", text.earlier(name))}${action("down", text.later(name))}
      </div>
      <div class="cl-options" role="group" aria-label="${escape(text.height(name))}" hidden>
        <div class="segmented">${(["auto", "half", "full"] as const).map((mode) =>
          `<button type="button" class="segment" data-mode="${mode}">${escape(text.sizes[mode])}</button>`).join("")}</div>
        <label class="cl-pixels"><input type="text" inputmode="numeric" maxlength="4" autocomplete="off" placeholder="—" aria-label="${escape(text.pixels)}"><span>px</span></label>
      </div>`;
    rows.set(id, row);
    const input = row.querySelector("input")!;
    const apply = () => {
      const value = input.value.trim();
      if (value && /^\d+$/.test(value)) sizeCard(id, Math.max(minimum[id], Math.min(MAX_HEIGHT, Number(value))));
      else if (!value && typeof cardHeight(id) === "number") sizeCard(id, "auto");
      input.value = custom(id);
    };
    input.addEventListener("change", apply);
    input.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" || event.isComposing) return;
      event.preventDefault();
      apply();
      input.blur();
    });
    row.addEventListener("click", (event) => {
      const target = (event.target as Element).closest("button");
      if (!target) return;
      const ids = cardOrder();
      const at = ids.indexOf(id);
      if (target.matches(".cl-show")) showCard(id, cardHidden(id));
      if (target.matches(".cl-size")) {
        open = open === id ? undefined : id;
        paint();
      }
      if (target.dataset.mode) sizeCard(id, target.dataset.mode as Height);
      if (target.matches(".cl-up") && at > 0) moveCard(id, ids[at - 1]!);
      if (target.matches(".cl-down") && at < ids.length - 1) moveCard(id, ids[at + 2] ?? null);
      if (target.matches(".cl-up, .cl-down, .cl-size")) {
        if (!target.disabled) target.focus({ preventScroll: true });
        else row.querySelector<HTMLButtonElement>(".cl-size")?.focus({ preventScroll: true });
        row.scrollIntoView({ block: "nearest" });
      }
    });
  }

  function custom(id: Card): string {
    const value = cardHeight(id);
    return typeof value === "number" ? String(value) : "";
  }

  function paint(): void {
    const ids = cardOrder();
    ids.forEach((id, i) => {
      const row = rows.get(id)!;
      if (list.children[i] !== row) list.insertBefore(row, list.children[i] ?? null);
      const value = cardHeight(id);
      const label = typeof value === "number" ? `${value} px` : text.sizes[value];
      const size = row.querySelector<HTMLButtonElement>(".cl-size")!;
      size.querySelector("span")!.textContent = label;
      size.setAttribute("aria-expanded", String(open === id));
      size.setAttribute("aria-label", `${text.height(names[id])}: ${label}`);
      row.querySelector(".cl-show")!.setAttribute("aria-checked", String(!cardHidden(id)));
      row.querySelector<HTMLButtonElement>(".cl-up")!.disabled = i === 0;
      row.querySelector<HTMLButtonElement>(".cl-down")!.disabled = i === ids.length - 1;
      row.querySelector<HTMLElement>(".cl-options")!.hidden = open !== id;
      for (const button of row.querySelectorAll<HTMLButtonElement>("[data-mode]")) {
        const chosen = button.dataset.mode === value;
        button.setAttribute("aria-pressed", String(chosen));
        button.classList.toggle("chosen", chosen);
      }
      const field = row.querySelector("input")!;
      if (field !== document.activeElement) field.value = custom(id);
      const visible = document.querySelector<HTMLElement>(`.sh-stack:not(.sh-focused) .sh-card[data-of="${id}"]:not(.shut, [hidden])`);
      field.placeholder = visible?.offsetHeight ? String(visible.offsetHeight) : "—";
    });
    reset.disabled = ids.every((id) => cardHeight(id) === "auto");
  }

  reset.addEventListener("click", resetHeights);
  body.querySelector(".sheet-go")!.addEventListener("click", () => sheet.close());
  body.addEventListener("submit", (event) => event.preventDefault());
  paint();
  const off = onCardsChosen(paint);
  sheet.dialog.addEventListener("close", off, { once: true });
  sheet.show();
  if (open) rows.get(open)?.scrollIntoView({ block: "nearest" });
}
