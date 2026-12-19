import { forNew } from "../storage/reuse";
import { loginsOf, type Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import { NewDraft, chooseAuthor, forgetFirstWords, type StartAt } from "./new-drafts";
import { NewTalk } from "./new-talk";
import { sameLogin } from "./reach";
import type { Page } from "./shell";
import type { Store } from "./store";

/** Each active draft has a page of its own, including its file objects and
 *  any transfer already in progress. Empty pages need no retained DOM. */
export class NewPages {
  private readonly drafts = new Map<string, NewTalk>();
  private choice: StartAt | null = null;

  constructor(
    private readonly store: Store,
    private readonly make: (draft: NewDraft) => NewTalk,
    private readonly waiting: string,
  ) {}

  select(at: StartAt | null): void {
    this.choice = at;
  }

  page(town: string | null): Page {
    const world = this.store.world.peek();
    if (!world) return this.pending();
    const first = forNew();
    const choice = this.choice;
    this.choice = null;
    const login = chooseAuthor(world, town, first ? { pick: null, machine: null, account: first.login } : choice);
    if (!login && world.accounts.hubs.length) return this.pending();
    const draft = new NewDraft(world, town, login);
    let talk = this.drafts.get(draft.key);
    if (!talk) {
      talk = this.make(draft);
      this.drafts.set(draft.key, talk);
    }
    talk.show(choice?.pick ?? null, choice?.machine ?? null, first, !!choice?.account);
    return talk;
  }

  private pending(): Page {
    const element = document.createElement("div");
    element.className = "new-talk-stage";
    element.setAttribute("role", "status");
    element.textContent = this.waiting;
    return { element, title: this.waiting };
  }

  /** Keep a hidden draft while it belongs to another network. Its files and
   *  words are discarded only on sign-out, never because it is offline. */
  forget(login: Login): void {
    forgetFirstWords(login);
    for (const [key, talk] of this.drafts) {
      if (talk.draft.login && sameLogin(talk.draft.login, login)) {
        this.drafts.delete(key);
        talk.dispose();
      }
    }
    if (this.choice?.account && sameLogin(this.choice.account, login)) this.choice = null;
  }

  changed(world: WorldNow, shown: Page | null, town: string | null): boolean {
    const open = shown instanceof NewTalk ? shown : null;
    if (!open) return !world.accounts.hubs.length || !!chooseAuthor(world, town, this.choice);
    if (!open.draft.matches(world)) return true;
    open.refresh();
    return false;
  }

  trim(shown: Page | null): void {
    for (const [key, talk] of this.drafts) {
      if (shown !== talk && talk.empty) {
        this.drafts.delete(key);
        talk.dispose();
      }
    }
  }
}

/** Compare the complete membership, independent of the visible network. */
export function signedOut(before: WorldNow, after: WorldNow): Login[] {
  return loginsOf(before.accounts).filter((login) => {
    const hub = after.accounts.hubs.find((item) => item.hub === login.hub);
    if (!hub?.logins.includes(login.account)) return true;
    const was = before.accounts.hubs.find((item) => item.hub === login.hub)?.accounts.find((a) => a.name === login.account);
    const now = hub.accounts.find((a) => a.name === login.account);
    return !!was && !!now && was.opened !== now.opened;
  });
}
