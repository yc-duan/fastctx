// The World, as the agents' pages draw it (`data.ts`): every machine's
// logins as their nodes recorded them, the assistances and plans the hubs
// keep, a login's usage report and its ledger's rows.

import { pickables, type Pickable } from "../app/agent-machines";
import { claudeTooOld, dirName } from "./programs";
import { t } from "../labels";
import { sameHome } from "../app/reach";
import type { AssistSeen, HubAccount } from "../world/accounts";
import { loginsOf } from "../world/accounts";
import { windowsShort } from "../app/agent-homes";
import { windowOf } from "../app/usage/model";
import type { LimitWindow } from "../world/agents";
import type { WorldNow } from "../world/bridge";
import type { AgentLogins, FoundProgram, Login as WorldLogin, MachineLogins, MachineLoginsHeard } from "../world/logins";
import type { UsageHandReset, UsageReport } from "../world/usage";
import type { CallOutcome, UsageCall, UsageCallsPage, UsageCallsQuery } from "../world/usage-calls";
import { managesOf } from "../world/accounts";
import { byTokens, FABLE_LINE, FABLE_TIMES, isFable, planNames, PLATE, SWING, timesOf, type Call, type CallsPage, type CallsQuery, type Days, type Expect, type Grant, type Line, type Login, type Machine, type Net, type Outcome, type PlanLabel, type Reset, type Series, type Split, type Unit } from "./data";
import { resetsSaid } from "./format";

/** A login's key in the pages and their addresses. */
export const idOf = (machine: string, agent: string, dir: string) => `${machine}|${agent}|${dir}`;
export function partsOf(id: string): { machine: string; agent: string; dir: string } {
  const [machine = "", agent = "", ...rest] = id.split("|");
  return { machine, agent, dir: rest.join("|") };
}

const DAY = 86400000;
const pad = (n: number) => String(n).padStart(2, "0");

export function agoSaid(at: Date, now: Date): string {
  const minutes = Math.round((now.getTime() - at.getTime()) / 60000);
  if (minutes < 1) return t("刚刚", "Just now");
  if (minutes < 60) return t(`${minutes} 分钟前`, `${minutes}m ago`);
  if (minutes < 1440) return t(`${Math.round(minutes / 60)} 小时前`, `${Math.round(minutes / 60)}h ago`);
  return daySaid(at);
}

const daySaid = (at: Date) => document.documentElement.lang === "en"
  ? at.toLocaleDateString("en-US", { month: "short", day: "numeric" }) : `${at.getMonth() + 1} 月 ${at.getDate()} 日`;
const momentSaid = (at: Date) => `${daySaid(at)} ${pad(at.getHours())}:${pad(at.getMinutes())}`;

/** The plan as a row shows it: as the agent named it, or for a token's
 *  login, as the administrator marked it. */
const planShown = (plan: string) => plan.charAt(0).toUpperCase() + plan.slice(1);

function reading(window: LimitWindow | undefined, now: Date): Login["five"] {
  if (!window) return undefined;
  const at = window.resets_at ? new Date(window.resets_at) : null;
  const reset = !!at && at.getTime() <= now.getTime();
  return { used: Math.min(100, window.used_tenths / 10), resets: at ? resetsSaid(at, now) : "", ...(reset ? { reset } : {}) };
}

function programSaid(program: FoundProgram): string {
  const name = program.within?.name ?? (program.path ? (program.path.split(/[\\/]/).pop() ?? "").replace(/\.(exe|cmd)$/i, "") : "");
  const how: Record<string, string> = { npm: "npm", pnpm: "pnpm", yarn: "yarn", bun: "bun", official: t("官方安装", "Official install"), winget: "winget", scoop: "scoop", chocolatey: "Chocolatey", homebrew: "Homebrew", desktop_app: t("桌面应用", "Desktop app"), extension: t("扩展", "Extension"), path: "PATH" };
  return [name, program.version ?? program.within?.version ?? "", how[program.how] ?? program.how, program.on_path ? t("在 PATH 中", "On PATH") : ""].filter(Boolean).join("　");
}

