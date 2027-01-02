import { inEditor } from "./editor";

// A retained VS Code webview may report a visible document even while its
// tab or view is hidden. Keep it mounted without treating it as a reader.
let covered = false;
export const pageHidden = () => covered || document.hidden;

export function editorVisibility(visible: boolean): void {
  if (covered === !visible) return;
  covered = !visible;
  document.documentElement.toggleAttribute("data-view-hidden", covered);
  document.dispatchEvent(new Event("fastctx-visibility"));
}

/** Keep a warm watch through quick tab switches. A long absence releases
 * the timeline, not the user's shared draft or the account watcher. */
export function restWhileHidden(park: () => void, resume: () => void): () => void {
  if (!inEditor()) return () => {};
  let timer = 0;
  let resting = false;
  const update = () => {
    clearTimeout(timer);
    if (covered) {
      timer = window.setTimeout(() => {
        resting = true;
        park();
      }, 6000);
    } else if (resting) {
      resting = false;
      resume();
    }
  };
  document.addEventListener("fastctx-visibility", update);
  update();
  return () => {
    clearTimeout(timer);
    document.removeEventListener("fastctx-visibility", update);
  };
}
