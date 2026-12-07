// Signing an Antigravity login in from this device: the login's machine
// starts the login's own sign-in and gives the link it shows; the account
// is chosen in any browser, and the code the page then shows, or the
// address it landed on, is handed back to that same sign-in. The code goes
// to that machine alone and is kept nowhere: not in this sheet once it
// closes either.

import { escape } from "../conversation/prose";
import { openOutside } from "../world/bridge";
import type { SignIn, SignInStep } from "../world/logins";
import { Sheet } from "./confirm";
import { copyButton, copyFrom } from "./copy-button";

/** What the sheet opens on: the login, and how its machine is asked. */
export interface SignInOpening {
  /** The login, as its line names it. */
  title: string;
  step(step: SignInStep): Promise<SignIn>;
  /** It signed in: the login is read again. */
  done(): void;
}

/** The longest code the machine takes: the address of the page, at most. */
const CODE_MOST = 8 * 1024;

type Stage =
  | { stage: "asking" }
  | { stage: "waiting"; url: string; minutes: number; finishing: boolean; why?: string }
  | { stage: "done"; said: string }
  | { stage: "failed"; why: string };

export class LoginSignInSheet {
  private readonly sheet = new Sheet("device-sheet login-sign-in-sheet");
  private opening: SignInOpening | null = null;
  private stage: Stage = { stage: "asking" };
  /** Which beginning the sheet shows: a later one stands over an earlier. */
  private begun = 0;
  /** The attempt the machine waits with, until it is done or ended. */
  private attempt: string | null = null;