export interface Seen {
  /** Each machine's record as last heard, by name. */
  records: Map<string, MachineLoginsHeard>;
  /** Each login's week as its node reckons it for this week, in quota
   *  dollars, where its usage was read. */
  plates: Map<string, number>;
  /** What each login's owner expects of its week, as its node told it
   *  with its usage. */
  expects: Map<string, Expect>;
  /** The resets made by hand in each login the reader may reset, newest
   *  first. */
  resets: Map<string, UsageHandReset[]>;
  /** The end of each login's week as its usage last told it: a reset is of
   *  that week. */
  weekEnds: Map<string, string>;
}

/** Takes what a login's usage says its week is reckoned to hold; whether
 *  anything the pages draw from changed. A report that says none, from a
 *  machine of before or from the copies here while it is away, leaves
 *  nothing of what an earlier one said. */
export function reckonedBy(seen: Seen, login: Login, report: UsageReport): boolean {
  const told = report.reckoning;
  if (report.week.end) seen.weekEnds.set(login.id, report.week.end);
  else seen.weekEnds.delete(login.id);
  if (!told) {
    const had = seen.plates.has(login.id) || seen.expects.has(login.id);
    seen.plates.delete(login.id);
    seen.expects.delete(login.id);
    seen.resets.delete(login.id);
    return had;
  }
  const [plate, expect] = [told.week / 1_000_000, { base: told.base / 1_000_000, swing: told.swing }];
  const had = seen.expects.get(login.id);
  const changed = seen.plates.get(login.id) !== plate || had?.base !== expect.base || had?.swing !== expect.swing;
  seen.plates.set(login.id, plate);
  seen.expects.set(login.id, expect);
  seen.resets.set(login.id, told.resets ?? []);
  return changed;
}

