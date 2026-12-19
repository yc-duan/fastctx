import { picture } from "../film/picture";
import type { Reel } from "../film/reel";

function journal(r: Reel, x: number, y: number) {
  r.block(x + 3, y + 6, 112, 130, "panel", 10);
  r.block(x, y, 112, 130, "raised", 9);
  r.block(x, y, 15, 130, "clay", 5);
  for (const h of [17, 37, 57, 77, 97, 117]) {
    r.blot([x + 9, y + h], 2.25, "graphite");
    r.curve([x - 6, y + h + 3], [x - 14, y + h - 9], [x + 9, y + h], 2.5, "ink");
  }
  r.scribble([x + 29, y + 24], 57, "ink");
  for (const [i, length] of [67, 57, 61, 45, 64].entries()) {
    const yy = y + 47 + i * 14;
    if (i === 2) r.block(x + 27, yy - 5, 53, 10, "clay", 2);
    r.scribble([x + 29, yy], length, "graphite", undefined, 0, 2.3);
  }
  r.pen(
    [
      [x + 82, y + 2],
      [x + 82, y + 20],
      [x + 88, y + 14],
      [x + 95, y + 20],
      [x + 95, y],
    ],
    3,
    "clay",
  );
}

function archive(r: Reel, x: number, y: number) {
  r.block(x + 4, y + 23, 136, 108, "panel", 9);
  for (let i = 0; i < 3; ++i) {
    const top = y + i * 17;
    const xx = x + 12 - i * 3;
    r.layer(`mem-leaf-${i}`, () => {
      r.block(xx + 7 + i * 33, top, 34, 21, (["add", "bubble", "clay"] as const)[i]!, 5);
      r.block(xx, top + 14, 119, 77, "raised", 7);
      r.line([xx + 7, top + 14], [xx + 113, top + 14], 1.2, "graphite");
      r.scribble([xx + 14, top + 23], 70 - i * 8, "graphite", undefined, 0, 2);
    });
  }
  r.block(x, y + 72, 141, 73, "clay", 9);
  r.pen(
    [
      [x + 1, y + 83],
      [x + 1, y + 135],
      [x + 6, y + 144],
      [x + 132, y + 144],
      [x + 139, y + 139],
      [x + 141, y + 78],
    ],
    2.2,
    "clay",
  );
  r.line([x + 2, y + 73], [x + 140, y + 73], 2.5, "clay");
  r.block(x + 38, y + 91, 64, 26, "raised", 4);
  r.blot([x + 44, y + 104], 2.3, "graphite");
  r.blot([x + 96, y + 104], 2.3, "graphite");
  r.scribble([x + 52, y + 104], 35, "ink");
}

export const transfer = picture("mem-transfer", 410, 200, (r) => {
  r.line([5, 179], [401, 179], 1.8, "graphite");
  journal(r, 20, 40);
  archive(r, 257, 32);
  r.dashes(
    [
      [134, 75],
      [144, 65],
      [160, 61],
      [170, 61],
    ],
    8,
    2.1,
    "graphite",
  );
  r.block(175, 35, 48, 48, "clay", 16);
  r.mark("codex", [181, 41], 36, "clay");
  r.pen(
    [
      [230, 63],
      [247, 64],
      [256, 71],
    ],
    2.5,
    "ink",
  );
  r.pen(
    [
      [246, 72],
      [257, 72],
      [255, 62],
    ],
    2.5,
    "ink",
  );
  r.layer("mem-slip", () => {
    r.block(161, 110, 68, 43, "panel", 6);
    r.block(166, 105, 68, 43, "raised", 6);
    r.line([177, 117], [220, 117], 2.8, "clay");
    r.scribble([177, 126], 42, "graphite", undefined, 0, 2);
    r.scribble([177, 136], 31, "graphite", undefined, 0, 2);
  });
});

export const archiveDrawing = picture("mem-cabinet", 220, 182, (r) => {
  archive(r, 38, 16);
  r.line([9, 165], [209, 165], 1.5, "graphite");
  r.pen(
    [
      [177, 52],
      [184, 41],
      [190, 30],
    ],
    3,
    "clay",
  );
  r.line([183, 57], [204, 50], 3, "clay");
  r.line([187, 66], [198, 68], 2.3, "clay");
});
