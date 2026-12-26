// The same device preference applies to new, active and queued messages.
import { signal } from "./app/signals";
import { composing } from "./typing";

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
  try {
    localStorage.setItem(KEY, next);
  } catch {
    // The preference remains active in this window.
  }
}

if (typeof window !== "undefined") {
  window.addEventListener("storage", (event) => {
    if (event.key === KEY || event.key === null) sendKey.set(read());
  });
}

/** A software keyboard's Return always inserts a line. Keep modified
 *  Return available to an attached keyboard on a touch device. */
export function sends(event: KeyboardEvent): boolean {
  if (event.key !== "Enter" || event.defaultPrevented || event.shiftKey || event.altKey || composing(event)) return false;
  if (event.ctrlKey || event.metaKey) return true;
  return sendKey.peek() === "enter" && !matchMedia("(pointer: coarse)").matches;
}
