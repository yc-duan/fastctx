import { bareName } from "../app/store";
import { followPlan } from "../side/plan-live";
import type { Address } from "../world/events";
import { planRead, type PlanAccount, type PlanPage } from "../world/plan";
import { routeOf, type Station } from "./hub-model";

type Entry = {
  key: string;
  address: Address;
  account: PlanAccount | null;
  visible: boolean;
  stop?: (() => void) | undefined;
};

/** Observe plans near the viewport only while the project overview is
 *  showing. Keep the drawing data, never whole plans for the whole project. */
export class ProjectPlans {
  private readonly rows = new Map<Element,Entry>();
  private readonly observer: IntersectionObserver;
  private readonly queue = new Set<() => void>();
  private readonly routes = new Map<string, Station[] | null>();
  private readonly unavailable = new Set<string>();
  private reading = 0;
  private frame = 0;

  constructor(
    private readonly root: HTMLElement,
    private readonly account: (address: Address) => PlanAccount | null,
    private readonly changed: (routes: ReadonlyMap<string, Station[] | null>, failed: ReadonlySet<string>) => void,
  ) {
    this.observer = new IntersectionObserver((changes) => {
      for (const change of changes) {
        const entry = this.rows.get(change.target);
        if (!entry) continue;
        entry.visible = change.isIntersecting;
        this.update(entry);
      }
    }, {root,rootMargin:"128px 0px"});
    document.addEventListener("visibilitychange", this.visible);
  }

  sync(enabled: boolean): void {
    const rows = enabled ? [...this.root.querySelectorAll<HTMLElement>(".ph-row[data-resident]")] : [];
    const remaining = new Set<Element>(rows);
    for (const [element, entry] of this.rows) {
      if (!remaining.has(element)) {
        entry.stop?.();
        this.observer.unobserve(element);
        this.rows.delete(element);
        this.routes.delete(entry.key);
        this.unavailable.delete(entry.key);
      }
    }
    for (const element of rows) {
      const address = { resident:element.dataset.resident!, machine:element.dataset.home! };
      const account = this.account(address);
      const previous = this.rows.get(element);
      if (previous && previous.address.resident === address.resident && previous.address.machine === address.machine &&
        previous.account?.account === account?.account && previous.account?.hub === account?.hub) continue;
      if (previous) {
        previous.stop?.();
        this.routes.delete(previous.key);
        this.unavailable.delete(previous.key);
        this.publish();
      }
      const key = `${address.resident}@${address.machine}`;
      const entry: Entry = {key,address,account,visible:previous?.visible ?? false};
      this.rows.set(element, entry);
      this.observer.observe(element);
      this.update(entry);
    }
  }

  close(): void {
    document.removeEventListener("visibilitychange", this.visible);
    this.observer.disconnect();
    this.sync(false);
    cancelAnimationFrame(this.frame);
  }

  private visible = () => {
    for (const entry of this.rows.values()) this.update(entry);
  };

  private update(entry: Entry): void {
    if (document.hidden || !entry.visible) {
      entry.stop?.();
      entry.stop = undefined;
      return;
    }
    if (entry.stop) return;
    const {key,address,account} = entry;
    let live = true;
    const stop = followPlan(address, account, (page) => {
      this.routes.set(key, routeOf(!page.metadata?.deleted && page.body ? page.body.markdown : null));
      this.publish();
    }, (issue) => {
      if (!!issue === this.unavailable.has(key)) return;
      if (issue) this.unavailable.add(key);
      else this.unavailable.delete(key);
      this.publish();
    }, () => this.read(entry, () => live));
    entry.stop = () => { live = false; stop(); };
  }

  private async read(entry: Entry, live: () => boolean): Promise<PlanPage> {
    if (this.reading >= 4) await new Promise<void>((resolve) => this.queue.add(resolve));
    else this.reading++;
    try {
      if (document.hidden || !entry.visible || !live()) throw new DOMException("The row left the screen", "AbortError");
      const {address, account} = entry;
      return await planRead(address.resident, account, bareName(address.machine));
    } finally {
      const next = this.queue.values().next().value;
      if (next) {
        this.queue.delete(next);
        next();
      } else this.reading--;
    }
  }

  private publish(): void {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.changed(this.routes, this.unavailable);
    });
  }
}
