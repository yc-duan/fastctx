// A paper plane lifts a command from a terminal window.
import { oval } from "../film/contours";
import type { Reel } from "../film/reel";
import { box, flash, object } from "./paper";

export function speed(r: Reel): void {
  r.surface(oval(201, 204, 154, 6), "panel");
  box(r, 66, 56, 221, 136, 14, "raised");
  box(r, 58, 49, 221, 136, 14);
  r.line([59, 78], [277, 78], 2, "graphite");
  for (const x of [76, 89, 102]) r.blot([x, 64], 3, x === 76 ? "clay" : "graphite");
  r.pen([[79, 98], [89, 107], [79, 116]], 4, "clay");
  r.line([100, 115], [119, 115], 3, "ink");
  r.check([84, 140], 14, "clay");
  r.scribble([102, 140], 54, "graphite");
  r.check([84, 161], 14, "clay");
  r.scribble([102, 161], 84, "graphite");

  r.layer("news-trail", () => {
    r.curve([148, 109], [181, 104], [220, 88], 3.8, "clay");
    r.curve([191, 118], [226, 111], [254, 99], 2.6, "graphite");
    r.curve([206, 144], [233, 139], [262, 125], 3.5, "clay");
    r.blot([176, 122], 2.8, "ink");
  });
  r.layer("news-plane", () => {
    object(r, [[228, 77], [410, 28], [347, 152], [309, 122], [277, 145], [278, 97]], "page");
    object(r, [[278, 97], [410, 28], [297, 108], [277, 145]], "clay");
    object(r, [[277, 145], [297, 108], [313, 121]], "raised");
    object(r, [[297, 108], [410, 28], [347, 152]], "clay");
    r.pen([[323, 113], [343, 131], [355, 109]], 2.2, "ink");
  });
  flash(r, 392, 118);
}
