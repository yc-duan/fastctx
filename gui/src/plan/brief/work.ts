import { picture } from "../../film/picture";
import type { Ink, Reel } from "../../film/reel";
import { sheet } from "./originals";

function browser(r: Reel, x: number, y: number, w: number, h: number) {
  sheet(r, x, y, w, h);
  r.line([x + 1, y + 21], [x + w - 1, y + 21], 1.8, "graphite");
  for (const i of [0, 1, 2]) r.blot([x + 12 + i * 10, y + 11], 2.6, i === 0 ? "clay" : "graphite");
  r.line([x + 43, y + 11], [x + w - 14, y + 11], 2, "graphite");
}

export const code = picture("cover code", 244, 170, (r) => {
  browser(r, 19, 15, 182, 126);
  for (const [i, n] of [2, 4, 3, 2, 3, 1].entries()) {
    const y = 51 + i * 15;
    const indent = i > 0 && i < 5 ? 12 : 0;
    r.blot([33, y], 2.3, "graphite");
    for (let k = 0; k < n; k++) r.line([45 + k * 30 + indent, y], [68 + k * 30 + indent, y], 3.7, k % 3 === 1 ? "clay" : "ink");
  }
  sheet(r, 131, 93, 98, 64);
  r.block(131, 93, 98, 64, "clay", 9);
  r.pen(
    [
      [160, 111],
      [147, 124],
      [160, 137],
    ],
    4,
    "ink",
  );
  r.line([185, 106], [174, 143], 4, "clay");
  r.pen(
    [
      [199, 112],
      [212, 124],
      [199, 138],
    ],
    4,
    "ink",
  );
});

export const design = picture("cover design", 244, 170, (r) => {
  browser(r, 17, 20, 176, 130);
  r.block(27, 50, 31, 89, "panel", 5);
  for (const y of [65, 79, 93, 107, 121]) r.line([35, y], [49, y], 2.5, "graphite");
  r.block(68, 50, 112, 41, "clay", 5);
  r.pen(
    [
      [80, 81],
      [105, 61],
      [123, 73],
      [135, 65],
      [160, 81],
    ],
    2.3,
    "clay",
  );
  r.blot([154, 61], 4, "clay");
  r.line([69, 106], [138, 106], 3.6, "ink");
  r.scribble([69, 121], 78, "graphite", undefined, 0, 2);
  r.scribble([69, 132], 57, "graphite", undefined, 0, 2);
  r.frame(144, 82, 76, 56, 7, 1.6, "graphite");
  for (const x of [144, 220]) for (const y of [82, 138]) r.blot([x, y], 3.1, "clay");
  r.pen(
    [
      [165, 98],
      [170, 130],
      [178, 120],
      [191, 135],
      [196, 130],
      [183, 116],
      [195, 111],
      [165, 98],
    ],
    2.9,
    "ink",
  );
});

function monitor(r: Reel, x: number, y: number, ink: Ink) {
  sheet(r, x, y, 79, 52);
  r.line([x + 39, y + 52], [x + 39, y + 62], 3, ink);
  r.line([x + 21, y + 62], [x + 57, y + 62], 3.5, ink);
  r.scribble([x + 12, y + 16], 39, ink);
  r.scribble([x + 12, y + 28], 55, "graphite", undefined, 0, 2);
  r.line([x + 12, y + 40], [x + 33, y + 40], 2.4, "graphite");
}

export const network = picture("cover network", 244, 170, (r) => {
  monitor(r, 10, 55, "ink");
  monitor(r, 156, 8, "ink");
  monitor(r, 156, 94, "ink");
  r.curve([122, 82], [118, 32], [154, 32], 2.5, "graphite");
  r.curve([122, 82], [118, 120], [154, 120], 2.5, "graphite");
  r.line([86, 82], [111, 82], 2.6, "clay");
  r.blot([121, 82], 12, "clay");
  r.ring([121, 82], 18, 1.8, "clay");
  for (const y of [32, 120]) r.blot([155, y], 3.4, "ink");
});

export const transfer = picture("cover transfer", 244, 170, (r) => {
  for (const x of [7, 145]) {
    const tone = x === 7 ? "panel" : "clay";
    r.block(x, 57, 42, 42, tone, 6);
    r.block(x, 68, 91, 69, tone, 7);
    sheet(r, x + 11, 54, 68, 71);
    r.scribble([x + 20, 64], 42, "ink", undefined, 0, 2);
    r.scribble([x + 20, 73], 48, "graphite", undefined, 0, 2);
    r.block(x, 82, 91, 59, "page", 6);
    r.block(x, 82, 91, 59, tone, 6);
    r.line([x + 2, 82], [x + 89, 82], 2, "graphite");
    if (x === 7) r.line([x + 32, 110], [x + 58, 110], 2.9, "ink");
    else r.check([x + 33, 111], 25, "clay");
  }
  r.arrow([61, 43], [120, -9], [184, 41], 3.2, "clay");
  r.dashes(
    [
      [104, 88],
      [141, 88],
    ],
    7,
    2,
    "ink",
  );
});

