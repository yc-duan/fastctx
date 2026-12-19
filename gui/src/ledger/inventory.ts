// Keep permission and availability separate. A refused request never
// inherits what a previous reader could see.
import { t } from "../labels";
import type { MachineLoginsHeard, WorldLogins } from "../world/logins";
import type { Login, Machine } from "./data";
import { escape } from "./ui";

export const addressOf = (answer: MachineLoginsHeard): string =>
  answer.observation?.source.written ?? (answer.kind === "answered" ? answer.logins.machine : answer.machine);

const received = new WeakMap<MachineLoginsHeard, string>();

export function receive(records: Map<string, MachineLoginsHeard>, world: WorldLogins, changed: Set<string>): void {
  const present = new Set(changed);
  for (const heard of world.machines) {
    const name = addressOf(heard);
    if (changed.has(name)) continue;
    present.add(name);
    const old = records.get(name);
    if (heard.kind === "answered") received.set(heard, new Date().toISOString());
    if ((heard.kind === "asking" || heard.kind === "offline") && old?.kind === "answered") {
      const from = old.observation?.source;
      const to = heard.observation?.source;
      const then = old.observation?.retained_at ?? received.get(old);
      if (then && from && to && from.key === to.key && from.hub === to.hub) {
        // Older nodes reported offline separately from the last answer.
        records.set(name, { ...old, observation: {
          ...heard.observation!, retained_at: then,
        } });
        continue;
      }
    }
    records.set(name, heard);
  }
  for (const name of records.keys()) if (!present.has(name)) records.delete(name);
}

export function status(device: Machine, login?: Login): string {
  const saved = device.retained;
  if (!device.online) return saved ? t(`离线，上次记录 ${saved}`, `Offline, last seen ${saved}`) : t("离线", "Offline");
  if (saved) return t(`上次记录 ${saved}`, `Last seen ${saved}`);
  if (device.silent) return t("未收到更新", "No update");
  if (device.partial) return t("部分账号未响应", "Partial response");
  if (login?.pending === "inventory") return t("登录信息待更新", "Login update pending");
  if (login?.pending === "usage") return t("额度待更新", "Limits pending");
  return "";
}

export const stale = (device: Machine, login?: Login): boolean =>
  !device.online || !!device.retained || !!device.silent || !!device.partial || login?.pending === "inventory";

export function retry(device: Machine): string {
  return `<button class="lg-word" type="button" data-act="retry-logins" data-machine="${escape(device.id)}"${device.refreshing ? " disabled" : ""}>${device.refreshing ? t("读取中…","Reading…") : t("重新读取","Retry")}</button>`;
}

export function inventoryNote(device: Machine, login?: Login): string {
  const info = status(device, login);
  if (!info) return "";
  return `<div class="lg-reminder" role="status"><span>${escape(info)}</span>${retry(device)}</div>`;
}
