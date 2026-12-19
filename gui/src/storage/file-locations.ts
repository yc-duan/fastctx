import { bytesSaid } from "../bytes";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { pages } from "../film/picture";
import type { FileEntry, StorageView } from "../world/storage";
import { deviceMark } from "./diagram";
import type { Words } from "./shared";

export interface Location {
  id: string;
  name: string;
  size: number;
  count: number;
}

export function locations(entries: readonly FileEntry[], view: StorageView): Location[] {
  const items = new Map<string, Location>();
  const names = new Map(view.devices.map((d) => [d.id, d.name]));
  for (const { file } of entries) {
    let location = items.get(file.computer);
    if (!location) {
      location = { id: file.computer, name: names.get(file.computer) ?? file.name, size: 0, count: 0 };
      items.set(file.computer, location);
    }
    location.size += file.file.size;
    location.count++;
  }
  return [...items.values()].sort((a, b) => b.size - a.size || a.name.localeCompare(b.name));
}

/** Each machine selects the same collection that its count and size describe. */
export function locationStrip(places: Location[], current: string, view: StorageView, loading: boolean, t: Words): string {
  const devices = new Map(view.devices.map((d) => [d.id, d]));
  const number = (n: number) => t(`${n} 个文件`, n === 1 ? "1 file" : `${n} files`);
  const one = (id: string, name: string, image: string, amount: string, count: number) => {
    const full = [name, number(count), amount].join(t("，", ", "));
    return `<button type="button" class="stg-store" aria-pressed="${current === id}" data-stg="store-${escape(id)}" title="${escape(full)}" aria-label="${escape(full)}">
      ${image}<span><span dir="auto">${escape(name)}</span><small>${amount}${loading ? "…" : ""}</small></span></button>`;
  };
  const size = places.reduce((n, p) => n + p.size, 0);
  const count = places.reduce((n, p) => n + p.count, 0);
  const shown = places.length > 3 ? places.slice(0, 2) : places.slice();
  const selected = places.find((p) => p.id === current);
  if (selected && !shown.includes(selected)) shown[shown.length - 1] = selected;
  return `<div class="stg-stores" role="group" aria-label="${t("按原件位置筛选", "Filter by file location")}">
    ${one("", t("全部", "All"), pages, bytesSaid(size), count)}
    ${shown.map((p) => one(p.id, p.name, deviceMark(devices.get(p.id)), bytesSaid(p.size), p.count)).join("")}
    ${places.length > shown.length ? `<button type="button" class="stg-store stg-more-stores" data-stg="places" aria-label="${t("所有存放位置", "All locations")}">${glyph("more", 19)}<span>${t("更多", "More")}</span></button>` : ""}
  </div>`;
}
