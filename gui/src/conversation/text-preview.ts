import { nativeDocument } from "../world/editor";
import { Sheet } from "../app/confirm";
import type { TextWords } from "./text-words";

/** Preview the immutable file bytes, rather than the input's later contents. */
export async function previewText(file: File, words: TextWords): Promise<void> {
  const limit = 1 << 20;
  const text = await file.slice(0, limit).text();
  if (nativeDocument({ kind: "snapshot", title: file.name, source: file.size > limit ? words.excerpt : "Fastctx", text })) return;
  const sheet = new Sheet("device-sheet text-preview-sheet");
  sheet.body.innerHTML = `${sheet.head(file.name, words.close)}<textarea class="text-rescue" readonly></textarea>`;
  const input = sheet.body.querySelector<HTMLTextAreaElement>("textarea")!;
  input.setAttribute("aria-label", file.name);
  if (file.size > limit) {
    const note = document.createElement("p");
    note.textContent = words.excerpt;
    input.before(note);
  }
  input.value = text;
  sheet.show();
}