/** The pages' network, from what the World holds now. */
export function netOf(world: WorldNow | null, seen: Seen, now: Date): Net {
  const machines: Machine[] = [];
  const logins: Login[] = [];
  const grants: Grant[] = [];
  const lines: Record<string, Line> = {};
  const plates: Record<string, number> = {};
  const expects: Record<string, Expect> = {};
  const mine = loginsOf(world?.accounts);
  const hubs = world?.accounts.hubs ?? [];
  let admin = false;
  for (const machine of pickables(world)) {
    if (machine.hold === "others") continue;
    const heard = seen.records.get(machine.written) ?? null;
    const observation = heard?.observation;
    const retained = observation?.retained_at;
    const missing = observation?.unanswered ?? [];
    const away = missing.length > 0 && missing.every((failure) => failure.kind === "offline");
    const record = heard?.kind === "answered" ? heard.logins : null;
    const visible = machine.written !== machine.name && observation
      ? (world?.accounts.hubs ?? []).filter((hub) => hub.hub === observation.source.hub)
      : hubs;
    const owner = machine.hold === "assist" || machine.hold === "shared" ? machine.owner : null;
    const ownerLogin = machine.ownerLogin;
    if (ownerLogin && hubs.find((hub) => hub.hub === ownerLogin.hub)?.accounts.some((account) => account.level === "super" && account.name === ownerLogin.account)) admin = true;
    machines.push({
      id: machine.written,
      kind: machine.form,
      here: machine.here,
      online: machine.online !== false && heard?.kind !== "offline" && !(retained && away),
      ...(retained ? { retained: agoSaid(new Date(retained), now) } : {}),
      ...(missing.length && heard?.kind === "answered" ? { partial: true } : {}),
      owner: machine.hold === "assist" ? owner : null,
      scanned: !!record?.scan,
      ...(machine.group ? {group: machine.group} : {}),
      ...(machine.hold === "shared" && owner ? { sharedBy: owner } : {}),
      ...(!heard || heard.kind === "asking" ? {loading:true} : {}),
      ...(heard?.kind === "no_answer" ? { silent: heard.reason } : {}),
      ...(record?.scan?.usual.state === "running" ? { scanning: true } : {}),
      ...(record?.scan?.usual.state === "failed" ? { scanFailed: record.scan.usual.reason } : {}),
      ...(record && machine.hold !== "assist" ? { folders: foldersOf(record), missing: missingOf(record) } : {}),
    });
    if (!record) continue;
    const present = new Set<string>();
    for (const [agent, side] of sidesOf(record)) {
      for (const [one, listed] of [...side.listed.map((one) => [one, true] as const), ...side.candidates.map((one) => [one, false] as const)]) {
        // Other programs, including VS Code itself, may create an
        // empty default home before the user asks to discover agents.
        if (!listed && one.integration !== "old" && one.integration !== "in") {
          if (!record.scan && one.found === "default") continue;
          if (one.integration === "absent" && (agent === "codex" || agent === "claude")) continue;
        }
        present.add(idOf(machine.written, agent, one.dir));
        // This week's figure where the login's usage was read; until then
        // what its owner expects, which the figure stands close to.
        const expected = one.ledger?.codex_base ?? one.week;
        const base = expected ? expected / 1_000_000 : undefined;
        const plate = seen.plates.get(idOf(machine.written, agent, one.dir)) ??
          (one.ledger?.total?.figure ? one.ledger.total.figure / 1_000_000 : one.mine?.figure ? one.mine.figure / 1_000_000 : base);
        const login = loginOf(world, machine, agent, side, one, listed, now, plate ?? PLATE);
        if (plate) plates[login.id] = plate;
        const expect = seen.expects.get(login.id) ?? (base || one.swing ? { base: base ?? PLATE, swing: one.swing ?? SWING } : undefined);
        if (expect) expects[login.id] = expect;
        logins.push(login);
        // One a login assists sees whom else it assists only where they
        // manage it with its owner, and then all but themselves.
        if (machine.hold === "assist" && !login.lent?.manages) continue;
        const given = assistsOn(visible, machine.name, agent, one).filter(({ hub, assist }) => machine.hold !== "assist" || !mine.some((own) => own.hub === hub && own.account === assist.account));
        for (const { assist } of given) {
          grants.push({ login: login.id, person: assist.account, limit: limitOf(assist, plate ?? PLATE), used: 0, fable: 0, until: assist.until ? momentSaid(new Date(assist.until)) : null, ...(managesOf(assist) ? { manages: true } : {}), ...(assist.direct === false ? { direct: false } : {}) });
        }
        const first = given[0]?.assist;
        if (first && (first.five_hour || first.turns)) lines[login.id] = { fiveStop: first.five_hour ?? null, turns: first.turns ?? null };
      }
    }
    // What a folder's search found and no one has taken up yet.
    for (const folder of record.folders ?? []) {
      for (const found of folder.search?.found ?? []) {
        const dir = joined(folder.dir, found.path);
        const key = idOf(machine.written, found.agent, dir);
        if (present.has(key)) continue;
        present.add(key);
        logins.push({ id: `found:${idOf(machine.written, found.agent, dir)}`, family: found.agent, machine: machine.written, dir, who: dirName(dir), plan: null, standing: "found", workbench: false, under: folder.dir });
      }
    }
  }
  const people = [...new Set(hubs.flatMap((hub) => hub.accounts.map((account) => account.name)).filter((name) => !mine.some((login) => login.account === name)))].sort();
  return { now, machines, logins, grants, lines, people, plates, expects, admin };
}

function joined(folder: string, path: string): string {
  const slash = folder.includes("\\") && !folder.includes("/") ? "\\" : "/";
  return folder.endsWith(slash) ? folder + path : folder + slash + path;
}

function sidesOf(record: MachineLogins): [string, AgentLogins][] {
  return [["claude", record.claude], ["codex", record.codex], ...Object.entries(record.others ?? {})];
}

function foldersOf(record: MachineLogins): NonNullable<Machine["folders"]> {
  return (record.folders ?? []).map((folder) => {
    const search = folder.search;
    const stage = search?.stage;
    const folders = search?.directories.toLocaleString("en-US");
    const found = search?.found.length ?? 0;
    const said =
      !search || !stage ? t("尚未搜索", "Not searched")
      : stage.state === "running" ? t(`正在搜索 ${folders} 个文件夹`, `Scanning ${folders} folders`)
      : stage.state === "failed" ? t(`搜索失败。${stage.reason}`, `Scan failed. ${stage.reason}`)
      : stage.state === "stopped" ? t(`已停止搜索（${folders} 个文件夹）`, `Scan stopped (${folders} folders)`)
      : t(`找到 ${found} 个登录`, found === 1 ? "1 login found" : `${found} logins found`);
    return { dir: folder.dir, said, busy: stage?.state === "running" };
  });
}

