// The project page's picture of now (`world-gui.md`, 项目主页): each
// conversation begun there a line of its own, its mark and its name, its
// way as its plan walks it, and at the end the colleagues it asked, the
// what waits for the user; beneath them, the machines
// the work stands on. Names are the only words; everything else is said
// where the pointer rests, or a click away.

import { agentMark, glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { HomeWords } from "../home/words";
import type { Address } from "../world/events";
import { titleOf } from "../world/names";
import type { ResidentNow } from "../world/world";
import { machine as picture, type Machine } from "../film/picture";
import { t } from "../labels";
import { groundDrawing, wayDrawing } from "./hub-draw";
import type { Hub, HubPlace, HubSession } from "./hub-model";
import type { ProjectWords } from "./words";

export interface HubViewOptions {
  words: ProjectWords;
  devices: (name: string) => { kind: Machine; online: boolean | null };
  incomplete: ReadonlySet<string>;
  home: HomeWords;
  /** "Claude laptop". */
  someone(r: ResidentNow): string;
  link(address: Address): string;
  machineLink(machine: string): string;
  now: Date;
}

const markOf = (r: ResidentNow) => agentMark(r.about.host.agent);
/** A state as the hub's classes name it. */
const stateOf = (r: ResidentNow) => (r.now?.activity === "busy" ? "ph-busy" : r.now?.activity === "asleep" || !r.now ? "ph-asleep" : "ph-idle");
const addressOf = (r: ResidentNow): Address => ({ resident: r.about.id, machine: r.about.machine });
const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();

/** The most marks beside a conversation of each kind; the rest are a count. */
const BESIDE = 3;

/** How long it has been so, as a conversation's line says on hover. */
function lasted(r: ResidentNow, options: HubViewOptions): string {
  const { home, now } = options;
  const since = now.getTime() - Date.parse(r.now?.since ?? r.about.born_at);
  return r.now?.activity === "busy" ? home.for(home.lasted(since)) : home.ago(since);
}

/** The picture: a line for each conversation, then the ground. */
export function hubPicture(hub: Hub, seed: string, options: HubViewOptions): string {
  const rows = hub.sessions.length
    ? `<ul class="ph-sessions">${hub.sessions.map((session) => sessionRow(session, options)).join("")}</ul>`
    : `<p class="quiet ph-empty">${escape(options.words.nobodyHere)}</p>`;
  return `<div class="ph-picture">${rows}${groundStrip(hub, seed, options)}</div>`;
}

function sessionRow(session: HubSession, options: HubViewOptions): string {
  const { r } = session;
  const { words, home } = options;
  const here = session.route?.find((station) => station.where === "here");
  const said = session.asked !== null ? home.waitingFor : lasted(r, options);
  const message = r.now?.trouble?.text ?? r.now?.last_said ?? "";
  const title = [options.someone(r), here ? `${here.label}　${said}` : said, oneLine(message).slice(0, 210)].filter(Boolean).join("\n");
  const failed = options.incomplete.has(session.key);
  const route = session.route;
  const checklist = route?.some((station) => station.where !== "path");
  const summary = route ? (checklist
    ? route.map((station) => `${station.where === "walked" ? "✓" : "○"} ${station.label}`).join("\n")
    : words.way(route.map((station) => station.label))) : "";
  const hint = [failed ? t("暂时读不到最新计划", "Latest plan unavailable") : "", summary].filter(Boolean).join("\n");
  const way = `<span class="ph-way${failed ? " ph-stale" : ""}"${hint ? ` title="${escape(hint)}"` : ""}>${route ? wayDrawing(route,session.key,session.asked !== null) : ""}${failed ? glyph("warning",15) : ""}</span>`;
  const watch = r.about.origin.kind === "user" && !r.moved ? ` data-resident="${escape(r.about.id)}" data-home="${escape(r.about.machine)}"` : "";
  return `<li data-key="${escape(session.key)}" class="ph-row" data-machines="${escape(session.machines.join(" "))}"${watch}>
    <a class="ph-conversation" href="${escape(options.link(addressOf(r)))}" title="${escape(title)}">
    <span class="ph-mark ${stateOf(r)}">${glyph(markOf(r), 20)}</span>
    <span class="ph-name">${escape(titleOf(r) ?? options.someone(r))}</span>
    ${way}
    </a>
    <span class="ph-company">${needMarks(session, options)}${company(session, options)}</span>
  </li>`;
}

/** What waits for the user: a question in clay. */
function needMarks(session: HubSession, options: HubViewOptions): string {
  if (session.asked === null) return "";
  const { words } = options;
  return `<span class="ph-need ph-need-ask" title="${escape([words.needAsked, oneLine(session.asked)].filter(Boolean).join("\n"))}">${glyph("ask", 16)}</span>`;
}

/** Its colleagues, a small mark each. */
function company(session: HubSession, options: HubViewOptions): string {
  const { words } = options;
  const colleagues = session.colleagues.slice(0, BESIDE).map((one) => {
    const label = one.about.origin.kind === "colleague" ? one.about.origin.label : "";
    return `<span class="ph-colleague ${stateOf(one)}" title="${escape(words.colleague(label, options.someone(one), lasted(one, options)))}">${glyph(markOf(one), 16)}</span>`;
  });
  const more = session.colleagues.length - BESIDE;
  return [
    ...colleagues,
    more > 0 ? `<span class="ph-more">+${more}</span>` : "",
  ].join("");
}

/** The machines the work stands on, along one ruled line. */
function groundStrip(hub: Hub, seed: string, options: HubViewOptions): string {
  if (!hub.ground.length) return "";
  const width = hub.ground.length <= 2 ? " few" : "";
  return `<div class="ph-ground${width}"><div class="ph-ground-line" aria-hidden="true">${groundDrawing(seed)}</div>
    <ul class="ph-places">${hub.ground.map((place) => placeCell(place, options)).join("")}</ul></div>`;
}

/** The most marks above a machine; the rest are a count. */
const ABOVE = 4;

function placeCell(place: HubPlace, options: HubViewOptions): string {
  const all = [
    ...place.agents.map((r) => `<span class="ph-place-agent ${stateOf(r)}">${glyph(markOf(r), 14)}</span>`),
    ...place.jobs.map(() => `<span class="ph-place-job"></span>`),
  ];
  const marks = all.slice(0, ABOVE).join("") + (all.length > ABOVE ? `<span class="ph-more">+${all.length - ABOVE}</span>` : "");
  const device = options.devices(place.machine);
  const description = options.words.ground(place.agents.length, place.jobs.length);
  const title = [place.machine, device.online === false ? t("离线", "Offline") : "", description].filter(Boolean).join("\n");
  return `<li data-key="${escape(place.machine)}"><a class="ph-place${device.online === false ? " ph-away" : ""}" href="${escape(options.machineLink(place.machine))}" data-machine="${escape(place.machine)}" title="${escape(title)}">
    <span class="ph-place-marks">${marks}</span>${picture(device.kind)}
    <span class="ph-place-name">${escape(place.machine)}</span>
  </a></li>`;
}
