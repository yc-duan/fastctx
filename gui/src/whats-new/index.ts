import { compareVersions } from "../world/updates";
import { present } from "./carousel";
import release from "./release.json";

/** The highest version opened by this app, independent of accounts, hubs,
 *  the bundled command and the device's installed service. */
const OPENED = "fastctx.appVersion";
const valid = (text: string | null): text is string => !!text && /^\d+\.\d+\.\d+(?:-beta\.\d+)?$/.test(text);

export function available(version: string): boolean {
  return version === release.version && release.pages.length > 0;
}

function remember(version: string): void {
  const highest = localStorage.getItem(OPENED);
  if (!valid(highest) || compareVersions(version, highest) > 0) localStorage.setItem(OPENED, version);
}

let stopWaiting: (() => void) | undefined;

/** An explicit visit also satisfies a pending introduction for this version. */
export function showHighlights(version: string, preview = false): void {
  if (!available(version)) return;
  stopWaiting?.();
  present();
  if (!preview) {
    try {
      remember(version);
    } catch {
      // Manual reading also works with storage disabled.
    }
  }
}

/** Start only in the main window, after language selection and the first page.
 *  The desktop installer can supply a prior version on the first supported upgrade. */
export function afterUpgrade(version: string, from: string | null, occupied: () => boolean): void {
  if (!valid(version)) return;
  try {
    const stored = localStorage.getItem(OPENED);
    const previous = valid(stored) ? stored : from;
    if (!valid(previous) || compareVersions(version, previous) <= 0 || !available(version)) {
      remember(version);
      return;
    }
    // Keep the installer evidence if the app is closed before the dialog can open.
    if (stored !== previous) localStorage.setItem(OPENED, previous);
  } catch {
    return;
  }

  stopWaiting?.();
  let timeout = 0;
  const events = ["focus", "blur", "visibilitychange", "hashchange", "close", "pointerdown", "pointerup", "pointercancel", "keydown", "input", "wheel"];
  const stop = () => {
    clearTimeout(timeout);
    for (const event of events) window.removeEventListener(event, schedule, true);
    window.removeEventListener("storage", changed);
    stopWaiting = undefined;
  };
  const changed = (event: StorageEvent) => {
    if (event.key === OPENED && valid(event.newValue) && compareVersions(event.newValue, version) >= 0) stop();
  };
  const blocked = () => document.hidden || !document.hasFocus() || occupied()
    || !!document.querySelector("dialog[open], [aria-modal=true]:not([hidden])")
    || !!document.activeElement?.matches("input, textarea, [contenteditable=true]");
  const open = () => {
    if (stopWaiting !== stop || blocked()) return;
    try {
      const current = localStorage.getItem(OPENED);
      if (!valid(current) || compareVersions(version, current) <= 0) return stop();
      showHighlights(version);
    } catch {
      stop();
    }
  };
  function schedule(event?: Event): void {
    clearTimeout(timeout);
    if (event?.type === "pointerdown" || document.hidden) return;
    timeout = window.setTimeout(() => {
      if (blocked()) return;
      // Auxiliary windows do not run this entry point. Serialize main windows
      // sharing an origin when the browser supports Web Locks.
      if (navigator.locks) void navigator.locks.request(OPENED, open).catch(open);
      else open();
    }, 650);
  }
  stopWaiting = stop;
  for (const event of events) window.addEventListener(event, schedule, { capture: true, passive: true });
  window.addEventListener("storage", changed);
  schedule();
}