function missingOf(record: MachineLogins): string[] {
  if (!record.scan || record.scan.usual.state === "running") return [];
  const names: [string, AgentLogins, string][] = [["claude", record.claude, "Claude Code"], ["codex", record.codex, "Codex"]];
  return names.filter(([, side]) => !side.programs.length && !side.listed.length && !side.candidates.length).map(([, , name]) => name);
}

function assistsOn(hubs: WorldNow["accounts"]["hubs"], machine: string, agent: string, login: WorldLogin): { hub: string; assist: AssistSeen }[] {
  const home = login.default ? null : login.dir;
  return hubs.flatMap((hub) => hub.assists.filter((assist) => assist.machine === machine && assist.agent === agent && sameHome(assist.home, home)).map((assist) => ({ hub: hub.hub, assist })));
}

/** The part of the week an assistance allows, of a hundred: its share where
 *  the hub keeps one, else its weekly dollars over the login's week. */
export function limitOf(assist: AssistSeen, plate: number): number | null {
  if (assist.share) return assist.share;
  if (!assist.weekly) return null;
  return Math.max(1, Math.round(((assist.weekly / 1_000_000) / plate) * 100));
}

function loginOf(world: WorldNow | null, machine: Pickable, agent: string, side: AgentLogins, one: WorldLogin, listed: boolean, now: Date, plate: number): Login {
  const identity = one.identity?.who.kind === "known" ? one.identity.who.value : null;
  const token = identity?.method === "oauth_token";
  const api = agent === "codex" && (identity?.method === "apiKey" || identity?.method === "apiProvider");
  const plan = planOf(world, machine, agent, one);
  const id = idOf(machine.written, agent, one.dir);
  const grouped = agent === "antigravity";
  const five = grouped || api ? undefined : reading(windowOf(one.limits, 300, now), now);
  const week = grouped || api ? undefined : reading(windowOf(one.limits, 10080, now), now);
  const reported = grouped ? windowsShort(one.limits, now.getTime(), agent).map((window) => ({
    label: window.label,
    reading: { used: window.width, reset: window.reset, resets: window.at ? resetsSaid(new Date(window.at), now) : "" },
  })) : undefined;
  const program = one.programs.map((index) => side.programs[index]).find(Boolean);
  const old = agent === "claude" ? claudeTooOld("claude", side.programs, one) : null;
  const unread = one.limits.kind === "known" ? undefined : one.limits.reason;
  const lent = machine.hold === "assist" ? lentOf(world, machine, agent, one, plate) : undefined;
  const credits = one.limits.kind === "known" ? one.limits.value.credits : undefined;
  // Whether the network's administrator allowed direct connections to its
  // machine, as the accounts' view says of the machine.
  const allowsDirect = (world?.accounts.hubs ?? []).some((hub) =>
    (machine.name === machine.written || machine.written === `${machine.name}.${hub.name}`) && hub.members.some((member) => member.name === machine.name && !!member.direct?.length));
  return {
    ...(allowsDirect ? { allowsDirect: true } : {}),
    ...(machine.hold === "mine" ? { ownMachine: true } : {}),
    id,
    family: agent,
    machine: machine.written,
    ...(one.refresh_pending ? { pending: one.refresh_pending } : {}),
    dir: one.dir,
    who: identity?.email ?? loginName(agent, one),
    ...(api ? { codexApi: true } : {}),
    ...(agent === "codex" && !api && (one.ledger?.codex_base || one.mine?.figure) ? { codexBudget: true } : {}),
    plan: api ? "API" : token ? (plan ? planNames[plan] : null) : identity?.plan ? planShown(identity.plan) : null,
    standing: one.integration === "old" || one.drift ? "renew" : listed ? "in" : "found",
    workbench: listed && !!one.workbench,
    ...(one.default ? { isDefault: true } : {}),
    ...(token ? { token: true, planSet: plan } : {}),
    ...(reported ? { reported } : {}),
    ...(five ? { five } : {}),
    ...(week ? { week } : {}),
    ...(unread && listed ? { unread } : {}),
    ...(credits ? { credits: credits.unlimited ? t("不限", "Unlimited") : (credits.balance ?? "") } : {}),
    ...(lent ? { lent } : {}),
    // The week its machine told with it: Fable of a hundred of the line,
    // which is half the week.
    ...((agent === "claude" || one.ledger?.codex_base) && one.ledger
      ? { ...(one.ledger.total && one.ledger.total.figure > 0 ? { weekEstimate: 100 * one.ledger.total.spent / one.ledger.total.figure } : {}),
          ...(agent === "claude" ? { fable: (one.ledger.fable * FABLE_LINE) / 100, ...(one.ledger.fable_held ? { fableHeld: true } : {}) } : {}),
          ledgerTold: true, ...(one.ledger.ends ? { weekEnds: new Date(one.ledger.ends) } : {}) }
      : {}),
    ...(identity && !identity.logged_in ? { loggedOut: true } : {}),
    ...(old ? { tooOld: old } : {}),
    ...(one.drift ? { drift: one.drift.kind === "changed" ? t("接入设置已被修改", "Integration settings changed") : t("Codex 输出上限需调高", "Raise the Codex output limit") } :
      one.integration === "old" ? { drift: t("旧版接入", "Earlier integration") } : {}),
    ...(one.change && !one.change.end ? { busy: one.change.into ? t("正在接入…", "Connecting…") : t("正在移除…", "Removing…") } : {}),
    ...(program ? { program: programSaid(program) } : {}),
    ...(one.auto_title !== undefined ? { autoTitle: one.auto_title } : {}),
    ...(one.models ? { models: one.models.map((model) => model.display_name || model.model || model.id) } : {}),
    ...(one.model_edits && ((one.model_edits.added?.length ?? 0) + (one.model_edits.removed?.length ?? 0) > 0) ? { modelsChanged: true } : {}),
    ...(one.idle_compaction ? { idle: one.idle_compaction } : {}),
    ...(one.limits.kind === "known" ? { readAt: agoSaid(new Date(one.limits.value.observed_at), now) } : {}),
    ...(one.pauses?.length ? { pauses: one.pauses } : {}),
    ...(one.auto_off ? { autoOff: true } : {}),
    // One who holds its machine sets its pauses, and is told which of them
    // are of their own accounts.
    ...(machine.hold === "mine" || machine.hold === "shared" ? { holds: true, me: loginsOf(world?.accounts).map((own) => ({ hub: own.hub, account: own.account })) } : {}),
  };
}

