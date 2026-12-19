// Small drawings share the film's washes, marks and handwriting. Keep the
// words and controls in HTML so the same scene can wrap, zoom and take focus.
import { Reel } from "./reel";
import "./film.css";
import "./picture.css";

export function picture(name: string, width: number, height: number, draw: (reel: Reel) => void, stretch = false): string {
  const reel = new Reel(name, width, height);
  draw(reel);
  return reel.picture(name, stretch);
}

export type Machine = "desktop" | "laptop" | "server" | "phone";

export function machine(kind: Machine): string {
  return devices[kind];
}

function equipment(kind: Machine): string {
  return picture(`film-machine fm-${kind}`, 160, 112, (r) => {
    switch (kind) {
      case "phone":
        r.block(52, 4, 56, 104, "raised", 12);
        r.line([70, 96], [90, 96], 3.4, "graphite");
        r.layer("fm-writing", () => {
          r.scribble([61, 35], 38, "ink");
          r.scribble([61, 54], 32, "graphite");
        });
        break;
      case "desktop":
        r.block(14, 6, 132, 82, "raised", 9);
        r.line([80, 89], [80, 104], 4, "graphite");
        r.line([56, 105], [104, 105], 4.2, "graphite");
        r.layer("fm-writing", () => {
          r.scribble([34, 36], 96, "ink");
          r.scribble([34, 58], 74, "graphite");
        });
        break;
      case "laptop":
        r.block(20, 12, 120, 78, "raised", 8);
        r.block(3, 88, 154, 13, "panel", 6);
        r.line([62, 90], [98, 90], 3, "graphite");
        r.layer("fm-writing", () => {
          r.scribble([38, 41], 86, "ink");
          r.scribble([38, 63], 62, "graphite");
        });
        break;
      case "server":
        for (const y of [10, 61]) {
          r.block(23, y, 114, 43, "raised", 8);
          r.line([38, y + 21], [86, y + 21], 3.8, "graphite");
          r.blot([117, y + 21], 4.8, "ink");
        }
        break;
    }
  });
}

const devices = {
  phone: equipment("phone"),
  desktop: equipment("desktop"),
  laptop: equipment("laptop"),
  server: equipment("server"),
};

/** A single highlighted sheet. The soft fill and dashed place are separate,
 * so the sheet can move without moving its destination. */
export const page = picture("film-document", 92, 110, (r) => {
  r.block(10, 10, 72, 90, "raised", 7);
  r.block(10, 10, 72, 90, "clay", 7);
  r.scribble([21, 32], 55, "ink");
  r.scribble([21, 51], 43, "graphite");
  r.scribble([21, 70], 48, "ink");
  r.frame(4, 4, 84, 102, 13, 2.6, "clay");
});

export const conversation = picture("film-conversation", 166, 120, (r) => {
  r.block(3, 3, 160, 114, "raised", 12);
  r.block(64, 14, 88, 25, "bubble", 9);
  r.layer("fm-question", () => r.scribble([73, 26], 72, "ink"));
  r.mark("claude", [11, 46], 24, "clay");
  r.scribble([40, 58], 110, "ink");
  r.scribble([40, 78], 70, "graphite");
  r.block(88, 87, 64, 20, "bubble", 8);
  r.layer("fm-question", () => r.scribble([98, 97], 45, "ink"));
});

export const pages = picture("film-pages", 148, 110, (r) => {
  r.block(40, 5, 94, 76, "panel", 8);
  r.block(26, 16, 94, 76, "panel", 8);
  r.block(12, 28, 94, 76, "raised", 8);
  r.scribble([24, 49], 73, "ink");
  r.scribble([24, 68], 64, "graphite");
  r.scribble([24, 86], 43, "graphite");
});

/** The short join between two controls stretches with the space between them. */
export const thread = picture(
  "film-join",
  100,
  24,
  (r) => {
    r.line([1, 12], [99, 12], 2.1, "graphite");
    r.layer("fm-traveller", () => r.blot([4, 12], 4.4, "clay"));
  },
  true
);
