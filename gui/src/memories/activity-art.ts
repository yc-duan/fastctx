import { picture } from "../film/picture";

/** A few different notes in a journal. Shape, not colour alone,
 * distinguishes adding a page, correcting it and filing pages together. */
export const marks = {
  added: picture("ma-mark", 40, 40, (r) => {
    r.block(7, 7, 23, 29, "panel", 3);
    r.block(10, 4, 23, 29, "raised", 3);
    r.scribble([14, 10], 14, "ink", undefined, 0, 1.2);
    r.scribble([14, 15], 10, "graphite", undefined, 0, 1.2);
    r.line([26, 21], [26, 32], 2.6, "clay");
    r.line([20, 26.5], [32, 26.5], 2.6, "clay");
  }),
  revised: picture("ma-mark", 40, 40, (r) => {
    r.block(5, 7, 25, 28, "raised", 4);
    r.scribble([10, 13], 14, "graphite", undefined, 0, 1.3);
    r.scribble([10, 19], 9, "graphite", undefined, 0, 1.3);
    r.line([10, 29], [20, 29], 1.7, "ink");
    r.surface([[20, 24], [31, 8], [36, 12], [24, 27], [18, 30]], "paint");
    r.line([30, 11], [34, 14], 1.3, "paper");
    r.line([19, 29], [20, 27], 2, "ink");
  }),
  merged: picture("ma-mark", 40, 40, (r) => {
    r.block(6, 6, 19, 23, "raised", 3);
    r.block(14, 12, 20, 23, "panel", 3);
    r.line([16, 12], [31, 12], 1.6, "graphite");
    r.scribble([18, 19], 11, "ink", undefined, 0, 1.3);
    r.scribble([18, 24], 9, "graphite", undefined, 0, 1.3);
    r.curve([8, 15], [4, 27], [13, 30], 2.1, "clay");
    r.pen([[10, 25], [14, 30], [8, 32]], 2, "clay");
  }),
  read: picture("ma-mark", 40, 40, (r) => {
    r.ring([20, 20], 6, 1.6, "graphite");
    r.check([16, 20], 8, "graphite");
  }),
};

/** Each day's stack uses the same scale for all visible days. A bookmark
 * shows how many runs changed the archive. */
export function dayBook(count: number, changed: number, largest: number): string {
  return picture("ma-stack", 48, 84, (r) => {
    const height = 15 + Math.round(count * 59 / largest);
    const top = 78 - height;
    r.block(6, top + 3, 36, height, "panel", 4);
    r.block(9, top, 31, height, "raised", 3);
    r.line([14, top + 2], [14, 76], 1.5, "graphite");
    const writing = Math.min(7, Math.floor((height - 8) / 7));
    for (let i = 0; i < writing; ++i)
      r.scribble([19, top + 8 + 7 * i], [15, 10, 12][i % 3], "graphite", undefined, 0, 1.3);
    if (changed) {
      const bottom = top + 8 + (height - 15) * changed / count;
      r.surface([[31, top - 1], [37, top - 1], [37, bottom], [34, bottom - 3], [31, bottom]], "paint");
    }
  });
}