/** A login known by its directory alone: the directory's name, with the
 *  folder it is in for one of Antigravity's, whose folders are all named
 *  `.gemini`, where it is not the default one. */
function loginName(agent: string, one: WorldLogin): string {
  const name = dirName(one.dir);
  if (agent !== "antigravity" || one.default) return name;
  const parts = one.dir.split(/[\\/]+/).filter(Boolean);
  return parts.length > 1 ? `${parts[parts.length - 2]}/${name}` : name;
}

function planOf(world: WorldNow | null, machine: Pickable, agent: string, one: WorldLogin): PlanLabel | null {
  const home = one.default ? null : one.dir;
  for (const hub of world?.accounts.hubs ?? []) {
    if (machine.name !== machine.written && machine.written !== `${machine.name}.${hub.name}`) continue;
    const seen = hub.plans?.find((plan) => plan.machine === machine.name && plan.agent === agent && sameHome(plan.home, home)) as ({ plan: PlanLabel; ultra?: boolean } | undefined);
    if (seen) return seen.plan === "max" && seen.ultra ? "ultra" : seen.plan;
  }
  return null;
}

function lentOf(world: WorldNow | null, machine: Pickable, agent: string, one: WorldLogin, plate: number): Login["lent"] {
  const home = one.default ? null : one.dir;
  const mine = loginsOf(world?.accounts);
  // What I used of its week, as its machine told with the login: each of a
  // thousand of the week there, of a hundred here.
  const told = one.mine
    ? { used: one.mine.week / 10, fable: one.mine.fable / 10, told: true, ...(one.mine.ends ? { ends: new Date(one.mine.ends) } : {}) }
    : { used: 0, fable: 0 };
  for (const hub of world?.accounts.hubs ?? []) {
    if (machine.name !== machine.written && machine.written !== `${machine.name}.${hub.name}`) continue;
    const assist = hub.assists.find((given) => given.machine === machine.name && given.agent === agent && sameHome(given.home, home) && mine.some((login) => login.hub === hub.hub && login.account === given.account));
    if (assist)
      return {
        by: machine.owner ?? "",
        limit: limitOf(assist, plate),
        ...told,
        until: assist.until ? momentSaid(new Date(assist.until)) : null,
        ...(managesOf(assist) ? { manages: true } : {}),
        // The account of mine the login assists, which asks of its machine as itself.
        as: { hub: hub.hub, account: assist.account },
      };
  }
  return { by: machine.owner ?? "", limit: null, ...told, until: null };
}

