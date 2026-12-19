// Pauses on a login's pages (`agent-pause-risk-control`). How a use paused
// is said wherever the login is drawn; on 「协助」, the line by which one who
// holds its machine pauses a person's use or lets the pause go; and 「风控」,
// what that holder reads of the pauses Claude's safety classifier set: each
// event, the conversations sealed in it, and each one's archive.

import { t } from "../labels";
import { Sheet } from "../app/confirm";
import { detailOf } from "../app/problem";
import { waiting } from "../app/waiting";
import { glyph } from "../conversation/glyphs";
import { pauseOf, type PauseEvent, type PauseState, type Subject } from "../world/risk";
import { byId, deeds, eventsOf, forgetEvents, grantsOf, ME, NOW, type Login } from "./data";
import { moment } from "./format";
import { rule } from "./marks";
import { draw, on, say } from "./state";
import { chevron, choices, escape, toggle } from "./ui";

/** Whether `subject` is one of the reader's own accounts on `login`. */
const mine = (login: Login, subject: Subject) => (login.me ?? []).some((own) => pauseOf(subject, own.hub, own.account));

/** Whether two subjects are the very same: the machine's own use, or the
 *  same account as opened when, or by its name alone in both. */
const same = (a: Subject, b: Subject) =>
  a.kind === "here" ? b.kind === "here" : b.kind === "account" && a.hub === b.hub && a.account === b.account && (a.opened ?? null) === (b.opened ?? null);

const standing = (login: Login) => (login.pauses ?? []).filter((pause) => pause.paused);

/** The reader's own use of `login`, paused: the pause shown to one it
 *  assists, which is theirs; for one who holds its machine, a pause of one of
 *  their accounts, or of the machine's own use where they have none. */
export function usePaused(login: Login): PauseState | undefined {
  const paused = standing(login);
  if (!login.holds) return paused.find((pause) => !login.me?.length || mine(login, pause.subject));
  return paused.find((pause) => mine(login, pause.subject) || (pause.subject.kind === "here" && !login.me?.length));
}

/** How many uses of `login` stand paused, as its holder is shown them, and
 *  whether Claude's safety classifier paused any of them. */
export function pausedCount(login: Login): { count: number; event: boolean } {
  const paused = login.holds ? standing(login) : [];
  return { count: paused.length, event: paused.some((pause) => pause.cause.kind === "event") };
}

/** The pause that stands on the use `person` names on `login`: an account by
 *  its name, the reader's own by `ME`, the machine's own use by none. */
export function pauseOn(login: Login, person: string | null): PauseState | undefined {
  return standing(login).find((pause) =>
    person === null ? pause.subject.kind === "here" : pause.subject.kind === "account" && (person === ME ? mine(login, pause.subject) : pause.subject.account === person && !mine(login, pause.subject)),
  );
}

/** The accounts paused on `login` that it assists no longer, and are not the
 *  reader's: each still has a pause to be let go. */
export function pausedBeside(login: Login): string[] {
  const known = new Set(grantsOf(login).map((grant) => grant.person));
  return [...new Set(standing(login).flatMap((pause) => (pause.subject.kind === "account" && !mine(login, pause.subject) && !known.has(pause.subject.account) ? [pause.subject.account] : [])))];
}

/** Why a pause stands, to the one it holds: said where they cannot use the
 *  login, with nothing to do about it but ask its machine's holder. */
export function pausedSaid(pause: PauseState): string {
  const at = moment(new Date(pause.since), NOW);
  return pause.cause.kind === "event"
    ? t(`Claude 的安全分类器触发后，已于 ${at} 暂停，待机器持有者解除`, `Paused at ${at} after a Claude safety event. The computer’s owner can restore access.`)
    : t(`由机器持有者于 ${at} 暂停，待其解除`, `Paused by the computer’s owner at ${at}. Contact them to restore access.`);
}

/** The mark of a use paused: two strokes and the word. */
export const pausedMark = (said = t("已暂停", "Paused"), title = "") => `<span class="rk-mark"${title ? ` title="${escape(title)}"` : ""}>${glyph("pause", 16)}<span>${said}</span></span>`;

