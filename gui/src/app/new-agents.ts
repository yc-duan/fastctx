// The account's reachable agents and live workbench logins. This projection
// is shared by the picker, the first-message form and the model selector.
import { readerNow } from "../ledger/reader";
import type { AgentFacts, AgentModel } from "../world/agents";
import type { WorldNow } from "../world/bridge";
import { accountOf, homeChoice, homeLabel, homesOf, installed, listed, loggedOut } from "./agent-homes";
import { pickerKinds, type PickerRow } from "./agent-picker";
import type { NewTalkOptions } from "./new-talk";
import {
  assistantsOf, loginKey, machinesOf, machineWritten, openersOn, ownerOf, owns, sameLogin, type Assistant,
} from "./reach";

/** How the user holds a machine: their own, another's they may work on,
 *  or another's with only an agent's login assisting them. */
type Hold = "mine" | "others" | "assist";

/** One agent's login a conversation may begin with. */
export interface Option {
  key: string;
  machine: string;
  written: string;
  agent: string;
  /** As the World is told it: the home's directory, or null for the
   *  default one. */
  home: string | null;
  /** Assisting one of the user's logins. */
  assistant: Assistant | null;
}

/** One machine in the picker, with the logins on it. */
export interface Line {
  hold: Hold;
  machine: string;
  written: string;
  here: boolean;
  online: boolean | null;
  owner: string | null;
  /** Another's machine shared with one of the user's logins, rather than
   *  a member's the super administrator may use. */
  shared: boolean;
  options: Option[];
}

/** `byLogin`: the machine's node keeps the workbench by login, and only the
 *  logins it is open in begin conversations there. */
type Asked = { state: "asking" } | { state: "known"; facts: AgentFacts[]; byLogin: boolean; retained: boolean } | { state: "unknown"; why: string } | { state: "offline" };

/** A login an agent can start in: its program is there and it is not
 *  known to be logged out. */
function usable(facts: AgentFacts): boolean {
  return installed(facts) && !loggedOut(facts);
}

export class NewAgents {
  private view: { world: WorldNow | null; lines: Line[]; index: Map<string, { option: Option; line: Line }> } | null = null;
  private readonly byLogin = new Map<string, AgentFacts>();
  constructor(
    private readonly options: Pick<NewTalkOptions, "store" | "draft" | "agents" | "words" | "homeWords">,
    private readonly draw: () => void,
  ) {}

  leave(): void {
    for (const done of this.waiters) done(true);
    this.askRound++;
    this.askingAll = false;
    this.view = null;
  }

  lines(world: WorldNow | null): Line[] {
    if (!this.view || this.view.world !== world) {
      const lines = this.list(world);
      const index = new Map<string, { option: Option; line: Line }>();
      for (const line of lines) for (const option of line.options) index.set(option.key, { option, line });
      this.view = { world, lines, index };
    }
    return this.view.lines;
  }

  lookup(key: string | null) {
    if (!key) return null;
    this.lines(this.options.store.world.peek());
    return this.view?.index.get(key) ?? null;
  }

  several(machine: string, agent: string): boolean {
    return homesOf(this.known(machine) ?? [], agent).filter(installed).length > 1;
  }

  private readonly asked = new Map<string, Asked>();
  /** Every machine is being asked about its agents. */
  askingAll = false;
  /** Which asking of every machine is the latest: an earlier one's answer
   *  comes too late to be drawn. */
  private askRound = 0;
  private reader = readerNow();

  /** What a machine said of its agents, once it has. */
  private known(machine: string | null): AgentFacts[] | null {
    const asked = machine ? this.asked.get(machine) : undefined;
    return asked?.state === "known" ? asked.facts : null;
  }

  /** The login an option names, as its machine says it, once it has. */
  factsOf(option: Option | null): AgentFacts | null {
    if (!option) return null;
    return this.byLogin.get(option.key) ?? null;
  }

  private readonly waiters = new Set<(cancelled: boolean) => void>();

