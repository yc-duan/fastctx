// The work proceeds from a checked entry to a flag.
import { picture } from "./picture";
import type { Reel } from "./reel";

function page(r: Reel) {
  r.block(7, 14, 74, 83, "panel", 7);
  r.block(14, 7, 74, 83, "raised", 7);
  r.scribble([25, 25], 49, "ink");
  r.scribble([25, 40], 37, "graphite");
  r.scribble([25, 56], 48, "graphite");
}

export const goal = picture("goal-run", 218, 106, (r) => {
  page(r);
  r.check([26, 65], 16, "clay");
  r.dashes([[50, 73], [92, 73], [112, 52], [142, 52], [160, 70], [181, 70]], 9, 2.7, "graphite");
  r.blot([112, 52], 5, "ink");
  r.blot([160, 70], 5, "ink");
  r.layer("state-mark", () => {
    r.line([182, 12], [182, 86], 3.5, "ink");
    r.line([173, 86], [192, 86], 3.3, "graphite");
    for (const [y, end] of [[16, 211], [22, 206], [28, 206], [34, 211]] as const)
      r.line([185, y], [end, y], 7, "clay");
  });
});