/** Whose a row of a report or the ledger is, as the pages name them: the
 *  login's own, or the account it worked for. */
function personOf(account: HubAccount | null, world: WorldNow | null): string | null {
  if (!account) return null;
  return loginsOf(world?.accounts).some((login) => login.hub === account.hub && login.account === account.account) ? null : account.account;
}

/** A login's usage report, as its usage page draws it. */
export function daysFrom(report: UsageReport, login: Login, plate: number, world: WorldNow | null, now: Date): Days {
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const count = 371;
  // Calendar columns are local dates. A daylight-saving day can have
  // twenty-three or twenty-five hours without moving the first column.
  const first = new Date(today.getFullYear(), today.getMonth(), today.getDate() - count + 1);
  const dates = Array.from({ length: count }, (_, index) => new Date(first.getFullYear(), first.getMonth(), first.getDate() + index));
  const midnight = (at: Date) => Date.UTC(at.getFullYear(), at.getMonth(), at.getDate());
  const start = midnight(first);
  const dayOf = (at: Date) => (midnight(at) - start) / DAY;
  // In a login another owns, the machine's own use is its owner's and the
  // reader's is their own; in the reader's own, both are theirs.
  const own = (account: HubAccount | null) => !!account && personOf(account, world) === null;
  // The login's owner, by the machine's own use or by their account.
  const owners = (account: HubAccount | null) => account === null || account.account === login.lent?.by;
  const people = report.people.map((person) => (login.lent ? (owners(person.account) ? login.lent.by || t("所有者", "Owner") : own(person.account) ? null : person.account!.account) : personOf(person.account, world)));
  const names = [...new Set(people.map((name) => name ?? t("我", "Me")))];
  const zero = () => new Array<number>(count).fill(0);
  const total: Record<Unit, number[]> = { quota: zero(), tokens: zero() };
  const byPerson: Record<Unit, number[][]> = { quota: names.map(zero), tokens: names.map(zero) };
  const byModel = [zero(), zero()];
  const fableSaid = login.family === "claude" && report.hours.some((hour) => hour.fable !== undefined);
  const hours = Array.from({ length: 7 }, () => new Array<number>(24).fill(0));
  const since = now.getTime() - 90 * DAY;
  for (const hour of report.hours) {
    const at = new Date(hour.at);
    const index = dayOf(at);
    if (index < 0 || index >= count) continue;
    // Quota dollars: API dollars, Fable's counted at its multiplier.
    const fable = (hour.fable ?? 0) / 1_000_000;
    const dollars = ((hour.usd ?? 0) - (hour.credits ?? 0)) / 1_000_000 + fable * (FABLE_TIMES - 1);
    total.quota[index]! += dollars;
    byModel[0]![index]! += fable * FABLE_TIMES;
    byModel[1]![index]! += dollars - fable * FABLE_TIMES;
    total.tokens[index]! += hour.tokens;
    const who = names.indexOf(people[hour.person] ?? t("我", "Me"));
    if (who >= 0) {
      byPerson.quota[who]![index]! += dollars;
      byPerson.tokens[who]![index]! += hour.tokens;
    }
    if (at.getTime() >= since) hours[(at.getDay() + 6) % 7]![at.getHours()]! += byTokens(login) ? hour.tokens : dollars;
  }
  // Days from older nodes carry API dollars alone; the week's Fable is
  // known apart, so the week's figures carry its multiplier either way.
  const parts: Record<Unit, Partial<Record<Split, Series>>> = { quota: {}, tokens: {} };
  if (fableSaid) parts.quota.model = { names: ["Fable", t("其他型号", "Other models")], values: byModel };
  if (names.length > 1) {
    parts.quota.person = { names, values: byPerson.quota };
    parts.tokens.person = { names, values: byPerson.tokens };
  }
  // What each person's week counts as: as the node reckons it, after the
  // resets made by hand, or from a node of before the week's dollars with
  // Fable's at its multiplier.
  const week = report.people.map((person, index) => {
    const fable = (person.fable?.usd ?? 0) / 1_000_000;
    const counted = person.counted ? { week: person.counted.week / 1_000_000, fable: person.counted.fable / 1_000_000 } : { week: ((person.week.usd ?? 0) - (person.week.credits ?? 0)) / 1_000_000 + fable * (FABLE_TIMES - 1), fable: fable * FABLE_TIMES };
    // The reader in another's login: named apart from its owner.
    const me = !!login.lent && own(person.account);
    return { name: me ? t("我", "Me") : login.lent && owners(person.account) ? null : (people[index] ?? null), ...counted, me };
  });
  const merged = new Map<string, { name: string | null; week: number; fable: number; me?: boolean }>();
  for (const one of week) {
    const key = one.me ? "\u0000me" : (one.name ?? "");
    const had = merged.get(key) ?? { name: one.name, week: 0, fable: 0 };
    merged.set(key, { name: one.name, week: had.week + one.week, fable: had.fable + one.fable, ...(one.me ? { me: true } : {}) });
  }
  const ledgered = [...merged.values()].reduce((sum, one) => sum + one.week, 0);
  // What each whole week came to: as the node measured it, or from a node
  // of before the week's dollars over its highest reading.
  const weeks = (
    report.reckoning
      ? (report.reckoning.weeks ?? []).filter((one) => one.came_to !== undefined).map((one) => ({ start: new Date(one.start), value: one.came_to! / 1_000_000 }))
      : (byTokens(login) ? [] : (report.weeks ?? [])).filter((span) => (span.used_tenths ?? 0) >= 50).map((span) => ({ start: new Date(span.start), value: span.used.reduce((sum, one) => sum + (one.usd ?? 0), 0) / 1_000_000 / ((span.used_tenths ?? 0) / 1000) }))
  ).slice(-8);
  const how: Record<string, string> = { automatic: t("自动检测", "Detected"), scheduled: t("周期重置", "Scheduled reset"), recorded: t("已记录", "Recorded") };
  // The resets on record: those the vendor's week made as it turned, and
  // those its owner made by hand, the newest of which can be taken back
  // while its week lasts.
  const made = report.reckoning?.resets ?? [];
  const newest = made.find((reset) => !reset.undone);
  const resets: (Reset & { when: number })[] = [
    ...(report.resets ?? []).map((reset) => ({ when: new Date(reset.confirmed_at).getTime(), at: momentSaid(new Date(reset.confirmed_at)), how: how[reset.source] ?? reset.source, from: Math.round((reset.before_used_tenths ?? 0) / 10), to: Math.round(reset.used_tenths / 10) })),
    ...made.map((reset) => ({
      when: new Date(reset.at).getTime(),
      at: momentSaid(new Date(reset.at)),
      how: reset.undone ? t("手动重置（已撤回）", "Manual reset (undone)") : t("手动重置", "Manual reset"),
      from: Math.round(reset.from_tenths / 10),
      to: Math.round(reset.to_tenths / 10),
      ...(reset === newest && new Date(reset.week_end).getTime() > now.getTime() ? { undo: true } : {}),
    })),
  ].sort((a, b) => b.when - a.when);
  return {
    dates,
    total,
    parts,
    hours,
    hoursAre: byTokens(login) ? "tokens" : "quota",
    people: [...merged.values()],
    weekCredits: report.people.reduce((total, person) => total + (person.week.credits ?? 0), 0) / 1_000_000,
    weeks,
    resets: report.resets || report.reckoning?.resets ? resets.map(({ when: _, ...reset }) => reset) : null,
    gap: login.week && !login.week.reset && (!login.lent || login.lent.manages) ? login.week.used - (ledgered / plate) * 100 : 0,
    weekEnd: report.week.end ?? null,
    holder: report.reckoning?.holder ?? null,
    // The vendor's week as its last reading has it, where one did: the end
    // of the week the ledger counts, told with the usage to everyone the
    // login works for.
    resetsAt: report.week.window && report.week.end ? new Date(report.week.end) : null,
  };
}

