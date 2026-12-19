import { Sheet } from "../app/confirm";
import { sameLogin } from "../app/reach";
import { bytesSaid } from "../bytes";
import { escape } from "../conversation/prose";
import type { Login } from "../world/accounts";
import type { AskData, FileEntry, PickedFile } from "../world/storage";
import { byName, files, Pages } from "./directory";
import { fileIcon } from "./file-kind";
import { busy, language, mark, sayError, searchBox } from "./shared";

export type PickStored = (accept: (file: PickedFile) => void) => Sheet;

/** Keep the picker on the draft's account, even when another account
 *  becomes active while the directory is being read. */
export function pickStored(ask: AskData, english: boolean, account: () => Login | null, accept: (file: PickedFile) => void): Sheet {
  const t = language(english);
  const login = account();
  const sheet = new Sheet("stg-sheet stg-chooser");
  const title = sheet.head(t("从已存文件添加", "Add stored files"), t("关闭", "Close"));
  const problem = (error: unknown) => {
    sheet.body.innerHTML = `${title}<p class="sheet-note" role="alert" title="${escape(String(error))}">${escape(sayError(error, t))}</p>`;
    sheet.anew();
  };
  if (!login) {
    sheet.body.innerHTML = `${title}<p class="stg-explain">${t("请先选择这段对话使用的账号。", "Choose a conversation account first.")}</p>`;
    sheet.show();
    return sheet;
  }
  const pages = new Pages(48);
  let entries: FileEntry[] = [];
  const selected = new Map<string, FileEntry>();
  sheet.body.classList.add("stg-edit");
  sheet.body.innerHTML = `${title}<div class="stg-edit-main">
    <p class="stg-explain">${t("原件留在存储电脑，无需重新上传。", "Originals stay on their computers. No new upload.")}</p>
    ${searchBox(t("查找文件或电脑", "Find a file or computer"), "")}
    <div class="stg-choose scroller">${busy(t)}</div><div data-pages></div>
    <p hidden class="sheet-note" role="status"></p></div>
    <footer class="sheet-foot"><span class="stg-secondary" data-selection></span>
    <button type="submit" disabled class="sheet-go">${t("添加", "Add")}</button></footer>`;
  const field = sheet.body.querySelector<HTMLInputElement>("input")!;
  const list = sheet.body.querySelector<HTMLElement>(".stg-choose")!;
  const paging = sheet.body.querySelector<HTMLElement>("[data-pages]")!;
  const button = sheet.body.querySelector<HTMLButtonElement>(".sheet-go")!;
  const active = () => sheet.dialog.open;
  const shown = () => entries.filter((e) => byName(`${e.file.file.name} ${e.file.name}`, field.value));
  function draw() {
    const match = shown();
    list.innerHTML =
      pages
        .slice(match)
        .map(({ file }) => {
          const id = file.original.id;
          const picked = selected.has(id);
          return `<button type="button" data-id="${escape(id)}" aria-pressed="${picked}">
      ${fileIcon(file.file)}<span><span title="${escape(file.file.name)}" dir="auto">${escape(file.file.name)}</span><small>${escape(file.name)}　${bytesSaid(file.file.size)}</small></span>
      ${mark(picked)}</button>`;
        })
        .join("") ||
      `<p class="stg-empty-line">${entries.length ? t("没有匹配的文件", "No matching files") : t("还没有已存文件", "No stored files yet")}</p>`;
    paging.innerHTML = pages.footer(match.length, t);
    button.disabled = !selected.size;
    sheet.body.querySelector<HTMLElement>("[data-selection]")!.textContent = selected.size
      ? t(`已选 ${selected.size} 个文件`, `${selected.size} selected`)
      : "";
  }
  field.oninput = () => {
    pages.offset = 0;
    draw();
    list.scrollTop = 0;
  };
  field.onkeydown = (e) => {
    if (e.key === "Enter") e.preventDefault();
  };
  list.onclick = (e) => {
    const key = (e.target as Element).closest<HTMLElement>("[data-id]")?.dataset.id;
    const entry = entries.find((e) => e.file.original.id === key);
    if (!entry || !key) return;
    if (selected.has(key)) selected.delete(key);
    else selected.set(key, entry);
    draw();
    list.querySelector<HTMLElement>(`[data-id="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
  };
  paging.onclick = (e) => {
    const key = (e.target as Element).closest<HTMLElement>("[data-stg]")?.dataset.stg;
    if (key && pages.move(key, shown().length)) {
      draw();
      list.scrollTop = 0;
    }
  };
  sheet.body.onsubmit = (event) => {
    event.preventDefault();
    if (!selected.size) return;
    const now = account();
    if (!now || !sameLogin(login, now)) return problem(t("账号已切换，请重新选择", "Account changed. Choose files again."));
    for (const entry of selected.values()) accept({ login, entry });
    selected.clear();
    sheet.close();
  };
  sheet.show();
  const received = (batch: FileEntry[]) => {
    if (!active()) return;
    entries = batch.sort((a, b) => b.file.created.localeCompare(a.file.created));
    draw();
  };
  void files(ask, login, active, received).then(received, (error) => {
    if (active()) problem(error);
  });
  return sheet;
}
