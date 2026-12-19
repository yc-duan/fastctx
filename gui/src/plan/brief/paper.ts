import { picture } from "../../film/picture";
import type { Reel } from "../../film/reel";
import { sheet } from "./originals";

function page(r: Reel, x: number, y: number, w: number, h: number) {
  sheet(r, x, y, w, h);
  r.block(x + 11, y + 12, w * 0.52, 10, "clay", 2);
  r.line([x + 15, y + 17], [x + w * 0.52, y + 17], 2.5, "ink");
  for (let i = 0; i < (h - 47) / 14; ++i)
    r.scribble([x + 13, y + 37 + i * 14], w * [0.65, 0.72, 0.52][i % 3]!, "graphite", undefined, 0, 2);
}

export const writing = picture("cover writing", 244, 170, (r) => {
  page(r, 28, 26, 99, 124);
  page(r, 77, 13, 110, 143);
  r.mark("edit", [138, 6], 89, "clay");
  r.line([99, 121], [159, 121], 3, "clay");
  r.scribble([99, 132], 35, "ink");
  r.scribble([170, 148], 55, "graphite", undefined, 0, 2);
});

export const research = picture("cover research", 244, 170, (r) => {
  page(r, 19, 28, 101, 119);
  page(r, 72, 13, 109, 126);
  r.blot([155, 83], 37, "graphite");
  r.ring([155, 83], 39, 5, "ink");
  r.line([183, 111], [219, 145], 11, "ink");
  r.line([190, 117], [217, 143], 5, "clay");
  r.layer("lens", () => {
    r.line([133, 79], [179, 79], 10, "clay");
    r.scribble([133, 78], 44, "ink", undefined, 0, 3.5);
    r.scribble([137, 96], 29, "ink", undefined, 0, 2.5);
  });
  r.curve([126, 64], [133, 54], [145, 53], 2.5, "clay");
});

export const comparison = picture("cover comparison", 244, 170, (r) => {
  for (const x of [10, 141]) {
    sheet(r, x, 21, 93, 125);
    r.block(x + 10, 32, 73, 42, x === 10 ? "panel" : "clay", 4);
    r.line([x + 10, 86], [x + 69, 86], 3, "ink");
    r.scribble([x + 10, 101], x === 10 ? 70 : 50, "graphite", undefined, 0, 2);
    r.scribble([x + 10, 115], x === 10 ? 43 : 65, "graphite", undefined, 0, 2);
    r.line([x + 10, 130], [x + 49, 130], 2, "graphite");
  }
  r.pen(
    [
      [26, 62],
      [46, 46],
      [59, 59],
      [70, 53],
      [87, 65],
    ],
    2.2,
    "graphite",
  );
  r.pen(
    [
      [157, 65],
      [173, 59],
      [187, 63],
      [203, 49],
      [217, 44],
    ],
    2.6,
    "clay",
  );
  r.arrow([93, 56], [123, 31], [149, 54], 2, "ink");
  r.arrow([148, 119], [117, 138], [94, 117], 2, "ink");
});

export const checklist = picture("cover checklist", 244, 170, (r) => {
  sheet(r, 40, 26, 139, 127);
  sheet(r, 55, 15, 139, 132);
  r.block(91, 9, 67, 18, "clay", 5);
  r.line([101, 17], [148, 17], 3, "clay");
  for (let i = 0; i < 4; i++) {
    const y = 46 + i * 26;
    if (i < 2) r.check([70, y], 14, "ink");
    else r.ring([77, y], 6, 1.7, i === 2 ? "clay" : "graphite");
    if (i === 2) r.block(95, y - 6, 79, 13, "clay", 4);
    r.scribble([97, y], [70, 53, 72, 45][i]!, i === 2 ? "clay" : "ink", undefined, 0, 2.2);
  }
  r.mark("edit", [153, 85], 68, "clay");
});

export const lesson = picture("cover lesson", 244, 170, (r) => {
  r.block(18, 36, 209, 118, "clay", 12);
  for (const x of [26, 124]) {
    sheet(r, x, 24, 95, 122);
    for (let i = 0; i < 4; i++) r.scribble([x + 13, 85 + i * 13], [68, 44, 63, 53][i]!, "graphite", undefined, 0, 2);
  }
  r.line([122, 27], [122, 141], 2.1, "graphite");
  r.ring([69, 55], 15, 2.6, "ink");
  r.pen(
    [
      [67, 36],
      [76, 62],
      [95, 64],
    ],
    2.4,
    "clay",
  );
  r.pen(
    [
      [143, 67],
      [167, 39],
      [196, 67],
      [143, 67],
    ],
    2.2,
    "ink",
  );
  r.pen(
    [
      [167, 40],
      [167, 64],
      [174, 64],
    ],
    2,
    "clay",
  );
  r.pen(
    [
      [185, 21],
      [185, 48],
      [193, 41],
      [200, 48],
      [200, 21],
    ],
    4,
    "clay",
  );
});

export const journey = picture("cover journey", 244, 170, (r) => {
  for (const [x, y] of [
    [19, 34],
    [87, 19],
    [155, 34],
  ] as const) {
    r.block(x, y, 69, 115, x === 87 ? "panel" : "raised", 5);
    r.pen(
      [
        [x + 12, y + 99],
        [x + 30, y + 72],
        [x + 39, y + 79],
        [x + 55, y + 62],
      ],
      1.9,
      "graphite",
    );
  }
  r.dashes(
    [
      [44, 56],
      [72, 48],
      [114, 62],
      [103, 85],
      [136, 102],
      [176, 92],
      [198, 67],
    ],
    8,
    3,
    "clay",
  );
  r.blot([44, 56], 5.5, "ink");
  r.ring([198, 46], 13, 3, "clay");
  r.pen(
    [
      [185, 46],
      [188, 54],
      [198, 69],
      [209, 53],
      [211, 46],
    ],
    3.2,
    "clay",
  );
  r.blot([198, 46], 4.2, "clay");
  r.ring([48, 122], 14, 1.7, "ink");
  r.pen(
    [
      [41, 131],
      [54, 111],
      [52, 124],
      [41, 131],
    ],
    2.6,
    "ink",
  );
});