  constructor() {
    this.sheet.body.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
      if (!button || button.disabled) return;
      if (button.dataset.copy !== undefined) void copyFrom(button, "已复制");
      else if (button.hasAttribute("data-open-link") && this.stage.stage === "waiting") void openOutside(this.stage.url).catch(() => {});
      else if (button.hasAttribute("data-finish")) void this.finish();
      else if (button.hasAttribute("data-again")) void this.begin();
      else if (button.hasAttribute("data-done")) this.sheet.close();
    });
    // Enter in the field finishes, and never closes the sheet as a form
    // of a dialog would.
    this.sheet.body.addEventListener("submit", (event) => {
      event.preventDefault();
      void this.finish();
    });
    // Closed, the attempt that waits ends, and what was typed goes with
    // what the sheet drew.
    this.sheet.dialog.addEventListener("close", () => {
      this.begun += 1;
      this.end();
      this.sheet.body.innerHTML = "";
      this.opening = null;
    });
  }

  open(opening: SignInOpening): void {
    this.opening = opening;
    this.sheet.body.innerHTML = "";
    void this.begin();
    this.sheet.show();
  }

  /** Ends the attempt the machine waits with, if there is one. */
  private end(): void {
    const { opening, attempt } = this;
    this.attempt = null;
    if (opening && attempt) void opening.step({ step: "cancel", attempt }).catch(() => {});
  }

  private async begin(): Promise<void> {
    const opening = this.opening;
    if (!opening) return;
    this.end();
    const begun = ++this.begun;
    this.stage = { stage: "asking" };
    this.draw();
    let stage: Stage;
    let attempt: string | null = null;
    try {
      const answer = await opening.step({ step: "begin" });
      if (answer.state === "waiting") attempt = answer.attempt;
      stage =
        answer.state === "waiting"
          ? { stage: "waiting", url: answer.url, minutes: answer.minutes, finishing: false }
          : answer.state === "done"
            ? { stage: "done", said: answer.said }
            : { stage: "failed", why: "登录程序没有给出链接" };
    } catch (error) {
      stage = { stage: "failed", why: error instanceof Error ? error.message : String(error) };
    }
    // Closed or begun again meanwhile: what this beginning started ends.
    if (begun !== this.begun) {
      if (attempt) void opening.step({ step: "cancel", attempt }).catch(() => {});
      return;
    }
    this.attempt = attempt;
    this.stage = stage;
    this.draw();
    this.sheet.body.querySelector<HTMLInputElement>("input[name=code]")?.focus();
  }

  private async finish(): Promise<void> {
    const { opening, stage, attempt } = this;
    if (!opening || stage.stage !== "waiting" || stage.finishing || !attempt) return;
    const field = this.sheet.body.querySelector<HTMLInputElement>("input[name=code]");
    const code = (field?.value ?? "").trim();
    // Measured as the machine measures it: in bytes of UTF-8.
    const bytes = new TextEncoder().encode(code).length;
    const why = !code ? "请粘贴授权码，或登录后到达的页面网址" : bytes > CODE_MOST || /[\r\n]/.test(code) ? "授权码或网址应为一行，且不超过 8192 个字节" : null;
    if (why) {
      this.stage = { ...stage, why };
      this.draw();
      return;
    }
    const begun = this.begun;
    this.stage = { stage: "waiting", url: stage.url, minutes: stage.minutes, finishing: true };
    this.sheet.busy = true;
    this.draw();
    let next: Stage;
    try {
      const answer = await opening.step({ step: "finish", code, attempt });
      next = answer.state === "done" ? { stage: "done", said: answer.said } : { stage: "failed", why: "登录没有完成" };
    } catch (error) {
      next = { stage: "failed", why: error instanceof Error ? error.message : String(error) };
    }
    this.sheet.busy = false;
    if (begun !== this.begun) return;
    // Signed in, the machine waits with this attempt no longer. Otherwise it
    // may still, as when the finish never reached it: closing, or beginning
    // again, ends it, and ending one that is gone does nothing.
    if (next.stage === "done") this.attempt = null;
    this.stage = next;
    this.draw();
    if (next.stage === "done") opening.done();
  }

  private draw(): void {
    const { sheet, opening, stage } = this;
    if (!opening) return;
    const head = sheet.head(`登录　${opening.title}`, "关闭");
    if (stage.stage === "asking") {
      sheet.body.innerHTML = `${head}<p class="si-lead">正在取得登录链接…</p>`;
    } else if (stage.stage === "waiting") {
      const off = stage.finishing ? " disabled" : "";
      const typed = sheet.body.querySelector<HTMLInputElement>("input[name=code]")?.value ?? "";
      sheet.body.innerHTML = `${head}
        <p class="si-lead">在任一设备的浏览器中打开下面的链接，选择 Google 账号。页面随后显示授权码；将授权码，或该页面的网址，粘贴到下方。</p>
        <div class="code-box code-line si-link"><code class="mono" title="${escape(stage.url)}">${escape(stage.url)}</code>${copyButton(stage.url, "复制链接")}</div>
        <button class="quiet-button si-open" type="button" data-open-link>在浏览器中打开</button>
        <label class="field"><span class="field-label">授权码或网址</span><input name="code" class="mono" type="text" autocomplete="off" spellcheck="false" autocapitalize="off"${off}><span class="field-hint">链接 ${stage.minutes} 分钟内有效。授权码只交给这台机器上的登录程序，不予保存。</span></label>
        <p class="sheet-note" role="alert"${stage.why ? "" : " hidden"}>${escape(stage.why ?? "")}</p>
        <footer class="sheet-foot"><span></span><button class="sheet-go" type="button" data-finish${off}>${stage.finishing ? "正在登录…" : "完成登录"}</button></footer>`;
      // What was typed stays while the reader is told what to change in
      // it, and is not shown again once it went to the machine.
      const field = sheet.body.querySelector<HTMLInputElement>("input[name=code]");
      if (field && !stage.finishing) field.value = typed;
    } else if (stage.stage === "done") {
      sheet.body.innerHTML = `${head}
        <p class="si-lead si-done">已登录。</p>
        <p class="field-hint si-said">${escape(stage.said)}</p>
        <footer class="sheet-foot"><span></span><button class="sheet-go" type="button" data-done>完成</button></footer>`;
    } else {
      sheet.body.innerHTML = `${head}
        <p class="sheet-note" role="alert">${escape(stage.why)}</p>
        <footer class="sheet-foot"><span></span><button class="sheet-go" type="button" data-again>重新开始</button></footer>`;
    }
    sheet.anew();
  }
}
