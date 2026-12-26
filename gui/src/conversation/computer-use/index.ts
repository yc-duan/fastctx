import { Sheet } from "../../app/confirm";
import type { Computer } from "../../world/computer-use";
import type { Conversation } from "../conversation";
import { escape } from "../prose";
import { glyph } from "../glyphs";
import { guidance, illustration, monitor, reason, type Say } from "./guide";
import { Setup } from "./setup";
import "./style.css";

export class ComputerUse {
  private readonly sheet = new Sheet("cua-sheet", true);
  private readonly say: Say;
  private readonly events = new AbortController();
  private readonly area: HTMLElement;
  private readonly note: HTMLElement;
  private devices: Computer[] = [];
  private setup: Setup | null = null;
  private machine = "";
  private revision: number | null = null;
  private serial = 0;
  private suspended = false;
  private writing = false;
  private refreshAfter = false;
  private retry = 0;
  private failures = 0;

  static button(english: boolean): string {
    const label = english ? "Computer Use" : "操作电脑";
    return `<button type="button" class="icon-button cua-toggle" aria-haspopup="dialog" title="${label}" aria-label="${label}">${monitor}<span>${label}</span></button>`;
  }

  constructor(private readonly button: HTMLButtonElement, private readonly conversation: Conversation, english: boolean) {
    this.say = (zh, en) => english ? en : zh;
    const { say, sheet } = this;
    const heading = say("操作电脑", "Computer Use");
    sheet.dialog.setAttribute("aria-label", heading);
    sheet.body.innerHTML = sheet.head(heading, say("关闭", "Close")) +
      `<div class="cua-area"></div><div class="cua-note" role="status"></div>
      <footer class="cua-foot"><span>${say("仅限本人的 Windows 电脑", "Your Windows computers only")}</span>
      <button class="text-button" type="button" data-cua="reload">${glyph("reread", 17)}${say("刷新", "Refresh")}</button></footer>`;
    this.area = sheet.body.querySelector(".cua-area")!;
    this.note = sheet.body.querySelector(".cua-note")!;
    const signal = this.events.signal;
    sheet.body.addEventListener("click", event => {
      const control = (event.target as Element).closest<HTMLButtonElement>("button");
      if (!control || control.disabled || this.writing) return;
      if (control.dataset.cua === "reload") void this.refresh();
      const row = control.closest<HTMLElement>("[data-device]");
      if (!row) return;
      const device = this.devices[Number(row.dataset.device)];
      if (device?.online && device.supported) {
        void this.set(device.name, control.getAttribute("aria-checked") !== "true", row);
      }
    }, { signal });
    sheet.dialog.addEventListener("close", () => {
      if (sheet.dialog.open) return;
      this.setup?.close();
      this.setup = null;
      this.area.replaceChildren();
      this.note.textContent = "";
    }, { signal });
    button.addEventListener("click", () => {
      if (this.machine) {
        void this.set(this.machine, false);
        return;
      }
      sheet.show();
      void this.refresh();
    }, { signal });
    const visible = () => {
      if (sheet.dialog.open || this.revision !== null) void this.refresh();
    };
    window.addEventListener("focus", visible, { signal });
    document.addEventListener("visibilitychange", visible, { signal });
  }

  changed(active: boolean, revision = 0): void {
    const next = active ? revision : null;
    if (this.revision === next) return;
    this.revision = next;
    this.failures = 0;
    this.serial++;
    this.indicate("");
    if (active || this.sheet.dialog.open) void this.refresh();
  }

  visible(shown: boolean): void {
    this.suspended = !shown;
    if (!shown) {
      this.setup?.close();
      clearTimeout(this.retry);
    } else if (this.revision !== null || this.sheet.dialog.open) void this.refresh();
  }

  dispose(): void {
    this.events.abort();
    this.setup?.close();
    clearTimeout(this.retry);
    this.serial++;
    this.sheet.dismiss();
  }

  private indicate(machine: string): void {
    this.machine = machine;
    const { button, say } = this;
    const label = machine ? say("停用操作", "Disable access") : say("操作电脑", "Computer Use");
    button.title = machine ? say(`停用 ${machine} 的电脑操作`, `Disable Computer Use on ${machine}`) : label;
    button.setAttribute("aria-label", button.title);
    if (machine) button.removeAttribute("aria-haspopup");
    else button.setAttribute("aria-haspopup", "dialog");
    button.classList.toggle("cua-live", !!machine);
    button.innerHTML = (machine ? glyph("stop", 22) : monitor) + `<span>${label}</span>`;
  }