const outcomes: Record<CallOutcome, Outcome> = { completed: "done", failed: "failed", interrupted: "stopped", held: "held", unknown: "unknown" };

/** One of the ledger's rows, as the requests' page draws it. */
function callOf(row: UsageCall, world: WorldNow | null, nameOf: (conversation: string) => string | null): Call {
  const model = row.model ?? t("未知型号", "Unknown model");
  const api = (row.usd ?? 0) / 1_000_000;
  const times = row.codex_rate?.multiplier ?? timesOf(model);
  const started = row.timing.started_at ? new Date(row.timing.started_at).getTime() : null;
  const ended = new Date(row.timing.ended_at).getTime();
  const firstAt = row.timing.first_at ? new Date(row.timing.first_at).getTime() : null;
  const tokens = row.tokens ?? {};
  return {
    key: row.cursor.at + "/" + row.cursor.key,
    at: new Date(row.timing.ended_at),
    missingTokens: !row.tokens,
    missingPrice: row.usd == null,
    approximate: row.timing.approximate,
    who: personOf(row.who, world),
    model,
    effort: row.effort ?? "",
    source: row.source,
    agent: row.agent,
    purpose: row.purpose ?? null,
    times,
    ...(row.codex_rate ? { speedFactor: row.codex_rate.speed_tenths / 10, unlisted: !row.codex_rate.rates } : {}),
    fresh: tokens.input ?? 0,
    cacheRead: tokens.cache_read ?? 0,
    reasoning: tokens.reasoning ?? 0,
    cacheWrite: tokens.cache_write ?? 0,
    output: tokens.output ?? 0,
    api,
    ...(row.fast ? { fast: row.fast } : {}),
    quota: row.codex_rate ? api : row.fast === "credits" ? 0 : api * times,
    first: started !== null && firstAt !== null ? (firstAt - started) / 1000 : 0,
    took: started !== null ? (ended - started) / 1000 : 0,
    outcome: outcomes[row.outcome] ?? "unknown",
    talk: row.conversation ? (nameOf(row.conversation) ?? row.conversation) : null,
    opens: row.conversation ? { conversation: row.conversation, turn: row.turn } : null,
  };
}

