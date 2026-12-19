// A discrete scale. Each labelled stop is a native choice including its
// share of the line. Changing a stop moves the ink, even with the keyboard.
import { escape } from "../conversation/prose";
import { picture } from "./picture";
import "./scale.css";

const joint = picture(
  "fm-rail",
  100,
  18,
  (r) => {
    r.line([0, 9], [100, 9], 2.6, "graphite");
  },
  true
);
const point = picture("fm-point", 26, 26, (r) => {
  r.blot([13, 13], 5, "graphite");
  r.layer("fm-selected", () => {
    r.ring([13, 13], 10, 2, "clay");
    r.blot([13, 13], 6, "clay");
  });
});

export function scale(name: string, label: string, choices: [string, string][], selected: string): string {
  return `<fieldset class="fm-scale"><legend>${escape(label)}</legend><div>
    ${choices
      .map(
        ([id, word]) => `<label><input type="radio" name="${escape(name)}" value="${escape(id)}" ${id === selected ? "checked" : ""}>
      <span>${joint}${point}<span>${escape(word)}</span></span></label>`
      )
      .join("")}
  </div></fieldset>`;
}