/** Who set a pause and when, as the line that lets it go says it. */
function causeSaid(login: Login, pause: PauseState): string {
  const at = moment(new Date(pause.since), NOW);
  if (pause.cause.kind === "event") return `${t("安全分类器触发","Claude safety event")}　${at}`;
  const by = mine(login, { kind:"account",hub: pause.cause.hub, account:pause.cause.account }) ? t("我", "you") : pause.cause.account;
  return `${t(`由 ${by} 暂停`,`Paused by ${by}`)}　${at}`;
}

/** The line of 「协助」 by which one who holds the login's machine pauses the
 *  use `person` names, or lets its pause go: as it stands, and why. */
export function useLine(login: Login, person: string | null, name = t("使用", "Access"), note = ""): string {
  const pause = pauseOn(login, person);
  const en = document.documentElement.lang === "en";
  const pending = deeds?.pending?.(login);
  const writing = pending?.kind === "pause" && pending.person === person;
  const said = writing ? (pending.paused ? (en ? "Pausing…" : "正在暂停…") : (en ? "Restoring access…" : "正在恢复…"))
    : pause ? causeSaid(login, pause) : note;
  return `<div class="choice-row"><span class="choice-name">${name}</span><div>${choices("use-set", [["on", en ? "Active" : "正常"], ["off", en ? "Pause" : "暂停"]], pause ? "off" : "on", `data-id="${escape(login.id)}" data-person="${person === null ? "" : escape(person)}"${pending ? " disabled" : ""}`)}${said ? `<p class="lg-edit-note${pause ? " lg-wrong" : ""}">${escape(said)}</p>` : ""}</div></div>`;
}

/** The row of a login's 「设置」 by which one who holds its machine turns
 *  the classifier's automatic pausing off, or on: Claude logins alone. */
export function autoRow(login: Login, set: (name: string, said: string, control: string) => string): string {
  if (!login.holds || login.family !== "claude") return "";
  const off = !!login.autoOff;
  return set(
    t("风控自动暂停", "Automatic pause"),
    off ? t("已关闭：触发 Claude 的安全分类器时，不自动暂停账号，不封存对话", "Off. A safety event will not automatically pause access or seal a conversation.") : t("触发 Claude 的安全分类器时，自动暂停该账号在此登录上的使用，并封存触发的对话", "When Claude reports a safety event, pause that account’s access to this login and seal the conversation."),
    toggle("risk-auto", !off, "", `data-id="${escape(login.id)}" aria-label="${t("风控自动暂停","Automatic pause")}"`),
  );
}

// ---- 风控

/** The events opened, by login and event: one that stands is open as it is
 *  first drawn, the rest as the reader left them. */
const opened = new Set<string>();
const drawn = new Set<string>();
const keyOf = (login: Login, event: PauseEvent) =>
  `${login.id}|${event.at}|${event.subject.kind === "here" ? "" : `${event.subject.hub}/${event.subject.account}/${event.subject.opened ?? ""}`}`;

const whoSaid = (login: Login, subject: Subject) => (subject.kind === "here" ? t("本机直接使用", "Local use") : mine(login, subject) ? t("我", "Me") : subject.account);

