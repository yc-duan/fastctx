import { link } from "../app/places";
import { ChoiceField, choiceField } from "../app/choice-field";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Choice, Runner } from "../world/memories";
import type { Sheet } from "../app/confirm";
import { handoff, loginLabel, sameLogin, sourceKey, sourceName } from "./runner-place";
import { type Account, type Words, reason } from "./shared";

export function runnerFields(t: Words): string {
  return `<div class="mem-fields">
      ${field("machine", t("登录来源", "Login source"))}
      ${field("login", t("工作台登录", "Workbench login"))}
      <div class="mem-login-info" role="status"></div>
      ${field("model", t("模型", "Model"))}
      ${field("effort", t("推理强度", "Reasoning effort"))}
    </div>`;
}

export function effortName(value: string | null | undefined, t: Words): string {
  switch (value) {
    case "minimal":
      return t("最低", "Minimal");
    case "low":
      return t("低", "Low");
    case "medium":
      return t("中", "Medium");
    case "high":
      return t("高", "High");
    case "max":
      return t("最高", "Maximum");
    case "xhigh":
      return t("极高", "Extra high");
    default:
      return value || t("自动", "Auto");
  }
}

/** Identify a login without filling the selector with identical path prefixes. */
export function hostName(runner?: Runner): string {
  return runner?.host === "antigravity" ? "Antigravity" : "Codex";
}

export function route(view: import("../world/memories").Overview, key: string): Runner | undefined {
  return view.settings?.by_project?.[key] ?? view.settings?.runner;
}

function field(name: string, label: string): string {
  return `<label>${label}${choiceField(name, label)}</label>`;
}

