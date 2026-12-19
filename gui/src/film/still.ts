// A small still uses the same nib and theme as a film. Its author supplies
// the geometry. Colors, pressure, outlines and SVG all stay local.
import { divide, oval, pairs, rounded, smooth } from "./contours";
import { picture } from "./picture";
import type { Ink, Reel, Tone } from "./reel";
import type { Point } from "../pen/shapes";

type Pigment = "paper" | "ash" | "apricot" | "ink" | "clay" | "mist" | "tint" | "soft" | "bold" | "fine";
type Brush = "box" | "oval" | "poly" | "blob" | "line" | "flow" | "dash" | "arrow" | "route" | "dot" | "bars" | "rays";

export interface Mark {
  brush: Brush;
  color: Pigment;
  args: number[];
}

const pens: Record<Pigment, [Ink, number]> = {
  ink: ["ink", 3.2], bold: ["ink", 5.4], soft: ["graphite", 2.35], fine: ["graphite", 1.6],
  clay: ["clay", 3.8], paper: ["paper", 2.6], ash: ["graphite", 2.35], mist: ["graphite", 1.6],
  apricot: ["clay", 3.8], tint: ["clay", 3.2],
};

function silhouette(r: Reel, path: Point[], color: Pigment) {
  if (path.length < 3) return;
  const solid = color === "ink" || color === "bold" || color === "clay";
  const clear = color === "mist" || color === "tint" || color === "fine";
  if (solid) {
    r.surface(path, color === "clay" ? "paint" : "ink");
    return;
  }
  const wash: Tone = color === "apricot" || color === "tint" ? "clay" : "raised";
  if (!clear) r.surface(path, "page");
  if (color !== "paper") r.surface(path, wash);
  if (!clear) r.pen(divide([...path, path[0]]), 2.7, "ink", undefined, undefined, 0.02);
}

function draw(r: Reel, { brush, color, args }: Mark) {
  const [x, y, w, h, extra] = args;
  const [ink, width] = pens[color];
  switch (brush) {
    case "box": return silhouette(r, rounded(x, y, w, h, extra), color);
    case "oval": return silhouette(r, oval(x, y, w, h), color);
    case "poly": return silhouette(r, pairs(args, true), color);
    case "blob": return silhouette(r, smooth(pairs(args, true), true), color);
    case "dot": return r.blot([x, y], w, ink);
    case "line":
      if (args.length === 4) return r.line([x, y], [w, h], width, ink);
      return r.pen(divide(pairs(args)), width, ink);
    case "flow": return r.pen(divide(smooth(pairs(args))), width, ink);
    case "dash": return r.dashes(pairs(args), 8.5, width, ink);
    case "arrow":
    case "route": {
      const size = Math.min(width, Math.max(1.6, Math.hypot(x - w, y - h) / 14));
      if (brush === "route") r.blot([x, y], 3.5, ink);
      return r.arrow([x, y], [(x + w) / 2, (y + h) / 2], [w, h], size, ink);
    }
    case "bars":
      return args.slice(3).forEach((height, index) => {
        const cx = x + w * index;
        if (height < 2) r.blot([cx, y], 1.4, ink);
        else r.line([cx, y - height], [cx, y + height], width, ink);
      });
    case "rays":
      for (let i = 0; i < extra; i++) {
        const a = i * Math.PI * 2 / extra - Math.PI / 2;
        const at = (radius: number): Point => [x + Math.cos(a) * radius, y + Math.sin(a) * radius];
        r.line(at(w), at(h), width, ink);
      }
  }
}

const drawn = new WeakMap<Mark[], string>();

export function still(strokes: Mark[]): string {
  const saved = drawn.get(strokes);
  if (saved) return saved;
  const svg = picture("cover film-still", 244, 170, (r) => {
    for (const mark of strokes) draw(r, mark);
  });
  drawn.set(strokes, svg);
  return svg;
}
