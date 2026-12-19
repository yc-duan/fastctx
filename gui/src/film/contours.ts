import type { Point } from "../pen/shapes";

const circle = Math.PI * 2;
const distance = ([x, y]: Point, [u, v]: Point) => Math.hypot(u - x, v - y);

export function pairs(coords: number[], closed = false): Point[] {
  const points: Point[] = [];
  for (let i = 0; i < coords.length; i += 2) {
    const p: Point = [coords[i], coords[i + 1]];
    if (!points.length || distance(points.at(-1)!, p) > 0) points.push(p);
  }
  if (closed && points.length > 1 && distance(points[0], points.at(-1)!) === 0) points.pop();
  return points;
}

/** Interpolate the given points with a Catmull–Rom spline. Closing a
 * silhouette uses the same tangent on both sides of the join. */
export function smooth(points: Point[], closed = false): Point[] {
  const n = points.length;
  if (n < 3) return points;
  const out: Point[] = [];
  const at = (index: number) => points[closed ? (index + n) % n : Math.min(n - 1, Math.max(0, index))];
  for (let i = 0; i < n - (closed ? 0 : 1); i++) {
    const a = at(i - 1), b = at(i), c = at(i + 1), d = at(i + 2);
    const steps = Math.max(5, Math.min(26, Math.ceil(distance(b, c) / 4)));
    for (let j = 0; j < steps; j++) {
      const t = j / steps;
      const coord = (k: 0 | 1) => b[k] + 0.5 * t * (
        c[k] - a[k] + t * (2 * a[k] - 5 * b[k] + 4 * c[k] - d[k] + t * (3 * (b[k] - c[k]) + d[k] - a[k]))
      );
      out.push([coord(0), coord(1)]);
    }
  }
  if (!closed) out.push(points[n - 1]);
  return out;
}

export function oval(x: number, y: number, rx: number, ry: number): Point[] {
  const count = Math.max(20, Math.ceil(1.35 * Math.max(rx, ry)));
  return Array.from({ length: count }, (_, i) => {
    const a = i * circle / count;
    const radius = 1 + Math.sin(a * 3 + 1) * 0.013 + Math.cos(a * 5) * 0.007;
    return [x + Math.cos(a) * rx * radius, y + Math.sin(a) * ry * radius];
  });
}

export function rounded(x: number, y: number, w: number, h: number, corner: number): Point[] {
  const r = Math.min(w / 2, h / 2, corner);
  if (!r) return [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
  const out: Point[] = [];
  const arc = (cx: number, cy: number, start: number) => {
    for (let i = 0; i <= 6; i++) {
      const a = start + i * circle / 24;
      out.push([cx + Math.cos(a) * r, cy + Math.sin(a) * r]);
    }
  };
  arc(x + w - r, y + r, -Math.PI / 2);
  arc(x + w - r, y + h - r, 0);
  arc(x + r, y + h - r, Math.PI / 2);
  arc(x + r, y + r, Math.PI);
  return out;
}

/** Long straight segments need intermediate points for nib pressure. */
export function divide(path: Point[]): Point[] {
  const out = [path[0]];
  for (let i = 1; i < path.length; i++) {
    const p = path[i - 1], q = path[i];
    const n = Math.max(1, Math.ceil(distance(p, q) / 5));
    for (let j = 1; j <= n; j++) out.push([p[0] + (q[0] - p[0]) * j / n, p[1] + (q[1] - p[1]) * j / n]);
  }
  return out;
}
