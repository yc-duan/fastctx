import type { GoalShown } from "./types";

type Goal = Pick<GoalShown, "id" | "objective" | "status" | "standing">;

/** Runtime bookkeeping can advance a revision without changing what the
 *  user saw. An action can follow those revisions, never a different goal. */
export function sameGoal(before: Goal | null | undefined, now: Goal | null | undefined): boolean {
  return before?.id === now?.id && before?.objective === now?.objective &&
    before?.status === now?.status && !!before?.standing === !!now?.standing;
}
