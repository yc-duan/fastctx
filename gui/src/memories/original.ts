import { Sheet } from "../app/confirm";
import { escape } from "../conversation/prose";
import { linesOf, TextLines } from "../files/text-lines";
import { MemoryLines } from "../longview";
import { history, type HistoryScope } from "../world/history";
import type { Collection, Evidence } from "../world/memories";
import { date, type Words } from "./shared";
import "./original.css";

export type ReadNote = (book: Collection, proof: Evidence) => Promise<string>;

/** A project may have been renamed or replaced. Only show the exact
 * revision cited in this article, including its original timestamp. */
export const original: ReadNote = async (book, proof) => {
  const { origin, address } = proof;
  const scope: HistoryScope | null = address
    ? { kind: "conversation", ...address }
    : book.project
      ? { kind: "project", project: book.project.name }
      : null;
  if (!scope || origin?.kind !== "history") throw new Error("missing note");
  const version = Number(origin.version);
  if (!Number.isSafeInteger(version) || version < 1) throw new Error("invalid source version");
  const { revision, text } = await history.read(scope, origin.name, version);
  if (
    revision.name !== origin.name ||
    revision.version !== version ||
    revision.author.at !== proof.at ||
    revision.deleted ||
    !text.includes(proof.quote)
  )
    throw new Error("the source no longer matches the citation");
  return text;
};

/** The former notes editor is unavailable after migration. This sheet
 * gives the user a read-only copy without reactivating that editor. */
export function showOriginal(book: Collection, proof: Evidence, read: ReadNote, t: Words, current: () => boolean): Sheet {
  const sheet = new Sheet("mem-original", true);
  const name = proof.origin?.kind === "history" ? proof.origin.name : "";
  const version = proof.origin?.kind === "history" ? proof.origin.version : "";
  sheet.body.innerHTML = `${sheet.head(name + ".md", t("关闭", "Close"))}
    <div class="mem-original-meta">${t("笔记原文", "Original note")} v${escape(version)}　<time>${date(proof.at, t)}</time></div>
    <div class="mem-original-place"></div>`;
  const box = sheet.body.querySelector<HTMLElement>(".mem-original-place")!;
  let rendered: TextLines | null = null;
  const present = () => sheet.dialog.open && current();
  const fetch = async () => {
    if (!present()) return;
    const reading = t("正在读取原文…", "Reading original…");
    const failed = t("原文暂时不可用。引文保留在记忆中。", "The original is unavailable. The quote is still in this memory.");
    box.textContent = reading;
    try {
      const text = await read(book, proof);
      if (!present()) return;
      rendered = new TextLines(new MemoryLines(linesOf(text)), { path: name + ".md", label: name, held: true, reading, failed });
      box.replaceChildren(rendered.element);
      rendered.shown();
    } catch {
      if (!present()) return;
      box.innerHTML = `<p role="alert">${failed} <button type="button" class="text-button">${t("重试", "Retry")}</button></p>`;
      box.querySelector("button")!.onclick = () => void fetch();
    }
  };
  sheet.dialog.addEventListener("close", () => rendered?.destroy(), { once: true });
  sheet.show();
  void fetch();
  return sheet;
}