export function riskView(login: Login): string {
  const events = eventsOf(login);
  if (events === null) return `<div class="lg-body lg-sheet">${waiting({ label: t("正在读取", "Loading"), shape: "rows", rows: 3 })}</div>`;
  if (events instanceof Error) return `<div class="lg-body lg-empty"><p>${t("读取失败","Could not load events")}</p><p class="lg-soft" title="${escape(events.message)}">${escape(events.message.slice(0, 120))}</p></div>`;
  if (!events.length)
    return `<div class="lg-body lg-empty"><span class="lg-empty-marks">${glyph("pause", 34)}</span><p>${t("暂无暂停事件","No pauses recorded")}</p><p class="lg-soft">${login.autoOff ? t("风控自动暂停已关闭：触发 Claude 的安全分类器时，不暂停账号，不封存对话", "Automatic pause is off. A safety event will not pause access or seal a conversation.") : t("触发 Claude 的安全分类器后，该账号在此登录上的使用即被暂停，触发的对话封存留档", "A safety event pauses that account’s access and seals the affected conversation.")}</p></div>`;
  const id = escape(login.id);
  const rows = events
    .map((event, at) => {
      const key = keyOf(login, event);
      const stands = !event.let_go;
      if (!drawn.has(key)) {
        drawn.add(key);
        if (stands) opened.add(key);
      }
      // Each conversation sealed in it stands on the event's own columns:
      // its name under the account, when it was sealed under when the event
      // began, and the way to its archive under how the event stands.
      const sealed = event.sealed
        .map(
          (seal, index) => `<div class="lg-row lg-cols rk-seal${seal.archived ? "" : " lg-still"}"${seal.archived ? ` role="button" tabindex="0" data-act="risk-archive" data-id="${id}" data-event="${at}" data-seal="${index}"` : ""}>
            <span class="rk-name">${escape(seal.name ?? seal.resident)}${seal.gone ? `<small>${t("原对话已删除","Original deleted")}</small>` : ""}</span>
            <span class="rk-when">${moment(new Date(seal.at), NOW)}</span>
            <span></span>
            <span class="rk-see">${seal.archived ? t("查看留档", "View archive") : t("留档制作中", "Archiving")}</span>
            <span class="lg-mark-end">${seal.archived ? chevron() : ""}</span>
          </div>`,
        )
        .join("");
      const lifter = event.let_go?.by;
      const by = lifter ? (mine(login, { kind: "account", ...lifter }) ? t("我", "Me") : lifter.account) : "";
      const state = stands
        ? `<span class="rk-state">${pausedMark(t("暂停中", "Paused"))}<button type="button" class="lg-word" data-act="risk-let-go" data-id="${id}" data-event="${at}">${t("解除","Restore")}</button></span>`
        : `<span class="lg-soft rk-lifted"${by ? ` title="${t(`由 ${escape(by)} 解除`,`Restored by ${escape(by)}`)}"` : ""}><span>${moment(new Date(event.let_go!.at), NOW)} ${t("解除","Restored")}</span><span>${t("已解除","Restored")}</span></span>`;
      return `<div class="lg-item rk-event${opened.has(key) ? " open" : ""}">
        <div class="lg-row lg-cols" role="button" tabindex="0" data-act="risk-open" data-id="${id}" data-event="${at}">
          <span>${escape(whoSaid(login, event.subject))}</span>
          <span class="rk-when">${moment(new Date(event.at), NOW)}</span>
          <span class="lg-soft">${event.sealed.length} ${t("段对话",event.sealed.length === 1 ? "chat" : "chats")}</span>
          ${state}
          <span class="lg-mark-end">${chevron()}</span>
        </div>
        <div class="lg-fold"><div class="lg-fold-inner"><div class="rk-sealed">
          ${sealed || `<p class="rk-nothing">${t("未找到封存的对话","No sealed conversations found")}</p>`}
        </div></div></div>
      </div>`;
    })
    .join("");
  return `<div class="lg-body lg-sheet"><div class="lg-list rk-events">
    <div class="lg-heads lg-cols"><span>${t("账号","Account")}</span><span>${t("触发时间","Event time")}</span><span>${t("封存","Sealed")}</span><span>${t("状态","Status")}</span><span></span></div>${rule(1)}
    ${rows}
  </div></div>`;
}

const eventOf = (element: HTMLElement): { login: Login; event: PauseEvent } | undefined => {
  const login = byId.get(element.dataset.id!);
  const events = login ? eventsOf(login) : null;
  const event = Array.isArray(events) ? events[Number(element.dataset.event)] : undefined;
  return login && event ? { login, event } : undefined;
};

on("risk-open", (row) => {
  const found = eventOf(row);
  if (!found) return;
  const key = keyOf(found.login, found.event);
  const open = !opened.has(key);
  if (open) opened.add(key);
  else opened.delete(key);
  row.closest(".lg-item")?.classList.toggle("open", open);
});

on("risk-archive", (row) => {
  const found = eventOf(row);
  const seal = found?.event.sealed[Number(row.dataset.seal)];
  if (!found || !seal) return;
  if (!seal.archived) return say(t("留档制作中，完成后可查看", "Preparing the archive"));
  if (deeds?.openArchive) deeds.openArchive(found.login, seal);
  else say(t("查看留档（样品未接入）", "Archives are unavailable in the preview"));
});

on("risk-let-go", (button) => {
  const found = eventOf(button);
  if (!found) return;
  const pause = standing(found.login).find((one) => same(one.subject, found.event.subject));
  if (!pause) return say(t("该暂停已解除", "Access has already been restored"));
  letGo(found.login, pause, whoSaid(found.login, pause.subject));
});

// ---- Pausing and letting go

