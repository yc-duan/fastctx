import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { goal } from "../film/attention";
import { privateDevice } from "../memories/access";
import { effortName } from "../memories/runner";
import { reason, type Words } from "../memories/shared";
import { checklist } from "../plan/brief/paper";
import { configureTask, taskLabel } from "../side/task-settings";
import { accountTasks, assignmentKey, type Assignment } from "../side/task-source";
import type { Role, View } from "../world/background";
import type { Reader } from "../world/memories";
import { AccountChoice } from "./profile-account";
import { enProfile, zhProfile } from "./profile-words";
import type { Sheet } from "./confirm";
import type { Page } from "./shell";
import { effect } from "./signals";
import type { Store } from "./store";
import type { TalkSettingsWords } from "./talk-settings-words";
import "./task-preferences.css";

interface Options {
  store: Store;
  words: TalkSettingsWords;
  head(title: string, actions?: string): string;
  english: boolean;
  sample?(reader: Reader): Assignment;
}

const roles = ["goal", "plan"] as const;

function feature(role: Role, t: Words): string {
  const plan = role === "plan";
  const text = plan
    ? t(
        "回到长对话时，看一张卡片就知道智能体在做什么、做到了哪一步、接下来要做什么。Codex 会把最新计划概括成最多五个步骤。可以只看文字，也可以让它配图。",
        "Catch up on a long conversation with one card. It shows the goal, what’s done and what’s next. Codex condenses the plan into up to five steps, with or without an illustration.",
      )
    : t(
        "目标模式让智能体持续工作，直到任务完成、遇到阻碍或目标暂停。你不用每轮都说「继续」。开启复核后，若智能体中途停下，另一个 Codex 会对照目标和工作记录，建议它下一步怎么做。",
        "With a goal, your agent keeps working until it finishes, gets stuck or the goal is paused. If it stops early, an optional Codex reviewer checks the work against your goal and suggests what the agent can still do.",
      );
  const where = plan
    ? t("保存新版计划后，卡片会在原位更新。完整计划在对话侧栏里。", "The card updates only when the plan changes. Open Plan in the side panel to read or edit it.")
    : t("点输入框旁的小旗或输入 /goal 即可设定目标，无需开启复核。", "Use the flag by the message box or type /goal to set a goal. Review is optional.");
  return `<section class="tp-feature" data-role="${role}">
    <figure aria-hidden="true">${plan ? checklist : goal}</figure>
    <header><h2>${taskLabel(role, t)}</h2><span role="status"></span></header>
    <p>${text}</p>
    <button type="button" class="tp-choose" disabled aria-haspopup="dialog"></button>
    <p class="tp-where">${where}</p>
  </section>`;
}

/** Display the same assignments as the side panel without opening a
 * conversation or subscribing to its plan. */
export class TaskPreferences implements Page {
  readonly element = document.createElement("div");
  readonly title: string;
  private readonly t: Words;
  private readonly choice: AccountChoice;
  private readonly stop: () => void;
  private release: (() => void) | null = null;
  private source: Assignment | null = null;
  private key = "";
  private sheet: Sheet | null = null;

  constructor(private readonly options: Options) {
    const { words, english, store } = options;
    const t = this.t = (zh: string, en: string) => english ? en : zh;
    this.title = words.tabs.tasks;
    this.choice = new AccountChoice(english ? enProfile : zhProfile, () => this.sync());
    this.element.className = "features-page tp-page";
    this.element.innerHTML = `${options.head('<span data-account-choice></span>')}
      <div class="tp-body scroller">
        <div class="tp-roles">${roles.map((role) => feature(role, t)).join("")}</div>
        <p class="tp-note"></p>
      </div>`;
    this.element.querySelector("[data-account-choice]")!.replaceWith(this.choice.element);
    this.stop = effect(() => {
      const world = store.world.get();
      if (world) this.choice.draw(world);
      this.sync();
    });
  }

  private detach(): void {
    this.source = null;
    this.sheet?.dismiss();
    this.sheet = null;
    this.release?.();
    this.release = null;
  }

