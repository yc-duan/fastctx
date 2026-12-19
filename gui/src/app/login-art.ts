// The highlighted machine is the one that will run the hub.
// Draw a diagram, never a scannable credential.
import { picture } from "../film/picture";
import type { Reel } from "../film/reel";

function screen(r: Reel, x: number, y: number, hub = false) {
  r.block(x, y, 94, 62, "raised", 7);
  r.block(x + 5, y + 5, 84, 50, "page", 4);
  r.line([x + 47, y + 62], [x + 47, y + 73], 2.2, "graphite");
  r.line([x + 29, y + 74], [x + 65, y + 74], 2.5, "graphite");
  r.line([x + 6, y + 1], [x + 85, y + 1], 1.7, "graphite");
  r.blot([x + 83, y + 59], 1.8, hub ? "clay" : "graphite");
}

function hubMark(r: Reel, x: number, y: number) {
  for (const [dx, dy] of [[-16, -8], [17, -9], [0, 15]] as const) {
    r.line([x, y], [x + dx, y + dy], 1.6, "graphite");
    r.blot([x + dx, y + dy], 4.4, "ink");
  }
  r.blot([x, y], 6.5, "clay");
}

function route(r: Reel, left: number, right: number) {
  r.curve([left, 56], [left + 11, 56], [left + 15, 47], 2, "graphite");
  r.curve([left + 15, 47], [left + 23, 33], [right, 35], 2, "graphite");
  r.layer("nw-signal", () => r.blot([left + 15, 47], 4.3, "clay"));
}

export const localHub = picture("nw-local", 200, 100, (r) => {
  screen(r, 7, 12, true);
  hubMark(r, 54, 41);
  route(r, 101, 141);
  r.block(140, 11, 51, 35, "raised", 4);
  r.scribble([148, 25], 29, "graphite", undefined, undefined, 1.9);
  r.block(136, 46, 59, 5, "raised", 3);
  r.line([118, 46], [118, 76], 1.6, "graphite");
  r.line([118, 76], [151, 76], 1.6, "graphite");
  r.block(151, 59, 21, 36, "raised", 4);
  r.line([157, 90], [166, 90], 1.7, "ink");
});

export const serverHub = picture("nw-server", 200, 100, (r) => {
  screen(r, 7, 12);
  r.pen([[26, 28], [34, 36], [26, 43]], 2.6, "ink");
  r.scribble([43, 36], 36, "graphite", undefined, undefined, 2.4);
  r.line([43, 46], [61, 46], 2.3, "graphite");
  route(r, 101, 140);
  for (const y of [17, 43, 69]) {
    r.block(138, y, 56, 21, "raised", 5);
    r.line([146, y + 11], [165, y + 11], 2.4, "ink");
    r.blot([184, y + 11], 2.8, y === 17 ? "clay" : "graphite");
  }
  r.line([146, 17], [188, 17], 1.8, "graphite");
});

export const joining = picture("nw-join", 200, 100, (r) => {
  screen(r, 7, 12);
  r.mark("key", [31, 19], 46, "ink");
  route(r, 101, 140);
  r.block(139, 14, 56, 66, "clay", 10);
  hubMark(r, 167, 45);
});

function finder(r: Reel, x: number, y: number) {
  r.block(x, y, 14, 14, "raised", 2);
  r.line([x, y], [x + 14, y], 1.7, "ink");
  r.line([x, y], [x, y + 14], 1.6, "ink");
  r.line([x, y + 14], [x + 14, y + 14], 1.6, "ink");
  r.line([x + 14, y + 14], [x + 14, y], 1.7, "ink");
  r.blot([x + 7, y + 7], 3.8, "ink");
}

export const scanFromComputer = picture("nw-scan", 284, 138, (r) => {
  r.block(8, 18, 176, 96, "panel", 10);
  r.line([9, 29], [9, 95], 1.7, "graphite");
  r.line([13, 19], [165, 18], 1.8, "graphite");
  r.block(2, 113, 187, 10, "raised", 5);
  r.line([16, 123], [170, 123], 1.7, "graphite");
  r.block(18, 28, 69, 76, "page", 6);
  r.mark("phone", [21, 31], 25, "ink");
  r.scribble([48, 45], 25, "ink", undefined, undefined, 2);
  r.scribble([27, 67], 42, "graphite", undefined, undefined, 1.9);
  r.block(26, 80, 50, 15, "clay", 6);
  r.scribble([33, 88], 35, "clay", undefined, undefined, 1.9);
  r.block(97, 32, 66, 66, "page", 7);
  finder(r, 108, 43);
  finder(r, 138, 43);
  finder(r, 108, 73);
  r.line([133, 65], [148, 65], 3, "ink");
  r.line([131, 74], [131, 85], 3.5, "ink");
  r.line([142, 76], [151, 83], 3.5, "ink");
  r.dashes([[162, 48], [221, 26]], 6, 1.8, "graphite");
  r.dashes([[162, 83], [221, 102]], 6, 1.8, "graphite");
  r.block(206, 6, 69, 125, "raised", 11);
  r.block(211, 13, 59, 108, "page", 8);
  r.line([230, 125], [249, 125], 2.1, "ink");
  r.mark("scan", [214, 35], 54, "ink");
  r.layer("nw-beam", () => r.line([219, 62], [263, 62], 3.4, "clay"));
});
