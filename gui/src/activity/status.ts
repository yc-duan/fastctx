import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { ActivityWords } from "./words";
import type { Reading } from "./feed";

/** Counts describe the displayed results. Only the details list machine
 *  names and the reasons a book could not be read. */
export function readStatus(read: Reading, words: ActivityWords, error: string): string {
  const { failed, incomplete, waiting, loading } = read;
  const label = [
    loading && read.changes.length ? words.loading(loading) : "",
    waiting.length ? words.offline(waiting.length) : "",
    failed.length ? words.failed(failed.length) : "",
    incomplete.length ? words.limited(incomplete.length) : "",
  ].filter(Boolean).join("　");
  const notice = error ? `<p role="alert" class="ay-error">${escape(words.bringFailed)} ${escape(error)}</p>` : "";
  if (!label) return notice;
  if (!failed.length && !waiting.length && !incomplete.length) {
    return `${notice}<p role="status" class="ay-progress">${escape(label)}</p>`;
  }
  const row = (name: string, reason: string) => `<li><b>${escape(name)}</b><span>${escape(reason)}</span></li>`;
  const details = failed.map(([name, detail]) => row(name, detail)).join("")
    + incomplete.map((name) => row(name, words.old)).join("")
    + waiting.map((name) => row(name, words.copy)).join("");
  return `${notice}<details class="ay-sources">
    <summary>${glyph("chevron",14)}<span>${escape(label)}</span></summary>
    <ul>${details}</ul><button type="button" class="text-button" data-retry>${escape(words.retry)}</button>
  </details>`;
}
