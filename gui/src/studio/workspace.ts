import { workbench } from "../main";
import { link, placeOf } from "../app/places";
import { effect } from "../app/signals";
import { workbenchShown } from "../app/workbench-shown";
import type { ContextPiece, Location } from "../world/editor-api";
import { report } from "./transport";
import { Excerpt } from "./excerpt";
import { firstWords } from "./first-words";

/** Restore against the real directory. A newly created webview may not
 * have seen its first login yet when the extension asks for a conversation. */
export function mount(initial: Location) {
  const { store, current, visit } = workbench;
  const excerpt = new Excerpt();
  firstWords(() => current().page);
  const network = () => store.world.peek()?.accounts.hubs[0]?.hub;
  let loaded = false;
  let restoring = false;
  let first = true;
  let reportedHub: string | undefined;
  const opened = () => {
    if (restoring) return;
    const { place, page } = current();
    if (!page) return;
    const hub = network();
    reportedHub = hub;
    report({ route: link(place), ...(hub ? { hub } : {}) }, !loaded);
    loaded = true;
    excerpt.page(page);
  };
  const go = (where: Location) => {
    const hub = where.hub;
    if (hub && hub !== network()) {
      if (!store.whole.peek()?.accounts.hubs.some((one) => one.hub === hub && one.logins.length)) {
        visit({ kind: "home" });
        return;
      }
      restoring = true;
      try { store.showNetwork(hub); }
      finally { restoring = false; }
    }
    const next = where.route ? placeOf(where.route)
      : workbenchShown.on.peek() ? { kind: "new" as const, town: null } : { kind: "agents" as const, machine: null };
    const active = current();
    if (!active.page || link(active.place) !== link(next)) visit(next);
    else {
      opened();
      if (next.kind === "new") active.page.element.querySelector("textarea")?.focus();
    }
  };
  window.addEventListener("fastctx-page", opened);
  window.addEventListener("fastctx-navigate", (e) => {
    workbench.uncover();
    go((e as CustomEvent<Location>).detail);
  });
  window.addEventListener("fastctx-excerpt", (e) => {
    workbench.uncover();
    const piece = (e as CustomEvent<{ piece: ContextPiece }>).detail.piece;
    if (excerpt.request(piece, current().page)) visit({ kind: "new", town: null });
  });
  window.addEventListener("fastctx-locked", () => excerpt.clear());
  document.addEventListener("keydown", (event) => {
    if (event.defaultPrevented || event.altKey || event.shiftKey || !(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "f") return;
    const field = current().page?.element.querySelector<HTMLInputElement>(".talks-search");
    if (!field || document.querySelector("dialog[open]")) return;
    event.preventDefault();
    event.stopPropagation();
    field.focus();
    field.select();
  });
  effect(() => {
    const world = store.world.get();
    if (first) {
      if (!world && !store.trouble.get()) return;
      first = false;
      queueMicrotask(() => go(initial));
    } else if (loaded && world && reportedHub !== network()) {
      queueMicrotask(() => {
        if (reportedHub !== network()) opened();
      });
    }
  });
}
