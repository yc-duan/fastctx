// The interface on an Android phone, beside the page: the phone calls the
// user when an agent starts waiting for them or a conversation they opened
// finishes, and when something goes wrong with a machine or the network,
// even with the app in the background; a tap on that call opens
// the conversation; and the settings say what the phone lets the World do
// in the background and where to change it. Watching who is waiting runs in
// the app's own process, without the page (`src-tauri/src/android`); the
// page gives it the rules and their words, the same as on a computer
// (`presence.ts`), and routes the taps.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { inShell } from "../world/bridge";
import { escape } from "../conversation/prose";
import { t } from "../labels";
import { morph } from "./morph";
import "./phone.css";
import type { Trouble } from "../world/accounts";
import type { Place } from "./places";
import type { PresenceWords } from "./presence";
import type { TroubleWords } from "./trouble-words";
import type { SettingsWords } from "./words";

export const onPhone = (): boolean => inShell() && /Android/i.test(navigator.userAgent);

const call = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(`plugin:android-world|${command}`, args);

interface Rule {
  when: "asked" | "told" | "finished";
  userStartedOnly: boolean;
  /** One title, or one for each thing an agent may ask, or for each way
   *  it tells the user something worth a call. */
  title: string | Record<string, string>;
  /** The body of a turn that compacted the conversation and said nothing else. */
  compacted?: string;
}

const ASKED_FOR = ["answer", "command", "change", "tool", "plan", "form", "other", "waiting"] as const;

/** Gives the phone the rules it calls the user by, in the interface's
 *  words, or turns them off. The same rules as a computer's: an agent that
 *  asks the user something, a colleague that tells them a reply or
 *  something urgent (what can wait is not pushed), and the answer that ends
 *  a turn the user's words began in a conversation opened through the
 *  World. The phone writes the body from the agent's own words, as a
 *  computer does. */
export function configurePhone(words: PresenceWords, enabled: boolean): Promise<void> {
  const who = "{who}";
  const rules: Rule[] = [
    { when: "asked", userStartedOnly: false, title: Object.fromEntries(ASKED_FOR.map((what) => [what, words.asked(who, what)])) },
    { when: "told", userStartedOnly: false, title: { reply: words.finished(who), urgent: words.urgent(who) } },
    { when: "finished", userStartedOnly: true, title: words.finished(who), compacted: words.compacted },
  ];
  return call("configure", { configuration: { enabled, agentNames: { codex: "Codex", claude: "Claude", antigravity: "Antigravity" }, rules, troubles: troubleTemplates(words.troubles) } });
}

/** The words of each kind of trouble as the phone fills them in: a title
 *  and a detail, made from a trouble whose every fact is its place
 *  (`{machine}`, `{count}`, `{seconds}`, `{bound}`, `{used}`, `{version}`),
 *  and the bounds by their plain names. The hub's own near a limit is a
 *  kind of its own. */
function troubleTemplates(words: TroubleWords): { titles: Record<string, string>; details: Record<string, string>; bounds: Record<string, string> } {
  const held = { count: "{count}", seconds: "{seconds}", version: "{version}" } as unknown as Pick<Trouble, "count" | "seconds" | "version">;
  const near = { bound: "{bound}", used: "{used}" } as unknown as NonNullable<Trouble["near"]>;
  const of = (kind: Trouble["kind"], machine: boolean, nearing = false): Trouble => ({ id: 0, at: "", kind, ...held, ...(machine ? { machine: "{machine}" } : {}), ...(nearing ? { near } : {}) });
  const kinds: [string, Trouble][] = [
    ["silent", of("silent", true)],
    ["drops", of("drops", true)],
    ["stuck", of("stuck", true)],
    ["near", of("near", true, true)],
    ["damaged", of("damaged", true)],
    ["violations", of("violations", true)],
    ["other", of("other", true)],
    ["outage", of("outage", false)],
    ["hub", of("hub", false)],
    ["hub_near", of("hub", false, true)],
    ["rollout", of("rollout", false)],
  ];
  return {
    titles: Object.fromEntries(kinds.map(([key, trouble]) => [key, words.title(trouble)])),
    details: Object.fromEntries(kinds.map(([key, trouble]) => [key, words.detail(trouble)])),
    bounds: words.bounds,
  };
}

/** Tells the phone which conversation the page shows, none on another
 *  page: what that one says is not called about while the app is in front
 *  of the user. */
export function tellPhoneViewing(place: Place): Promise<void> {
  const conversation = place.kind === "talk" ? `${place.address.resident}@${place.address.machine}` : "";
  return call("viewing", { conversation });
}

