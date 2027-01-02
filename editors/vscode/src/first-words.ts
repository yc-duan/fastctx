import { randomUUID } from "node:crypto";
import type { Location } from "../../../gui/src/world/editor-api.js" with { "resolution-mode": "import" };

export type Endpoint = {
  location(): Location | undefined;
  epoch(): number;
  send(message: object): Thenable<boolean>;
};

function at(a: Location | undefined, b: Location): boolean {
  return a?.route === b.route && a.hub === b.hub;
}

/** One explicit transition, confined to a single editor window. Ask for
 * first words only after both views agree on the destination. Neither the
 * extension's persisted state nor the route contains a draft. */
export class FirstWords {
  private next?: { source: Endpoint; target: Endpoint; where: Location; epoch: number; ticket: string; due: number; stage: "ready" | "offer" | "accept" };

  follow(source: Endpoint, target: Endpoint) {
    this.cancel();
    const where = source.location();
    if (!where || !/^#\/new(?:\/|$)/.test(where.route)) return;
    this.next = { source, target, where, epoch: source.epoch(), ticket: randomUUID(), due: Date.now() + 15_000, stage: "ready" };
  }

  cancel() {
    delete this.next;
  }

  arrived(view: Endpoint, where: Location | undefined) {
    const job = this.next;
    if (!job || job.target !== view || job.stage !== "ready" || !at(where, job.where)) return;
    if (!this.valid(job)) return this.cancel();
    job.stage = "offer";
    void job.source.send({ event: "first", action: "offer", ticket: job.ticket, epoch: job.epoch });
  }

  reply(view: Endpoint, message: Record<string, unknown>) {
    const job = this.next;
    if (!job || message.ticket !== job.ticket) return;
    if (!this.valid(job)) return this.cancel();
    const { source, target, ticket } = job;
    if (view === source && job.stage === "offer") {
      if (!message.words) return this.cancel();
      job.stage = "accept";
      void target.send({ event: "first", action: "accept", words: message.words, ticket, epoch: target.epoch() });
    } else if (view === target && job.stage === "accept") {
      this.cancel();
      if (message.accepted === true) void source.send({ event: "first", action: "moved", ticket, epoch: source.epoch() });
    }
  }

  private valid(job: NonNullable<FirstWords["next"]>) {
    return job.due > Date.now() && job.epoch === job.source.epoch() &&
      at(job.source.location(), job.where) && at(job.target.location(), job.where);
  }
}
