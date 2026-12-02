// The archive of a conversation Claude's safety classifier stopped, read by
// a holder of its machine (`agent-pause-risk-control`): the
// turn the event was in, the five before it and the one after, drawn as the
// page draws a conversation, with nothing to say to it. Read from the
// archive's machine as the sheet opens, and kept nowhere.

import { Conversation } from "../conversation/conversation";
import { ConversationView } from "../conversation/view";
import type { Words } from "../words";
import type { MachineName } from "../world/events";
import type { ArchiveRead } from "../world/risk";
import { Sheet } from "./confirm";
import { detailOf } from "./problem";
import type { RiskWords } from "./risk-words";
import { sayWaiting } from "./waiting";

/** How long apart an archive still being made is read again: at first, and
 *  at most, the wait doubling every `AGAIN_DOUBLES` readings. Making one can
 *  wait an hour for the event's own records. */
const AGAIN_MS = 5000;
const AGAIN_MOST_MS = 30000;
const AGAIN_DOUBLES = 12;

export interface ArchiveOpening {
  /** The conversation, as the reader knows it. */
  name: string;
  /** The machine it lived on, and the one this interface runs on. */
  machine: MachineName;
  here: MachineName;
  read(): Promise<ArchiveRead>;
}

export class ArchiveSheet {
  private readonly sheet = new Sheet("archive-sheet", true);
  private view: ConversationView | null = null;
  private reading = 0;

  constructor(
    private readonly words: RiskWords["archive"],
    private readonly talk: Words,
    private readonly english: boolean,
  ) {
    this.sheet.dialog.addEventListener("close", () => {
      this.reading += 1;
      this.view?.destroy();
      this.view = null;
    });
  }

  async open(opening: ArchiveOpening): Promise<void> {
    const { sheet, words } = this;
    this.view?.destroy();
    this.view = null;
    sheet.body.innerHTML = `${sheet.head(`${words.title}　${opening.name}`, words.close)}
      <p class="archive-note"></p>
      <div class="archive-scroll scroller"><div class="archive-transcript conversation"></div></div>`;
    const note = sheet.body.querySelector<HTMLElement>(".archive-note")!;
    sayWaiting(note, words.reading);
    sheet.show();
    const reading = ++this.reading;
    // An archive still being made is read again, a while apart, as long as
    // the sheet stays open.
    for (let tries = 0; ; tries += 1) {
      let read: ArchiveRead;
      try {
        read = await opening.read();
      } catch (error) {
        if (reading !== this.reading) return;
        note.textContent = words.unreadable;
        note.title = detailOf(error);
        return;
      }
      if (reading !== this.reading) return;
      if (!(read.short ?? []).some((reason) => reason.kind === "making")) {
        this.show(opening, read, note);
        return;
      }
      note.textContent = words.making;
      const wait = Math.min(AGAIN_MOST_MS, AGAIN_MS * 2 ** Math.floor(tries / AGAIN_DOUBLES));
      await new Promise((resolve) => setTimeout(resolve, wait));
      if (reading !== this.reading) return;
    }
  }

  /** Draws what was read: where the event's own record was not found,
   *  only why. */
  private show(opening: ArchiveOpening, read: ArchiveRead, note: HTMLElement): void {
    const { sheet, words } = this;
    const said: string[] = [];
    if (!read.found) {
      if (read.short?.length) said.push(words.short(read.short));
      said.push(words.notFound);
      note.textContent = said.join(" ");
      return;
    }
    said.push(words.shown(read.earlier, read.later));
    if (read.cut) said.push(words.cut);
    if (!read.whole) said.push(words.short(read.short ?? []));
    note.textContent = said.join(" ");
    const conversation = new Conversation();
    const scroller = sheet.body.querySelector<HTMLElement>(".archive-scroll")!;
    this.view = new ConversationView(sheet.body.querySelector<HTMLElement>(".archive-transcript")!, conversation, {
      words: this.talk,
      english: this.english,
      here: opening.here,
      residentMachine: opening.machine,
      scroller,
      nested: true,
      reading: () => {},
      following: () => false,
    });
    conversation.history(read.events);
    this.view.update(true);
  }
}
