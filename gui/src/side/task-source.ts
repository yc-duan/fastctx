import { featureAccount } from "../app/conversation-account";
import { effect } from "../app/signals";
import { bareName, type Store } from "../app/store";
import { privateDevice } from "../memories/access";
import { after } from "../world/again";
import { assignments, tasks, type Action, type Answer, type BriefPage, type CardDelivery, type Role, type Tasks, type View } from "../world/background";
import type { Piece, Reader } from "../world/memories";
import type { Address } from "../world/wire";
import { recordWatch } from "./record-watch";

export interface Source {
  reader: Reader;
  ask(action: Action): Promise<Answer>;
  follow(render: (role: Role, view: View | null, problem?: string) => void): () => void;
  brief(show: (item: CardDelivery | null) => void): () => void;
  retry(): void;
}
export type Assignment = Omit<Source, "brief">;
export type SourceOf = (show: (account: Source | null) => void) => () => void;

type Render = Parameters<Source["follow"]>[0];
const accounts = new Map<string, Choices>();

/** Split views share one account subscription. An old response must never
 * repopulate a selector after the user's permission or choice changed. */
class Choices {
  private readonly drawing = new Set<Render>();
  private readonly latest: Partial<Record<Role, View>> = {};
  private readonly serial = { plan: 0, goal: 0 };
  private readonly waits: Partial<Record<Role, () => void>> = {};
  private readonly failures = { plan: 0, goal: 0 };
  private watch?: ReturnType<typeof recordWatch<Piece>>;
  private reopen?: () => void;
  private refusals = 0;

  constructor(
    private readonly key: string,
    private readonly api: Pick<Tasks, "ask" | "settings">,
  ) {}

  follow(render: Render): () => void {
    this.drawing.add(render);
    for (const role of ["plan", "goal"] as const) {
      if (this.latest[role]) render(role, this.latest[role]!);
    }
    this.watch ??= recordWatch<Piece>(
      this.api.settings,
      (piece) => {
        if (piece.kind === "interrupted") {
          this.clear(piece.error);
          // A quick regrant may have overtaken the directory update.
          // Reopen a refused subscription only while this reader still
          // has a view. The next response must authorize it anew.
          if (piece.terminal && ++this.refusals <= 5) {
            this.reopen = after(this.refusals + 1, () => this.retry());
          }
        } else if (piece.kind === "reload") {
          this.refusals = 0;
          this.read("plan");
          this.read("goal");
        } else if (piece.key === "goal" || piece.key === "plan") {
          const role = piece.key;
          if (this.latest[role]?.version === piece.version) return;
          this.invalidate(role);
          this.read(role);
        }
      },
      (why) => this.clear(why),
    );
    return () => {
      this.drawing.delete(render);
      if (this.drawing.size) return;
      this.reopen?.();
      this.watch?.stop();
      this.clear();
      accounts.delete(this.key);
    };
  }

  private clear(problem?: string) {
    this.invalidate("plan", problem);
    this.invalidate("goal", problem);
  }

  private invalidate(role: Role, problem?: string) {
    ++this.serial[role];
    this.waits[role]?.();
    delete this.waits[role];
    delete this.latest[role];
    for (const show of this.drawing) show(role, null, problem);
  }

  private read(role: Role) {
    this.waits[role]?.();
    delete this.waits[role];
    const ticket = ++this.serial[role];
    void this.api
      .ask({ action: "view", role })
      .then((answer) => {
        if (this.serial[role] !== ticket || answer.kind !== "view") return;
        this.failures[role] = 0;
        this.latest[role] = answer.view;
        for (const show of this.drawing) show(role, answer.view);
      })
      .catch((error: unknown) => {
        if (this.serial[role] !== ticket) return;
        this.invalidate(role, String(error));
        this.waits[role] = after(++this.failures[role] + 1, () => this.read(role));
      });
  }

  retry() {
    this.reopen?.();
    delete this.reopen;
    this.watch?.retry();
  }
}

/** No conversation is opened or subscribed to when editing an account's defaults. */
export function assignmentKey(hub: string, reader: Reader, opened?: string | null, device?: string): string {
  return JSON.stringify([hub, reader.hub, reader.account, opened, device]);
}

export function accountTasks(reader: Reader, key: string): Assignment {
  const api = assignments(reader);
  const choices = accounts.get(key) ?? new Choices(key, api);
  accounts.set(key, choices);
  return {
    reader,
    ask: api.ask,
    retry: () => choices.retry(),
    follow: (render) => choices.follow(render),
  };
}

export function liveTasks(store: Store, address: Address): SourceOf {
  return (show) => {
    let held = "";
    return effect(() => {
      const world = store.whole.get();
      const login = featureAccount(world, address);
      const hub = world?.accounts.hubs.find((h) => h.hub === login?.hub);
      const member = hub?.members.find((m) => m.name === (hub.me ?? world?.accounts.machine));
      const source = bareName(address.machine);
      const owner = hub?.members.find((m) => m.name === source || m.was?.includes(source));
      if (!world || !hub?.background_codex || !login || hub.link.kind !== "online" || !privateDevice(world, hub, login.account)) {
        if (held) show(null);
        held = "";
        return;
      }
      const opened = hub.accounts.find((one) => one.name === login.account)?.opened;
      const reader = { hub: hub.name, account: login.account };
      const key = assignmentKey(hub.hub, reader, opened, member?.key);
      const identity = JSON.stringify([key, owner?.key, owner?.name]);
      if (identity === held) return;
      held = identity;
      // Close the old account before looking up the shared subscription.
      show(null);
      const api = tasks(reader, { resident: address.resident, machine: source });
      show({
        ...accountTasks(reader, key),
        brief: (take) => {
          const older = async (before: number): Promise<BriefPage> => {
            const answer = await api.ask({ action: "brief_page", owner: { resident: address.resident, machine: source }, before });
            if (answer.kind !== "brief_page") throw new Error("Missing plan card page");
            return answer.page;
          };
          const watch = recordWatch<BriefPage | null>(api.brief, (page) => take(page ? { page, older } : null), () => take(null));
          return () => watch.stop();
        },
      });
    });
  };
}
