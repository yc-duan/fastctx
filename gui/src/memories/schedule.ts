import { location, loginHint, onLine } from "./runner-place";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { picture } from "../film/picture";
import type { Overview, Runner, Schedule } from "../world/memories";
import { form } from "./editor";
import { hostName, runnerFields, selectRunner } from "./runner";
import { date, nameOf, toggle, type Account, type Words } from "./shared";
import "./schedule.css";

function clock(minute: number) {
  const pad = (v: number) => String(v).padStart(2, "0");
  return `${pad(Math.floor(minute / 60))}:${pad(minute % 60)}`;
}

/** The clock on the archive shows its next local appointment. */
function evening(minute: number) {
  return picture("mem-evening", 184, 128, r => {
    const moon: [number, number][] = [];
    for (let i = 0; i <= 26; i++) {
      const a = -1.47 - i * 4.44 / 26;
      moon.push([57 + 27 * Math.cos(a), 42 + 27 * Math.sin(a)]);
    }
    for (let i = 0; i <= 19; i++) {
      const a = 1.22 + i * 2.82 / 19;
      moon.push([71 + 23 * Math.cos(a), 32 + 23 * Math.sin(a)]);
    }
    r.surface(moon, "clay");
    r.layer("mem-pulse", () => {
      for (const [x, y, d] of [[86,24,6],[20,61,4],[117,39,4],[157,21,5],[70,46,3]] as const) {
        r.line([x-d,y],[x+d,y],2,"graphite");
        r.line([x,y-d-1],[x,y+d+1],2,"graphite");
      }
    });
    for (const [x, y, w, tone] of [[19,96,111,"clay"],[29,79,107,"panel"],[20,63,104,"raised"]] as const) {
      r.block(x, y, w, 18, tone, 6);
      r.block(x+10, y+4, w-9, 10, "page", 3);
      r.scribble([x+14,y+9],w-20,"graphite",undefined,undefined,1.6);
    }
    r.block(103, 50, 66, 66, "raised", 33);
    r.ring([136,83],31,2.5,"ink");
    for (let i = 0; i < 12; i++) {
      const a = Math.PI * i / 6;
      r.blot([136 + Math.cos(a)*25,83 + Math.sin(a)*25],i%3 ? 1.1 : 1.8,"graphite");
    }
    for (const [a,d] of [[minute * Math.PI / 360,15],[minute * Math.PI / 30,21]] as const)
      r.line([136,83],[136 + Math.sin(a)*d,83 - Math.cos(a)*d],3.1,"ink");
    r.blot([136,83],3,"clay");
  });
}

function identity(r: Runner, t: Words): string {
  return `<span class="mem-engine"><span>${escape(r.model || t("自动选择", "Automatic"))}</span>
    <small title="${escape(loginHint(r, t))}">${escape([hostName(r), location(r, t)].filter(Boolean).join("　"))}</small></span>`;
}

function zoneLabel(s: Schedule): string {
  const zone = s.calendar.zone;
  try {
    return new Intl.DateTimeFormat("en-GB", {timeZone:zone,timeZoneName:"shortOffset"})
      .formatToParts(new Date(s.next)).find(p => p.type === "timeZoneName")?.value ?? zone;
  } catch { return zone; }
}

function result(s: Schedule, t: Words) {
  const last = s.last;
  if (!last) return "";
  const ended = {
    completed: t("已完成","Completed"), interrupted: t("已中断","Interrupted"),
    cancelled: t("已取消","Cancelled"), failed: t("未完成，请检查所选登录","Failed. Check the selected login."),
  };
  const count = last.revised || last.removed
    ? t(`修订 ${last.revised} 篇，移除 ${last.removed} 篇`, `${last.revised} revised, ${last.removed} removed`)
    : last.end === "completed" ? t("无需改动", "No changes needed") : "";
  return `<div class="md-result"><span>${date(last.at, t)}</span><span>${ended[last.end]}</span>
    ${count ? `<span>${count}</span>` : ""}</div>`;
}

