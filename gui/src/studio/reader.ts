// The editor, not the workbench page, owns file content, selection,
// search, zoom and splitting. The page keeps the place in navigation.
import type { ReaderOptions } from "../app/reader";
import type { Page } from "../app/shell";
import { escape } from "../conversation/prose";
import { leafOf } from "../conversation/file-kind";
import { nativeDocument } from "../world/editor";
import { t } from "../labels";

export class ReaderPage implements Page {
  readonly title: string;
  readonly element = document.createElement("div");

  constructor(options: ReaderOptions) {
    const { machine, path, tail } = options;
    this.title = leafOf(path);
    this.element.className = "reader-page";
    this.element.innerHTML = `${options.head(`<h1 class="page-title">${escape(this.title)}</h1>`)}
      <div class="studio-path scroller"><p>${escape(machine)}</p><p>${escape(path)}</p>
      <button type="button" class="text-button">${t("在 VS Code 中打开", "Open in VS Code")}</button></div>`;
    const open = () => nativeDocument({ kind: "file", machine, path, ...(tail ? { line: Number.MAX_SAFE_INTEGER } : {}) });
    this.element.querySelector(".studio-path button")?.addEventListener("click", open);
    open();
  }
}
