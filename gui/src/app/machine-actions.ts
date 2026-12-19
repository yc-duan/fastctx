import { glyph, type GlyphName } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { ActsMenu } from "./acts-menu";
import { link } from "./places";
import type { MachinesWords } from "./account-words";
import type { MachinePageWords } from "./machine-page-words";
import type { Machine } from "./reach";

interface Item {
  act: string;
  icon: GlyphName;
  label: string;
  href?: string;
}

export function machineActions(machine: Machine, names: MachinesWords, page: MachinePageWords,
  enabled: { talk: boolean; managed: boolean; share: boolean; rename: boolean }): Item[] {
  const all: Item[] = [];
  const name = machine.written;
  if (!enabled.managed) {
    if (enabled.talk) all.push({ act: "talk", icon: "plus", label: names.talk });
    all.push({ act: "agents", icon: "agents", label: names.hosts, href: link({kind: "agents", machine: name}) });
  }
  if (enabled.share) all.push({ act: "share", icon: "colleague", label: names.share });
  if (!enabled.managed) {
    const href = link({ kind: "files", machine: machine.here ? machine.name : name, path: null, tab: null });
    all.push({ act: "files", icon: "folder", label: page.files, href });
  }
  if (enabled.rename) all.push({ act: "rename", icon: "edit", label: page.rename });
  all.push({ act: "map", icon: "machine", label: page.onMap, href: link({kind: "machines", focus: name}) });
  return all;
}

/** The wide header and the phone menu project the same allowed actions. */
export class MachineActions {
  private readonly menu = new ActsMenu();
  private items: Item[] = [];
  private machine = "";
  private drawn = "";

  render(machine: string, items: Item[], label: string): string {
    const markup = items.filter((entry) => entry.act !== "rename").map(({act, icon, label, href}) => {
      const title = escape(label);
      const attrs = `title="${title}" aria-label="${title}"`;
      if (act === "map") return `<a class="icon-button mp-act-map" href="${escape(href!)}" ${attrs}>${glyph(icon, 17)}</a>`;
      const content = `${glyph(icon, 15)}<span>${title}</span>`;
      const style = `class="text-button quiet-button mp-act" data-action-name="${act}" ${attrs}`;
      return href ? `<a ${style} href="${escape(href)}">${content}</a>` :
        `<button ${style} type="button" data-act="${act}">${content}</button>`;
    }).join("");
    const html = markup + (items.length
      ? `<button class="icon-button mp-more" type="button" data-act="machine-actions" aria-haspopup="menu" aria-expanded="false" aria-label="${escape(label)}">${glyph("more", 18)}</button>`
      : "");
    if (machine !== this.machine || html !== this.drawn) this.close();
    this.machine = machine;
    this.items = items;
    this.drawn = html;
    return html;
  }

  open(anchor: HTMLElement, act: (name: string) => void): void {
    this.menu.open(anchor, this.machine, this.items.filter((item) => item.act !== "talk"), (id) => {
      const item = this.items.find((entry) => entry.act === id);
      if (!item) return;
      if (item.href) location.hash = item.href;
      else act(id);
    });
  }

  close(): void {
    this.menu.close();
  }
}
