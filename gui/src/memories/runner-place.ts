import type { Choice, Runner } from "../world/memories";
import type { Words } from "./shared";

/** Group assistance by the account offering it, just like a new chat. */
export function sourceKey(r: Runner): string {
  return r.via?.grant ? `from:${r.via.owner}` : `on:${r.device}`;
}

export function sourceName(r: Runner, t: Words): string {
  if (r.via?.grant) return t(`来自 ${r.via.owner} 的协助`, `Assisted by ${r.via.owner}`);
  return r.machine;
}

export function onLine(r: Runner, names: string[]): boolean {
  return names.includes(r.machine) && (!r.via || !!r.via.keeper && names.includes(r.via.keeper.machine));
}

export function loginHint(r: Runner, t: Words): string {
  if (r.via?.grant) return sourceName(r, t);
  return r.dir;
}

export function location(r: Runner, t: Words): string {
  const folder = r.via?.grant ? null : r.dir.split(/[\\/]/).filter(Boolean).at(-1);
  return [sourceName(r, t), folder].filter(Boolean).join("　");
}

export function handoff(r: Runner, t: Words): string {
  if (!r.via) return "";
  const by = r.via.grant
    ? t(`${r.via.owner} 的电脑会收到任务材料，使用该登录请求模型。`,
        `Task material goes to the computer provided by ${r.via.owner}, which runs the model request.`)
    : t("所选电脑会收到任务材料，并使用该登录调用模型。",
        "The selected computer receives task material and runs the model request.");
  const via = r.via.keeper
    ? t(`你的电脑 ${r.via.keeper.machine} 也需在线，负责收发任务。`,
        `Your computer ${r.via.keeper.machine} coordinates the task. Both must be online.`)
    : t("可先保存。添加一台自己登录且未整机共享的电脑后，才能自动收发任务。",
        "You can save now. Add a private computer signed in to your account to coordinate tasks.");
  return t(by + via, by + " " + via);
}

/** Compare the host and grant as well: the same path may now refer to
 * a different workbench or be covered by a different authorization. */
export function sameLogin(a: Runner, b: Runner): boolean {
  return a.device === b.device && (a.host ?? "codex") === (b.host ?? "codex")
    && a.dir === b.dir && a.via?.owner === b.via?.owner && a.via?.grant === b.via?.grant;
}

export function loginLabel(choice: Choice, all: Choice[], t: Words): string {
  const peers = all.filter(c => (c.runner.host ?? "codex") === (choice.runner.host ?? "codex"));
  if (choice.runner.via?.grant) {
    const label = (c: Choice) => c.name || (c.runner.via?.default_login ? t("默认登录", "Default login") : t("协助登录", "Assisted login"));
    const same = peers.filter(c => label(c) === label(choice));
    return same.length > 1 ? `#${same.indexOf(choice) + 1}  ${label(choice)}` : label(choice);
  }
  const parts = (item: Choice) => item.runner.dir.split(/[\\/]/).filter(Boolean);
  const others = peers.filter((c) => c !== choice && c.name === choice.name);
  if (choice.name && !others.length) return choice.name;
  const path = parts(choice);
  for (let length = 1; length <= path.length; ++length) {
    const suffix = path.slice(-length).join("/");
    if (!others.some((c) => parts(c).slice(-length).join("/") === suffix)) return choice.name ? `${choice.name} (${suffix})` : suffix;
  }
  return choice.runner.dir;
}
