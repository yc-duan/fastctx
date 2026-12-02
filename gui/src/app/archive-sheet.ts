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
    try {
      const read = await opening.read();
      if (reading !== this.reading) return;
      note.textContent = [
        read.found ? null : words.notFound,
        words.shown(read.earlier, read.later),
        read.whole ? null : words.short(read.short ?? []),
      ]
        .filter(Boolean)
        .join(" ");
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
    } catch (error) {
      if (reading !== this.reading) return;
      note.textContent = words.unreadable;
      note.title = detailOf(error);
    }
  }
}
