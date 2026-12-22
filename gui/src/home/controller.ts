import type { Store } from "../app/store";
import { effect } from "../app/signals";
import { inNoNetwork } from "../app/reach";
import type { MachinesWords } from "../app/account-words";
import type { Page } from "../app/shell";
import type { VersionMismatch } from "../world/renewal";
import { HomePage, type HomeOptions } from "./page";
import { Overview } from "./overview";

interface Options extends Omit<HomeOptions, "drawing"> {
  store: Store;
  machines: MachinesWords;
  mismatch(): VersionMismatch | null;
}

/** The network and its work come from the same live snapshot as the sidebar. */
export function frontPage(options: Options): Page {
  const drawing = new Overview(options.machines);
  const page = new HomePage({ ...options, drawing: drawing.element });
  const stop = effect(() => {
    const world = options.store.world.get();
    const trouble = options.store.trouble.get();
    if (trouble) {
      page.unreachable(trouble, options.mismatch());
    } else if (world) {
      const online = !inNoNetwork(world);
      page.showDrawing(online);
      if (online) drawing.update(world);
      page.update(world, options.store.clock.get());
    }
  });
  return {
    element: page.element,
    title: options.words.world,
    leave() {
      stop();
      page.dispose();
      drawing.dispose();
    },
  };
}