  leave(): void {
    this.stop();
    this.detach();
    this.choice.leave();
  }

  private sync(): void {
    const { t, choice, options } = this;
    const world = options.store.world.peek();
    const login = choice.chosen();
    const hub = world?.accounts.hubs.find((h) => h.hub === login?.hub);
    const member = hub?.members.find((m) => m.name === (hub.me ?? world?.accounts.machine));
    const problem = !world || !login || !hub ? t("请先登录网络账号。", "Sign in to your network first.")
      : hub.link.kind !== "online" ? t("等待重新连接网络。", "Waiting for the network to reconnect.")
      : !hub.background_codex ? t("更新中枢后可配置这两项功能。", "Update the hub to configure these features.")
      : !privateDevice(world, hub, login.account) ? t("请在自己的未共享设备上配置。", "Use a private device you own to configure these features.") : "";
    const reader = login && { hub: login.hubName, account: login.account };
    const key = problem || !reader || !hub ? problem : assignmentKey(hub.hub, reader,
      hub.accounts.find((a) => a.name === reader.account)?.opened, member?.key);
    if (key === this.key) return;
    this.key = key;
    this.detach();
    const note = this.element.querySelector(".tp-note")!;
    note.textContent = problem;
    for (const role of roles) this.render(role, null, problem ? null : undefined);
    if (problem || !reader) return;
    note.textContent = t(`两项分别配置，适用于 ${reader.account}@${reader.hub} 的所有对话。后台请求使用所选 Codex 登录的额度。`,
      `Configured separately for all conversations of ${reader.account}@${reader.hub}. Requests use the selected Codex login’s allowance.`);
    const source = this.source = options.sample?.(reader) ?? accountTasks(reader, key);
    this.release = source.follow((role, view, issue) => {
      if (source !== this.source) return;
      if (issue && !view) {
        this.sheet?.dismiss();
        this.sheet = null;
      }
      this.render(role, view, issue);
    });
  }

  private render(role: Role, view: View | null, issue?: string | null): void {
    const { t, source } = this;
    const block = this.element.querySelector<HTMLElement>(`[data-role="${role}"]`)!;
    const button = block.querySelector<HTMLButtonElement>(".tp-choose")!;
    const status = block.querySelector<HTMLElement>("[role=status]")!;
    const on = !!view?.settings?.on;
    const runner = view?.settings?.runner;
    status.textContent = !view ? issue ? t("读取失败", "Unavailable") : "" : on ? t("已开启", "On") : t("未开启", "Off");
    status.classList.toggle("is-on", on);
    const name = taskLabel(role, t);
    const label = !view ? issue === null ? t("暂不可用", "Unavailable") : issue ? t("重试", "Retry") : t("读取中…", "Loading…")
      : runner ? runner.model || t("自动选择 GPT", "Automatic GPT")
        : role === "goal" ? t("设置目标复核", "Set up goal review") : t("设置计划概览", "Set up plan summaries");
    button.disabled = !view && !issue;
    button.title = issue ? reason(issue, t) : runner?.dir ?? "";
    button.setAttribute("aria-label", view && !runner ? label : t(`设置${name}，${label}`, `Configure ${name}, ${label}`));
    const details = runner ? [runner.machine, runner.dir.split(/[\\/]/).filter(Boolean).at(-1), effortName(runner.effort, t)] : [];
    if (role === "plan" && runner) details.push(view?.settings?.illustrate === false ? t("仅文字", "Text only") : t("图文", "Illustrated"));
    button.innerHTML = `<span>${escape(label)}${runner ? `<small>${escape(details.filter(Boolean).join("　"))}</small>` : ""}</span>
      ${glyph(issue ? "reread" : "back", 16)}`;
    button.onclick = () => {
      if (!source || source !== this.source) return;
      if (!view) return source.retry();
      this.sheet?.dismiss();
      this.sheet = configureTask(source, role, view, t, () => this.source === source);
    };
  }
}
