// A login's pauses (`agent-pause-risk-control`), on its 「设置」: whose use
// is paused and why, one line each; for a holder of its machine, the way to
// let each go and to pause an account or the machine's own use. One the
// login assists sees its own pause alone, with nothing to do about it.

import { Sheet } from "../app/confirm";
import { detailOf } from "../app/problem";
import type { PauseState, Subject } from "../world/risk";
import { byId, deeds, grantsOf, ME, type Login } from "./data";
import { on } from "./state";
import { escape } from "./ui";

/** Who a pause's subject is, as a row says it. */
const subjectSaid = (subject: Subject) => (subject.kind === "here" ? "本机直接使用" : subject.account);

/** Who set a pause. */
const causeSaid = (pause: PauseState) => (pause.cause.kind === "event" ? "安全分类器触发" : `由 ${pause.cause.account} 暂停`);

type Set = (name: string, said: string, control: string, more?: string) => string;

/** A login's pauses on its 「设置」, each row drawn by `set`. */
export function pauseRows(login: Login, set: Set): string {
  const pauses = login.pauses ?? [];
  if (!login.holds) return pauses.length ? set("暂停", "你在此登录上的使用已暂停，消息将保留至机器持有者解除暂停", "") : "";
  const id = escape(login.id);
  const lines = pauses
    .map(
      (pause, at) =>
        `<div class="login-pause"><span class="login-pause-who">${escape(subjectSaid(pause.subject))}</span><span class="login-pause-why">${escape(causeSaid(pause))}</span><button type="button" class="lg-word" data-act="let-go" data-id="${id}" data-pause="${at}">解除</button></div>`,
    )
    .join("");
  return set(
    "暂停",
    pauses.length ? `${pauses.length} 项暂停中` : "暂停某个账号在此登录上的使用，消息将保留至解除暂停",
    `<button type="button" class="lg-word" data-act="pause-subject" data-id="${id}">暂停…</button>`,
    lines ? `<div class="login-pauses">${lines}</div>` : "",
  );
}

/** Asks once in a sheet of its own, says what went wrong where it was not
 *  done, and closes once it was. */
function ask(title: string, what: string, go: string, fields: string, act: (body: HTMLElement) => Promise<void>): void {
  const sheet = new Sheet("device-sheet confirm-sheet");
  sheet.body.innerHTML = `${sheet.head(title, "取消")}
    <p class="confirm-what">${escape(what)}</p>
    ${fields}
    <p class="sheet-note" role="alert" hidden></p>
    <footer class="sheet-foot"><span></span><button class="sheet-go danger" type="submit">${escape(go)}</button></footer>`;
  sheet.body.onsubmit = (event) => {
    event.preventDefault();
    if (sheet.busy) return;
    const button = sheet.body.querySelector<HTMLButtonElement>(".sheet-go")!;
    const note = sheet.body.querySelector<HTMLElement>(".sheet-note")!;
    sheet.busy = true;
    button.disabled = true;
    button.textContent = "正在处理";
    act(sheet.body).then(
      () => {
        sheet.busy = false;
        sheet.close();
      },
      (error: unknown) => {
        sheet.busy = false;
        button.disabled = false;
        button.textContent = go;
        note.hidden = false;
        note.textContent = `操作失败：${detailOf(error)}`;
      },
    );
  };
  sheet.show();
}

on("let-go", (button) => {
  const login = byId.get(button.dataset.id!);
  const pause = login?.pauses?.[Number(button.dataset.pause)];
  if (!login || !pause || !deeds?.letGo) return;
  const letGo = deeds.letGo.bind(deeds);
  ask("解除暂停", `${subjectSaid(pause.subject)}在此登录上的使用将恢复，保留的消息随后发送；已封存的对话保持封存。`, "解除", "", () =>
    letGo(login, pause),
  );
});

on("pause-subject", (button) => {
  const login = byId.get(button.dataset.id!);
  if (!login || !deeds?.pauseSubject) return;
  const pauseSubject = deeds.pauseSubject.bind(deeds);
  // Whom it may pause: those the login assists, the holder, and the
  // machine's own use.
  const people: [string, string][] = [
    ...grantsOf(login).map((grant): [string, string] => [grant.person, grant.person]),
    [ME, "我"],
    ["", "本机直接使用"],
  ];
  const fields = `<div class="login-pauses" role="radiogroup">${people
    .map(
      ([value, said], at) =>
        `<label class="login-pause"><input type="radio" name="pause-who" value="${escape(value)}"${at === 0 ? " checked" : ""}><span class="login-pause-who">${escape(said)}</span></label>`,
    )
    .join("")}</div>`;
  ask("暂停使用", "暂停后，所选账号在此登录上的对话不再向模型发出请求，消息将保留至解除暂停。", "暂停", fields, (body) => {
    const chosen = body.querySelector<HTMLInputElement>("input[name=pause-who]:checked")?.value ?? "";
    return pauseSubject(login, chosen === "" ? null : chosen);
  });
});
