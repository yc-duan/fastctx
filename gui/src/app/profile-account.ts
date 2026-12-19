// Whose own configuration a page shows (`world-user-config.md`): the account
// this device is logged in to, or where it is logged in to more than one,
// the one chosen from a pill in the head, drawn as the agents' machine pill
// is. The choice is kept on this device.

import { glyph } from "../conversation/glyphs";
import { Popover } from "../conversation/popover";
import { escape } from "../conversation/prose";
import { loginsOf, type Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import type { McpCall, McpReply, Profile, ProfileView } from "../world/profile";
import { alignChoices } from "./profile-menu";
import { loginIdentity } from "./account-id";
import type { ProfileWords } from "./profile-words";

/** How the account's own pages reach its node: the World's calls, or the
 *  specimen's. */
export interface ProfileCalls {
  read(hub: string, account: string): Promise<ProfileView>;
  write(hub: string, account: string, profile: Profile): Promise<number>;
  mcp(hub: string, account: string, call: McpCall): Promise<McpReply>;
}

const KEPT = "profile.account";

export function loginKey(login: Login): string {
  return `${login.hub}/${login.account}`;
}

function kept(): string | null {
  try {
    return localStorage.getItem(KEPT);
  } catch {
    return null;
  }
}

function keep(key: string): void {
  try {
    localStorage.setItem(KEPT, key);
  } catch {
    // Chosen for this visit only.
  }
}

export class AccountChoice {
  /** The place in the head the pill goes. */
  readonly element: HTMLElement;
  private menu: { element: HTMLElement; popover: Popover } | null = null;
  private drawn = "";
  private choices = "";
  private logins: Login[] = [];
  private key: string | null = kept();
  private selected: Login | null = null;
  private signature = "";
  private identities = new Map<string, string>();

  constructor(
    private readonly words: ProfileWords,
    private readonly changed: (login: Login) => void,
    initial?:{hub:string;account:string},
  ) {
    if(initial)this.key=`${initial.hub}/${initial.account}`;
    this.element = document.createElement("span");
    this.element.className = "prof-account";
    this.element.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      const item = target.closest<HTMLElement>("[data-account]");
      if (item) {
        this.menu?.popover.hide();
        const key = item.dataset.account!;
        const current = this.chosen();
        if (current && key === loginKey(current)) return;
        this.key = key;
        keep(key);
        this.draw(null);
        const login = this.chosen();
        if (login) this.changed(login);
      } else if (target.closest("[data-account-open]")) this.open();
    });
  }

  /** The same object across view refreshes, a new object on every
   *  selection change, including switching away and immediately back. */
  chosen(): Login | null {
    return this.selected;
  }

  identity(): string | null {
    return this.selected ? this.identities.get(loginKey(this.selected)) ?? null : null;
  }

  /** A receipt from a previous visit cannot update this selection. */
  current(login: Login): boolean {
    return this.selected === login;
  }

  /** Use the account of the card being followed, not the last card edited. */
  follow(): void {
    if (this.selected) keep(loginKey(this.selected));
  }

  /** Draws the pill as the World now stands; a pill only where there is a
   *  choice. */
  draw(world: WorldNow | null): void {
    if (world) {
      this.logins = loginsOf(world.accounts);
      this.identities = new Map(this.logins.map((login) => [loginKey(login), loginIdentity(world, login)]));
    }
    const next = this.logins.find((login) => loginKey(login) === this.key) ?? this.logins[0] ?? null;
    const signature = next ? JSON.stringify([this.identities.get(loginKey(next)), next.hubName]) : "";
    if (signature !== this.signature) {
      this.selected = next ? { ...next } : null;
      this.signature = signature;
    }
    const chosen = this.chosen();
    const html =
      this.logins.length > 1 && chosen
        ? `<button class="agents-pick" type="button" data-account-open aria-haspopup="menu" aria-label="${escape(this.words.account + "　" + chosen.account + "　" + chosen.hubName)}">
            <span class="agents-pick-icon" aria-hidden="true">${glyph("person", 15)}</span><span class="agents-pick-name">${escape(chosen.account)}</span><span class="agents-pick-sub">${escape(chosen.hubName)}</span>${glyph("chevron", 14)}</button>`
        : "";
    const choices=JSON.stringify(this.logins);
    if (html === this.drawn && this.choices === choices) return;
    this.choices=choices;
    const open = this.menu?.popover.open ?? false;
    this.menu?.popover.dispose();
    this.menu?.element.remove();
    this.menu = null;
    this.element.innerHTML = html;
    this.drawn = html;
    if (open && html) this.open();
  }

  private open(): void {
    const anchor = this.element.querySelector<HTMLElement>(".agents-pick");
    if (!anchor) return;
    if (this.menu) {
      this.menu.popover.toggle();
      if (this.menu.popover.open) alignChoices(this.menu.element, anchor);
      return;
    }
    const chosen = this.chosen();
    const element = document.createElement("div");
    element.className = "map-menu agents-pick-menu";
    element.setAttribute("role", "menu");
    element.innerHTML = `<div class="agents-pick-group" role="group">${this.logins
      .map((login) => {
        const on = chosen !== null && loginKey(login) === loginKey(chosen);
        return `<button class="agents-pick-item${on ? " current" : ""}" type="button" role="menuitemradio" aria-checked="${on}" data-account="${escape(loginKey(login))}">
          <span class="agents-pick-icon" aria-hidden="true">${glyph("person", 15)}</span><span class="agents-pick-name">${escape(login.account)}</span><span class="agents-pick-sub">${escape(login.hubName)}</span></button>`;
      })
      .join("")}</div>`;
    this.element.append(element);
    const popover = new Popover(element, anchor, () => {});
    this.menu = { element, popover };
    popover.show();
    alignChoices(element, anchor, popover);
    element.querySelector<HTMLElement>(".agents-pick-item.current")?.focus({ preventScroll: true });
  }

  leave(): void {
    this.selected = null;
    this.signature = "";
    this.menu?.popover.dispose();
    this.menu?.element.remove();
    this.menu = null;
  }
}
