import { mapOf } from "../app/map-of";
import type { MapNode } from "../app/map-nodes";
import type { MachinesWords } from "../app/account-words";
import { link } from "../app/places";
import { machinesOf } from "../app/reach";
import { Sheet } from "../app/confirm";
import { redrawKeepingFocus } from "../app/focus";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Machine } from "../film/picture";
import { t } from "../labels";
import type { WorldNow } from "../world/bridge";
import { equipment, hub, trunk } from "./equipment";
import "./overview.css";

interface Branch {
  key: string;
  label: string;
  nodes: MapNode[];
}

function byOwner(nodes: MapNode[]): Branch[] {
  const branches = new Map<string, Branch>();
  for (const node of nodes) {
    const parent = node.group?.within ?? node.group;
    const key = parent?.key ?? "mine";
    let branch = branches.get(key);
    if (!branch) {
      branch = { key, label: parent?.label ?? node.name, nodes: [] };
      branches.set(key, branch);
    }
    branch.nodes.push(node);
  }
  return [...branches.values()];
}

function localBranches(nodes: MapNode[]): Branch[] {
  const rooms = new Map<string, Branch>();
  const loose = [];
  for (const node of nodes) {
    const group = node.group;
    if (group?.within && !node.here) {
      if (!rooms.has(group.key)) rooms.set(group.key, { key: group.key, label: group.label, nodes: [] });
      rooms.get(group.key)!.nodes.push(node);
    } else loose.push({ key: node.key, label: node.name, nodes: [node] });
  }
  return [...loose, ...rooms.values()];
}

function destination(node: MapNode): string {
  if (node.device || node.hold === "assist") return link({ kind: "machines", focus: node.key });
  return node.hold === "visitor" ? link({ kind: "machines" }) : link({ kind: "machine", name: node.name });
}

function condition(node: MapNode): string {
  return node.online === null ? t("状态未知", "Unknown") : node.online ? t("在线", "Online") : t("离线", "Offline");
}

function summary(nodes: MapNode[]): string {
  const online = nodes.filter((node) => node.online).length;
  return t(`${online} / ${nodes.length} 在线`, `${online}/${nodes.length} online`);
}

/** A compact, keyboard-accessible view of the same tree as Machines.
 *  Keep useful hit targets by opening large groups in a device list. */
export class Overview {
  readonly element = document.createElement("div");
  private readonly details = new Sheet("device-sheet net-sheet");
  private readonly forms = new Map<string, Machine>();
  private readonly choices = new Map<string, Branch>();
  private selected: string | null = null;
  private last: WorldNow | null = null;
  private drawn = "";
  private list = "";

  constructor(private readonly words: MachinesWords) {
    this.element.className = "net-overview";
    this.element.addEventListener("click", (event) => {
      const key = (event.target as Element).closest<HTMLElement>("[data-branch]")?.dataset.branch;
      if (!key || !this.choices.has(key)) return;
      this.selected = key;
      this.list = "";
      this.details.body.innerHTML = `${this.details.head(this.choices.get(key)!.label, t("关闭", "Close"))}
        <label class="net-search">${glyph("search", 16)}<input type="search" placeholder="${t("查找机器", "Find a machine")}" aria-label="${t("查找机器", "Find a machine")}"></label>
        <div class="net-list scroller"></div>`;
      this.fill();
      this.details.show();
      this.details.body.querySelector<HTMLButtonElement>(".sheet-close")?.focus({ preventScroll: true });
    });
    this.details.body.oninput = () => this.fill();
    this.details.body.onsubmit = (event) => event.preventDefault();
    this.details.body.onclick = (event) => {
      if ((event.target as Element).closest("a")) this.details.dismiss();
    };
    this.details.dialog.addEventListener("close", () => {
      if (!this.details.dialog.open) this.selected = null;
    });
  }

  private fill(): void {
    const branch = this.selected && this.choices.get(this.selected);
    if (!branch) return this.details.dismiss();
    const body = this.details.body;
    const query = body.querySelector("input")!.value.trim().toLowerCase();
    const list = body.querySelector<HTMLElement>(".net-list")!;
    const rows = branch.nodes.filter((item) => !query || [item.name, item.group?.label, item.group?.within?.label].some((name) => name?.toLowerCase().includes(query)));
    const html = rows.map((item) => {
      const label = item.group?.within && item.group.label !== branch.label && !item.name.startsWith(item.group.label) ? item.group.label : "";
      return `<a class="net-entry${item.online ? "" : " idle"}" href="${escape(destination(item))}">
        ${glyph(this.form(item), 17)}<span>${escape([item.name, label].filter(Boolean).join("　"))}</span><span>${condition(item)}</span>
      </a>`;
    }).join("") || `<p class="front-quiet">${t("没有匹配的机器", "No matching machines")}</p>`;
    if (html === this.list) return;
    this.list = html;
    redrawKeepingFocus(list, () => { list.innerHTML = html; });
  }

  private form(node: MapNode): Machine {
    return node.device ? "phone" : this.forms.get(node.key) ?? "desktop";
  }

