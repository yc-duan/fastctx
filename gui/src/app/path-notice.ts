// Shown once, at start, when a terminal or Codex finds another fastctx first
// on its PATH: typing `fastctx` there does not reach this computer's World,
// and an old release's unapply would delete the whole .fastctx. The settings
// row keeps saying it afterwards.

import { escape } from "../conversation/prose";
import { sameBuild, type RenewalStatus } from "../world/renewal";
import { Sheet } from "./confirm";
import { detailOf } from "./problem";
import { pathFacts, pathSignature } from "./path-facts";
import type { SettingsWords } from "./words";

const SEEN = "path-notice";

export function showPathNotice(status: RenewalStatus, words: SettingsWords, close: string, repair: () => Promise<void>): void {
  // A package manager may put this very executable in another directory.
  // Keep those paths in settings, without interrupting a clean launch.
  const placed = status.installed ?? status.client;
  const commands = status.commands?.filter(c => c.legacy_unapply || !placed?.digest || !sameBuild(c.build, placed)) ?? [];
  const facts = pathFacts(commands, words);
  if (!facts.length) {
    // A conflict that was resolved and later returned is a new incident.
    try { localStorage.removeItem(SEEN); } catch { /* Storage is optional. */ }
    return;
  }
  const signature = pathSignature(facts);
  try {
    if (localStorage.getItem(SEEN) === signature) return;
  } catch {
    // Without storage the notice is shown each time; nothing else depends on it.
  }
  const sheet = new Sheet("confirm-sheet path-sheet");
  const rows = facts
    .map((fact) => `<li class="path-row" title="${escape(fact.detail)}"><span>${escape(fact.heading)}</span><code>${escape(fact.detail.split("\n")[0] ?? "")}</code></li>`)
    .join("");
  const legacy = facts.some((fact) => fact.legacy);
  const unverified = commands.some(c => !c.build && c.path !== "fastctx" && !c.is_world);
  const versions = new Set(commands.flatMap(c => c.legacy_unapply && c.build ? [c.build.version] : []));
  const list = `<ul class="path-rows">${rows}</ul>`;
  const paths = legacy ? `<p class="choice-margin choice-warn">${escape(words.pathLegacy)}</p>
      <details><summary>${escape(words.pathSources([...versions].join(", ")))}</summary>${list}</details>` : list;
  sheet.body.innerHTML = `${sheet.head(legacy ? words.pathLegacyTitle : words.pathTitle, close)}
    <div class="scroller path-body">
      ${paths}
      <div class="path-response">
        <div class="path-next" role="status">${escape(legacy ? words.pathRepair : unverified ? words.pathUnverified : words.checkPath)}</div>
        ${legacy ? `<span aria-hidden="true">${escape(words.checkPath)}</span>` : ""}
      </div>
    </div>
    <footer class="sheet-foot">
      ${legacy ? `<button class="text-button sheet-close" type="button">${escape(close)}</button>` : "<span></span>"}
      <button class="sheet-go" type="submit"${legacy ? " data-repair" : ""}>${escape(legacy ? words.fixPath : words.pathOk)}</button>
    </footer>`;
  if (legacy) {
    const submit = sheet.body.querySelector<HTMLButtonElement>("[type=submit]")!;
    const response = sheet.body.querySelector<HTMLElement>(".path-next")!;
    sheet.body.onsubmit = async (event) => {
      event.preventDefault();
      if (sheet.busy) return;
      sheet.busy = true;
      for (const button of sheet.body.querySelectorAll("button")) button.disabled = true;
      response.classList.remove("failed");
      response.textContent = words.renewPhase.preparing;
      response.scrollIntoView({ block: "nearest" });
      try {
        await repair();
        response.textContent = words.checkPath;
        submit.textContent = words.pathOk;
        sheet.body.onsubmit = null;
        submit.parentElement?.querySelector(".sheet-close")?.replaceWith(document.createElement("span"));
      } catch (error) {
        const detail = detailOf(error);
        const reason = detail.includes("cannot keep the former command at ") ? words.pathBackup
          : detail.includes("already names another program") ? words.pathBlocked : words.renewFailed(detail);
        if (detail && detail !== reason) {
          response.innerHTML = `<details><summary>${escape(reason)}</summary><code>${escape(detail)}</code></details>`;
        } else {
          response.textContent = reason;
        }
        response.classList.add("failed");
      } finally {
        sheet.busy = false;
        for (const button of sheet.body.querySelectorAll("button")) button.disabled = false;
        submit.focus({ preventScroll: true });
        response.scrollIntoView({ block: "nearest" });
      }
    };
  }
  sheet.dialog.addEventListener("close", () => {
    try {
      localStorage.setItem(SEEN, signature);
    } catch {
      // As above.
    }
  });
  sheet.show();
}
