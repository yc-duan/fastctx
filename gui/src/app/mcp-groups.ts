// Keep a server next to the computer that starts it. Direct connections
// have no computer to choose and get their own place in the same list.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { machine as computer, picture } from "../film/picture";
import type { WorldNow } from "../world/bridge";
import type { Listed } from "../world/profile";
import { pickables, type Pickable } from "./agent-machines";
import type { ProfileWords } from "./profile-words";
import { machinesOf } from "./reach";
import "./mcp-groups.css";

const web = picture("mcp-address", 160, 112, (r) => {
  r.ring([78, 56], 46, 4, "graphite");
  r.curve([78, 10], [35, 56], [78, 102], 3.5, "graphite");
  r.curve([78, 10], [121, 56], [78, 102], 3.5, "graphite");
  r.curve([37, 35], [78, 52], [119, 35], 3, "graphite");
  r.curve([36, 75], [78, 60], [120, 75], 3, "graphite");
  r.blot([98, 41], 7, "clay");
});

export function machineOf(machines: Pickable[], name: string): Pickable | undefined {
  return machines.find((one) => one.name === name || one.written === name);
}

export function rank(machine: Pickable | undefined): number {
  if (!machine) return 9;
  if (machine.here) return 0;
  const hold = machine.hold === "mine" ? 1 : machine.hold === "shared" ? 2 : 3;
  return machine.online === true ? hold : hold + 4;
}

type Render = (listed: Listed, away: boolean, windows: boolean) => string;

export function groups(servers: Listed[], world: WorldNow | null, words: ProfileWords["mcp"], render: Render): string {
  const machines = pickables(world);
  const byMachine = new Map<string, Listed[]>();
  const remote: Listed[] = [];
  const unknown: Listed[] = [];
  for (const listed of servers) {
    const server = listed.server;
    if (server.kind === "command") {
      const name = machineOf(machines, server.machine)?.written ?? server.machine;
      const group = byMachine.get(name) ?? [];
      group.push(listed);
      byMachine.set(name, group);
    } else if (server.kind === "remote") remote.push(listed);
    else unknown.push(listed);
  }
  const section = (image: string, title: string, note: string, add: string, content: string, away = false) => `
    <section class="mcp-group">
      <header class="mcp-group-heading${away ? " away" : ""}">
        ${image}<h2>${escape(title)}${note ? `<span class="mcp-group-note">${escape(note)}</span>` : ""}</h2>${add}
      </header>
      <ul class="mcp-rows">${content}</ul>
    </section>`;
  const order = [...byMachine.keys()].sort((a, b) => rank(machineOf(machines, a)) - rank(machineOf(machines, b)) || a.localeCompare(b));
  const facts = new Map(machinesOf(world).map((one) => [one.name, one.facts]));
  const rendered = order.map((name) => {
    const machine = machineOf(machines, name);
    const away = machine?.online !== true && !machine?.here;
    const status = machine?.here ? words.here : !machine || machine.online === null ? words.unknown : away ? words.offline : words.online;
    const info = facts.get(machine?.name ?? name);
    const windows = info && "Ok" in info ? info.Ok?.os === "windows" : false;
    const add = !away && machine && machine.hold !== "assist"
      ? `<button class="mcp-group-add" type="button" data-add-on="${escape(name)}" aria-label="${escape(words.addOn(name))}" title="${escape(words.addOn(name))}">${glyph("plus", 16)}</button>`
      : "";
    const content = byMachine.get(name)!.map((listed) => render(listed, away, windows)).join("");
    return section(computer(machine?.form ?? "desktop"), name, status, add, content, away);
  });
  if (remote.length) rendered.push(section(web, words.remote, words.direct, "", remote.map((one) => render(one, false, false)).join("")));
  if (unknown.length) rendered.push(section(glyph("plug", 22), words.unknown, "", "", unknown.map((one) => render(one, true, false)).join(""), true));
  return `<div class="mcp-groups prof-board">${rendered.join("")}</div>`;
}
