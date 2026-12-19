import { Sheet } from "../app/confirm";
import { bytesSaid } from "../bytes";
import { escape } from "../conversation/prose";
import type { ConversationSpace } from "../world/data";
import { byName, Pages } from "./directory";
import { searchBox, type Words } from "./shared";

/** Only individually attributable local files are shown per conversation. */
export function recordings(entries: ConversationSpace[], t: Words): Sheet {
  const sheet = new Sheet("stg-sheet stg-recordings");
  const pager = new Pages(40);
  sheet.body.innerHTML = `${sheet.head(t("对话占用明细", "Conversation sizes"), t("关闭", "Close"))}
    <p class="stg-explain">${t("只统计本机可单独归属的记录、命令输出和临时文件。共享的资料库和文件原件另计。", "Local records, command output and working files for each conversation. Shared databases and originals are counted separately.")}</p>
    ${searchBox(t("查找对话", "Find a conversation"), "")}
    <div class="stg-choose scroller"></div><div data-pages></div>`;
  sheet.body.onsubmit = (e) => e.preventDefault();
  const field = sheet.body.querySelector<HTMLInputElement>("input")!;
  const list = sheet.body.querySelector<HTMLElement>(".stg-choose")!;
  const footer = sheet.body.querySelector<HTMLElement>("[data-pages]")!;
  const matches = () => entries.filter((e) => byName(`${e.title ?? ""} ${e.name} ${e.town ?? ""}`, field.value));
  const draw = () => {
    const shown = matches();
    list.innerHTML =
      pager
        .slice(shown)
        .map((e) => {
          const k = e.parts;
          const host = k.host.kept === "none" ? 0 : (k.host.bytes ?? 0);
          const detail =
            k.host.kept === "gone_by_claude"
              ? k.host.days
                ? t(`Claude Code 已按 ${k.host.days} 天保留期删除记录`, `Claude Code deleted the record after ${k.host.days} days.`)
                : t("Claude Code 已删除记录", "Claude Code deleted the record.")
              : k.host.kept === "kept" && k.host.days
                ? t(
                    `Claude Code 会删除 ${k.host.days} 天未改动的记录`,
                    `Claude Code removes records after ${k.host.days} days of inactivity.`
                  )
                : "";
          const value =
            k.host.kept === "missing" && !host ? t("未找到", "Missing") : k.host.kept === "none" ? t("无", "None") : bytesSaid(host);
          return `<details><summary><span>${escape(e.title || e.name)}</span><span>${bytesSaid(e.bytes)}</span></summary>
        <small>${escape(e.name)}${e.town ? "　" + escape(e.town) : ""}</small>
        <dl>
          <dt>${t("智能体记录", "Agent records")}</dt><dd>${value}</dd>
          <dt>${t("对话目录", "Conversation folder")}</dt><dd>${bytesSaid(k.records)}</dd>
          <dt>${t("命令输出和临时文件", "Output and working files")}</dt><dd>${bytesSaid(k.command_output)}</dd>
        </dl>${detail ? `<small>${escape(detail)}</small>` : ""}</details>`;
        })
        .join("") || `<p class="stg-empty-line">${t("没有匹配的对话", "No matching conversations")}</p>`;
    list.scrollTop = 0;
    footer.innerHTML = pager.footer(shown.length, t);
  };
  field.oninput = () => {
    pager.offset = 0;
    draw();
  };
  footer.onclick = (e) => {
    const action = (e.target as Element).closest<HTMLElement>("[data-stg]")?.dataset.stg;
    if (action && pager.move(action, matches().length)) draw();
  };
  draw();
  sheet.show();
  return sheet;
}