export function dreamPanel(view: Overview, t: Words, online: string[], saving: boolean): string {
  if (!view.dream) return `<p class="mem-muted">${t("更新中枢后即可设置 Dream。","Update the hub to set up Dream.")}</p>`;
  const s = view.dream.schedule;
  const active = !!s?.active && s.on && view.settings?.on && Date.parse(s.active.until) > Date.now();
  const waiting = s?.on && (!!s.requested || Date.parse(s.next) <= Date.now());
  const off = !view.settings?.on;
  const state = off ? t("记忆已关闭", "Memory is off") : !s?.on ? t("未开启", "Off")
    : !onLine(s.runner, online) ? t("等待电脑上线", "Waiting for computer")
    : active ? s.active?.accepted ? t("正在整理","Organizing") : t("正在启动","Starting")
    : waiting ? t("等待记忆智能体空闲","Waiting for idle agents") : t("已开启","On");
  const n = s?.calendar.every_days ?? 7;
  const time = s?.calendar.minute ?? 180;
  const rhythm = n === 1 ? t("每天","Daily") : t(`每 ${n} 天`,`Every ${n} days`);
  const edit = t("设置 Dream", "Set up Dream");
  const button = !s ? edit : active ? t("停止这次整理","Stop this run")
    : waiting ? t("取消等待","Cancel request") : t("立即整理","Run now");
  return `<div class="md-content${active ? " mem-running" : ""}">
    <div class="mem-head"><h2>Dream</h2><small class="mem-status" role="status">${state}</small>
      ${s ? toggle("dream-auto", "Dream", s.on, saving || off && !s.on) : ""}</div>
    <div class="md-intro">
      <div aria-hidden="true">${evening(time)}</div>
      <div><p>${t("在记忆智能体空闲时整理个人和所有项目的档案，合并相近的文章，删减重复或过时的内容。","Review personal and project archives when memory agents are idle. Merge related articles and trim outdated or repeated material.")}</p>
        <p class="mem-muted">${t("只整理已有内容。期间的新消息会在结束后交给记忆智能体。","Only existing articles are used. New messages wait until Dream finishes.")}</p></div>
    </div>
    ${s ? `<button type="button" class="md-schedule" data-mem="dream-setup" aria-label="${edit}" ${saving || active || off ? "disabled" : ""}>
      <span><span>${rhythm}　${clock(time)}</span><small>${escape(zoneLabel(s))}</small></span>
      ${identity(s.runner,t)}${glyph("chevron",15)}</button>` : ""}
    <div class="mem-last"><small>${s?.on && !off ? t("下次 ", "Next ") + date(s.next,t) : ""}</small>
      <button type="button" class="${s ? "text-button" : "sheet-go"}" data-mem="${!s ? "dream-setup" : active || waiting ? "dream-cancel" : "dream-run"}"
        ${saving || off || s && !s.on ? "disabled" : ""}>${button}</button></div>
    ${s ? result(s,t) : ""}
  </div>`;
}

export function configureDream(ctx: Account, dream: NonNullable<Overview["dream"]>) {
  const { t } = ctx;
  const old = dream.schedule;
  const zone = old?.calendar.zone ?? (Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC");
  const sheet = form(ctx, t("设置 Dream","Set up Dream"), `<div class="md-calendar">
    <label>${t("间隔天数","Every (days)")}<input name="every" type="number" required min="1" max="65535" step="1" value="${old?.calendar.every_days ?? 7}"></label>
    <label>${t("执行时间","Time")}<input name="time" type="time" required value="${clock(old?.calendar.minute ?? 180)}"></label>
    </div><p class="mem-muted">${t("时区","Time zone")}　${escape(zone)}</p>
    ${runnerFields(t)}<p class="mem-muted">${t("Dream 使用单独的登录设置，档案内容会交给所选模型。","Dream has its own assignment. The selected model receives archive content.")}</p>`,
    old?.on ? t("保存","Save") : t("开启 Dream","Enable Dream"), async (form) => {
      const data = new FormData(form.body as HTMLFormElement);
      const [hour, minute] = String(data.get("time")).split(":").map(Number);
      await ctx.save({action:"dream", expected:dream.version, change:{action:"configure", runner:select(),
        calendar:{every_days:Number(data.get("every")), minute: hour*60+minute, zone}}});
    });
  const select = selectRunner(ctx,sheet,old?.runner);
  return sheet;
}

export function overrides(view: Overview, t: Words, saving: boolean) {
  if (!view.routing || !view.settings || view.settings.import || !view.projects.length) return "";
  const rows = view.projects.map(({id}) => {
    const runner = view.settings?.by_project?.[id];
    if (!runner) return "";
    const key = escape(id);
    return `<div class="md-choice"><button type="button" data-mem="project-edit" data-go="${key}">
      <span>${glyph("folder",17)}${escape(nameOf(view,id,t))}</span>${identity(runner,t)}</button>
      <button type="button" class="text-button" data-mem="project-default" data-go="${key}" ${saving ? "disabled" : ""}>${t("恢复默认","Use default")}</button></div>`;
  }).join("");
  return `<div class="mem-head"><h2>${t("项目设置", "Projects")}</h2>
    <button type="button" class="text-button" data-mem="project-add" aria-haspopup="menu" ${saving ? "disabled" : ""}>${glyph("plus",16)}${t("选择项目", "Choose a project")}</button></div>
    <p class="mem-muted">${t("未单独设置的项目使用默认记忆智能体。","Other projects use the default memory agent.")}</p>${rows}`;
}

export function configureProject(ctx: Account, view: Overview, key: string) {
  const {t} = ctx;
  const sheet = form(ctx,t("项目记忆智能体","Project memory agent"),
    `<strong>${escape(nameOf(view,key,t))}</strong>${runnerFields(t)}
    <p class="mem-muted">${t("只更改该项目的整理任务。所选模型可查阅你的私人工作台资料。","Only this project's assignment changes. The selected model can consult your private workbench material.")}</p>`,
    t("保存","Save"), async () => ctx.save({action:"project_runner", project:key, expected:view.version!, runner:select()}));
  const select = selectRunner(ctx, sheet, view.settings?.by_project?.[key] ?? view.settings?.runner);
  return sheet;
}
