// The same device preference applies to new, active and queued messages.
import { signal } from "./app/signals";
import { composing } from "./typing";
import { inEditor } from "./world/editor";

const KEY = "composer.sendKey";
export type SendKey = "enter" | "modified";

function read(): SendKey {
  try {
    return localStorage.getItem(KEY) === "modified" ? "modified" : "enter";
  } catch {
    return "enter";
  }
}

export const sendKey = signal<SendKey>(read());

export function chooseSendKey(next: SendKey): void {
  sendKey.set(next);
  if (inEditor()) window.dispatchEvent(new CustomEvent("fastctx-choose", { detail: { key: "sendKey", value: next } }));
  try {
    localStorage.setItem(KEY, next);
  } catch {
    // The preference remains active in this window.
  }
}

if (typeof window !== "undefined") {
  window.addEventListener("fastctx-preferences", () => sendKey.set(read()));
  window.addEventListener("storage", (event) => {
    if (event.key === KEY || event.key === null) sendKey.set(read());
  });
}

/** A software keyboard's Return always inserts a line. Keep modified
 *  Return available to an attached keyboard on a touch device. */
export function sends(event: KeyboardEvent): boolean {
  if (event.key !== "Enter" || event.defaultPrevented || event.shiftKey || event.altKey || composing(event)) return false;
  if (event.ctrlKey || event.metaKey) return true;
  // An editor webview may advertise a coarse pointer on a desktop.
  const physical = inEditor() || !matchMedia("(pointer: coarse)").matches;
  return sendKey.peek() === "enter" && physical;
}
