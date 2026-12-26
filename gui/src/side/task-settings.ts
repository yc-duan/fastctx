import { sourceName } from "../memories/runner-place";
import type { Sheet } from "../app/confirm";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { form } from "../memories/editor";
import { goal as goalDrawing } from "../film/attention";
import { checklist } from "../plan/brief/paper";
import { runnerFields, selectRunner } from "../memories/runner";
import { reason, type Words } from "../memories/shared";
import type { Action, CardDelivery, Role, View } from "../world/background";
import type { Assignment, Source, SourceOf } from "./task-source";
import "./task-settings.css";

export function taskLabel(role: Role, t: Words): string {
  return role === "plan" ? t("计划概览", "Plan summary") : t("目标复核", "Goal review");
}

export function configureTask(source: Assignment, role: Role, view: View, t: Words, current: () => boolean): Sheet {
  const plan = role === "plan";
  const prior = view.settings;
  const on = prior?.on;
  let illustrate = prior?.illustrate ?? true;
  const { hub, account } = source.reader;
  const words = plan
    ? t(
        "每次保存新版计划，计划智能体都会把进度和待办写成概览，完成后插入对话。",
        "After a plan is saved, the agent adds the finished summary to the conversation. Earlier cards stay in place.",
      )
    : t(
        "主智能体停下时，复核智能体对照目标检查遗漏。它只提建议，不能判定完成或解除暂停。",
        "When your agent stops, the reviewer checks for unfinished work. It can offer advice but cannot complete or resume a goal.",
      );
  const ctx = {
    t,
    current,
    logins: async () => {
      const reply = await source.ask({ action: "logins" });
      if (reply.kind !== "logins") throw new Error(t("未能读取登录。", "Could not read logins."));
      return reply.choices;
    },
  };
  const send = async (action: Action) => {
    const reply = await source.ask(action);
    if (reply.kind !== "saved") throw new Error(t("尚未确认保存结果。", "Save not confirmed yet."));
  };
  const name = taskLabel(role, t);
  const drawing = plan ? `<button type="button" role="switch" name="illustrate" class="task-illustration"
        aria-checked="${illustrate}" aria-label="${t("绘制插图", "Draw illustrations")}">
      <span>${t("绘制插图", "Draw illustrations")}<small></small></span>
      <span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span>
    </button>` : "";
  const materials = plan
    ? t("计划内容", "the plan")
    : t("目标、计划和近期工作记录", "the goal, plan and recent work");
  const sheet = form(
    ctx,
    name,
    `<div class="task-intro"><figure aria-hidden="true">${plan ? checklist : goalDrawing}</figure><p>${words}</p></div>
     <p class="mem-muted">${t(`适用于 ${escape(account)}@${escape(hub)} 的所有对话。所选电脑将${materials}发给模型服务商，使用该登录的额度。`, `Applies to all conversations for ${escape(account)}@${escape(hub)}. The chosen computer sends ${materials} to the model provider using this login’s allowance.`)}</p>
     ${drawing}${runnerFields(t)}`,
    on ? t("保存", "Save") : t("开启", "Enable"),
    async () => {
      await send({ action: "configure", role, expected: view.version, runner: chosen(), ...(plan ? { illustrate } : {}) });
    },
  );
  const switcher = sheet.body.querySelector<HTMLButtonElement>(".task-illustration");
  if (switcher) {
    const show = () => {
      switcher.setAttribute("aria-checked", String(illustrate));
      switcher.querySelector("small")!.textContent = illustrate
        ? t("先显示文字，绘制新图会额外消耗额度。", "Steps appear first. New illustrations use extra model calls.")
        : t("仅显示文字，不请求绘图。", "Text only. No drawing requests.");
    };
    switcher.onclick = () => { illustrate = !illustrate; show(); };
    show();
  }
  const chosen = selectRunner(ctx, sheet, prior?.runner);
  if (on && view.version !== null) {
    const expected = view.version;
    const stop = document.createElement("button");
    stop.className = "text-button task-off";
    stop.type = "button";
    stop.textContent = t("停用", "Turn off");
    stop.setAttribute("aria-label", t(`停用${name}`, `Turn off ${name.toLowerCase()}`));
    sheet.body.querySelector(".sheet-foot")!.prepend(stop);
    stop.onclick = async () => {
      if (!current() || sheet.busy) return;
      sheet.busy = true;
      sheet.body.inert = true;
      const alert = sheet.body.querySelector<HTMLElement>("[role=alert]")!;
      alert.hidden = true;
      try {
        await send({ action: "enable", role, expected, on: false });
        sheet.busy = false;
        sheet.close();
      } catch (e) {
        alert.textContent = reason(e, t);
        alert.hidden = false;
        alert.scrollIntoView({ block: "nearest" });
      } finally {
        sheet.body.inert = false;
        sheet.busy = false;
      }
    };
  }
  return sheet;
}