  /** A freshly opened view can receive a draft before its first login
   * snapshot. Wait for that choice, never substitute a different model. */
  async ready(pick: string | null, model: string | null): Promise<boolean> {
    const known = () => {
      if (!pick) return true;
      const facts = this.byLogin.get(pick);
      return !!facts && (!model || facts.models.kind === "known");
    };
    if (known()) return true;
    return new Promise((resolve) => {
      const finish = (cancelled: boolean) => {
        if (!cancelled && !known()) return;
        clearTimeout(timer);
        this.waiters.delete(finish);
        resolve(!cancelled);
      };
      const timer = setTimeout(() => finish(true), 4000);
      this.waiters.add(finish);
    });
  }

  /** Asks every machine reached what agents it has, at once: one being
   *  asked keeps what it said before, and is drawn once it answered. */
  askAll(): Promise<void> {
    const reader = readerNow();
    if (reader !== this.reader) {
      this.reader = reader;
      this.view = null;
      this.asked.clear();
      this.byLogin.clear();
    }
    const round = ++this.askRound;
    this.askingAll = true;
    return this.options
      .agents(null)
      .then((world) => {
        if (round !== this.askRound || reader !== readerNow()) return;
        const destinations = new Set<string>();
        for (const answer of world.machines) {
          const machine = answer.observation?.source.written ?? (answer.kind === "answered" ? answer.reply.machine : answer.machine);
          destinations.add(machine);
          if (answer.kind === "answered") {
            const retained = !!answer.observation?.retained_at || !!answer.observation?.unanswered?.length;
            this.asked.set(machine, { state: "known", facts: answer.reply.agents, byLogin: !!answer.reply.by_login, retained });
          } else if (answer.kind === "offline") this.asked.set(machine, { state: "offline" });
          else if (answer.kind === "asking") {
            if (this.asked.get(machine)?.state !== "known") this.asked.set(machine, { state: "asking" });
          } else this.asked.set(machine, { state: "unknown", why: answer.reason });
        }
        for (const name of this.asked.keys()) if (!destinations.has(name)) this.asked.delete(name);
      })
      .catch((error: unknown) => {
        if (round !== this.askRound) return;
        for (const line of this.lines(this.options.store.world.peek())) {
          if (!this.asked.has(line.written)) this.asked.set(line.written, { state: "unknown", why: String(error) });
        }
      })
      .finally(() => {
        if (round !== this.askRound) return;
        this.askingAll = false;
        this.view = null;
        this.byLogin.clear();
        for (const [name, asked] of this.asked) {
          if (asked.state !== "known") continue;
          for (const login of asked.facts) this.byLogin.set(loginKey(name, login.agent, homeChoice(login)), login);
        }
        this.draw();
        for (const done of this.waiters) done(false);
      });
  }

