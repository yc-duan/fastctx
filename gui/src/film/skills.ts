// The skills page's film, under its question mark (`world-gui.md`, 功能):
// each of the account's computers keeps the skills as folders; one is
// changed on this computer, the change goes up to the hub and down to the
// others, and the computer that was offline catches up once it is back.
// Thirteen seconds, small: one composition, as a card over the page is
// wide on a phone too.

import type { Point } from "../pen/shapes";
import { Reel, type Built } from "./reel";

export interface SkillsFilmWords {
  /** What is said under the film, in order. */
  captions: readonly [string, string, string, string];
  /** The hub, as the interface names it. */
  hub: string;
  /** This computer, a laptop and a server, as the film names them. */
  machines: readonly [string, string, string];
}

const WIDTH = 1000;
const HEIGHT = 500;
const HUB: Point = [500, 104];
/** Where each computer's mark stands: this one, the laptop, the server. */
const MACHINES: readonly Point[] = [
  [190, 300],
  [500, 300],
  [810, 300],
];
const MARKS = ["desktop", "laptop", "server"] as const;
const LABEL = 30;
/** When the server, offline until then, comes back. */
const BACK = 10100;

export function skillsFilm(words: SkillsFilmWords): Built {
  const reel = new Reel("skills", WIDTH, HEIGHT);
  const [first, second, third, fourth] = words.captions;
  reel.say(200, first);
  reel.say(3600, second);
  reel.say(6800, third);
  reel.say(10000, fourth);

  // Each computer and its folder of skills; the server faint, as offline.
  const machine = (index: number, when: number) => {
    const [x, y] = MACHINES[index]!;
    reel.mark(MARKS[index]!, [x - 52, y - 52], 104, "graphite", when);
    reel.text([x, y + 84], words.machines[index]!, LABEL, "graphite", when + 150, { anchor: "middle" });
    reel.mark("folder", [x - 26, y + 104], 52, "ink", when + 600);
  };
  machine(0, 300);
  machine(1, 500);
  const [sx, sy] = MACHINES[2]!;
  reel.group([sx, sy], [{ t: 0, o: 0.35 }, { t: BACK, o: 0.35 }, { t: BACK + 300, o: 1 }], () => machine(2, 700));

  // The hub, and each computer's line up to it.
  const [hx, hy] = HUB;
  reel.ring([hx, hy], 24, 3.2, "ink", 1700, 420);
  reel.blot([hx, hy], 6, "ink", 2100);
  reel.text([hx, hy - 44], words.hub, LABEL, "ink", 2200, { anchor: "middle" });
  const lines = MACHINES.map(([x, y]) => square([x, y - 66], [hx, hy + 30]));
  lines.forEach((line, index) => reel.dashes(line, 22, 3.2, "graphite", 2400 + index * 200, 600));

  // This computer's folder changed: a file set in it, written.
  const [dx, dy] = MACHINES[0]!;
  reel.mark("file", [dx + 36, dy + 106], 46, "clay", 3900);
  reel.scribble([dx + 90, dy + 134], 64, "clay", 4300, 600, 3);

  // The change goes up to the hub and down to the laptop.
  const down = (line: Point[]) => [...line].reverse();
  reel.travel(lines[0]!, 9, "clay", 6900, 900);
  reel.travel(down(lines[1]!), 9, "clay", 7800, 800);
  reel.check([MACHINES[1]![0] + 40, MACHINES[1]![1] + 124], 30, "clay", 8700);

  // The server comes back and catches up.
  reel.travel(down(lines[2]!), 9, "clay", BACK + 400, 900);
  reel.check([sx + 40, sy + 124], 30, "clay", BACK + 1400);

  return reel.build(13200);
}

/** A square path, as the machines page draws its lines: up from `from`,
 *  across, then up into `to`. */
function square(from: Point, to: Point): Point[] {
  const turn = from[1] - (from[1] - to[1]) * 0.55;
  return [from, [from[0], turn], [to[0], turn], to];
}