  private async refresh(): Promise<void> {
    if (this.suspended || document.hidden || this.events.signal.aborted) return;
    if (this.writing) { this.refreshAfter = true; return; }
    const { sheet, say } = this;
    const token = ++this.serial;
    clearTimeout(this.retry);
    if (sheet.dialog.open) this.note.textContent = say("正在读取电脑列表…", "Checking your computers…");
    try {
      const result = await this.conversation.desktop({ do: "read" });
      if (token !== this.serial || this.suspended) return;
      if (result?.state === "panel") {
        this.failures = 0;
        this.indicate(result.active?.machine ?? "");
        this.devices = result.computers;
        if (sheet.dialog.open) this.list();
      } else {
        this.indicate("");
        if (sheet.dialog.open) this.unavailable(result?.state === "unavailable" ? reason(result.reason, say) : say("对话未连接。", "Conversation not connected."));
      }
    } catch {
      if (token !== this.serial) return;
      if (sheet.dialog.open) this.unavailable(say("无法读取电脑列表，请刷新。", "Could not load the device list. Refresh to try again."));
      if (this.revision !== null && this.failures < 6) {
        this.retry = window.setTimeout(() => void this.refresh(), Math.min(10000, 600 * 2 ** this.failures++));
      }
    }
  }

  private async set(machine: string, enabled: boolean, row?: HTMLElement): Promise<void> {
    if (this.writing) return;
    this.writing = true;
    this.button.disabled = true;
    this.serial++;
    const { say, sheet } = this;
    const control = row?.querySelector<HTMLButtonElement>("button");
    if (control) control.disabled = true;
    this.note.textContent = say("正在保存…", "Saving…");
    let error = "";
    try {
      const answer = await this.conversation.desktop({ do: "access", machine, enabled });
      if (this.events.signal.aborted) return;
      if (answer?.state === "updated" && answer.enabled === enabled) {
        if (!enabled && this.machine === machine) this.indicate("");
        this.note.textContent = "";
        if (control) control.setAttribute("aria-checked", String(enabled));
        if (row) await this.setup?.check(row);
      } else {
        error = answer?.state === "unavailable" ? reason(answer.reason, say) : say("未收到电脑确认。", "No confirmation from the computer.");
      }
    } catch {
      error = say("未收到确认。请在目标电脑按 Ctrl + Alt + F9 停止操作。", "No confirmation. Press Ctrl + Alt + F9 on the computer to stop control.");
    } finally {
      this.writing = false;
      this.button.disabled = false;
      if (!this.events.signal.aborted && error) {
        if (control) control.disabled = false;
        if (!sheet.dialog.open) sheet.show();
        this.note.textContent = error;
      }
      if (this.refreshAfter) {
        this.refreshAfter = false;
        if (!error) void this.refresh();
      }
    }
  }

  private unavailable(message: string): void {
    this.setup?.close();
    this.area.innerHTML = `<p class="cua-copy">${escape(message)}</p>${guidance(this.say)}`;
    this.note.textContent = "";
  }

  private list(): void {
    const { say, area } = this;
    const prior = area.scrollTop;
    const expanded = area.querySelector("details")?.open;
    this.setup?.close();
    const rows = this.devices.map((d, i) => {
      const label = !d.online ? say("离线", "Offline") : !d.supported ? say("需更新", "Update required") : say("检查中…", "Checking…");
      return `<div class="cua-row" data-device="${i}">${glyph("machine", 24)}
        <div><bdi>${escape(d.name)}</bdi><small>${label}</small></div>
        <button type="button" class="cua-switch" role="switch" aria-label="${escape(d.name)}" aria-checked="false" hidden disabled>
          <span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span>
        </button></div>`;
    }).join("");
    area.innerHTML = `<div class="cua-intro">${illustration()}<div>
      <h3>${say("电脑访问权限", "Computer access")}</h3>
      <p>${say("电脑操作默认开启。Codex 按任务选择电脑，在前台操作应用。", "Access is on by default. Codex chooses a PC and uses apps in the foreground.")}</p>
      </div></div>
      <div class="cua-options">${rows || `<p class="cua-copy">${say("未找到本人的 Windows 电脑。", "No Windows computers found for this account.")}</p>`}</div>
      <p class="cua-copy">${say("应用名称、窗口标题和画面会发送给模型。停用后，本账号的所有对话都无法操作该电脑。", "App names, window titles and screen contents go to the model. Turning off a PC here blocks access from all your conversations.")}</p>
      ${guidance(say)}`;
    this.note.textContent = "";
    area.querySelector("details")!.open = expanded ?? !rows;
    area.scrollTop = prior;
    this.setup = new Setup(this.conversation, this.devices, say, area);
  }
}
