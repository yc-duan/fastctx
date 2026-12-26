import { ActsMenu, type MenuEntry } from "../app/acts-menu";
import { arrangeCards } from "./arrange";
import { cardHidden, cardNames, cardOrder, marks, showCard, type Card } from "./shown";
import type { Dock } from "./pane";
import type { SideWords } from "./words";

export function cardMenu(
  menu: ActsMenu, anchor: HTMLElement | [number, number], words: SideWords,
  choices: {
    card?: Card | undefined;
    pull?: (() => void) | undefined;
    placement?: { current: Dock; available: readonly Dock[]; set(dock: Dock): void };
  },
): void {
  const { card, pull, placement } = choices;
  const names = cardNames(words);
  const entries: MenuEntry[] = [];
  if (pull) entries.push({ act: "pull", icon: "dock-out", label: words.board.out });
  entries.push({ act: "layout", icon: "tune", label: words.home.layout }, { rule: true });
  for (const id of cardOrder()) {
    entries.push({
      act: id, icon: marks[id], label: names[id], on: !cardHidden(id),
      toggle: {
        key: id,
        async change(on) { showCard(id, on); return true; },
      },
    });
  }
  if (placement) {
    entries.push({ rule: true });
    for (const dock of ["right", "bottom", "left"] as const) {
      entries.push({ act: dock, label: words.docks[dock], checked: placement.current === dock, disabled: !placement.available.includes(dock) });
    }
  }
  const choose = (act: string) => {
    if (act === "layout") arrangeCards(words, card);
    else if (act === "pull") pull?.();
    else if (act === "right" || act === "bottom" || act === "left") placement?.set(act);
  };
  if (Array.isArray(anchor)) menu.openAt(anchor, words.home.shows, entries, choose);
  else menu.open(anchor, words.home.shows, entries, choose);
}