  /** Every machine with agents the user may begin a conversation with,
   *  as they hold it, and the logins on each as its machine says them;
   *  where it has not said, a login of each agent, as unknown is not no. */
  private list(world: WorldNow | null): Line[] {
    const author = this.options.draft.login;
    const hub = author ? world?.accounts.hubs.find((one) => one.hub === author.hub) : undefined;
    const shares = new Set(hub?.shares.filter((share) => share.account === author?.account).map((share) => share.machine));
    const lines: Line[] = [];
    for (const machine of machinesOf(world)) {
      if (author ? !openersOn(world, machine).some((login) => sameLogin(login, author)) : !machine.here) continue;
      const mine = machine.here || !!author && owns(machine, author);
      const owner = !mine && author ? ownerOf(machine, author) : null;
      const shared = !mine && shares.has(machine.name);
      const facts = this.known(machine.written);
      const asked = this.asked.get(machine.written);
      const byLogin = asked?.state === "known" && asked.byLogin;
      const options = facts
        ? pickerKinds.flatMap((agent) =>
            homesOf(facts, agent)
              // The World uses only the logins in a machine's agent list,
              // and of those only the ones the workbench is open in.
              .filter((home) => installed(home) && listed(home) && ((!byLogin && agent !== "antigravity") || !!home.workbench))
              .map((home) => this.option(machine.name, machine.written, agent, homeChoice(home), null)),
          )
        : // Unknown is not none: each agent the World has always driven stands
          // for itself until the machine says; another waits to be said.
          ["codex", "claude"].map((agent) => this.option(machine.name, machine.written, agent, null, null));
      lines.push({ hold: mine ? "mine" : "others", machine: machine.name, written: machine.written, here: machine.here, online: machine.here ? true : machine.online, owner, shared, options });
    }
    for (const assistant of assistantsOf(world)) {
      if (assistant.agent === "antigravity" || !author || !sameLogin(assistant.login, author)) continue;
      let line = lines.find((one) => one.hold === "assist" && one.written === assistant.written);
      if (!line) {
        line = { hold: "assist", machine: assistant.machine, written: assistant.written, here: false, online: assistant.online, owner: assistant.owner, shared: false, options: [] };
        lines.push(line);
      }
      if (!line.options.some((option) => option.agent === assistant.agent && option.home === assistant.home)) {
        line.options.push(this.option(assistant.machine, assistant.written, assistant.agent, assistant.home, assistant));
      }
    }
    return lines;
  }

  private option(machine: string, written: string, agent: string, home: string | null, assistant: Assistant | null): Option {
    return { key: loginKey(written, agent, home), machine, written, agent, home, assistant };
  }

  /** Whether an option can begin a conversation: its machine answers and
   *  its login is usable, or its machine has not said otherwise. */
  startable(option: Option, line: Line): boolean {
    const asked = this.asked.get(option.written);
    if (line.online === false || asked?.state === "offline" || (asked?.state === "known" && asked.retained)) return false;
    const facts = this.factsOf(option);
    if (facts) return usable(facts);
    return this.known(option.written) === null;
  }

  /** The models the chosen login's program lists. */
  modelsOf(option: Option | null): AgentModel[] {
    const facts = this.factsOf(option);
    return facts?.models.kind === "known" ? facts.models.value : [];
  }

  /** Who is logged in to a login, where that tells it apart: the machine
   *  has several of its agent's logins, or it assists. */
  who(option: Option, line: Line): string | null {
    const facts = this.factsOf(option);
    if (!facts) return null;
    const several = line.options.filter((other) => other.agent === option.agent).length > 1;
    return several || option.assistant ? (accountOf(facts).email ?? homeLabel(facts, this.options.homeWords)) : null;
  }

  /** One login as a row of the picker: who is logged in; why it cannot
   *  begin, or that Claude still needs the user's consent there. */
  row(option: Option, line: Line, chosen: string | null): PickerRow {
    const { words } = this.options;
    const asked = this.asked.get(option.written);
    const facts = this.factsOf(option);
    let note: string | null = null;
    if (line.online === false) note = words.offline;
    else if (!asked || asked.state === "asking" || (this.askingAll && !facts && asked.state !== "known")) note = words.asking;
    else if (asked.state === "offline") note = words.offline;
    else if (asked.state === "unknown" || asked.retained) note = words.unsure;
    else if (!facts) note = option.assistant ? words.assistantGone : words.notInstalled;
    else if (loggedOut(facts)) note = words.loggedOut;
    const caution = !note && facts?.unattended?.kind === "known" && !facts.unattended.value ? words.needsConsent : null;
    return {
      key: option.key,
      agent: option.agent,
      facts,
      who: facts ? (accountOf(facts).email ?? homeLabel(facts, this.options.homeWords)) : null,
      note,
      caution,
      startable: this.startable(option, line),
      chosen: option.key === chosen,
    };
  }

  /** What is known of a line's computer: its kind, for its icon. */
  machineOf(line: Line) {
    const machine = machineWritten(this.options.store.world.peek(), line.written);
    return machine && "Ok" in machine.facts && machine.facts.Ok ? machine.facts.Ok : null;
  }

}