  private button(branch: Branch, content: string, style: string): string {
    const nodes = branch.nodes;
    const single = nodes.length === 1 ? nodes[0] : null;
    const tip = single ? `${single.title}\n${condition(single)}` : `${branch.label}\n${summary(nodes)}`;
    const attrs = `class="${style}" title="${escape(tip)}"`;
    if (single) return `<a ${attrs} href="${escape(destination(single))}">${content}</a>`;
    this.choices.set(branch.key, branch);
    return `<button ${attrs} type="button" aria-haspopup="dialog" data-branch="${escape(branch.key)}">${content}</button>`;
  }

  private device(branch: Branch): string {
    const first = branch.nodes[0]!;
    const group = first.key !== branch.key;
    const busy = branch.nodes.reduce((n, node) => n + (node.online ? node.busy : 0), 0);
    const busySaid = busy ? t(`${busy} 个智能体在工作`, `${busy} agents working`) : "";
    const lights = busy > 3 ? `<span class="net-total">${busy}</span>` : "<i></i>".repeat(busy);
    const many = branch.nodes.length > 1;
    const mark = equipment(many ? "group" : this.form(first));
    const label = first.here ? t("本机", "Here") : many ? summary(branch.nodes) : busy ? t("工作中", "Working") : condition(first);
    const lit = branch.nodes.some((node) => node.online);
    const name = group && !many ? first.name : branch.label;
    return this.button(branch, `<span class="net-picture">${mark}${lights ? `<span class="net-lights" aria-label="${busySaid}">${lights}</span>` : ""}</span>
      <span class="net-label">${escape(name)}</span>
      <span class="net-caption">${label}</span>`, `net-station${lit ? "" : " idle"}${first.here ? " here" : ""}`);
  }

  private branch(branch: Branch): string {
    const first = branch.nodes[0]!;
    const icon = first.hold === "assist" ? equipment("assist") : glyph("person", 15);
    const state = branch.nodes.length > 1 ? summary(branch.nodes) : first.hold === "assist" ? condition(first) : escape(first.name);
    const muted = branch.nodes.some((one) => one.online) ? "" : " idle";
    const person = branch.key.startsWith("of:") ? branch.key.slice(3) : "";
    const label = person ? t(`${person} 的设备`, `${person}’s devices`) : branch.label;
    return this.button(branch, `${icon}<span class="net-label">${escape(label)}</span><span class="net-caption">${state}</span>`, `net-branch${muted}`);
  }

  update(world: WorldNow): void {
    if (world === this.last) return;
    this.last = world;
    const map = mapOf(world, this.words);
    const main = map.hubs[0];
    if (!main) {
      this.drawn = "";
      this.element.replaceChildren();
      this.details.dismiss();
      return;
    }
    const assisted = new Set(map.nodes.filter((node) => node.hold === "assist").map((node) => node.key.slice(7)));
    const visible = map.nodes.filter((node) => node.hold !== "visitor" || !assisted.has(node.name));
    this.choices.clear();
    this.forms.clear();
    for (const one of machinesOf(world)) this.forms.set(`m:${one.written}`, one.facts.Ok?.form ?? "desktop");
    const mine = visible.filter((node) => node.hold === "mine");
    const local = localBranches(mine).sort((a, b) => Number(b.nodes[0]!.here) - Number(a.nodes[0]!.here));
    const others = byOwner(visible.filter((node) => node.hold !== "mine"));
    const limited = (branches: Branch[], max: number, id: string, label: string) =>
      branches.length <= max ? branches : [...branches.slice(0, max - 1), { key: id, label, nodes: branches.slice(max - 1).flatMap((branch) => branch.nodes) }];
    const own = limited(local, 8, "remaining", t("其他设备", "More"));
    const shared = limited(others, 5, "shared", t("其他成员", "More people"));
    const count = visible.filter((item) => item.online === true).length;
    const state = map.hubLabels.get(main.id) || t(`共 ${visible.length} 台设备，${count} 台在线`, `${count} of ${visible.length} online`);
    const network = link({ kind: "machines", focus: `hub:${main.id}` });
    const html = `<div class="net-head">
      <a class="net-root" href="${escape(network)}">${hub}<span><strong>${escape(main.name)}</strong><span>${escape(state)}</span></span></a>
      <a class="net-manage" href="${link({ kind: "machines" })}">${t("机器", "Machines")}${glyph("launch", 14)}</a>
    </div>
    ${own.length ? `<div class="net-rail">${trunk}<div class="net-local" style="--net-count:${own.length}">${own.map((item) => this.device(item)).join("")}</div></div>` : ""}
    ${shared.length ? `<div class="net-rail">${trunk}<div class="net-shared">${shared.map((item) => this.branch(item)).join("")}</div></div>` : ""}`;
    if (this.drawn !== html) {
      this.drawn = html;
      redrawKeepingFocus(this.element, () => { this.element.innerHTML = html; });
    }
    if (this.selected && this.details.dialog.open) this.fill();
  }

  dispose(): void {
    this.details.dismiss();
    this.last = null;
  }
}
