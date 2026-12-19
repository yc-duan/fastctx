import { goalPast, goalRead, goalShown, goalUpdate, watchGoal, type GoalChange, type GoalPiece, type GoalTarget, type GoalView } from "../world/goal";
import { recordWatch } from "./record-watch";
import type { SideSeams } from "./seams";
import type { GoalShown } from "./types";

/** Save the user's text over the current revision, re-evaluating open vs.
 *  edit each time. A delayed control stays with its particular goal. */
export function liveGoal(target: GoalTarget): SideSeams["goal"] {
  let current: GoalView | null = null;
  let generation = 0;
  let draw: ((goal: GoalShown | null) => void) | null = null;
  const receive = (view: GoalView, notified: boolean) => {
    if (current && ((view.version ?? 0) < (current.version ?? 0) || (!notified && current.version === view.version))) return;
    current = view;
    draw?.(goalShown(view));
  };

  async function change(version: number | undefined, make: (view: GoalView | null) => GoalChange): Promise<boolean> {
    const active = generation;
    const original = current;
    const initial = make(original);
    const writing = initial.change === "open" || initial.change === "edit";
    if (!writing && version !== undefined && version !== original?.version) return false;
    let view = original;
    for (let attempt = 0; attempt < 3; attempt++) {
      const result = await goalUpdate(target, crypto.randomUUID(), view?.version ?? null, make(view));
      if (active !== generation) return false;
      if (result.result === "goal") {
        receive(result.view, false);
        return true;
      }
      const read = await goalRead(target);
      if (active !== generation) return false;
      receive(read, false);
      view = current;
      if (!view || (!writing && original?.goal?.id !== view.goal?.id)) return false;
    }
    return false;
  }

  return {
    watch(show, report) {
      generation++;
      draw = show;
      const trouble = (detail: string) => report?.({ detail, retry: () => watch.retry() });
      const watch = recordWatch<GoalPiece>((take) => watchGoal(target, take), (piece) => {
        if (piece.kind === "interrupted") {
          if (piece.terminal) {
            generation++;
            current = null;
            show(null, true);
          }
          trouble(piece.error);
          return;
        }
        report?.(null);
        receive(piece.view, true);
      }, trouble);
      return () => {
        generation++;
        watch.stop();
        draw = null;
      };
    },
    set: (objective, version, standing) => change(version, (view) => {
      const goal = view?.goal;
      return goal && goal.status !== "complete" ? { change: "edit", objective } : { change: "open", objective, ...(standing ? { standing: true } : {}) };
    }),
    past: () => goalPast(target),
    pause: (version) => change(version, () => ({ change: "pause" })),
    resume: (version) => change(version, () => ({ change: "resume" })),
    clear: (version) => change(version, () => ({ change: "clear" })),
  };
}