interface Activation {
  id: string;
  route: string;
  action: "open";
  notificationId: string;
}

/** Opens what each tapped call was about, in the order they were tapped,
 *  each told back to the phone once it is open. The phone keeps them across
 *  the app being closed, so a cold start opens the last one too. */
export async function routeActivations(): Promise<void> {
  let draining = false;
  const drain = async () => {
    if (draining) return;
    draining = true;
    try {
      const { deliveries } = await call<{ deliveries: Activation[] }>("pending_activations");
      for (const delivery of deliveries) {
        location.hash = delivery.route;
        await call("acknowledge", { id: delivery.id });
      }
    } finally {
      draining = false;
    }
  };
  await listen("android-world-pending", () => void drain().catch((error: unknown) => console.error("opening a tapped call", error)));
  await drain();
}

export interface PhoneStatus {
  notificationsAllowed: boolean;
  alertChannelAllowed: boolean;
  batteryOptimizationExempt: boolean;
  powerSave: boolean;
  manufacturer: string;
  model: string;
  /** What the phone is called in its own settings, or its maker and model. */
  deviceName: string;
  /** Whether the background connection runs now, and why it could not start. */
  serviceRunning: boolean;
  serviceError: string | null;
  /** The World the phone is in, by its name; none before it joins one. */
  connection: { name: string | null };
  background: {
    vendor: "honor" | "huawei" | "xiaomi" | "other";
    backgroundRestricted: boolean | null;
    /** Whether the maker has a page where an app is let start by itself. */
    hasAutostart: boolean;
    /** How the app's last run ended, where Android keeps it. */
    lastExit: { reason: number; at: number; byUser: boolean } | null;
  };
}

export type Destination = "application" | "battery" | "notifications" | "autostart" | "vendorBattery";

/** What this phone remembers the user said: kept in the page's own storage,
 *  which a private window or a cleared phone may not keep. */
