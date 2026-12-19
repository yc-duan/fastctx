// A terminal on the left, the same run tool the host will list in the
// middle, and machines on the right. All captions and controls stay in HTML.
import { picture } from "../film/picture";
import type { Reel } from "../film/reel";

function terminal(r: Reel, x: number, y: number): void {
  r.block(x, y, 142, 100, "panel", 12);
  r.block(x + 4, y + 4, 134, 92, "raised", 9);
  for (const j of [14, 23, 32]) r.blot([x + j, y + 14], 2.6, "graphite");
  r.line([x + 8, y + 24], [x + 133, y + 24], 1.4, "graphite");
  r.pen([[x + 19, y + 38], [x + 27, y + 45], [x + 19, y + 53]], 3.4, "clay");
  r.scribble([x + 37, y + 45], 73, "ink");
  r.scribble([x + 37, y + 67], 48, "graphite");
  r.layer("at-cursor", () => r.line([x + 96, y + 60], [x + 96, y + 74], 3.8, "clay"));
}

function plug(r: Reel, x: number, y: number) {
  r.block(x - 13, y - 12, 24, 24, "clay", 6);
  r.pen([[x + 10, y - 12], [x - 5, y - 12], [x - 11, y - 9], [x - 14, y - 3], [x - 14, y + 3], [x - 11, y + 9], [x - 6, y + 12], [x + 10, y + 12]], 3, "clay");
  r.line([x + 10, y - 13], [x + 10, y + 13], 3.4, "clay");
  for (const dy of [-6, 6]) r.line([x + 11, y + dy], [x + 21, y + dy], 3, "clay");
}

export const introduction = picture("at-illustration", 410, 172, (r) => {
  terminal(r, 12, 35);
  r.curve([151, 86], [175, 86], [184, 102], 3.3, "clay");
  r.curve([184, 102], [210, 147], [226, 103], 3.4, "clay");
  r.curve([226, 103], [233, 86], [251, 86], 3.4, "clay");
  plug(r, 263, 86);
  r.layer("at-spark", () => {
    r.line([280, 66], [287, 54], 2.7, "clay");
    r.line([288, 71], [302, 65], 2.8, "clay");
    r.line([289, 102], [300, 110], 2.8, "clay");
  });
  r.block(313, 1, 82, 49, "panel", 6);
  r.block(318, 6, 72, 39, "raised", 4);
  r.line([354, 50], [354, 59], 2.9, "ink");
  r.line([340, 59], [369, 59], 2.7, "ink");
  r.scribble([328, 20], 50, "graphite", undefined, undefined, 2);
  r.scribble([328, 32], 33, "graphite", undefined, undefined, 2);
  for (const y of [75, 96]) {
    r.block(313, y, 82, 18, "panel", 4);
    r.line([322, y + 9], [347, y + 9], 2.5, "graphite");
    r.blot([384, y + 9], 2.8, "clay");
  }
  r.block(313, 128, 82, 41, "panel", 7);
  r.block(318, 132, 72, 33, "raised", 4);
  r.pen([[303, 165], [405, 165], [397, 170], [309, 170], [303, 165]], 2.1, "graphite");
  r.pen([[332, 141], [338, 147], [332, 153]], 2.2, "ink");
  r.line([343, 153], [353, 153], 2.1, "ink");
});

export const connected = picture("at-connection", 238, 112, (r) => {
  terminal(r, 2, 6);
  r.curve([141, 47], [160, 49], [164, 68], 4, "clay");
  r.curve([164, 68], [179, 105], [195, 68], 4, "clay");
  r.curve([195, 68], [198, 60], [204, 60], 4, "clay");
  plug(r, 217, 60);
});

export const line = picture("at-connection-line", 130, 44, (r) => {
  r.line([1, 22], [52, 22], 2.8, "clay");
  plug(r, 64, 22);
  r.line([86, 22], [128, 22], 2.8, "graphite");
  r.layer("at-signal", () => r.blot([1, 22], 5, "clay"));
}, true);
