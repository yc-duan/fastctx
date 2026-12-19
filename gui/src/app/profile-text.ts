// Account-scoped unsaved text is local to the device. A save receipt may
// remove only the exact text submitted, not later typing in another page.

import type { Login } from "../world/accounts";
import { belongs } from "./account-id";
import { loginKey, type AccountChoice } from "./profile-account";

type Field = "prompt.claude" | "prompt.codex" | "subagents" | "collaboration";
const PREFIX = "profile.text:";

export class ProfileText {
  private readonly key: string;
  private readonly legacy: string;

  constructor(choice: AccountChoice, field: Field) {
    this.key = PREFIX + field + ":" + choice.identity();
    this.legacy = `profile.${field}.${loginKey(choice.chosen()!)}`;
  }

  read(): string | null {
    try {
      const kept = localStorage.getItem(this.key);
      if (kept !== null) return kept;
      const older = localStorage.getItem(this.legacy);
      if (older !== null) {
        localStorage.setItem(this.key, older);
        localStorage.removeItem(this.legacy);
      }
      return older;
    } catch {
      return null;
    }
  }

  keep(text: string, saved: string): void {
    try {
      if (text === saved) localStorage.removeItem(this.key);
      else localStorage.setItem(this.key, text);
    } catch {
      // The editor still holds the text when storage is unavailable.
    }
  }

  clear(sent?: string): void {
    try {
      if (sent === undefined || sent === localStorage.getItem(this.key)) localStorage.removeItem(this.key);
    } catch {
      // Local storage can be disabled.
    }
  }
}

export function forgetProfileText(login: Login): void {
  try {
    for (const key of Object.keys(localStorage)) {
      const owned = key.startsWith(PREFIX) && belongs(key.slice(key.indexOf(":", PREFIX.length) + 1), login);
      const old = /^profile\.(prompt\.(claude|codex)|subagents)\./.test(key) && key.endsWith("." + loginKey(login));
      if (owned || old) localStorage.removeItem(key);
    }
    if (localStorage.getItem("profile.account") === loginKey(login)) localStorage.removeItem("profile.account");
  } catch {
    // Local storage can be disabled.
  }
}
