import type { ComposerQueued } from "../world/composer";
import { glyph } from "./glyphs";
import { escape } from "./prose";
import type { QueueWords } from "./queue";
import "./queued-message.css";

export function queuedMessage(item: ComposerQueued, words: QueueWords, sending: boolean): string {
  const { draft, returned, editing } = item;
  const title = returned === "unconfirmed" ? words.unconfirmed : returned ? words.returned : item.error;
  const tone = returned ? " returned" : item.error ? " wrong" : "";
  const text = draft.text.replace(/\s+/g, " ").trim();
  const count = draft.attachments.length + draft.uploads.length;
  const files = count ? words.files(count) : "";
  const label = sending ? words.sending : returned ? words.sendAgain : words.sendNow;
  const immediate = returned ? words.sendAgain : words.sendNowTitle;
  const disabled = sending ? " disabled" : "";
  const state = editing ? words.editingElsewhere : "";
  return `<li class="queue-row queue-message${tone}" data-key="${escape(item.id)}"${title ? ` title="${escape(title)}"` : ""}>
    <button class="queue-grip" type="button" aria-label="${escape(words.reorder)}" title="${escape(words.reorder)}"${disabled}>${glyph("grip", 14)}</button>
    <span class="queue-text" title="${escape(draft.text)}">${escape(text || files)}</span>
    ${count && text ? `<span class="queue-files">${escape(files)}</span>` : ""}
    ${state ? `<span class="queue-state">${escape(state)}</span>` : ""}
    <span class="queue-acts">
      <button class="text-button queue-now" type="button" data-queue="now" title="${escape(immediate)}"${disabled}>${glyph("guide", 14)}<span>${escape(label)}</span></button>
      <button class="icon-button" type="button" data-queue="edit" aria-label="${escape(words.edit)}" title="${escape(words.edit)}"${disabled}>${glyph("edit", 14)}</button>
      <button class="icon-button" type="button" data-queue="remove" aria-label="${escape(words.remove)}" title="${escape(words.remove)}"${disabled}>${glyph("close", 14)}</button>
    </span>
  </li>`;
}
