import { link } from "../app/places";
import { ChoiceField, choiceField } from "../app/choice-field";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Choice, Runner } from "../world/memories";
import type { Sheet } from "../app/confirm";
import { type Account, type Words, reason } from "./shared";

export function runnerFields(t: Words): string {
  return `<div class="mem-fields">
      ${field("machine", t("运行电脑", "Computer"))}
      ${field("login", t("Codex 登录", "Codex login"))}
      <div class="mem-login-info" role="status"></div>
      ${field("model", t("GPT 型号", "GPT model"))}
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
    case "xhigh":
      return t("极高", "Extra high");
    default:
      return value || t("自动", "Auto");
  }
}

/** Identify a login without filling the selector with identical path prefixes. */
function loginLabel(choice: Choice, all: Choice[]): string {
  const parts = (item: Choice) => item.runner.dir.split(/[\\/]/).filter(Boolean);
  const others = all.filter((c) => c !== choice && c.name === choice.name);
  if (choice.name && !others.length) return choice.name;
  const path = parts(choice);
  for (let length = 1; length <= path.length; ++length) {
    const suffix = path.slice(-length).join("/");
    if (!others.some((c) => parts(c).slice(-length).join("/") === suffix)) return choice.name ? `${choice.name} (${suffix})` : suffix;
  }
  return choice.runner.dir;
}

function field(name: string, label: string): string {
  return `<label>${label}${choiceField(name, label)}</label>`;
}

/** Each feature owns its choice. Lookup is shared, never the last selection. */
export function selectRunner(ctx: Pick<Account, "t" | "logins" | "current">, sheet: Sheet, chosen?: Runner) {
  const { t } = ctx;
  let choices: Choice[] = [];
  const submit = sheet.body.querySelector<HTMLButtonElement>("[type=submit]")!;
  const computer: ChoiceField = new ChoiceField(sheet.body, "machine", () => machine());
  const login: ChoiceField = new ChoiceField(sheet.body, "login", () => pick());
  const model: ChoiceField = new ChoiceField(sheet.body, "model", () => {
    submit.disabled = !selected();
    strength();
  });
  const effort = new ChoiceField(sheet.body, "effort", () => { submit.disabled = !selected(); });
  const info = sheet.body.querySelector<HTMLElement>(".mem-login-info")!;
  const selected = () => choices.find((c) => c.runner.device === computer.value && c.runner.dir === login.value);
  const automatic = { label: t("自动选择", "Automatic"), value: "" };
  const chooseLogin = { label: t("选择登录", "Choose a login"), value: "" };
  const chooseComputer = { label: t("选择电脑", "Choose computer"), value: "" };
  const strength = (keep = false) => {
    const levels = selected()?.efforts?.[model.value] ?? [];
    const previous = keep ? chosen?.effort : null;
    const missing = previous && !levels.includes(previous);
    if (missing) submit.disabled = true;
    const stale = missing ? [{
      label: t(`${previous}（不可用）`, `${previous} (unavailable)`), value: previous, disabled: true,
    }] : [];
    effort.set([automatic, ...levels.map((value) => ({ label: effortName(value, t), value })), ...stale],
      previous ?? "", !!model.value && (!!levels.length || !!missing));
  };
  const pick = () => {
    const option = selected();
    const same = !!option && option.runner.device === chosen?.device && option.runner.dir === chosen?.dir;
    const missing = same && !!chosen?.model && !option.models.includes(chosen.model);
    const models = (option?.models ?? []).map((value) => ({ label: value, value }));
    // A stale catalog must not turn an explicit model into an automatic assignment.
    const stale = missing ? [{
      label: t(`${chosen.model}（不可用）`, `${chosen.model} (unavailable)`), value: chosen.model!, disabled: true,
    }] : [];
    submit.disabled = !option || missing;
    model.set([automatic, ...models, ...stale], same ? chosen.model ?? "" : "", !!option);
    const path = option?.runner.dir;
    info.innerHTML = path
      ? `<details class="mem-path"><summary>${glyph("chevron", 13)}${t("查看登录目录", "Show login folder")}</summary><code>${escape(path)}</code></details>`
      : "";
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
  const machine = (keepLogin?: string) => {
    const offered = choices.filter((c) => c.runner.device === computer.value);
    const options = offered.map((choice) => ({ label: loginLabel(choice, offered), value: choice.runner.dir }));
    const prior = offered.find((c) => c.runner.dir === keepLogin)
      ?? offered.find((c) => c.runner.device === chosen?.device && c.runner.dir === chosen?.dir);
    if (!prior && (offered.length !== 1 || chosen)) options.unshift(chooseLogin);
    login.set(options, prior?.runner.dir, !!offered.length);
    pick();
  };
  const find = async () => {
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
      choices = await ctx.logins();
    } catch (e) {
      problem = reason(e, t);
    }
    if (!ctx.current() || !sheet.dialog.open) return;
    if (!choices.length) {
      computer.set([{ label: t("暂无可用电脑", "None available"), value: "" }], "", false);
      info.innerHTML = `<p>${escape(
        problem ||
          t(
            "请在未整机共享的自有电脑上更新 Fastctx，为 Codex 登录开启工作台。",
            "Update Fastctx and open the workbench for a Codex login on a private computer you own.",
          ),
      )}</p>
        <a href="${link({ kind: "agents", machine: null })}">${t("管理智能体", "Manage agents")}</a>
        <button type="button" class="text-button" data-find>${t("重新查找", "Try again")}</button>`;
      info.querySelector("[data-find]")!.addEventListener("click", () => void find());
      info.querySelector("a")!.addEventListener("click", () => sheet.close());
      return;
    }
    const computers = new Map(choices.map(({ runner }) => [runner.device, runner.machine]));
    const options = Array.from(computers, ([value, label]) => ({ value, label }));
    const prior = keep && computers.has(keep.runner.device) ? keep.runner : chosen;
    if (prior ? !computers.has(prior.device) : computers.size > 1) options.unshift(chooseComputer);
    computer.set(options, prior?.device);
    machine(keep?.runner.device === computer.value ? keep.runner.dir : undefined);
  };
  void find();
  return () => {
    const choice = selected();
    if (!choice || submit.disabled) throw new Error(t("请选择可用的登录。", "Select an available login."));
    return { ...choice.runner, model: model.value || null, effort: effort.value || null };
  };
}
