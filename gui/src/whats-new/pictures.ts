// These are illustrations for the shipped pages, independent of the user's machines.
import { divide, oval, rounded, smooth } from "../film/contours";
import { picture } from "../film/picture";
import type { Ink, Reel, Tone } from "../film/reel";
import type { Point } from "../pen/shapes";

function object(r: Reel, points: Point[], tone: Tone = "page", pen: Ink = "ink"): void {
  if (tone !== "page") r.surface(points, "page");
  r.surface(points, tone);
  r.pen(divide([...points, points[0]]), 2.4, pen, undefined, undefined, 0.03);
}

function box(r: Reel, x: number, y: number, w: number, h: number, radius: number, tone: Tone = "page"): void {
  object(r, rounded(x, y, w, h, radius), tone);
}

function flash(r: Reel, x: number, y: number): void {
  r.layer("news-flash", () => {
    r.line([x - 5, y - 4], [x - 8, y - 18], 3.5, "clay");
    r.line([x + 3, y - 2], [x + 12, y - 15], 3.5, "clay");
    r.line([x + 8, y + 6], [x + 23, y + 3], 3.5, "clay");
  });
}

function server(r: Reel, x: number, y: number, width: number): void {
  for (const offset of [0, 25]) {
    const top = y + offset;
    box(r, x, top, width, 22, 5);
    r.line([x + 10, top + 11], [x + width * 0.53, top + 11], 3, "graphite");
    r.blot([x + width - 12, top + 11], 3.5, "clay");
  }
}

function world(r: Reel): void {
  const columns = [102, 238, 374];
  for (const x of columns) {
    r.line([x, 76], [x, 107], 2.3, "graphite");
    r.blot([x, 107], 4, "graphite");
  }
  r.line([102, 107], [374, 107], 2.4, "graphite");
  for (const x of [161, 315]) {
    r.line([x, 107], [x, 141], 2.4, "clay");
    r.blot([x, 107], 4.4, "clay");
  }
  box(r, 57, 29, 90, 55, 7);
  r.scribble([70, 48], 60, "ink");
  r.scribble([70, 63], 39, "graphite");
  box(r, 48, 79, 108, 8, 4, "raised");
  r.line([91, 81], [112, 81], 2, "graphite");
  box(r, 218, 17, 40, 71, 7);
  r.line([232, 23], [244, 23], 2.6, "graphite");
  r.block(226, 32, 24, 13, "clay", 4);
  r.scribble([226, 56], 24, "ink");
  r.scribble([226, 66], 17, "graphite");
  r.blot([238, 81], 2.3, "graphite");
  server(r, 333, 36, 82);
  r.surface(oval(233, 211, 170, 6), "panel");
  r.block(70, 135, 161, 68, "raised", 13);
  box(r, 65, 129, 161, 68, 13);
  r.block(78, 142, 42, 42, "clay", 12);
  r.mark("ask", [82, 146], 34, "clay");
  r.scribble([133, 154], 75, "ink");
  r.scribble([133, 172], 54, "graphite");
  flash(r, 61, 127);
  r.block(257, 135, 152, 68, "raised", 13);
  box(r, 252, 129, 152, 68, 13);
  r.mark("terminal", [266, 145], 35, "ink");
  r.line([312, 154], [383, 154], 3.5, "graphite");
  r.line([312, 174], [358, 174], 3.5, "clay");
  r.blot([366, 174], 3.8, "clay");
}

function reading(r: Reel): void {
  r.surface(oval(240, 208, 173, 7), "panel");
  object(r, [[78, 52], [204, 53], [231, 62], [254, 53], [380, 49], [385, 192], [252, 195], [230, 204], [210, 195], [73, 192]], "raised");
  object(r, smooth([[91, 44], [183, 37], [231, 52], [231, 194], [181, 180], [86, 181]], false), "page");
  object(r, smooth([[231, 52], [277, 38], [369, 40], [371, 180], [289, 180], [231, 194]], false), "page");
  r.curve([231, 53], [225, 140], [231, 194], 2, "graphite");
  r.block(114, 92, 96, 17, "clay", 4);
  for (const [index, length] of [68, 84, 84, 57, 73, 47].entries()) {
    r.scribble([119, 68 + index * 16], length, index === 2 ? "ink" : "graphite");
  }
  r.layer("news-bookmark", () => {
    r.surface([[160, 35], [183, 35], [185, 88], [172, 78], [161, 88]], "paint");
    r.line([163, 35], [180, 35], 2, "ink");
  });
  r.block(255, 70, 88, 28, "bubble", 8);
  r.scribble([264, 84], 68, "ink");
  r.scribble([249, 115], 88, "ink");
  r.scribble([249, 131], 61, "graphite");
  r.scribble([249, 147], 82, "graphite");
  r.scribble([249, 163], 40, "graphite");
  r.layer("news-message", () => {
    box(r, 307, 12, 101, 48, 14, "clay");
    r.surface([[325, 56], [322, 72], [346, 56]], "page");
    r.surface([[325, 56], [322, 72], [346, 56]], "clay");
    r.pen([[326, 59], [322, 72], [343, 59]], 2.5, "ink");
    for (const x of [339, 357, 375]) r.blot([x, 36], 4.4, "clay");
  });
  r.arrow([400, 86], [418, 139], [390, 169], 3, "clay");
}

function terminal(r: Reel): void {
  r.surface(oval(243, 200, 194, 8), "panel");
  r.pen(smooth([[340, 82], [374, 85], [384, 39], [419, 39], [413, 113]]), 3, "clay");
  server(r, 346, 100, 91);
  r.line([390, 147], [390, 181], 2.6, "graphite");
  r.line([390, 181], [328, 181], 2.6, "graphite");
  box(r, 100, 28, 235, 151, 14, "raised");
  box(r, 111, 40, 213, 128, 8);
  r.line([112, 62], [323, 62], 2, "graphite");
  for (const x of [123, 134, 145]) r.blot([x, 51], 2.6, x === 123 ? "clay" : "graphite");
  r.pen([[129, 78], [137, 86], [129, 94]], 3.4, "clay");
  r.text([151, 93], "fastctx ui", 22, "ink", 0, { mono: true });
  r.layer("news-caret", () => r.line([290, 78], [290, 97], 4, "clay"));
  r.check([137, 120], 16, "clay");
  r.scribble([158, 120], 137, "graphite");
  r.blot([137, 143], 4, "graphite");
  r.scribble([158, 143], 96, "ink");
  object(r, [[99, 174], [336, 174], [363, 188], [356, 195], [80, 195], [73, 188]], "page");
  r.line([75, 188], [361, 188], 2, "graphite");
  r.block(192, 178, 52, 6, "raised", 3);
  r.curve([48, 155], [20, 155], [49, 179], 3.2, "ink");
  box(r, 45, 144, 43, 44, 8, "clay");
  r.curve([46, 148], [67, 156], [88, 148], 2.2, "ink");
  r.curve([58, 136], [45, 121], [60, 110], 2.3, "graphite");
  r.curve([72, 133], [60, 124], [74, 116], 2.2, "graphite");
  flash(r, 338, 27);
}

const drawings: Record<string, (reel: Reel) => void> = { world, reading, terminal };

export function illustration(name: string): string {
  return picture(`news-art news-${name}`, 480, 228, drawings[name] ?? world);
}
