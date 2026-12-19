import { ChoiceField, choiceField } from "../app/choice-field";
import { Sheet } from "../app/confirm";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { t } from "../labels";
import { exportArchive, type ArchiveProgress, type ArchiveSource } from "../world/archive";
import { inShell } from "../world/bridge";
import type { HistorySource } from "./browser";
import "./export.css";

interface Choice {
  source: ArchiveSource;
  title: string;
}

let active: ExportSheet | null = null;

export function closeExport(): void {
  active?.close();
}

export function exportProject(project: string, title: string): void {
  closeExport();
  active = new ExportSheet([{source:{kind:"project", project},title}]);
}

export function exportNotes(sources: HistorySource[], chosen: string | undefined): void {
  const choices: Choice[] = sources.map(({scope,title}) => ({
    source:{kind:"notes",scope},
    title: title?.name ?? (scope.kind === "project" ? scope.project : scope.resident),
  }));
  closeExport();
  active = new ExportSheet(choices, sources.findIndex((entry) => entry.id === chosen));
}

class ExportSheet {
  private readonly sheet = new Sheet("hb-export");
  private readonly controller = new AbortController();
  private selected: number;
  private saving = false;
  private busy = false;

  constructor(private readonly choices: Choice[], initial = 0) {
    this.selected = Math.max(0, initial);
    this.sheet.dialog.addEventListener("cancel", () => {
      if (!this.saving) this.controller.abort();
    });
    this.sheet.dialog.addEventListener("close", () => {
      this.controller.abort();
      if (active === this) active = null;
    });
    this.sheet.body.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
      if (button?.hasAttribute("data-export")) void this.save();
      if (button?.hasAttribute("data-cancel") || button?.classList.contains("sheet-close")) this.close();
    });
    this.draw();
    this.sheet.show();
  }

  close(): void {
    if (this.saving) return;
    this.controller.abort();
    this.sheet.close();
  }

  private draw(): void {
    const {source, title} = this.choices[this.selected]!;
    const project = source.kind === "project";
    const heading = project ? t("导出项目资料", "Export project") : t("导出笔记", "Export notes");
    const choose = this.choices.length > 1
      ? choiceField("notes", t("笔记来源", "Notes from"))
      : `<b>${escape(title)}</b>`;
    const detail = project
      ? t("项目说明、须知、机器和地址簿，以及已保存的笔记。", "Project description, instructions, computers, paths and saved notes.")
      : t("每篇笔记保留原有的 Markdown 格式和文件名。", "Each note keeps its Markdown, header and filename.");
    const excludes = project
      ? t("只含你能看到的资料。对话、自动记忆和路径里的文件不随包导出。", "Only visible records are included. Conversations, automatic memories and files at those paths stay separate.")
      : t("只导出已保存的当前版本，不含已撤下的笔记和草稿。", "Only saved, current versions are included. Retired notes and drafts stay separate.");
    const demo = import.meta.env.DEV && !inShell();
    this.sheet.body.innerHTML = `${this.sheet.head(heading,t("关闭","Close"))}
      <div class="hb-package">
        ${glyph("folder",24)}
        <div>${choose}<p>${detail}</p></div>
        <span>ZIP</span>
      </div>
      <p class="hb-excludes">${excludes}</p>
      <div class="hb-progress" role="status" aria-live="polite">${demo ? t("浏览器预览不会写入文件。","This browser preview does not write files.") : ""}</div>
      <div class="sheet-foot">
        <button type="button" class="text-button" data-cancel>${t("取消","Cancel")}</button>
        <button type="button" class="sheet-go" data-export>${t("导出 ZIP","Export ZIP")}</button>
      </div>`;
    if (this.choices.length > 1) {
      const field = new ChoiceField(this.sheet.body, "notes", (value) => { this.selected = Number(value); });
      field.set(this.choices.map(({ title }, index) => ({ value: String(index), label: title })), String(this.selected));
    }
  }

  private update = (stage: ArchiveProgress) => {
    if (this.controller.signal.aborted) return;
    this.saving = stage.kind === "saving";
    this.sheet.busy = this.saving;
    const message = this.sheet.body.querySelector<HTMLElement>(".hb-progress")!;
    const cancel = this.sheet.body.querySelector<HTMLButtonElement>("[data-cancel]")!;
    cancel.disabled = this.saving;
    if (stage.kind === "saving") message.textContent = t("请选择保存位置", "Choose a destination");
    else if (!stage.total) message.textContent = t("正在读取资料", "Reading documents");
    else {
      const label = t(`正在整理笔记  ${stage.done} / ${stage.total}`, `Preparing notes  ${stage.done} / ${stage.total}`);
      message.innerHTML = `<span>${label}</span><progress value="${stage.done}" max="${stage.total}" aria-label="${label}"></progress>`;
    }
  };

  private async save(): Promise<void> {
    if (this.busy || this.controller.signal.aborted) return;
    const {body} = this.sheet;
    this.busy = true;
    const start = body.querySelector<HTMLButtonElement>("[data-export]")!;
    start.disabled = true;
    const selector = body.querySelector<HTMLButtonElement>(".choice-field");
    if (selector) selector.disabled = true;
    this.update({kind:"preparing",id:0,done:0,total:0});
    let failure: string | null = null;
    try {
      if (import.meta.env.DEV && !inShell()) {
        for (const done of [1, 3, 4]) {
          await new Promise((resolve) => setTimeout(resolve, 220));
          this.update({kind:"preparing",id:0,done,total:4});
        }
        if (!this.controller.signal.aborted) this.draw();
        return;
      }
      const result = await exportArchive(this.choices[this.selected]!.source, this.update, this.controller.signal);
      if (result.kind === "failed") failure = result.reason;
      else if (result.kind === "saved") {
        this.sheet.busy = false;
        this.sheet.close();
        return;
      }
    } catch (error) {
      failure = error instanceof Error ? error.message : String(error);
    } finally {
      this.busy = false;
      this.saving = false;
      this.sheet.busy = false;
    }
    if (this.controller.signal.aborted) return;
    this.draw();
    if (failure) {
      const message = body.querySelector<HTMLElement>(".hb-progress")!;
      const reason = failure.includes("changed during export") ? t("资料已在别处修改，请重新导出。", "The documents changed. Export again to get the latest versions.") : failure;
      message.setAttribute("role", "alert");
      message.textContent = reason;
      body.querySelector<HTMLButtonElement>("[data-export]")!.textContent = t("重试", "Retry");
    }
  }
}
