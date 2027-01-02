import { escape } from "../conversation/prose";
import { picture } from "../film/picture";
import { scale } from "../film/scale";
import { chooseMotion, chosenMotion, motions, type Motion } from "../motion";
import { chooseSize, chooseTheme, chosenSize, chosenTheme, DEFAULT_SIZE, textSizes, themes, type Theme } from "../theme";
import { desktopAvailable } from "../world/desktop";
import { inEditor } from "../world/editor";
import { chooseNotifying, notifying } from "./presence";
import type { SettingsOptions } from "./settings";
import { effect } from "./signals";
import { workbenchShown } from "./workbench-shown";
import "./appearance.css";

const sample = picture("st-sample", 108, 64, (r) => {
  r.block(0, 0, 108, 64, "page", 7);
  r.block(40, 10, 58, 17, "bubble", 6);
  r.layer("st-words", () => r.scribble([48, 19], 40, "ink", undefined, undefined, 2.1));
  r.blot([14, 38], 3.3, "clay");
  r.scribble([24, 38], 66, "ink", undefined, undefined, 2.1);
  r.scribble([24, 49], 42, "graphite", undefined, undefined, 2.1);
});

function swatch(theme: string): string {
  const paper = (name: string) => `<span data-theme="${name}">${sample}</span>`;
  return `<span class="st-swatch">${theme ? paper(theme) : paper("warm-white") + paper("warm-black")}</span>`;
}

type Pair = [string, string];
function options(kind: string, label: string, values: Pair[], current: string, hint = ""): string {
  const cards = kind === "theme";
  const details = hint ? `<span class="st-explain">${escape(hint)}</span>` : "";
  const choices = values.map(([value, text]) => `<label>
    <input type="radio" name="${kind}" data-choice="${kind}" value="${escape(value)}"${value === current ? " checked" : ""}>
    <span>${cards ? swatch(value) : ""}${escape(text)}</span>
  </label>`);
  return `<fieldset class="st-choice st-${kind}"><legend>${escape(label)}</legend>
    <div>${choices.join("")}</div>${details}</fieldset>`;
}

/** Native radio groups keep their keyboard navigation and focus as the
 *  document's theme and text metrics change around them. */
export function appearance(root: HTMLElement, settings: SettingsOptions): () => void {
  const { words, language } = settings;
  const sizes: Pair[] = textSizes.map((size) => [size, words.sizes[size]!]);
  const previews: Pair[] = themes.map((value) => [value, words.themes[value]]);
  const show = () => workbenchShown.on.peek() ? "on" : "off";
  root.innerHTML = [
    '<div class="st-reading">',
    options("theme", words.theme, [["", words.system], ...previews], chosenTheme() ?? ""),
    scale("size", words.textSize, sizes, chosenSize() ?? DEFAULT_SIZE),
    options("motion", words.motion, motions.map((motion) => [motion, words.motions[motion]]), chosenMotion()),
    '</div><div class="st-preferences">',
    options("language", words.language, [["zh","中文"], ["en","English"]], language),
    options("workbench", words.workbench, [["on", words.workbenchOn], ["off", words.workbenchOff]], show(), words.workbenchWhat),
    desktopAvailable() || settings.phone
      ? options("notify", words.notify, [["on",words.notifyOn],["off",words.notifyOff]], notifying() ? "on" : "off") : "",
    '</div>',
  ].join("");
  for (const radio of root.querySelectorAll<HTMLInputElement>(".fm-scale input")) {
    radio.dataset.choice = "size";
    radio.title = `${words.sizes[radio.value]} (${radio.value} px)`;
    const label = radio.parentElement!.querySelector<HTMLElement>("span > span")!;
    label.dataset.size = radio.value;
    radio.setAttribute("aria-label", radio.title);
  }
  root.addEventListener("change", (event) => {
    const input = event.target;
    if (!(input instanceof HTMLInputElement) || !input.checked) return;
    const value = input.value;
    if (inEditor()) {
      const choose = (key: string, value: unknown) =>
        window.dispatchEvent(new CustomEvent("fastctx-choose", { detail: { key, value } }));
      if (input.name === "size") choose("textSize", Number(value));
      if (input.name === "motion") choose("motion", value);
      if (input.name === "notify") choose("notifications", value === "on");
    }
    switch (input.name) {
      case "theme": {
        chooseTheme(value ? (value as Theme) : null);
        break;
      }
      case "size": chooseSize(value === DEFAULT_SIZE ? null : value); break;
      case "motion": chooseMotion(value as Motion); break;
      case "language": settings.chooseLanguage(value as "zh" | "en"); break;
      case "workbench": workbenchShown.choose(value === "on", settings.store.world.peek()); break;
      case "notify":
        chooseNotifying(value === "on");
        settings.notifyChanged?.(value === "on");
        break;
    }
  });
  const update = () => {
    for (const [key, value] of Object.entries({
      theme: chosenTheme() ?? "", size: chosenSize() ?? DEFAULT_SIZE, motion: chosenMotion(), notify: notifying() ? "on" : "off",
    })) {
      const selected = root.querySelector<HTMLInputElement>(`[name="${key}"][value="${value}"]`);
      if (selected) selected.checked = true;
    }
  };
  if (inEditor()) window.addEventListener("fastctx-preferences", update);
  const stop = effect(() => {
    const selected = workbenchShown.on.get() ? "on" : "off";
    root.querySelector<HTMLInputElement>(`[name=workbench][value="${selected}"]`)!.checked = true;
  });
  return () => {
    stop();
    window.removeEventListener("fastctx-preferences", update);
  };
}
