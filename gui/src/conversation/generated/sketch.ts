// An unfinished landscape, drawn with the same pens as the workbench.
// Only the last brushstroke moves; it doesn't imply a progress estimate.
import { picture } from "../../film/picture";

export const sketch = picture("made-sketch", 112, 78, (r) => {
  r.block(5, 10, 89, 62, "raised", 7);
  r.line([11, 10], [86, 10], 2.2, "graphite");
  r.curve([5, 18], [3, 10], [12, 10], 2.2, "graphite");
  r.line([5, 17], [5, 65], 2.2, "graphite");
  r.curve([5, 64], [5, 72], [13, 72], 2.2, "graphite");
  r.line([12, 72], [87, 72], 2.2, "graphite");
  r.curve([85, 72], [94, 73], [94, 64], 2.2, "graphite");
  r.line([94, 63], [94, 45], 2.2, "graphite");
  r.blot([29, 29], 8, "clay");
  r.surface([[12, 58], [39, 36], [53, 47], [65, 38], [89, 61], [12, 62]], "clay");
  r.pen([[12, 56], [24, 47], [38, 35], [55, 48], [67, 56]], 2.8, "ink");
  r.pen([[52, 45], [65, 35], [72, 41], [88, 53]], 2.4, "ink");
  r.layer("made-stroke", () => r.curve([14, 62], [38, 58], [67, 61], 4, "clay"));
  r.layer("made-brush", () => {
    r.surface([[67, 31], [95, 3], [104, 11], [74, 38], [61, 43]], "paint");
    r.surface([[61, 43], [65, 33], [71, 39]], "ink");
    r.line([69, 30], [76, 36], 2, "paper");
    r.line([92, 6], [100, 13], 2, "paper");
  });
});