/** Asks once in a sheet of its own, says what went wrong where it was not
 *  done, and closes once it was. */
function ask(title: string, what: string, go: string, danger: boolean, act: () => Promise<void>): void {
  const sheet = new Sheet("device-sheet confirm-sheet");
  sheet.body.innerHTML = `${sheet.head(title, t("取消", "Cancel"))}
    <p class="confirm-what">${escape(what)}</p>
    <p class="sheet-note" role="alert" hidden></p>
    <footer class="sheet-foot"><span></span><button class="sheet-go${danger ? " danger" : ""}" type="submit">${escape(go)}</button></footer>`;
  sheet.body.onsubmit = (event) => {
    event.preventDefault();
    if (sheet.busy) return;
    const button = sheet.body.querySelector<HTMLButtonElement>(".sheet-go")!;
    const note = sheet.body.querySelector<HTMLElement>(".sheet-note")!;
    sheet.busy = true;
    button.disabled = true;
    button.textContent = t("正在处理", "Working…");
    act().then(
      () => {
        sheet.busy = false;
        sheet.close();
      },
      (error: unknown) => {
        sheet.busy = false;
        button.disabled = false;
        button.textContent = go;
        note.hidden = false;
        note.textContent = `${t("操作失败。","Operation failed. ")}${detailOf(error)}`;
      },
    );
  };
  sheet.show();
}

/** Lets `pause` go once the holder says so. A specimen keeps its own pauses,
 *  and lets one go as the World would. */
function letGo(login: Login, pause: PauseState, whose: string): void {
  const act = deeds?.letGo
    ? async () => {
        await deeds!.letGo!(login, pause);
        forgetEvents(login);
      }
    : async () => {
        pause.paused = false;
        pause.since = NOW.toISOString();
        draw();
      };
  const name = whose === t("我","Me") ? t("你", "you") : whose;
  ask(t("解除暂停","Restore access"),t(`${name}将恢复使用此登录，随后发送保留的消息。封存的对话保持封存。`,`Restore access for ${name} and deliver the waiting messages. Sealed conversations stay sealed.`),t("解除","Restore"),false,act);
}

on("risk-auto", (button) => {
  const login = byId.get(button.dataset.id!);
  if (!login) return;
  const off = !login.autoOff;
  // A specimen keeps the switch itself.
  const act = deeds?.riskAuto
    ? deeds.riskAuto.bind(deeds, login, off)
    : async () => {
        login.autoOff = off;
        draw();
      };
  if (!off) return void act().catch((error: unknown) => say(`${t("操作失败。","Operation failed. ")}${detailOf(error)}`));
  ask(t("关闭风控自动暂停", "Turn off automatic pause"), t("关闭后，此登录上触发 Claude 的安全分类器时，不再自动暂停账号，也不封存对话；已有的暂停与封存不受影响，仍可在协助页手动暂停。", "New safety events will no longer pause access or seal conversations automatically. Existing pauses and archives stay in place. You can still pause access manually in Assistance."), t("关闭", "Turn off"), true, act);
});

on("use-set", (button) => {
  const login = byId.get(button.dataset.id!);
  if (!login) return;
  const person = button.dataset.person === "" ? null : button.dataset.person!;
  const pause = pauseOn(login, person);
  const whose = person === null ? t("本机直接使用", "Local use") : person === ME ? t("我", "Me") : person;
  if (button.dataset.value === "on") {
    if (pause) letGo(login, pause, whose);
    return;
  }
  if (pause) return;
  const act = deeds?.pauseSubject
    ? deeds.pauseSubject.bind(deeds, login, person)
    : async () => {
        const own = login.me?.[0] ?? { hub: "", account: "" };
        const subject: Subject = person === null ? { kind: "here" } : { kind: "account", hub: own.hub, account: person === ME ? own.account : person };
        (login.pauses ??= []).push({ subject, version: 1, paused: true, since: NOW.toISOString(), cause: { kind: "holder", ...own, op: "specimen" } });
        draw();
      };
  const name = whose === t("我","Me") ? t("你", "you") : whose;
  ask(t("暂停使用","Pause access"),t(`${name}在此登录上的对话将暂停。正在进行的轮次会停止，消息保留至解除暂停。`,`Stop active turns for ${name} on this login. Messages wait until you restore access.`), t("暂停","Pause"), true, act);
});
