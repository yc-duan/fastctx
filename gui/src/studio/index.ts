import { configuration, connect, documentToEditor, post } from "./transport";
import type { Preferences } from "../world/editor-api";
import { editorFiles } from "../world/editor";
import "./studio.css";
import "./placement.css";

function configure(prefs: Preferences) {
  const root = document.documentElement;
  const languageChanged = !root.lang.startsWith(prefs.lang);
  root.lang = prefs.lang;
  root.dataset.theme = prefs.theme;
  root.style.setProperty("--body-size", prefs.textSize + "px");
  root.toggleAttribute("data-reduced", prefs.motion === "off" ||
    (prefs.motion === "system" && matchMedia("(prefers-reduced-motion: reduce)").matches));
  try {
    localStorage.setItem("lang", prefs.lang);
    localStorage.setItem("composer.sendKey", prefs.sendKey);
    if (prefs.autoTheme) localStorage.removeItem("theme");
    else localStorage.setItem("theme", prefs.theme);
    localStorage.setItem("bodySize", String(prefs.textSize));
    localStorage.setItem("motion", prefs.motion);
    localStorage.setItem("notify", prefs.notifications ? "on" : "off");
  } catch { /* The editor configuration is still available for this window. */ }
  document.documentElement.dataset.editorTheme = prefs.theme;
  if (languageChanged && root.dataset.running) post({ event: "retry" });
  else window.dispatchEvent(new CustomEvent("fastctx-preferences", { detail: prefs }));
}

async function start() {
  const hello = await connect(configure);
  configure(hello.config);
  if (hello.card) {
    document.documentElement.dataset.card = hello.card;
    history.replaceState(null, "", hello.route);
  }
  editorFiles(documentToEditor, () => configuration().machine);
  // The VS Code host otherwise consumes fragment links as scroll requests.
  document.addEventListener("click", (event) => {
    const anchor = event.target instanceof Element ? event.target.closest("a[href]") : null;
    const href = anchor?.getAttribute("href");
    if (!href || event.defaultPrevented || event.button !== 0) return;
    if (href.startsWith("#/")) {
      if ((event.ctrlKey || event.metaKey) && href.startsWith("#/talk/")) return;
      event.preventDefault();
      // Keep bubbling: the app must also close an open navigation drawer.
      location.hash = href;
    }
  });
  window.addEventListener("fastctx-extension", () => post({ event: "manageExtension" }));
  window.addEventListener("fastctx-locked", () => post({ event: "lock" }));
  window.addEventListener("fastctx-say", (event) => post({ event: "board", value: (event as CustomEvent).detail }));
  window.addEventListener("fastctx-choose", (event) => post({ event: "preference", ...(event as CustomEvent).detail }));
  const { setConnectionMode } = await import("../world/bridge");
  setConnectionMode("local");
  if (hello.card) await import("../board/main");
  else {
    const { mount } = await import("./workspace");
    mount(hello);
  }
  document.documentElement.dataset.running = "true";
}

void start().catch((error: unknown) => {
  const card = document.createElement("main");
  card.className = "studio-error";
  const text = document.createElement("p");
  text.textContent = String(error);
  const button = document.createElement("button");
  button.className = "text-button";
  button.textContent = document.documentElement.lang.startsWith("zh") ? "重新打开工作台" : "Reopen Workbench";
  button.onclick = () => post({ event: "retry" });
  card.append(text, button);
  document.getElementById("app")!.replaceChildren(card);
});
