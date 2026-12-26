import type { Computer, DesktopIssue } from "../../world/computer-use";
import type { Conversation } from "../conversation";
import type { Say } from "./guide";

export function status(issue: DesktopIssue, say: Say): string {
  switch (issue) {
    case "offline": return say("离线", "Offline");
    case "disabled": return say("已停用", "Disabled");
    case "older": return say("需更新", "Update required");
    case "windows_only": return say("不支持", "Unsupported");
    case "not_installed": return say("未安装 ChatGPT", "Install ChatGPT");
    case "sign_in": return say("需登录", "Sign in");
    case "start_app": return say("请打开 ChatGPT", "Open ChatGPT");
    case "enable": return say("需开启 Any App", "Enable Any App");
    case "locked": return say("需解锁", "Unlock");
    case "busy": return say("使用中", "Busy");
    default: return say("未能核实", "Not verified");
  }
}

/** Only check visible rows while the user is looking at the device list. These
 * checks never reserve an interactive desktop or read window titles. */
export class Setup {
  private observer: IntersectionObserver;
  private visible = new Set<HTMLElement>();
  private running = 0;
  private closed = false;

  constructor(
    private readonly conversation: Conversation,
    private readonly computers: Computer[],
    private readonly say: Say,
    area: HTMLElement,
  ) {
    this.observer = new IntersectionObserver(entries => {
      for (const entry of entries) {
        const row = entry.target as HTMLElement;
        if (entry.isIntersecting) this.visible.add(row);
        else this.visible.delete(row);
      }
      this.next();
    }, { root: area });
    for (const row of area.querySelectorAll<HTMLElement>("[data-device]")) {
      const computer = computers[Number(row.dataset.device)];
      if (computer?.online && computer.supported) this.observer.observe(row);
    }
  }

  close(): void {
    this.closed = true;
    this.observer.disconnect();
    this.visible.clear();
  }

  private next(): void {
    while (!this.closed && this.visible.size && this.running < 2) {
      const row = this.visible.values().next().value!;
      this.visible.delete(row);
      this.observer.unobserve(row);
      this.running++;
      void this.check(row).finally(() => {
        this.running--;
        this.next();
      });
    }
  }

  async check(row: HTMLElement): Promise<void> {
    const machine = this.computers[Number(row.dataset.device)]?.name;
    if (!machine) return;
    const control = row.querySelector<HTMLButtonElement>("button")!;
    control.disabled = true;
    const label = row.querySelector("small")!;
    label.textContent = this.say("检查中…", "Checking…");
    let issue: DesktopIssue | null = "unavailable";
    try {
      const result = await this.conversation.desktop({ do: "setup", machine });
      if (result?.state === "configured") issue = null;
      else if (result?.state === "unavailable") issue = result.reason;
    } catch { /* A failed check is not evidence that the switch is on. */ }
    if (this.closed || !row.isConnected) return;
    label.textContent = issue ? status(issue, this.say) : this.say("可用", "Available");
    const known = !issue || ["disabled", "not_installed", "sign_in", "start_app", "enable", "locked", "busy"].includes(issue);
    control.disabled = !known;
    control.hidden = !known;
    if (known) control.setAttribute("aria-checked", String(issue !== "disabled"));
  }
}
