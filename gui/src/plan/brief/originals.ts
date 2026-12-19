import { picture } from "../../film/picture";
import type { Reel } from "../../film/reel";
export const complete = picture("complete", 24, 24, (r) => r.check([4, 14], 15.5, "ink"));
export const next = picture("next", 24, 24, (r) => r.ring([12, 12], 6.8, 1.55, "graphite"));
export const waiting = picture("waiting", 24, 24, (r) => r.mark("clock", [1, 1], 22, "graphite"));
export const current = picture("current", 24, 24, (r) => {
  r.line([2, 12], [20, 12], 2.4, "clay");
  r.pen(
    [
      [13, 5],
      [20, 12],
      [13, 19],
    ],
    2.6,
    "clay",
  );
});
export function sheet(r: Reel, x: number, y: number, w: number, h: number) {
  r.block(x, y, w, h, "page", 7);
  r.block(x, y, w, h, "raised", 7);
}
function littlePhone(r: Reel, x: number, y: number, full: boolean) {
  r.block(x, y, 76, 128, "page", 13);
  r.block(x, y, 76, 128, "raised", 13);
  r.block(x + 6, y + 6, 64, 112, "page", 8);
  r.line([x + 31, y + 11], [x + 45, y + 11], 3, "graphite");
  r.line([x + 28, y + 122], [x + 48, y + 122], 2.7, "graphite");
  r.block(x + 12, y + 99, 52, 13, "raised", 4);
  if (full) {
    r.block(x + 27, y + 20, 37, 16, "raised", 5);
    r.line([x + 33, y + 28], [x + 59, y + 28], 2, "graphite");
    r.scribble([x + 13, y + 48], 44, "ink", undefined, undefined, 2.2);
    r.scribble([x + 13, y + 61], 37, "graphite", undefined, undefined, 2.1);
    r.block(x + 20, y + 73, 44, 17, "clay", 4);
    r.scribble([x + 26, y + 82], 33, "clay", undefined, undefined, 2);
  } else {
    r.frame(x + 13, y + 21, 50, 62, 7, 1.6, "graphite");
    r.mark("update", [x + 26, y + 62], 24, "graphite");
  }
}
export const phone = picture("cover phone", 244, 170, (r) => {
  r.layer("faint", () => littlePhone(r, 10, 23, false));
  r.dashes(
    [
      [91, 86],
      [142, 86],
    ],
    9,
    1.9,
    "graphite",
  );
  r.pen(
    [
      [131, 79],
      [141, 86],
      [131, 93],
    ],
    2.3,
    "ink",
  );
  littlePhone(r, 150, 18, true);
  r.arrow([234, 35], [247, 74], [234, 110], 2.5, "clay");
  r.line([203, 7], [207, 1], 2.4, "clay");
  r.line([214, 10], [223, 5], 2.5, "clay");
});
export const memory = picture("cover memory", 244, 170, (r) => {
  for (let i = 0; i < 3; i++) {
    const y = 8 + i * 54;
    sheet(r, 10, y, 66, 44);
    r.scribble([19, y + 14], 48, i === 1 ? "ink" : "graphite", undefined, undefined, 2.2);
    r.line([19, y + 27], [i === 2 ? 61 : 51, y + 27], 2.3, i === 1 ? "graphite" : "ink");
    r.curve([80, y + 22], [110, y + 22], [124, 84], 1.9, i === 1 ? "clay" : "graphite");
  }
  r.blot([122, 84], 4.4, "clay");
  r.line([121, 84], [143, 84], 2.1, "clay");
  sheet(r, 158, 17, 78, 114);
  sheet(r, 147, 29, 79, 114);
  r.block(147, 29, 11, 114, "clay", 4);
  for (let y = 46; y <= 130; y += 20) r.line([140, y], [153, y], 3, "graphite");
  r.block(166, 46, 49, 11, "clay", 3);
  r.line([170, 51], [203, 51], 2.4, "clay");
  for (let i = 0; i < 4; i++)
    r.scribble([166, 72 + i * 15], i === 3 ? 28 : 47, i === 0 ? "ink" : "graphite", undefined, undefined, 2.1);
  r.mark("edit", [193, 104], 49, "clay");
});
export const interview = picture("cover interview", 244, 170, (r) => {
  r.block(6, 49, 141, 73, "raised", 11);
  for (let i = 0; i < 25; i++) {
    const h = 4 + Math.abs(Math.sin(i * 1.13) * Math.cos(i * 0.37) * 23);
    r.line([14 + 5 * i, 86 - h], [14 + 5 * i, 86 + h], 2.7, i > 9 && i < 16 ? "clay" : "ink");
  }
  r.line([76, 39], [76, 133], 1.8, "clay");
  r.blot([76, 39], 4, "clay");
  r.curve([76, 39], [79, 16], [147, 34], 1.9, "clay");
  sheet(r, 128, 18, 105, 135);
  r.block(141, 32, 55, 10, "clay", 3);
  for (let i = 0; i < 4; i++)
    r.scribble([141, 55 + i * 15], i === 2 ? 58 : 80, i === 2 ? "graphite" : "ink", undefined, undefined, 2.1);
  r.block(140, 82, 79, 18, "clay", 3);
  r.line([142, 120], [202, 120], 2.2, "graphite");
  r.line([142, 133], [179, 133], 2.2, "graphite");
  r.mark("edit", [193, 109], 46, "clay");
});
