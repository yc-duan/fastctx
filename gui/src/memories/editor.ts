import { Sheet } from "../app/confirm";
import { escape } from "../conversation/prose";
import type { Collection, Entry } from "../world/memories";
import { reason, type Account } from "./shared";

export function form(ctx: Pick<Account, "t" | "current">, name: string, fields: string, action: string, save: (sheet: Sheet) => Promise<void>): Sheet {
  const { t } = ctx;
  const sheet = new Sheet("mem-sheet");
  sheet.body.innerHTML = `${sheet.head(name, t("关闭", "Close"))}
    <div class="mem-form scroller">${fields}<p role="alert" class="mem-error" hidden></p></div>
    <footer class="sheet-foot">
      <button type="button" class="text-button sheet-close">${t("取消", "Cancel")}</button>
      <button type="submit" class="sheet-go">${escape(action)}</button>
    </footer>`;
  const submit = sheet.body.querySelector<HTMLButtonElement>("button[type=submit]")!;
  const failure = sheet.body.querySelector<HTMLElement>("[role=alert]")!;
  sheet.body.onsubmit = async (e) => {
    e.preventDefault();
    if (sheet.busy || submit.disabled) return;
    if (!ctx.current()) { sheet.close(); return; }
    sheet.busy = true;
    failure.hidden = true;
    sheet.body.inert = true;
    submit.textContent = t("保存中…", "Saving…");
    try {
      await save(sheet);
      sheet.busy = false;
      sheet.close();
    } catch (error) {
      failure.hidden = false;
      failure.textContent = reason(error, t);
      failure.scrollIntoView({ block: "nearest" });
    } finally {
      sheet.busy = false;
      sheet.body.inert = false;
      submit.textContent = action;
    }
  };
  sheet.show();
  return sheet;
}

/** A stale edit is refused. The author keeps the unsaved draft in this sheet. */
export function editor(ctx: Account, book: Collection, entry?: Entry): Sheet {
  const { t } = ctx;
  const version = book.version;
  const edit = form(ctx, entry ? t("修订记忆", "Edit memory") : t("添加记忆", "Add a memory"),
    `<label>${t("主题", "Topic")}<input type="text" required name="title" value="${escape(entry?.title ?? "")}" autocomplete="off"></label>
     <label>${t("简述", "Description")}<input type="text" name="description" value="${escape(entry?.description ?? "")}" placeholder="${t("一句话和关键词，最多 80 字", "Purpose and keywords, up to 80 characters")}" autocomplete="off"></label>
     <label>${t("内容", "Memory")}<textarea required rows="6" name="text">${escape(entry?.text ?? "")}</textarea></label>
     <p class="mem-muted">${t("整理智能体可以继续修订或删除这篇记忆。", "The organizer can later revise or remove this article.")}</p>`,
    t("保存", "Save"), async (sheet) => {
      const title = sheet.body.querySelector<HTMLInputElement>("input")!.value.trim();
      const text = sheet.body.querySelector<HTMLTextAreaElement>("textarea")!.value.trim();
      const description = sheet.body.querySelector<HTMLInputElement>('[name=description]')!.value.trim();
      if (title !== entry?.title && [...title].length > 32) throw new Error(t("主题最多 32 字。","Use up to 32 characters for the topic."));
      if (description !== entry?.description && [...description].length > 80) throw new Error(t("简述最多 80 字。", "Use up to 80 characters for the description."));
      if (!title || !text) throw new Error(t("请填写主题和内容。", "Enter both a topic and a memory."));
      try {
        await ctx.save({ action: "save", key: book.key, expected: version, id: entry?.id ?? null, title, ...(description !== (entry?.description ?? "") ? { description } : {}), text });
      } catch (error) {
        if (/this memory was removed/i.test(String(error))) {
          throw new Error(t("这条记忆已删除，可以复制草稿后重新添加。", "This memory was deleted. Copy your draft to a new entry."));
        }
        throw error;
      }
    });
  edit.body.querySelector<HTMLElement>(entry ? "textarea" : "input")?.focus();
  return edit;
}
