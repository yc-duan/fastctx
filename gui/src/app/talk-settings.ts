// Settings shared by workbench conversations. Memory has its own
// workbench page, independently of the last settings tab visited.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Host, HostPrefs } from "./host-prefs";
import { link, type Place } from "./places";
import type { Page } from "./shell";
import { effect } from "./signals";
import type { Store } from "./store";
import type { TalkSettingsWords } from "./talk-settings-words";

export type SettingsTab = "skills" | "mcp" | "models" | "tasks" | "collab";
export type { Host } from "./host-prefs";

const TABS: SettingsTab[] = ["skills", "mcp", "models", "tasks", "collab"];
const HOSTS: Host[] = ["claude", "codex", "antigravity"];
const KEPT_TAB = "talk.settings";

/** The part of the settings a place shows; none where it is no part of them. */
export function settingsTabOf(place: Place): SettingsTab | null {
  if (place.kind === "agents" && (place.section === "skills" || place.section === "mcp")) return place.section;
  if (place.kind === "agents" && (place.tab === "prefs" || place.section === "prompt")) return "models";
  if (place.kind === "subagents" || place.kind === "prompt") return "models";
  if (place.kind === "feature" && place.feature === "tasks") return "tasks";
  if (place.kind === "feature" && (place.feature === "collaboration" || place.feature === "conversations")) return "collab";
  return null;
}

/** Where a part of the settings is. */
export function settingsPlace(tab: SettingsTab): Place {
  switch (tab) {
    case "skills":
    case "mcp":
      return { kind: "agents", machine: null, section: tab };
    case "models":
      return { kind: "agents", machine: null, section: "claude", tab: "prefs" };
    case "tasks":
      return { kind: "feature", feature: "tasks" };
    case "collab":
      return { kind: "feature", feature: "collaboration" };
  }
}

/** The settings as last left: the sidebar's way in. */
export function keptSettings(): Place {
  try {
    const kept = localStorage.getItem(KEPT_TAB) as SettingsTab | null;
    if (kept && TABS.includes(kept)) return settingsPlace(kept);
  } catch {
    // A device that keeps nothing opens the models.
  }
  return settingsPlace("models");
}

/** Keep the page title and actions in the window head. Section navigation
 *  stays aligned with the page content across all settings views. */
export function settingsHead(
  head: (title: string, actions?: string) => string,
  words: TalkSettingsWords,
  current: SettingsTab,
): (title: string, actions?: string) => string {
  try {
    localStorage.setItem(KEPT_TAB, current);
  } catch {
    // Kept for this visit only.
  }
  const tabs = TABS.map((tab) => {
    const name = escape(words.tabs[tab]);
    const abbreviation = words.short[tab];
    const label = abbreviation ? `<span class="cset-full">${name}</span><span class="cset-short">${escape(abbreviation)}</span>` : name;
    return `<a class="segment${tab === current ? " chosen" : ""}" href="${link(settingsPlace(tab))}" aria-label="${name}"${tab === current ? ' aria-current="page"' : ""}>${label}</a>`;
  }).join("");
  const full = escape(words.title);
  const heading = `<h1 class="page-title cset-title" aria-label="${full}"><span class="cset-long-title">${full}</span><span class="cset-narrow-title">${escape(words.narrowTitle)}</span></h1>`;
  const nav = `<nav class="segmented cset-tabs" data-tab-group="talk-settings" aria-label="${full}">${tabs}</nav>`;
  return (title, actions) => head(heading + title.replace(/<h1 class="page-title[^"]*">[\s\S]*?<\/h1>/, ""), actions)
    + `<div class="cset-rail">${nav}</div>`;
}

export interface ModelPrefsOptions {
  store: Store;
  words: TalkSettingsWords;
  head(title: string, actions?: string): string;
  initial: Host;
  make(agent: Host): HostPrefs;
}

/** The models tab: each agent's preferences on a card of its own, side by
 *  side, the agent's mark and name at its head with the account they are
 *  of and what became of the last choice. */
export class ModelPrefsPage implements Page {
  readonly element: HTMLElement;
  readonly title: string;
  private readonly prefs: HostPrefs[];
  private readonly stop: () => void;

  constructor(options: ModelPrefsOptions) {
    const { words } = options;
    this.title = words.title;
    this.element = document.createElement("div");
    this.element.className = "agents-page cset-models";
    const order = [options.initial, ...HOSTS.filter((agent) => agent !== options.initial)];
    const next = (agent: Host) => order[(order.indexOf(agent) + 1) % order.length]!;
    this.element.innerHTML = `${settingsHead(options.head, words, "models")("")}
      <div class="cset-cards scroller">${HOSTS.map(
        (agent) => `<section class="cset-card" data-agent="${agent}"${agent === options.initial ? " data-first" : ""}>
          <header class="cset-card-head">
            <span class="cset-card-mark" aria-hidden="true">${glyph(agent, 22)}</span>
            <h2 class="cset-card-name" tabindex="-1">${escape(words.agents[agent])}</h2>
            <button type="button" class="cset-jump" data-reach="${next(agent)}">
              ${escape(words.agents[next(agent)])}${glyph("chevron", 14)}
            </button>
            <span class="cset-card-account"></span>
            <span class="cset-card-status"></span>
          </header>
        </section>`,
      ).join("")}</div>`;
    const cards = this.element.querySelector<HTMLElement>(".cset-cards")!;
    cards.addEventListener("click", (event) => {
      const agent = (event.target as HTMLElement).closest<HTMLElement>("[data-reach]")?.dataset.reach;
      if (!HOSTS.some((host) => host === agent)) return;
      const section = cards.querySelector<HTMLElement>(`[data-agent="${agent}"]`)!;
      section.querySelector<HTMLElement>(".cset-card-name")!.focus({ preventScroll: true });
      const top = cards.scrollTop + section.getBoundingClientRect().top - cards.getBoundingClientRect().top;
      cards.scrollTo({ top, behavior: document.documentElement.hasAttribute("data-reduced") ? "instant" : "smooth" });
    });
    this.prefs = HOSTS.map((agent) => {
      const prefs = options.make(agent);
      const card = this.element.querySelector<HTMLElement>(`.cset-card[data-agent="${agent}"]`)!;
      card.querySelector(".cset-card-account")!.replaceWith(prefs.account);
      card.querySelector(".cset-card-status")!.replaceWith(prefs.status);
      prefs.element.classList.remove("scroller");
      prefs.element.hidden = false;
      card.append(prefs.element);
      return prefs;
    });
    this.stop = effect(() => {
      const world = options.store.world.get();
      for (const prefs of this.prefs) prefs.draw(world);
    });
    for (const prefs of this.prefs) prefs.shown();
  }

  leave(): void {
    this.stop();
    for (const prefs of this.prefs) prefs.leave();
  }
}