const remembered = (key: string): boolean => {
  try {
    return localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
};
const remember = (key: string): void => {
  try {
    localStorage.setItem(key, "1");
  } catch {
    // Not kept: asked again next time.
  }
};

/** The user said the maker's switches, which no app can read, are set. */
const VENDOR_SET = "phone-vendor-set";

/** Whether the system ended the app's last run in the background while it
 *  was meant to keep its connection: not the user, nor a crash of its own
 *  (`ApplicationExitInfo`: crash 4, native crash 5, not responding 6). */
export function killedInBackground(status: PhoneStatus): boolean {
  const exit = status.background.lastExit;
  return exit !== null && !exit.byUser && ![4, 5, 6].includes(exit.reason);
}

// What keeps the phone online in the background is in the settings, on the
// device's page (`PhoneRow`), and nowhere else: nothing opens over the app
// to walk through it (the user, 2026-11-20: "这个其实没必要啊…放在手机的设置里面
// 不就行了"). A sheet did, as the app came to the front after the system
// ended it in the background, which a Xiaomi does every time, all set.

/** What the settings ask of the phone. */
export interface PhoneSeam {
  status(): Promise<PhoneStatus>;
  /** Asks the user to allow calls, where the system asks. */
  allow(): Promise<unknown>;
  open(destination: Destination): Promise<unknown>;
}

export const phoneSeam: PhoneSeam = {
  status: () => call<PhoneStatus>("status"),
  allow: () => call("request_notifications"),
  open: (destination) => call("settings", { destination }),
};

/** The phone's own settings that decide whether the World can call the
 *  user from the background, as the phone reports them, with the way to
 *  change each. What a phone maker keeps private is not read; it is said
 *  where to find it. */
export class PhoneRow {
  private active = false;
  private sequence = 0;
  private working = false;
  private instructions = false;
  private status: PhoneStatus | null = null;
  private said = "";
  /** What the phone or the World said, for the pointer's rest. */
  private why = "";

  constructor(
    private readonly element: HTMLElement,
    private readonly words: SettingsWords,
    private readonly phone: PhoneSeam,
  ) {
    element.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-phone]");
      if (!button || !this.active || this.working) return;
      const what = button.dataset.phone!;
      if (what === "vendorDone") {
        remember(VENDOR_SET);
        this.instructions = false;
        this.draw();
        this.element.querySelector<HTMLElement>("[data-phone=steps]")?.focus();
      } else if (what === "steps") {
        this.instructions = !this.instructions;
        this.draw();
      } else if (what === "retry") {
        this.ask();
      } else void this.open(what as Destination | "ask");
    });
  }

  /** Only a visible settings pane needs to hear about returning from Android. */
  show(on: boolean): void {
    if (this.active === on) return;
    this.active = on;
    if (on) {
      document.addEventListener("visibilitychange", this.visible);
      this.visible();
    } else {
      document.removeEventListener("visibilitychange", this.visible);
      this.sequence++;
      this.working = false;
    }
  }

  private visible = (): void => {
    if (this.active && !document.hidden) this.ask();
  };

  private async open(what: Destination | "ask"): Promise<void> {
    const current = ++this.sequence;
    this.working = true;
    this.said = "";
    this.draw();
    try {
      if (what === "ask") await this.phone.allow();
      else await this.phone.open(what);
      if (this.sequence === current) {
        this.working = false;
        this.ask();
      }
    } catch (error) {
      if (this.sequence === current) this.failed(error);
    }
  }

  private failed(error: unknown): void {
    this.working = false;
    this.why = error instanceof Error ? error.message : String(error);
    this.said = this.words.notDone(this.why);
    this.draw();
  }

  private ask(): void {
    const current = ++this.sequence;
    this.phone.status().then(
      (status) => {
        if (this.sequence !== current) return;
        this.status = status;
        this.working = false;
        this.why = "";
        this.said = "";
        this.draw();
      },
      (error: unknown) => {
        if (this.sequence === current) this.failed(error);
      },
    );
  }

  private draw(): void {
    const { words, status } = this;
    const button = (what: string, label: string, short = label, attrs = "") =>
      `<button type="button" class="text-button" data-phone="${what}" aria-label="${escape(label)}"${this.working ? " disabled" : ""}${attrs}>${escape(short)}</button>`;
    const rows: string[] = [];
    const row = (label: string, body: string, action = "") => {
      rows.push(`<dt>${escape(label)}</dt><dd${action ? "" : ' class="sd-wide"'}>${body}</dd>${action ? `<dd class="sd-act">${action}</dd>` : ""}`);
    };
    if (status) {
      const issue = status.serviceError ? words.notDone(status.serviceError) : killedInBackground(status) ? words.phoneKilled : "";
      row(words.phoneKeep, `<span>${escape(status.serviceRunning ? words.phoneKeepOn : words.phoneKeepOff)}</span>${
        issue ? `<p class="settings-said">${escape(issue)}</p>` : ""}`);
      const allowed = status.notificationsAllowed && status.alertChannelAllowed;
      row(words.phoneNotices, escape(allowed ? words.phoneNoticesOn : words.phoneNoticesOff),
        allowed ? "" : status.notificationsAllowed
          ? button("notifications", words.phoneOpenNotices, t("设置", "Settings"))
          : button("ask", words.phoneAllow, t("允许", "Allow")));
      row(words.phoneBattery,
        `<span>${escape(status.batteryOptimizationExempt ? words.phoneBatteryOn : words.phoneBatteryOff)}</span>${
          status.powerSave ? `<p class="settings-said">${escape(words.phonePowerSave)}</p>` : ""}`,
        status.batteryOptimizationExempt ? "" : button("battery", words.phoneOpenBattery, t("设置", "Settings")));
      const steps = words.phoneVendor[status.background.vendor];
      if (steps.length) {
        const set = remembered(VENDOR_SET);
        const label = this.instructions ? t("收起", "Hide") : t("查看", "Review");
        row(words.phoneMaker(status.manufacturer),
          set ? escape(words.phoneVendorSet) : t("检查后台权限", "Check background access"),
          button("steps", label, label, ` aria-expanded="${this.instructions}"`));
        if (this.instructions) {
          rows.push(`<dd class="sd-wide phone-guide">
            <ol class="settings-steps">${steps.map((step) => `<li>${escape(step)}</li>`).join("")}</ol>
            <div class="phone-links">
              ${status.background.hasAutostart ? button("autostart", words.phoneAutostart) : ""}
              ${status.background.vendor === "xiaomi" ? button("vendorBattery", words.phoneVendorBattery) : ""}
              ${button("application", words.phoneOpenApp)}
              ${set ? "" : button("vendorDone", words.phoneVendorDone)}
            </div>
          </dd>`);
        }
      }
    }
    if (this.said) row("", `<span role="alert" title="${escape(this.why)}">${escape(this.said)}</span>`, button("retry", t("重试", "Retry")));
    this.element.hidden = !rows.length;
    morph(this.element, rows.join(""));
  }
}