/** One control in each feature. The conversation never borrows the
 * assignment of another view, login or background task. */
export function taskSettings(
  sourceOf: SourceOf,
  english: boolean,
  plan: HTMLElement,
  goal: HTMLElement | null,
  present: (item: CardDelivery | null) => void,
): () => void {
  const t: Words = (zh, en) => (english ? en : zh);
  const button = (role: Role) => {
    const control = document.createElement("button");
    control.type = "button";
    control.className = `task-choice task-${role}`;
    control.hidden = true;
    control.setAttribute("aria-haspopup", "dialog");
    control.innerHTML = `${glyph(role === "plan" ? "steps" : "goal", 17)}<span class="task-name">${taskLabel(role, t)}</span>${role === "plan" ? `<span class="task-short">${t("概览", "Summary")}</span>` : ""}<small></small>`;
    return control;
  };
  const controls = { plan: button("plan"), goal: button("goal") };
  plan.querySelector(".pb-acts")!.before(controls.plan);
  goal?.querySelector(".gp-details")!.before(controls.goal);
  let active: Source | null = null;
  let sheet: Sheet | null = null;
  let release: (() => void) | undefined;
  let unwatch: (() => void) | undefined;
  const leave = () => {
    active = null;
    sheet?.dismiss();
    sheet = null;
    release?.();
    release = undefined;
    unwatch?.();
    unwatch = undefined;
    present(null);
    for (const control of Object.values(controls)) {
      control.hidden = true;
      control.onclick = null;
    }
  };
  const stop = sourceOf((source) => {
    leave();
    if (!source) return;
    active = source;
    release = source.follow((role, view, issue) => {
      if (active !== source) return;
      const control = controls[role];
      if (issue && !view) {
        sheet?.dismiss();
        sheet = null;
      }
      const on = !!view?.settings?.on;
      if (role === "plan") {
        if (!on) {
          unwatch?.();
          unwatch = undefined;
          present(null);
        } else {
          unwatch ??= source.brief((item) => {
            if (active === source) present(item);
          });
        }
      }
      control.hidden = false;
      control.disabled = !view && !issue;
      control.classList.toggle("task-on", on);
      control.querySelector("small")!.textContent = !view
        ? issue
          ? t("重试", "Retry")
          : "…"
        : on
          ? role === "plan" && view.settings?.illustrate === false ? t("仅文字", "Text only") : t("已开启", "On")
          : t("未开启", "Off");
      control.setAttribute("aria-label", `${taskLabel(role, t)}${t("，", ", ")}${control.querySelector("small")!.textContent}`);
      control.title = issue ? reason(issue, t) : view?.settings?.on ? sourceName(view.settings.runner, t) : taskLabel(role, t);
      control.onclick = () => {
        if (active !== source) return;
        if (!view) {
          source.retry();
          return;
        }
        sheet?.dismiss();
        sheet = configureTask(source, role, view, t, () => active === source);
      };
    });
  });
  return () => {
    stop();
    leave();
  };
}
