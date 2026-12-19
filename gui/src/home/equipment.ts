import { machine, picture, type Machine } from "../film/picture";

export const hub = picture("net-hub", 102, 82, (r) => {
  r.block(16, 15, 68, 50, "panel", 14);
  r.block(10, 10, 68, 51, "raised", 12);
  r.frame(10, 10, 68, 51, 60, 2.4, "graphite");
  r.line([21, 26], [51, 26], 3.2, "ink");
  r.line([21, 35], [39, 35], 3.2, "graphite");
  r.ring([63, 27], 6, 2.6, "clay");
  r.blot([63, 27], 2.5, "clay");
  for (let pin = 0; pin < 5; pin++) r.line([22 + pin * 6, 45], [22 + pin * 6, 52], 2.7, "graphite");
  r.curve([62, 48], [99, 46], [93, 62], 2.4, "ink");
  r.curve([93, 62], [92, 73], [70, 73], 2.4, "ink");
  r.line([70, 73], [50, 73], 2.4, "ink");
  r.blot([50, 73], 3, "clay");
});

const cluster = picture("net-cluster", 160, 112, (r) => {
  for (const [x, y] of [[53, 5], [7, 33]] as const) {
    r.block(x, y, 100, 63, "raised", 9);
    r.line([x + 51, y + 63], [x + 51, y + 73], 4, "graphite");
    r.line([x + 30, y + 74], [x + 70, y + 74], 4, "graphite");
    r.scribble([x + 14, y + 23], 65, "ink");
    r.scribble([x + 14, y + 40], 40, "graphite");
  }
});

const assistant = picture("net-assist", 94, 76, (r) => {
  r.frame(9, 7, 76, 62, 10, 2.6, "clay");
  r.mark("agents", [23, 14], 48, "ink");
});

export function equipment(form: Machine | "group" | "assist"): string {
  if (form === "group") return cluster;
  if (form === "assist") return assistant;
  return machine(form);
}

export const trunk = picture("net-wire", 70, 118, (r) => {
  r.line([12, 0], [12, 88], 2.6, "graphite");
  r.curve([12, 88], [12, 105], [31, 105], 2.6, "graphite");
  r.line([31, 105], [65, 105], 2.6, "graphite");
  r.blot([65, 105], 4.7, "graphite");
}, true);
