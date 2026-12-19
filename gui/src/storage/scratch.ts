import { Sheet } from "../app/confirm";
import { escape } from "../conversation/prose";
import { bytesSaid } from "../bytes";
import type { Temporary } from "../world/data";
import type { Options } from "./context";
import { byName } from "./directory";
import { mark, searchBox, when, type Words } from "./shared";

export function temporary(options: Options, t: Words, rooms: Temporary[], done: (message: string, bad?: boolean) => void): Sheet {
  const selected = new Set<string>();
  const sheet = new Sheet("stg-sheet stg-working");
  const text = t(
    "只清理本机的临时文件。对话和原件保留，正在使用的目录无法清理。",
    "Clear temporary files here only. Conversations and originals stay. Active folders cannot be cleared."
  );
  sheet.body.innerHTML = `${sheet.head(t("临时文件", "Working files"), t("关闭", "Close"))}
    <p class="stg-explain">${text}</p>
    ${searchBox(t("查找任务或对话", "Find a task or conversation"), "")}
    <div class="stg-choose scroller"></div>
    <footer class="sheet-foot"><button type="button" class="text-button" data-all></button><button type="submit" class="sheet-go danger"></button></footer>`;
  const all = sheet.body.querySelector<HTMLButtonElement>("[data-all]")!;
  const list = sheet.body.querySelector<HTMLElement>(".stg-choose")!;
  const search = sheet.body.querySelector<HTMLInputElement>("input")!;
  const submit = sheet.body.querySelector<HTMLButtonElement>(".sheet-go")!;
  const matching = () => rooms.filter((room) => byName(room.title, search.value));
  const picked = () => rooms.filter((room) => selected.has(room.key.room));
  const draw = () => {
    list.innerHTML =
      matching()
        .map(
          (
            room
          ) => `<button type="button" data-room="${escape(room.key.room)}" aria-pressed="${selected.has(room.key.room)}" ${room.busy ? "disabled" : ""}>
      ${mark(selected.has(room.key.room))}<span><span>${escape(room.title)}</span>
      <small>${room.busy ? t("使用中", "In use") : room.guest ? t("跨机任务", "Remote task") : t("本机对话", "Local conversation")}${room.changed ? "　" + when(Date.parse(room.changed), t) : ""}</small></span><small>${bytesSaid(room.bytes)}</small>
    </button>`
        )
        .join("") || `<p class="stg-empty-line">${t("没有匹配的记录", "No matches")}</p>`;
    all.textContent = matching().every((r) => r.busy || selected.has(r.key.room))
      ? t("取消全选", "Clear selection")
      : t("全选", "Select all");
    submit.disabled = !selected.size;
    submit.textContent = t("清理", "Clear") + (selected.size ? ` ${bytesSaid(picked().reduce((sum, r) => sum + r.bytes, 0))}` : "");
  };
  search.oninput = draw;
  search.onkeydown = (e) => {
    if (e.key === "Enter") e.preventDefault();
  };
  all.onclick = () => {
    const group = matching().filter((r) => !r.busy);
    const uncheck = group.every((r) => selected.has(r.key.room));
    for (const r of group)
      if (uncheck) selected.delete(r.key.room);
      else selected.add(r.key.room);
    draw();
  };
  list.onclick = (e) => {
    const key = (e.target as Element).closest<HTMLElement>("[data-room]")?.dataset.room;
    if (!key) return;
    if (selected.has(key)) selected.delete(key);
    else selected.add(key);
    draw();
    list.querySelector<HTMLElement>(`[data-room="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
  };
  sheet.body.onsubmit = (e) => {
    e.preventDefault();
    const entries = picked();
    if (!entries.length) return;
    let failed: string[] = [];
    options.confirm.ask({
      title: t("清理临时文件", "Clear working files"),
      what: t(
        `将清空 ${entries.length} 个临时目录，里面的文件无法恢复。若有需要，请先另存。`,
        `Empty ${entries.length} working folders permanently? Save any files you need first.`
      ),
      go: t("确认清理", "Clear files"),
      act: async () => {
        const result = await options.ask({ do: "clear_scratch", rooms: entries.map((r) => r.key) });
        if (result.data !== "scratch_cleared") throw new Error("the cleanup was not confirmed");
        failed = result.results.flatMap((r) => (r.outcome.outcome === "deleted" ? [] : [r.name]));
      },
      done: () => {
        sheet.close();
        done(
          failed.length
            ? t(`有 ${failed.length} 个目录已变化或仍在使用，未清理`, `${failed.length} folders changed or were in use and were kept.`)
            : t("临时文件已清理", "Working files cleared"),
          !!failed.length
        );
      },
    });
  };
  draw();
  sheet.show();
  return sheet;
}
