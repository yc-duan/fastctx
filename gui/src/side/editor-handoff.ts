// Moving a plan between windows must not submit the draft, expose it in
// the window URL, or overwrite edits made after a failed handoff.
import type { PlanPage } from "../plan/panel";
import type { EditorHandoff } from "./board";

export class EditorLink {
  private lent: EditorHandoff | null = null;
  private ready = false;

  constructor(private readonly page: PlanPage, private readonly incoming?: EditorHandoff) {}

  firstPlan(): void {
    if (this.ready) return;
    this.ready = true;
    if (this.incoming?.draft) this.page.restore(this.incoming.draft);
  }

  offer(): EditorHandoff {
    this.lent = { ticket: crypto.randomUUID(), draft: this.page.draft() };
    return this.lent;
  }

  takeBack(): EditorHandoff | undefined {
    if (!this.incoming || !this.ready) return this.incoming;
    return { ticket: this.incoming.ticket, draft: this.page.draft() };
  }

  accept(returned: EditorHandoff): void {
    if (!this.lent || returned.ticket !== this.lent.ticket) return;
    const sent = this.lent.draft;
    this.lent = null;
    const current = this.page.draft();
    if (current?.text !== sent?.text || current?.version !== sent?.version) return;
    this.page.restore(returned.draft);
  }
}
