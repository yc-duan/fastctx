import type { KeptWords } from "./model";

/** Only coordinates travel with the live snapshot. The conversation
 *  takes over these notices when the agent receives them. */
export class FailedDeliveries {
  private readonly root = document.createElement("details");
  private readonly label = document.createElement("summary");
  private readonly list = document.createElement("ul");
  private shown = "";

  constructor(dock: HTMLElement, private readonly english: boolean) {
    this.root.className = "delivery-problems";
    this.root.hidden = true;
    this.root.append(this.label, this.list);
    dock.prepend(this.root);
  }

  show(entries: readonly KeptWords[]): void {
    const stamp = entries.map(entry => entry.id).join(" ");
    if (stamp === this.shown) return;
    this.shown = stamp;
    this.root.hidden = !entries.length;
    if (!entries.length) {
      this.root.open = false;
      this.list.replaceChildren();
      return;
    }
    const count = entries.length;
    this.label.textContent = this.english
      ? `${count} delivery ${count === 1 ? "issue" : "issues"} pending for the next turn`
      : `${count} 条远端通知未送达，将在下一轮告知智能体`;
    this.list.replaceChildren(...entries.map(({ undelivered }) => {
      const row = document.createElement("li");
      const job = undelivered?.job;
      const when = new Date(undelivered!.at).toLocaleString(this.english ? "en" : "zh-CN");
      const what = job
        ? this.english ? `Could not receive the result of ${job[1]} on ${job[0]}` : `${job[0]} 上的作业 ${job[1]} 结果无法送达`
        : this.english ? "A remote notification could not be delivered" : "远端通知未能送达";
      row.textContent = `${when}　${what}`;
      return row;
    }));
  }
}
