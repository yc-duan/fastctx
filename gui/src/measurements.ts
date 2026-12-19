/** Local, window-lifetime aggregates. Neither arguments nor results are
 *  retained, and the set of keys does not grow with the number of pages. */
type Operation =
  | "open" | "talk" | "control" | "plan_read" | "plan_write" | "goal_read" | "goal_update"
  | "change_agent_login" | "risk_pause" | "agent_calls" | "agent_usage" | "assist" | "account_change";

type Metric = Operation | "first_visible_row" | "resume_visible_row";

type Timing = {
  count: number;
  failed: number;
  last: number;
  max: number;
};

const times = new Map<Metric, Timing>();

function record(kind: Metric, elapsed: number, failed = false): void {
  const value = Math.max(0, Math.round(elapsed));
  const sample = times.get(kind) ?? { count: 0, failed: 0, last: 0, max: 0 };
  sample.count++;
  if (failed) sample.failed++;
  sample.last = value;
  sample.max = Math.max(sample.max,value);
  times.set(kind, sample);
}

export function readingTimes(): Record<string, Timing> {
  return Object.fromEntries([...times].map(([key, value]) => [key, { ...value }]));
}

/** Time the complete native call as seen by its caller, including failures. */
export async function timed<T>(name: Operation, work: () => Promise<T>): Promise<T> {
  const began = performance.now();
  try {
    const result = await work();
    record(name, performance.now() - began);
    return result;
  } catch (error) {
    record(name, performance.now() - began, true);
    throw error;
  }
}

/** Count only rows inside the actual viewport. The observation ends on
 *  suspension so that time spent away is not counted as rendering. */
export function firstVisible(again: boolean, done: () => void): IntersectionObserver | null {
  if (document.hidden || typeof IntersectionObserver === "undefined") return null;
  const began = performance.now();
  const observer = new IntersectionObserver((entries) => {
    if (!entries.some(({ target, isIntersecting, intersectionRect }) =>
      target.isConnected && isIntersecting && intersectionRect.height > 0 && intersectionRect.width > 0)) return;
    if (!document.hidden) record(again ? "resume_visible_row" : "first_visible_row", performance.now() - began);
    done();
  });
  return observer;
}
