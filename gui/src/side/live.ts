// The panel's seams for a conversation in the World, and for one in a
// specimen. Its colleagues are the residents the World lists as asked by
// it; its plan and goal come from the conversation's own records.

import { effect } from "../app/signals";
import { bareName, jobsOf, residentsOf } from "../app/store";
import { titleOf } from "../world/names";
import type { LiveFact } from "../plan/live";
import type { Store } from "../app/store";

import type { PlanShown, PageSeams } from "../plan/panel";
import type { PlanWords } from "../plan/words";
import type { WorldNow } from "../world/bridge";
import { planWrite, type PlanAccount, type PlanPage } from "../world/plan";
import { liveGoal } from "./goal-live";
import { liveTasks, type SourceOf } from "./task-source";
import { followPlan } from "./plan-live";
import { followCollaboration } from "./collaboration-follow";
import type { Address } from "../world/wire";

import { goalSamples, pastSamples, teamSample } from "./samples";
import type { SideSeams } from "./seams";
import type { GoalShown, PastGoal, WhereShown } from "./types";
import { whereOf } from "./where-live";
import type { SideWords } from "./words";
import { featureAccount } from "../app/conversation-account";



/** How a conversation or job a plan names stands now. */
export function planFact(
  world: WorldNow | null,
  id: string,
  words: PlanWords,
  took: (ms: number) => string,
  now: number,
): LiveFact | null {
  const resident = residentsOf(world).find((r) => r.about.id === id);
  if (resident) {
    const busy = resident.now?.activity === "busy";
    const since = Date.parse(resident.now?.since ?? resident.about.born_at);
    return {
      kind: "resident",
      agent: /codex/i.test(resident.about.host.agent) ? "codex" : "claude",
      label: titleOf(resident) ?? id,
      state: resident.now?.trouble ? words.live.failed : busy ? words.live.working(took(now - since)) : words.live.resting,
      lit: busy,
    };
  }
  const job = jobsOf(world).find((one) => one.job === id);
  if (job) return { kind: "job", label: job.command, state: words.live.running(took(now - Date.parse(job.started_at))), lit: true };
  return null;
}

export interface LiveSide {
  words: SideWords;
  planWords: PlanWords;
  store: Store;
  address: Address;
  /** No goal is set here (`SideSeams.noGoal`). */
  noGoal?: boolean;
  /** The history its model works with (`SideSeams.history`). */
  history?: SideSeams["history"];
  /** A span of time, short. */
  took(ms: number): string;
  /** Opens what one of the world's ids names, from the plan. */
  openId(id: string): void;
  /** Where a computer's page is read. */
  machineLink(machine: string): string | null;
  /** Shows a folder of this computer in the system's own window. */
  reveal?: ((path: string) => void) | undefined;
  /** The account's MCP servers, by name, for the account at `hub`. */
  servers?: (hub: string, account: string) => Promise<string[]>;
  /** Turns the account's MCP servers in `off` off for this conversation. */
  mcpOff?: (off: string[]) => Promise<void>;
}



/** The account a conversation works for, where it is one, by its hub's name. */
function accountOf(store: Store, address: Address): PlanAccount | null {
  const account = featureAccount(store.whole.peek(), address);
  return account ? { hub: account.hubName, account: account.account } : null;
}

/** The plan page's shape, read from the World's stored plan. */
function planShownOf(page: PlanPage, words: SideWords, now: number): PlanShown | null {
  const at = page.metadata;
  if (!at || at.deleted || !page.body) return null;
  return { source: page.body.markdown, version: at.version, when: words.goal.at(Date.parse(at.at), now) };
}