/** What the ledger is asked for a page: of the page's own size, or, of a
 *  node that knows no sizes (`legacy`), the page of 100 it falls in and
 *  where in it the page starts. */
export function askedOf(query: CallsQuery, person: UsageCallsQuery["person"], legacy: boolean): { ask: UsageCallsQuery; skip: number } {
  const offset = (query.page - 1) * query.size;
  return {
    ask: {
      ...(legacy ? { page: Math.floor(offset / 100) } : { page: query.page - 1, size: query.size }),
      ...(query.from ? { from: query.from.toISOString() } : {}),
      ...(query.until ? { until: query.until.toISOString() } : {}),
      ...(query.model ? { model: query.model } : {}),
      ...(query.source ? { source: query.source } : {}),
      ...(query.outcome ? { outcome: ({ done: "completed", failed: "failed", stopped: "interrupted", held: "held", unknown: "unknown" } as const)[query.outcome] } : {}),
      ...(person !== undefined ? { person } : {}),
      ...(query.turn ? { conversation: query.turn.conversation, turn: query.turn.turn } : {}),
    },
    skip: legacy ? offset % 100 : 0,
  };
}

export function callsFrom(page: UsageCallsPage, query: CallsQuery, skip: number, world: WorldNow | null, seen: { models: Set<string>; people: Set<string> }, nameOf: (conversation: string) => string | null): CallsPage {
  const rows = page.rows.slice(skip, skip + query.size).map((row) => callOf(row, world, nameOf));
  for (const row of page.rows) {
    if (row.model) seen.models.add(row.model);
    const who = personOf(row.who, world);
    if (who) seen.people.add(who);
  }
  const sum = page.sum ? { input: page.sum.input, output: page.sum.output, credits: (page.sum.credits ?? 0) / 1_000_000, quota: (page.sum.usd - (page.sum.credits ?? 0) + (page.sum.fable_usd ?? 0) * (FABLE_TIMES - 1)) / 1_000_000 } : null;
  return { rows, total: page.total ?? null, sum, models: [...seen.models].sort((a, b) => Number(isFable(b)) - Number(isFable(a)) || a.localeCompare(b)), people: [...seen.people].sort() };
}
