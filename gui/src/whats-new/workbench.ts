import { oval, smooth } from "../film/contours";
import type { Reel } from "../film/reel";
import { box, flash, object } from "./paper";

function pointer(r: Reel, x: number, y: number): void {
  r.layer("news-caret", () => {
    object(r, [[x, y], [x + 8, y + 36], [x + 15, y + 27], [x + 23, y + 40],
      [x + 30, y + 36], [x + 22, y + 23], [x + 35, y + 21]], "page");
  });
}

/** Bring a selection from the editor to the draft beside it. */
export function editor(r: Reel): void {
  r.surface(oval(241, 207, 179, 7), "panel");
  box(r, 65, 31, 354, 169, 13, "raised");
  box(r, 59, 25, 354, 169, 13);
  r.line([60, 52], [412, 52], 2, "ink");
  for (const x of [75, 86, 97]) r.blot([x, 39], 2.7, x === 75 ? "clay" : "graphite");
  r.line([272, 53], [272, 193], 2.2, "ink");
  r.line([90, 54], [90, 191], 1.5, "graphite");
  r.text([120, 45], "</>", 17, "clay", 0, { mono: true });
  r.scribble([153, 39], 57, "graphite");
  r.block(98, 91, 139, 43, "clay", 6);
  for (const [i, [indent, length]] of [[0, 81], [15, 94], [15, 58], [15, 105], [0, 26]].entries()) {
    const y = 76 + i * 24;
    r.line([74, y], [79, y], 2.2, "graphite");
    r.scribble([108 + indent, y], length, i === 1 || i === 2 ? "ink" : "graphite");
  }
  r.block(318, 63, 81, 24, "bubble", 9);
  r.scribble([329, 75], 58, "ink");
  r.scribble([287, 100], 88, "ink");
  r.scribble([287, 115], 55, "graphite");
  r.layer("news-message", () => {
    box(r, 284, 136, 116, 44, 10, "raised");
    r.block(293, 144, 70, 27, "clay", 4);
    r.line([300, 152], [351, 152], 2.8, "ink");
    r.line([300, 163], [334, 163], 2.8, "ink");
    r.mark("send", [370, 147], 21, "ink");
  });
  r.arrow([226, 112], [260, 111], [297, 150], 3.4, "clay");
  pointer(r, 189, 117);
  flash(r, 418, 57);
}

export function workspace(r: Reel): void {
  r.surface(oval(232, 204, 171, 6), "panel");
  box(r, 64, 24, 329, 173, 13);
  r.line([65, 49], [392, 49], 2.1, "ink");
  for (const x of [78, 89, 100]) r.blot([x, 37], 2.7, "graphite");
  r.line([230, 50], [230, 196], 2.1, "ink");
  r.block(120, 71, 92, 29, "bubble", 10);
  r.scribble([133, 86], 70, "ink");
  r.scribble([83, 119], 119, "ink");
  r.scribble([83, 138], 82, "graphite");
  r.block(78, 160, 135, 24, "panel", 8);
  r.mark("send", [189, 162], 19, "ink");
  box(r, 242, 61, 139, 83, 8, "clay");
  r.check([257, 84], 13, "clay");
  r.line([282, 82], [347, 82], 3, "ink");
  r.check([257, 104], 13, "clay");
  r.line([282, 102], [327, 102], 3, "ink");
  r.ring([263, 122], 5.6, 2, "graphite");
  r.line([282, 122], [356, 122], 3, "graphite");
  box(r, 242, 155, 139, 29, 7, "raised");
  r.mark("file", [250, 158], 23, "graphite");
  r.line([282, 170], [326, 170], 3, "graphite");
  r.line([289, 144], [334, 144], 5.2, "clay");
  r.arrow([414, 92], [421, 119], [414, 143], 3, "clay");
  pointer(r, 331, 141);
}

export function colleagues(r: Reel): void {
  r.surface(oval(231, 205, 173, 6), "panel");
  r.pen(smooth([[102, 76], [102, 112], [110, 129], [155, 129]]), 2.5, "graphite");
  r.pen(smooth([[102, 113], [102, 161], [110, 180], [155, 180]]), 2.5, "graphite");
  box(r, 73, 32, 248, 55, 14);
  r.mark("person", [88, 44], 32, "ink");
  r.scribble([136, 60], 95, "ink");
  r.line([278, 56], [288, 65], 3.5, "clay");
  r.line([288, 65], [298, 56], 3.5, "clay");
  for (const y of [108, 159]) {
    box(r, 137, y, 220, 41, 12, y === 108 ? "clay" : "page");
    r.mark(y === 108 ? "goal" : "file", [151, y + 7], 27, y === 108 ? "clay" : "graphite");
    r.scribble([191, y + 21], y === 108 ? 91 : 123, "ink");
  }
  r.layer("news-message", () => {
    box(r, 322, 65, 89, 50, 15, "raised");
    r.surface([[340, 111], [330, 130], [358, 112]], "page");
    r.surface([[340, 111], [330, 130], [358, 112]], "raised");
    r.pen([[340, 115], [330, 130], [354, 115]], 2.4, "ink");
    for (const x of [352, 366, 380]) r.blot([x, 90], 3.8, "clay");
  });
  flash(r, 369, 54);
}

export function computer(r: Reel): void {
  r.surface(oval(238, 202, 177, 7), "panel");
  box(r, 93, 28, 269, 145, 11);
  r.line([94, 151], [361, 151], 2.2, "ink");
  object(r, [[205, 173], [251, 173], [255, 195], [201, 195]], "raised");
  r.line([177, 196], [280, 196], 4, "ink");
  box(r, 119, 51, 119, 76, 8, "raised");
  r.line([121, 70], [237, 70], 2.1, "graphite");
  r.scribble([136, 90], 73, "graphite");
  r.scribble([136, 108], 47, "graphite");
  box(r, 199, 81, 121, 58, 9);
  r.scribble([213, 98], 78, "ink");
  r.block(255, 113, 52, 15, "clay", 5);
  r.check([274, 121], 12, "clay");
  pointer(r, 292, 121);
  box(r, 326, 18, 72, 35, 16, "raised");
  r.blot([378, 35], 11, "clay");
  box(r, 43, 119, 116, 70, 8);
  box(r, 55, 131, 92, 47, 4, "raised");
  r.scribble([68, 147], 65, "graphite");
  r.scribble([68, 161], 39, "graphite");
  object(r, [[31, 189], [171, 189], [161, 200], [41, 200]], "raised");
  r.line([90, 192], [110, 192], 3.1, "ink");
  flash(r, 53, 103);
}
