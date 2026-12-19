import type { Overview } from "../world/memories";
import type { SessionEvent } from "../world/events";
import { date, type Words } from "./shared";
import { sourceOf } from "./migration";
import type { Dialogue } from "../world/memories";

export const allowed = (view: Overview, scope: string) =>
  scope === "personal" || view.projects.some(p => p.id === scope);

export function activeScope(view: Overview, offline: boolean): string | null {
  const s = view.status;
  const id = view.settings?.import ? "personal" : s?.active?.project ?? "personal";
  return !offline && view.settings?.on && s?.settings === view.version && s.stage === "running" && s.active
    && allowed(view, id) ? id : null;
}

export function working(view: Overview, key: string, offline: boolean): boolean {
  if (offline || !view.settings?.on || !view.status || view.status.settings !== view.version) return false;
  if (!view.settings.import && view.status.active_agents?.length)
    return view.status.active_agents.some(a => (a.project ?? "personal") === key && allowed(view,key));
  return activeScope(view,offline) === key;
}

function recent(view: Overview, key: string) {
  return (view.status?.recent ?? []).filter(row => allowed(view,row.source.project ?? "personal") && (view.settings?.import || (row.source.project ?? "personal") === key));
}

export function statusLine(view: Overview, scope: string, offline: boolean, t: Words): string {
  const s = view.status;
  if (!view.settings?.on) return t("整理已暂停", "Paused");
  if (view.dream?.schedule?.active) return t("等待 Dream 完成，新消息已排队", "Waiting for Dream. New messages are queued.");
  if (offline) return t("执行电脑离线，消息会在上线后送达", "Offline, messages will wait for reconnection");
  if (!s || s.settings !== view.version) return t("正在连接整理电脑…", "Connecting to the organizer…");
  if (working(view,scope,offline)) {
    const who = s.active_agents?.find(a => (a.project ?? "personal") === scope) ?? s.active;
    if (!who) return t("正在整理", "Organizing");
    const work = s.active === who ? s.work : null;
    const what = who.direct ? t("正在回复", "Responding") :
      t("正在整理", "Organizing") + " " + sourceOf(who, view, t);
    const detail = work?.revisions ? t(`保存 ${work.revisions} 次`, `${work.revisions} saves`) : "";
    return [what, detail].filter(Boolean).join("　");
  }
  if (s.stage === "failed") return s.retry ? t("等待重试", "Retry pending") : t("已停止自动重试，请先重试整理", "Retry organization to resume");
  if (s.stage === "waiting") return t("正在等待整理电脑", "Waiting for the organizer");
  const latest = recent(view, scope)[0];
  return latest ? t("上次改动 ", "Last change ") + date(latest.at, t) : t("可以发消息", "Ready for a message");
}

/** Feed the workspace reader only public correspondence and published
 * archive changes. A model thread id never becomes a resident address. */
export function events(dialogue: Dialogue, view: Overview, scope: string, t: Words, active: boolean): SessionEvent[] {
  const entries: SessionEvent[] = [];
  for (const letter of dialogue.letters) {
    const turn = letter.id;
    entries.push({ at: letter.sent, event: "heard", turn, delivery: null, from: {kind:"user",machine:""}, text: letter.text });
    if (letter.received && (letter.reply || active)) {
      entries.push({ at: letter.received, event:"turn_started", turn });
    }
    if (letter.reply) {
      const { at, text } = letter.reply;
      entries.push({ at, event: "finished", turn, item: { id: `answer-${turn}`, kind: "message", text } });
      entries.push({ at, event: "turn_ended", turn, end: {how:"completed",reason:null,duration_ms:null,last_message:text} });
    }
  }
  for (const row of recent(view,scope)) {
    if (!row.added && !row.updated && !row.removed) continue;
    const parts: string[] = [];
    if (row.added) parts.push(t(`新建 ${row.added} 篇`, `${row.added} added`));
    if (row.updated) parts.push(t(`修订 ${row.updated} 篇`, `${row.updated} revised`));
    if (row.removed) parts.push(t(`归并或移除 ${row.removed} 篇`, `${row.removed} merged or removed`));
    const id = `archive-${row.at}`;
    entries.push({ at: row.at, turn: id, event:"finished", item: {
      id, kind:"tool", name:parts.join(t("，", ", ")), server:"fastctx_archive", machine:null, does:{as:"call"},
      input:{}, output:[{type:"text",text:sourceOf(row.source,view,t)}], status:"done", duration_ms:null,
    } });
  }
  entries.sort((a,b) => Date.parse(a.at)-Date.parse(b.at));
  // Adjacent revisions form one expandable activity in the workspace.
  let group = "";
  for (const event of entries) {
    if (event.event === "finished" && event.item.kind === "tool") {
      group ||= event.item.id;
      event.turn = group;
    } else group = "";
  }
  return entries;
}
