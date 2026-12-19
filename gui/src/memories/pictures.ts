import { picture } from "../film/picture";

/** The two first strokes on different sheets become a single, indexed line. */
export const gathered = picture("mem-gathered", 300, 120, (r) => {
  for (const [y, mark] of [[9, "claude"], [68, "antigravity"]] as const) {
    r.block(4, y, 91, 42, "raised", 7);
    r.mark(mark, [12, y + 9], 22, "graphite");
    r.scribble([42, y + 15], 43, "ink");
    r.scribble([42, y + 28], 28, "graphite");
    r.curve([102, y + 20], [125, y + 18], [136, 59], 2, "graphite");
  }
  r.layer("mem-pulse", () => {
    r.block(127, 41, 37, 38, "clay", 11);
    r.mark("codex", [132, 46], 28, "clay");
  });
  r.line([174, 60], [199, 60], 2.4, "ink");
  r.pen([[192, 53], [200, 60], [192, 68]], 2.6, "ink");
  r.block(218, 11, 75, 89, "panel", 8);
  r.block(208, 20, 75, 89, "raised", 8);
  r.block(219, 35, 54, 9, "clay", 3);
  r.scribble([220, 39], 52, "ink");
  r.scribble([220, 57], 45, "ink");
  r.scribble([220, 74], 50, "graphite");
  r.scribble([220, 90], 30, "graphite");
});

export const empty = picture("mem-empty", 200, 116, (r) => {
  r.block(54, 9, 104, 82, "panel", 10);
  r.block(41, 19, 104, 82, "raised", 10);
  r.block(41, 19, 18, 82, "clay", 6);
  for (const y of [35, 53, 72, 89]) r.line([34, y], [50, y], 4.5, "graphite");
  r.line([72, 38], [128, 38], 2.6, "graphite");
  r.line([72, 56], [111, 56], 2.6, "graphite");
  r.mark("edit", [107, 56], 64, "clay");
});
