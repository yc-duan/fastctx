import { divide, rounded } from "../film/contours";
import type { Ink, Reel, Tone } from "../film/reel";
import type { Point } from "../pen/shapes";

export function object(r: Reel, points: Point[], tone: Tone = "page", pen: Ink = "ink"): void {
  if (tone !== "page") r.surface(points, "page");
  r.surface(points, tone);
  r.pen(divide([...points, points[0]]), 2.4, pen, undefined, undefined, 0.03);
}

export function box(r: Reel, x: number, y: number, w: number, h: number, radius: number, tone: Tone = "page"): void {
  object(r, rounded(x, y, w, h, radius), tone);
}

export function flash(r: Reel, x: number, y: number): void {
  r.layer("news-flash", () => {
    r.line([x - 5, y - 4], [x - 8, y - 18], 3.5, "clay");
    r.line([x + 3, y - 2], [x + 12, y - 15], 3.5, "clay");
    r.line([x + 8, y + 6], [x + 23, y + 3], 3.5, "clay");
  });
}