/** Each feature owns its choice. Lookup is shared, never the last selection. */
export function selectRunner(ctx: Pick<Account, "t" | "logins" | "current">, sheet: Sheet, chosen?: Runner) {
  const { t } = ctx;
  let choices: Choice[] = [];
  const submit = sheet.body.querySelector<HTMLButtonElement>("[type=submit]")!;
  let lookup = 0;
  const computer = new ChoiceField(sheet.body, "machine", () => machine());
  const login = new ChoiceField(sheet.body, "login", () => pick());
  const model = new ChoiceField(sheet.body, "model", () => strength());
  const effort = new ChoiceField(sheet.body, "effort", () => validity());
  const info = sheet.body.querySelector<HTMLElement>(".mem-login-info")!;
  const selected = () => login.value ? choices[Number(login.value)] : undefined;
  const validity = () => {
    const option = selected();
    submit.disabled = !option || sourceKey(option.runner) !== computer.value
      || !!model.value && !option.models.includes(model.value)
      || !!effort.value && !option.efforts?.[model.value]?.includes(effort.value);
  };
  const automatic = { label: t("自动选择", "Automatic"), value: "" };
  const chooseLogin = { label: t("选择登录", "Choose"), value: "" };
  const chooseComputer = { label: t("选择来源", "Choose"), value: "" };
  const strength = (keep = false) => {
    const offered = selected()?.efforts?.[model.value];
    const levels = Array.isArray(offered) ? offered : [];
    const previous = keep ? chosen?.effort : null;
    const missing = previous && !levels.includes(previous);
    const stale = missing ? [{
      label: t(`${previous}（不可用）`, `${previous} (unavailable)`), value: previous, disabled: true,
    }] : [];
    effort.set([automatic, ...levels.map((value) => ({ label: effortName(value, t), value })), ...stale],
      previous ?? "", !!model.value && (!!levels.length || !!missing));
    validity();
  };
  const pick = () => {
    const option = selected();
    const same = !!option && !!chosen && sameLogin(option.runner, chosen);
    const missing = same && !!chosen?.model && !option.models.includes(chosen.model);
    const models = (option?.models ?? []).map((value) => ({ label: value, value }));
    // A stale catalog must not turn an explicit model into an automatic assignment.
    const stale = missing ? [{
      label: t(`${chosen.model}（不可用）`, `${chosen.model} (unavailable)`), value: chosen.model!, disabled: true,
    }] : [];
    model.set([automatic, ...models, ...stale], same ? chosen.model ?? "" : "", !!option);
    const path = option && !option.runner.via?.grant ? option.runner.dir : "";
    info.innerHTML = path
      ? `<details class="mem-path"><summary>${glyph("chevron", 13)}${t("查看登录目录", "Show login folder")}</summary><code>${escape(path)}</code></details>`
      : "";
    if (option?.runner.via) {
      const note = document.createElement("p");
      note.className = "mem-handoff";
      note.textContent = handoff(option.runner, t);
      info.append(note);
    }
    strength(same && !missing);
    if (option && !option.models.length) {
      const message = document.createElement("p");
      message.textContent = t(
        "暂未收到型号清单。可以先用自动选择，或重新读取。",
        "The model list hasn’t arrived. Use Automatic or refresh the list.",
      );
      const retry = document.createElement("button");
      retry.type = "button";
      retry.className = "text-button";
      retry.textContent = t("重新读取", "Refresh models");
      retry.onclick = () => {
        void find();
      };
      info.append(message, retry);
    }
  };
  const machine = (keep?: Runner) => {
    const offered = choices.filter(c => sourceKey(c.runner) === computer.value);
    const options = offered.map(c => ({
      label: `${hostName(c.runner)}　${loginLabel(c, offered, t)}`, value: String(choices.indexOf(c)),
    }));
    const previous = keep ?? chosen;
    const prior = previous && offered.find(c => sameLogin(c.runner, previous));
    if (!prior && (offered.length !== 1 || previous && sourceKey(previous) === computer.value)) options.unshift(chooseLogin);
    login.set(options, prior ? String(choices.indexOf(prior)) : undefined, !!offered.length);
    pick();
  };
  const find = async () => {
    const ticket = ++lookup;
    const keep = selected();
    choices = [];
    submit.disabled = true;
    computer.set([{ label: t("查找中…", "Finding…"), value: "" }], "", false);
    login.set([chooseLogin], "", false);
    model.set([automatic], "", false);
    effort.set([automatic], "", false);
    info.textContent = "";
    let problem = "";
    try {
      const found = await ctx.logins();
      if (ticket !== lookup) return;
      choices = found.filter(c => c.runner.host === undefined || c.runner.host === "codex" || c.runner.host === "antigravity");
    } catch (e) {
      problem = reason(e, t);
    }
    if (ticket !== lookup || !ctx.current() || !sheet.dialog.open) return;
    if (!choices.length) {
      computer.set([{ label: t("暂无可用登录", "No logins available"), value: "" }], "", false);
      info.innerHTML = `<p>${escape(
        problem ||
          t(
            "请选择能开启新对话的 Codex 或 Antigravity 登录，包括别人提供的协助。",
            "Use a Codex or Antigravity login that can start a chat, including logins offered to you.",
          ),
      )}</p>
        <a href="${link({ kind: "agents", machine: null })}">${t("管理智能体", "Manage agents")}</a>
        <button type="button" class="text-button" data-find>${t("重新查找", "Try again")}</button>`;
      info.querySelector("[data-find]")!.addEventListener("click", () => void find());
      info.querySelector("a")!.addEventListener("click", () => sheet.close());
      return;
    }
    const computers = new Map(choices.map(({ runner }) => [sourceKey(runner), sourceName(runner, t)]));
    const options = Array.from(computers, ([value, label]) => ({ value, label }));
    const prior = keep?.runner ?? chosen;
    if (prior ? !computers.has(sourceKey(prior)) : computers.size > 1 || choices.some(c => c.runner.via)) {
      options.unshift(chooseComputer);
    }
    computer.set(options, prior && sourceKey(prior));
    machine(prior);
  };
  void find();
  return () => {
    const choice = selected();
    if (!choice || submit.disabled) throw new Error(t("请选择可用的登录。", "Select an available login."));
    return { ...choice.runner, model: model.value || null, effort: effort.value || null };
  };
}