export const data = picture("cover data", 244, 170, (r) => {
  sheet(r, 20, 17, 199, 132);
  for (const [i, height] of [19, 37, 30, 62, 76, 69].entries()) {
    const x = 40 + i * 29;
    r.block(x, 130 - height, 16, height, i === 4 ? "clay" : "panel", 3);
    r.line([x + 3, 130 - height], [x + 14, 130 - height], 2.6, i === 4 ? "clay" : "graphite");
  }
  r.line([34, 130], [205, 130], 2.4, "ink");
  const line = [
    [43, 89],
    [75, 74],
    [105, 82],
    [133, 49],
    [170, 36],
    [200, 42],
  ] as [number, number][];
  r.pen(line, 2.5, "ink");
  line.forEach((pt) => r.blot(pt, 4.2, "clay"));
  r.scribble([37, 33], 51, "graphite", undefined, 0, 2);
});

export const repair = picture("cover repair", 244, 170, (r) => {
  r.mark("settings", [6, 24], 135, "graphite");
  r.ring([73, 91], 38, 3, "ink");
  r.block(126, 18, 97, 124, "raised", 13);
  r.mark("repair", [128, 27], 93, "clay");
  r.line([145, 121], [200, 121], 3.5, "ink");
  r.scribble([113, 151], 106, "graphite", undefined, 0, 1.6);
  r.blot([117, 114], 4, "clay");
  r.blot([101, 138], 3, "clay");
});

export const experiment = picture("cover experiment", 244, 170, (r) => {
  r.line([20, 144], [226, 144], 1.8, "graphite");
  for (const [x, w, top] of [
    [37, 83, 24],
    [132, 66, 52],
  ] as const) {
    const m = x + w / 2;
    r.pen(
      [
        [m - 14, top],
        [m - 14, top + 33],
        [x, 130],
        [x + 2, 140],
        [x + w - 4, 140],
        [x + w, 129],
        [m + 14, top + 33],
        [m + 14, top],
      ],
      3,
      "ink",
    );
    r.line([m - 20, top], [m + 20, top], 4, "ink");
    for (let i = 0; i < 7; i++) {
      const y = 130 - i * 5;
      const dx = w / 2 - i * 2.1 - 7;
      r.line([m - dx, y], [m + dx, y], 5, top < 40 ? "clay" : "graphite");
    }
    for (let i = 0; i < 3; ++i) r.ring([m + (i % 2 ? 5 : -5), 88 - i * 12], 3 + i, 1.5, "clay");
  }
  r.blot([154, 33], 3.5, "clay");
  r.ring([172, 18], 7, 2, "graphite");
});

export const release = picture("cover release", 244, 170, (r) => {
  r.block(42, 71, 145, 79, "clay", 4);
  r.pen(
    [
      [42, 71],
      [111, 96],
      [187, 71],
      [187, 128],
      [111, 156],
      [42, 128],
      [42, 71],
    ],
    2.6,
    "ink",
  );
  r.line([111, 96], [111, 156], 2.2, "ink");
  r.pen(
    [
      [42, 71],
      [26, 46],
      [93, 67],
      [111, 96],
      [138, 68],
      [208, 45],
      [187, 71],
    ],
    2.6,
    "ink",
  );
  r.line([26, 46], [88, 31], 2.1, "graphite");
  r.line([208, 45], [146, 31], 2.1, "graphite");
  r.line([116, 58], [116, 8], 4.1, "clay");
  r.pen(
    [
      [98, 26],
      [116, 7],
      [134, 25],
    ],
    4.1,
    "clay",
  );
  r.check([131, 122], 27, "clay");
});

export const audio = picture("cover audio", 244, 170, (r) => {
  sheet(r, 12, 34, 220, 104);
  r.block(94, 37, 69, 97, "clay", 4);
  for (let i = 0; i < 34; i++) {
    const x = 23 + i * 6;
    const h = 3 + Math.abs(Math.sin(i * 0.76) * Math.cos(i * 0.21)) * 32;
    r.line([x, 86 - h], [x, 86 + h], 3, x > 94 && x < 163 ? "clay" : "ink");
  }
  r.line([95, 23], [95, 147], 2.4, "clay");
  r.line([163, 23], [163, 147], 2.4, "clay");
  r.blot([95, 22], 4, "clay");
  r.blot([163, 22], 4, "clay");
});
