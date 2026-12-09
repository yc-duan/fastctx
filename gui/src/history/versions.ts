// A document's versions (`world-history.md`), in a sheet over the page: the
// newest first, each under who wrote it and when, to look at or to take as
// the newest; at the foot, taking the document down and deleting it for
// good.

import { Sheet } from "../app/confirm";
import { escape } from "../conversation/prose";
import type { HistoryAuthor, HistoryDocument } from "../world/history";
import type { HistoryWords } from "./words";

export interface VersionsSeams {
  /** Reads a version; the newest where `version` is null. */
  look(version: number | null): void;
  /** Takes a version's text as the newest. */
  restore(version: number): void;
  /** Takes the document down, as it stands at `expected`. */
  retire(expected: number): void;
  /** Deletes the document for good, as it stands at `expected`. */
  remove(expected: number): void;
  writer(author: HistoryAuthor): string;
  ago(at: Date): string;
}

export class HistoryVersions {
  private readonly sheet = new Sheet("form-sheet hb-versions");

  constructor(
    private readonly words: HistoryWords,
    private readonly close: string,
  ) {}

  /** Lists the versions of `doc`, the one read marked. */
  show(doc: HistoryDocument, seams: VersionsSeams): void {
    const { words, sheet } = this;
    const versions = [...doc.versions].sort((a, b) => b.version - a.version);
    const latest = versions[0];
    sheet.body.innerHTML = `
      ${sheet.head(words.versions, this.close)}
      <ol class="hb-versions-list">${versions
        .map((one) => {
          const shown = one.version === doc.revision.version;
          const tags = [one === latest ? words.current : "", one.retired ? words.retired : ""].filter(Boolean);
          return `<li class="hb-version${shown ? " shown" : ""}">
            <div class="hb-version-line"><span>${escape(words.version(one.version))}</span>${tags.map((tag) => `<span class="tag">${escape(tag)}</span>`).join("")}</div>
            <div class="hb-version-by">${escape(words.changed(seams.writer(one.author), seams.ago(new Date(one.author.at))))}</div>
            <div class="hb-version-go">${shown ? "" : `<button class="text-button" type="button" data-look="${one.version}">${escape(words.look)}</button>`}${
              one === latest ? "" : `<button class="text-button" type="button" data-bring="${one.version}">${escape(words.restore)}</button>`
            }</div>
          </li>`;
        })
        .join("")}</ol>
      <footer class="sheet-foot"><span class="hb-versions-acts">${latest && !latest.retired ? `<button class="text-button danger" type="button" data-retire>${escape(words.retire)}</button>` : ""}${latest ? `<button class="text-button danger" type="button" data-remove>${escape(words.remove)}</button>` : ""}</span><button class="sheet-go sheet-close" type="button">${escape(this.close)}</button></footer>`;
    sheet.body.onsubmit = (event) => event.preventDefault();
    sheet.body.onclick = (event) => {
      const target = event.target as HTMLElement;
      const look = target.closest<HTMLElement>("[data-look]")?.dataset.look;
      const bring = target.closest<HTMLElement>("[data-bring]")?.dataset.bring;
      const retire = !!target.closest("[data-retire]");
      const remove = !!target.closest("[data-remove]");
      if (look === undefined && bring === undefined && !retire && !remove) return;
      sheet.close();
      if (look !== undefined) seams.look(Number(look) === latest?.version ? null : Number(look));
      else if (bring !== undefined) seams.restore(Number(bring));
      else if (latest && retire) seams.retire(latest.version);
      else if (latest) seams.remove(latest.version);
    };
    sheet.show();
  }

  /** Shut with the page that opened it. */
  leave(): void {
    this.sheet.close();
  }
}