export function liveSide(options: LiveSide): SideSeams {
  const owner = options.address.resident;
  const at = () => accountOf(options.store, options.address);
  const plan: Omit<PageSeams, "answer"> = {
    facts: (id) => planFact(options.store.world.peek(), id, options.planWords, options.took, Date.now()),
    open: (id) => options.openId(id),
    save: async (source, expected) => {
      const result = await planWrite(owner, expected, source, at(), bareName(options.address.machine));
      return result.result === "page" ? { ok: true } : { ok: false, current: result.current?.version ?? null };
    },
  };
  const actor = featureAccount(options.store.whole.peek(), options.address);
  return {
    words: options.words,
    self: options.address,
    tasks: liveTasks(options.store, options.address),
    ...(options.noGoal ? { noGoal: true } : {}),
    ...(options.history ? { history: options.history } : {}),
    where: (show) => effect(() => show(whereOf(options.store.world.get(), options.address, options.machineLink))),
    ...(options.reveal ? { reveal: options.reveal } : {}),
    ...(options.servers && options.mcpOff
      ? {
          mcp: {
            servers: async () => {
              const account = at();
              return account ? (options.servers?.(account.hub, account.account) ?? []) : [];
            },
            set: (off: string[]) => options.mcpOff!(off),
          },
        }
      : {}),
    plan: {
      words: options.planWords,
      seams: plan,
      watch: (show, report) => followPlan(options.address, at(), (page) => {
        show(planShownOf(page, options.words, Date.now()));
      }, report),
    },
    goal: liveGoal({
      residentId: owner,
      machineName: options.address.machine,
      account: actor ? { hub: actor.hub, account: actor.account } : null,
    }),
    colleagues: (show) => followCollaboration(options.store, options.address, options.words, show),
  };
}

/** A specimen conversation's side: a plan, a goal in the state `goal`
 *  names (under way at first), a team, and its own history where it is in
 *  no project. */
export function specimenSide(
  words: SideWords,
  planWords: PlanWords,
  plan: PlanShown & { facts: PageSeams["facts"] },
  english: boolean,
  side: { self: Address; solo?: boolean; tasks?: SourceOf; goal?: string | null; history?: SideSeams["history"]; where: () => WhereShown | null },
): SideSeams {
  let goal: GoalShown | null = side.goal === "none" ? null : (goalSamples(english, Date.now())[side.goal ?? "active"] ?? null);
  const past: PastGoal[] = side.solo ? [] : pastSamples(english, Date.now());
  // A goal done or cleared joins the earlier ones, as the World keeps it.
  const retire = () => {
    if (goal) past.push({ id: goal.id ?? `goal-${past.length}`, objective: goal.objective, done: goal.status === "complete", standing: goal.standing === true, created: goal.since - goal.worked, closed: Date.now(), statement: goal.statement ?? null });
  };
  const shows = new Set<(goal: GoalShown | null) => void>();
  const tell = (next: GoalShown | null) => {
    goal = next;
    for (const show of shows) show(goal);
  };
  const wait = () => new Promise<void>((resolve) => setTimeout(resolve, 300));
  return {
    words,
    self: side.self,
    ...(side.tasks ? { tasks: side.tasks } : {}),
    ...(side.history ? { history: side.history } : {}),
    where: (show) => {
      show(side.where());
      return () => {};
    },
    plan: {
      words: planWords,
      seams: { facts: plan.facts, save: async () => ({ ok: true }) },
      watch: (show) => {
        show(plan);
        return () => {};
      },
    },
    goal: {
      watch: (show) => {
        shows.add(show);
        show(goal);
        return () => shows.delete(show);
      },
      set: async (objective, _seen, standing) => {
        await wait();
        if (goal && goal.status !== "complete") tell({ ...goal, objective, version: goal.version + 1 });
        else {
          retire();
          tell({ objective, version: (goal?.version ?? 0) + 1, status: "active", worked: 0, since: Date.now(), id: `goal-${Date.now()}`, ...(standing ? { standing: true } : {}) });
        }
        return true;
      },
      past: async () => past.map((one) => ({ ...one })),
      pause: async () => {
        await wait();
        if (goal) tell({ ...goal, status: "paused", worked: goal.worked + Date.now() - goal.since, since: Date.now(), paused: { by: "user", until: null } });
        return true;
      },
      resume: async () => {
        await wait();
        if (goal) tell({ ...goal, status: "active", since: Date.now(), paused: null });
        return true;
      },
      clear: async () => {
        await wait();
        retire();
        tell(null);
        return true;
      },
    },
    colleagues: (show) => {
      show(side.solo ? [] : teamSample(english));
      return () => {};
    },
  };
}
