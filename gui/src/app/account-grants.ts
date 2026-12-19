import { glyph, type GlyphName } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { managesOf, type AssistSeen, type HubAccounts, type ShareSeen } from "../world/accounts";
import { wholeDollars } from "../world/money";
import { agentName } from "../world/names";
import { t } from "../labels";
import type { MeWords } from "./me-words";
import "./account-grants.css";

interface Person {
  machines: ShareSeen[];
  agents: AssistSeen[];
}

export function assistKey(assist: AssistSeen): string {
  return [assist.machine, assist.agent, assist.home ?? "", assist.account].join("\n");
}

export function shareKey({ machine, account }: ShareSeen): string {
  return `${machine}\n${account}`;
}

function grant(mark: GlyphName, label: string, details: string[], action: "unassist" | "unshare" | "unshare-group", attrs: string, take: string, tip = "", pending = false): string {
  const summary = details.filter(Boolean).map((detail) => `<span>${escape(detail)}</span>`).join("");
  const edit = action === "unassist" ? "edit-assist" : "edit-share";
  return `<li class="mg-grant"${tip ? ` title="${escape(tip)}"` : ""}>
    <button type="button" class="mg-edit" data-act="${edit}" ${attrs}${pending ? " disabled" : ""}>
      ${glyph(mark, 17)}
      <span class="mg-grant-name">${escape(label)}</span>
      <span class="mg-grant-terms">${summary}</span>
    </button>
    <button type="button" class="icon-button mg-revoke" data-act="${action}" ${attrs} aria-label="${escape(take)}" title="${escape(take)}"${pending ? ' disabled aria-busy="true"' : ""}>${glyph(pending ? "history" : "close", 16)}</button>
  </li>`;
}

/** Group only machines included in the current grant. A room can be
 *  shared with one account in full and another only in part. */
export function grantsOf(hub: HubAccounts, owner: string, words: MeWords, short: (at: Date) => string, busy: (key: string) => boolean): string {
  const mine = new Map(hub.members.filter((member) => member.home === owner).map((member) => [member.name, member.group]));
  const people = new Map<string, Person>();
  const person = (name: string) => {
    let row = people.get(name);
    if (!row) {
      row = { machines: [], agents: [] };
      people.set(name, row);
    }
    return row;
  };
  for (const share of hub.shares) if (mine.has(share.machine)) person(share.account).machines.push(share);
  for (const assist of hub.assists) if (mine.has(assist.machine)) person(assist.account).agents.push(assist);
  if (!people.size) return "";
  const rows = [...people].sort(([a], [b]) => a.localeCompare(b)).map(([name, { machines, agents }]) => {
    const rooms = new Map<string, ShareSeen[]>();
    const entries: string[] = [];
    const withdraw = (label: string) => words.takeBack(words.sharedLabel(label, name));
    const alone = (share: ShareSeen) => {
      const terms = [
        share.jobs ? t(`最多 ${share.jobs} 条作业`, `Up to ${share.jobs} jobs`) : "",
        share.pending !== undefined ? t("待生效", "Pending") : "",
      ];
      entries.push(grant("machine", share.machine, terms, "unshare", `data-machine="${escape(share.machine)}" data-name="${escape(name)}"`,
        withdraw(share.machine), "", busy(shareKey(share))));
    };
    for (const share of machines) {
      const room = mine.get(share.machine);
      if (!room) alone(share);
      else if (rooms.has(room)) rooms.get(room)!.push(share);
      else rooms.set(room, [share]);
    }
    for (const [room, group] of rooms) {
      if (group.length === 1) {
        alone(group[0]!);
        continue;
      }
      const title = words.groupOf(room, group.length);
      const pending = group.filter((entry) => entry.pending !== undefined).length;
      entries.push(grant("group", title, [pending ? t(`${pending} 台待生效`, `${pending} pending`) : ""],
        "unshare-group", `data-group="${escape(room)}" data-name="${escape(name)}"`, withdraw(title),
        group.map((entry) => entry.machine).join(words.separator), group.some((entry) => busy(shareKey(entry)))));
    }
    for (const assist of agents) {
      const folder = assist.home?.split(/[\\/]/).filter(Boolean).pop();
      const login = folder ? `${agentName(assist.agent)} (${folder})` : agentName(assist.agent);
      const label = t(`${assist.machine} 上的 ${login}`, `${login} on ${assist.machine}`);
      const terms = [
        managesOf(assist) ? t("共管", "Manager") : "",
        assist.share ? t(`每周 ${assist.share}%`, `${assist.share}% weekly`) : assist.weekly ? words.weeklyShort(wholeDollars(assist.weekly / 1_000_000)) : "",
        assist.daily ? words.dailyShort(wholeDollars(assist.daily / 1_000_000)) : "",
        assist.until ? words.untilShort(short(new Date(assist.until))) : "",
      ];
      const mark = assist.agent === "claude" || assist.agent === "codex" || assist.agent === "antigravity" ? assist.agent : "agents";
      entries.push(grant(mark, label, terms, "unassist", `data-assist="${escape(assistKey(assist))}"`,
        words.takeBack(words.assistLabel(label, name)), assist.home ?? ""));
    }
    return `<li class="mg-person">
      <h4>${glyph("person", 16)}<span>${escape(name)}</span></h4>
      <ul>${entries.join("")}</ul>
    </li>`;
  });
  return `<ul class="mg-people">${rows.join("")}</ul>`;
}
