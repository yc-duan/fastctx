// The intermediate zoom level can have room for a legible name long
// before a title strip is tall enough for its menu. Keep the text and
// the area that selects the machine on the same scale threshold.
import { escape } from "../conversation/prose";
import type { Bounds } from "../map-canvas";
import { nameInGroup } from "./machine-groups";
import type { MachineMapScene } from "./machine-map";
import { RING, ROW, type Placement } from "./map-layout";

export function namedRings(room: number, scale: number, font: number): boolean {
  return ROW * scale >= Math.max(24, font * 1.7) && room * scale >= 3.6 * font;
}

export function ringNames(scene: MachineMapScene, layout: Placement, region: Bounds, room: number): string[] {
  const text: string[] = [];
  const right = region.x + region.width;
  const below = region.y + region.height;
  for (const node of scene.nodes) {
    const point = layout.machines.get(node.key);
    if (!point) continue;
    const [x, y] = point;
    if (x > right || x + RING + room + 15 < region.x || y < region.y || y > below) continue;
    const name = nameInGroup(node.name, node.group?.within ? node.group.label : null);
    const muted = node.online === false || node.hold === "visitor";
    const dim = (scene.lit && !scene.lit.has(node.key)) || (scene.found && !scene.found.has(node.key));
    const place = `--x:${(x + RING + 15).toFixed(1)};--y:${y.toFixed(1)};--room:${room.toFixed(1)}`;
    text.push(`<div class="mw-machine${muted ? " quiet" : ""}${dim ? " unlit" : ""}" data-name="${escape(node.key)}" style="${place}"><span class="mw-name">${escape(name)}</span></div>`);
  }
  return text;
}
