import { Sheet } from "../app/confirm";
import { assistantsOf } from "../app/reach";
import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import { scale } from "../film/scale";
import { deviceMark } from "./diagram";
import { loginKey } from "../app/profile-account";
import { RETENTION_DAYS, type RetentionAnswer, type RetentionAsk } from "../world/retention";
import type { Context } from "./context";
import { filterRows } from "./choices";
import { busy, sayError, searchBox, type Words } from "./shared";

interface Location {
  name: string;
  written: string;
  online: boolean;
}

function places(ctx: Context): Location[] {
  const result: Location[] = ctx.view.devices
    .filter((d) => d.computer)
    .map((d) => ({ name: d.name, written: `${d.name}.${ctx.login.hubName}`, online: d.online }));
  for (const assist of assistantsOf(ctx.options.store.world.peek())) {
    if (loginKey(assist.login) !== loginKey(ctx.login) || result.some((d) => d.name === assist.machine)) continue;
    result.push({ name: assist.machine, written: assist.written, online: assist.online !== false });
  }
  return result;
}

export const period = (n: number | undefined, t: Words) => (n ? t(`${n} 天`, `${n} days`) : t("不自动清理", "Never"));

function daysRow(t: Words, label: string, key: string, value?: number): string {
  return scale(
    key,
    t(`${label}的闲置天数`, `Days idle for ${label}`),
    [...RETENTION_DAYS.map((n): [string, string] => [String(n), String(n)]), ["0", t("关闭", "Off")]],
    String(value ?? 0)
  );
}

/** Idle expiration deletes conversations everywhere. It has a dedicated
 *  confirmation, apart from clearing the cache on a single device. */
export function retention(ctx: Context): Sheet {
  const { t, options, login } = ctx;
  const devices = places(ctx);
  const sheet = new Sheet("stg-sheet");
  const account = { hub: login.hub, account: login.account };
  const title = t("闲置对话自动删除", "Automatic conversation deletion");
  const header = sheet.head(title, t("关闭", "Close"));
  let serial = 0;
  const list = () => {
    serial++;
    sheet.body.onsubmit = (event) => event.preventDefault();
    sheet.body.innerHTML = `${header}<p class="stg-explain">${t("按对话运行的位置设置。到期后会从所有设备删除对话，默认关闭。", "Choose where conversations run. Expiration deletes them on every device. Off by default.")}</p>
    ${devices.length > 8 ? searchBox(t("查找电脑", "Find a computer"), "") : ""}
    <div class="stg-choose scroller">${devices.length ? devices.map((d, i) => `<button type="button" data-machine="${i}" ${d.online ? "" : "disabled"}>${deviceMark(ctx.view.devices.find((device) => device.name === d.name))}<span>${escape(d.name)}</span>${d.online ? glyph("chevron", 15) : t("离线", "Offline")}</button>`).join("") : t("没有可设置的电脑", "No computers available")}</div>`;
    filterRows(sheet.body, "[data-machine]", t);
  };
  sheet.body.onclick = async (event) => {
    const el = (event.target as Element).closest<HTMLElement>("[data-machine],[data-return]");
    if (!el || sheet.busy) return;
    if (el.hasAttribute("data-return")) return list();
    const device = devices[Number(el.dataset.machine)];
    if (!device) return;
    const current = ++serial;
    const back = `<button type="button" class="text-button" data-return>${glyph("back", 14)}${escape(device.name)}</button>`;
    sheet.body.innerHTML = `${header}${back}${busy(t)}`;
    try {
      const answer = await options.retention(device.written, { do: "read" }, account);
      if (!ctx.current() || serial !== current || !sheet.dialog.open) return;
      const { rule } = answer;
      const mine = rule.accounts?.find((a) => a.of.hub === account.hub && a.of.account === account.account);
      const grace = answer.owner ? rule.grace_until : mine?.grace_until;
      const due = grace && Date.parse(grace) > Date.now() ? new Date(grace).toLocaleDateString(t("zh-CN", "en-US")) : null;
      sheet.body.innerHTML = `${header}${back}
        <p class="stg-explain">${t("从最后一次活动开始计算。开启或缩短期限后有 7 天宽限期。", "Time runs from the last activity. Enabling or shortening a period grants seven days of grace.")}</p>
        ${
          answer.owner
            ? daysRow(t, t("本人的对话", "Your conversations"), "own", rule.own_days) +
              daysRow(t, t("协助他人的对话上限", "Limit for people you assist"), "assisted", rule.assisted_days)
            : daysRow(t, t("我的对话", "My conversations"), "mine", mine?.days) +
              (rule.assisted_days
                ? `<p class="stg-help">${t("持有者设置的上限", "Owner’s limit")} ${period(rule.assisted_days, t)}</p>`
                : "")
        }
        ${due ? `<p class="stg-help">${t(`宽限期至 ${due}`, `Grace period ends ${due}`)}</p>` : ""}
        <footer class="sheet-foot"><span></span><button type="submit" class="sheet-go">${t("保存", "Save")}</button></footer>`;
      sheet.body.onsubmit = (e) => {
        e.preventDefault();
        const fields = new FormData(sheet.body as HTMLFormElement);
        const read = (key: string) => Number(fields.get(key)) || null;
        const ask: RetentionAsk = answer.owner
          ? { do: "owner", own_days: read("own"), assisted_days: read("assisted") }
          : { do: "mine", days: read("mine") };
        const limits = answer.owner
          ? [
              [read("own"), rule.own_days],
              [read("assisted"), rule.assisted_days],
            ]
          : [[read("mine"), mine?.days]];
        const short = limits.flatMap(([next, was]) => (next && (!was || next < was) ? [next] : []));
        const apply = async () => {
          if (!ctx.current()) throw new Error("the account changed");
          const saved = await options.retention(device.written, ask, account);
          if (saved.owner !== answer.owner) throw new Error("machine ownership changed");
        };
        const done = () => {
          sheet.close();
          ctx.report(t("闲置期限已更新", "Expiration updated"));
        };
        if (!short.length) {
          sheet.busy = true;
          void apply().then(
            () => {
              sheet.busy = false;
              done();
            },
            (error) => {
              sheet.busy = false;
              ctx.error(error);
            }
          );
        } else {
          const n = dueCount(answer, Math.min(...short));
          options.confirm.ask({
            title,
            what: t(
              `${device.name} 上按这次缩短的期限计算，宽限期结束时最多有 ${n} 段对话到期。自动删除会移除所有设备上的副本，以及没有其他用途且未保留的文件。`,
              `Up to ${n} conversations on ${device.name} may expire after the grace period. Deletion removes all copies and any unused files you haven’t kept.`
            ),
            go: t("确认自动删除", "Confirm automatic deletion"),
            act: apply,
            done,
          });
        }
      };
    } catch (error) {
      if (current === serial)
        sheet.body.innerHTML = `${header}${back}<p class="sheet-note" role="alert" title="${escape(String(error))}">${escape(sayError(error, t))}</p>`;
    }
  };
  list();
  sheet.show();
  return sheet;
}

function dueCount(result: RetentionAnswer, days: number): number {
  const end = Date.now() + 7 * 86400000;
  return result.conversations.filter((c) => Date.parse(c.idle_since) + days * 86400000 <= end).length;
}
