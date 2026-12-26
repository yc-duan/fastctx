import { onLine, sourceName } from "./runner-place";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { picture } from "../film/picture";
import type { Overview } from "../world/memories";
import { route, hostName } from "./runner";
import { working } from "./dialogue-view";
import { date, nameOf, type Words } from "./shared";
import "./agent-cards.css";

/** A notebook for personal work, a tabbed folder for each project. */
function drawing(personal: boolean, active: boolean, gravity: boolean): string {
  return picture("mc-drawing", 104, 86, r => {
    if (personal) {
      r.block(17, 13, 59, 64, "panel", 5);
      r.block(21, 8, 61, 65, "raised", 5);
      r.block(20, 8, 10, 65, "clay", 3);
      for (const y of [18, 33, 48, 63]) r.line([16,y],[25,y],3.2,"graphite");
    } else {
      r.block(8, 20, 34, 15, "clay", 5);
      r.block(8, 27, 82, 48, "panel", 6);
      r.block(16, 15, 59, 49, "raised", 4);
      r.block(23, 10, 60, 51, "raised", 5);
    }
    r.scribble([37,22],34,"ink");
    r.scribble([37,30],23,"graphite");
    if (!personal) r.block(11, 38, 82, 36, "clay", 6);
    else r.scribble([37,38],31,"graphite");
    r.layer(active ? "mem-pulse" : "", () => {
      r.mark(gravity ? "antigravity" : "codex", [personal ? 39 : 36, personal ? 42 : 43], 26, "ink");
    });
    if (active) {
      r.mark("edit", [66,38],37,"ink");
      r.line([86,16],[91,11],2.3,"clay");
      r.line([89,23],[98,21],2.3,"clay");
    }
  });
}

const pictures = Array.from({length: 8}, (_, i) => drawing(!!(i & 1), !!(i & 2), !!(i & 4)));

export function agentCards(view: Overview, online: string[], t: Words): string {
  const s = view.status;
  if (!s?.can_message) return `<p class="mem-muted">${t("请更新中枢和整理电脑后再进入对话。", "Update the hub and organizer computer to open chats.")}</p>`;
  const last = new Map<string,string>();
  const touch = (key: string, at: string) => { if ((last.get(key) ?? "") < at) last.set(key, at); };
  for (const log of view.dialogues ?? []) touch(log.key,log.at);
  for (const a of s.recent ?? []) touch(a.source.project ?? "personal",a.at);
  const scopes = ["personal",...view.projects.map(p => p.id)].map(key => {
    const runner = route(view, key);
    const offline = !!runner && !onLine(runner, online);
    return { key, name:nameOf(view,key,t), active:working(view,key,offline), at:last.get(key), runner, offline };
  });
  const groups = [true,false].map(busy => {
    const agents = scopes.filter(s => s.active === busy).sort((left,right) =>
      (right.at ?? "").localeCompare(left.at ?? "") || left.name.localeCompare(right.name));
    if (!agents.length) return "";
    const heading = busy ? t("正在工作", "Active") : t("其他智能体", "Other agents");
    const buttons = agents.map(({key,name,active,at,runner,offline}) => {
      const line = !view.settings?.on ? t("已暂停", "Paused") : offline ? t("正在等待电脑", "Waiting for computer")
        : view.dream?.schedule?.active ? t("等待 Dream 完成", "Waiting for Dream") : active ? t("正在工作", "Active") : at ? date(at,t) : t("开始对话", "Start a chat");
      return `<button type="button" class="mc-card${busy ? " mem-running" : ""}" title="${escape([hostName(runner), runner && sourceName(runner, t), runner?.model].filter(Boolean).join('　'))}" data-mem="organizer" data-go="${escape(key)}">
        <span aria-hidden="true">${pictures[(key==="personal"?1:0)+(active?2:0)+(runner?.host==="antigravity"?4:0)]}</span>
        <span class="mc-card-words"><span>${escape(name)}</span><span>${line}</span></span>${glyph("launch",16)}</button>`;
    });
    return `<section>${busy || agents.length!==scopes.length ? `<h2>${heading}</h2>` : ""}
      <div class="mc-grid">${buttons.join("")}</div></section>`;
  });
  return groups.join("");
}
