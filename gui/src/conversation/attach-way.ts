// The paperclip offers a new upload or an original from the account.
// Touch devices get the camera in the same menu.

import type { AttachWords } from "./attach";
import { glyph } from "./glyphs";
import { escape } from "./prose";

export function wireAttach(
  page: HTMLElement,
  button: HTMLButtonElement,
  menus: HTMLElement,
  words: AttachWords,
  ways: { files(): void; photo(): void; stored?:(()=>void) | undefined },
): void {
  button.hidden = false;
  button.innerHTML = glyph("attach", 18);
  button.setAttribute("aria-label", words.attach);
  button.title = words.attach;
  const camera=matchMedia("(pointer: coarse)").matches;
  if (!camera && !ways.stored) {
    button.addEventListener("click", () => ways.files());
    return;
  }
  const menu = document.createElement("div");
  menu.className = "composer-menu attach-pop";
  menu.setAttribute("role", "menu");
  menu.hidden = true;
  menu.innerHTML =
    (camera ? `<button class="attach-row" type="button" role="menuitem" data-way="photo">${glyph("camera", 18)}<span>${escape(words.photo)}</span></button>` : "") +
    `<button class="attach-row" type="button" role="menuitem" data-way="files">${glyph("attach", 18)}<span>${escape(words.attach)}</span></button>`+
    (ways.stored ? `<button class="attach-row" type="button" role="menuitem" data-way="stored">${glyph("disk",18)}<span>${escape(words.stored)}</span></button>`:"");
  menus.append(menu);
  button.setAttribute("aria-haspopup", "menu");
  button.setAttribute("aria-expanded", "false");
  const show = (open: boolean) => {
    menu.hidden = !open;
    button.setAttribute("aria-expanded", String(open));
  };
  button.addEventListener("click", () => show(menu.hidden));
  menu.addEventListener("keydown",event=>{
    const rows=[...menu.querySelectorAll<HTMLButtonElement>("button")];
    if(!["ArrowDown","ArrowUp","Home","End"].includes(event.key))return;
    event.preventDefault();event.stopPropagation();
    const at=rows.findIndex(el=>el===document.activeElement);
    const next=event.key==="Home"?0:event.key==="End"?rows.length-1:at+(event.key==="ArrowDown"?1:-1);
    rows[(next+rows.length)%rows.length]?.focus();
  });
  button.addEventListener("keydown",event=>{
    if(["ArrowDown","ArrowUp"].includes(event.key)){
      event.preventDefault();show(true);
      menu.querySelector<HTMLButtonElement>(event.key==="ArrowDown"?"button":"button:last-child")?.focus();
    }
  });
  menu.addEventListener("click", (event) => {
    const way = (event.target as HTMLElement).closest<HTMLElement>("[data-way]")?.dataset.way;
    if (!way) return;
    show(false);
    if (way === "photo") ways.photo();
    else if(way==="stored")ways.stored?.();
    else ways.files();
  });
  page.addEventListener("pointerdown", (event) => {
    const target = event.target as Node;
    if (!menu.hidden && !menu.contains(target) && !button.contains(target)) show(false);
  });
  page.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !menu.hidden) {
      show(false);
      button.focus();
    }
  });
}
