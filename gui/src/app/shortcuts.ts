import { escape } from "../conversation/prose";
import { chooseSendKey, sendKey } from "../send-key";
import { effect } from "./signals";
import { inEditor } from "../world/editor";
import type { SettingsWords } from "./words";

export function shortcuts(root: HTMLElement, words: SettingsWords): () => void {
  const mac = document.documentElement.dataset.frame === "macos" || /Mac/.test(navigator.platform);
  const modified = mac ? "⌘+Enter" : "Ctrl+Enter";
  // These combinations belong to VS Code, including the chord prefix.
  const available = words.keyList.filter(([key]) => !inEditor() || !["Ctrl+K", "Ctrl+B", "Ctrl+N"].includes(key));
  root.innerHTML = `
    <fieldset class="st-choice st-send-key">
      <legend>${escape(words.sendKey)}</legend>
      <div>
        <label><input type="radio" name="send-key" value="enter"><span>Enter</span></label>
        <label><input type="radio" name="send-key" value="modified"><span>${modified}</span></label>
      </div>
      <span class="st-explain" aria-live="polite"></span>
    </fieldset>
    <dl class="facts keys">${available.map(([keys, what]) =>
      `<dt>${(mac ? keys.replace(/^Ctrl\+/, "⌘+") : keys).split(" ").map((key) => `<kbd>${escape(key)}</kbd>`).join(" ")}</dt><dd>${escape(what)}</dd>`,
    ).join("")}</dl>`;
  root.addEventListener("change", (event) => {
    const option = event.target;
    if (option instanceof HTMLInputElement && option.checked && (option.value === "enter" || option.value === "modified")) {
      chooseSendKey(option.value);
    }
  });
  const label = root.querySelector<HTMLElement>(".st-explain")!;
  return effect(() => {
    const mode = sendKey.get();
    root.querySelector<HTMLInputElement>(`input[value="${mode}"]`)!.checked = true;
    label.textContent = words.newLine(mode === "enter" ? "Shift+Enter" : "Enter");
  });
}
