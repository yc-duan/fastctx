// A turn can reach its reader through either the message or the end first.

import { CUT } from "./cut-short";
import type { Entry } from "./model";

const WORDS_AT_LEAST = 40;

/** Whether a message saying `message` says the words a turn's end told it
 *  ended with: the same whole; or, where either was cut short (and marked
 *  so) or the message is still `coming` in, the same as far as it goes.
 *  Two whole messages that differ anywhere are two. One saying nothing yet,
 *  or too little to tell, is not. */
export function sameWords(message: string, told: string, coming: boolean): boolean {
  const said = message.trim();
  const words = told.trim();
  if (said === "" || words === "") return false;
  if (said === words) return true;
  const cut = (text: string) => (text.endsWith(CUT) ? text.slice(0, -CUT.length).trimEnd() : null);
  const begins = (part: string, whole: string) => part.length >= WORDS_AT_LEAST && whole.startsWith(part);
  const saidCut = cut(said);
  const wordsCut = cut(words);
  if (saidCut !== null && wordsCut !== null) {
    const shared = Math.min(saidCut.length, wordsCut.length);
    return shared >= WORDS_AT_LEAST && saidCut.slice(0, shared) === wordsCut.slice(0, shared);
  }
  if (saidCut !== null) return begins(saidCut, words);
  if (wordsCut !== null) return begins(wordsCut, said);
  return coming && begins(said, words);
}

/** The item a turn's last words shown from its end stand as (`Fold.lastWords`). */
export const LAST_WORDS = "last-words";

/** Where a turn's last words shown from its end are kept. */
export function lastWordsKey(turn: string): string {
  return `w:${turn}`;
}

/** Each page folds its own events. A turn's last tool, message and end
 *  can be on separate pages. Never suppress two ordinary messages. */
export class ExportAnswers {
  private turn: string | null = null;
  private messages: { text: string; writing: boolean }[] = [];
  private fromEnd: string | null = null;

  include(entry: Entry): boolean {
    if (entry.kind !== "tool" && entry.kind !== "ended" && !(entry.kind === "prose" && entry.prose === "message")) return true;
    if (entry.turn !== this.turn || entry.kind === "tool") {
      this.turn = entry.turn;
      this.messages = [];
      this.fromEnd = null;
    }
    if (entry.kind === "ended") this.messages = [];
    if (entry.kind !== "prose") return true;
    if (entry.item === LAST_WORDS && entry.key === lastWordsKey(entry.turn)) {
      if (this.messages.some(({ text, writing }) => sameWords(text, entry.text, writing))) return false;
      this.fromEnd = entry.text;
    } else if (this.fromEnd && sameWords(entry.text, this.fromEnd, entry.writing)) {
      this.fromEnd = null;
      return false;
    } else {
      this.messages.push({ text: entry.text, writing: entry.writing });
    }
    return true;
  }
}
