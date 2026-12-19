import { readerNow } from "./reader";
import { glyph } from "../conversation/glyphs";
import { exportText } from "../world/files";
import type { CallCursor } from "../world/usage-calls";
import { feed, type CallsQuery, type Login } from "./data";
import { count } from "./format";
import { draw, say } from "./state";
import { t as text } from "../labels";
import { escape } from "./ui";



interface Exporting {
  stop: AbortController;
  count: number;
  total: number | null;
  choosing: boolean;
}

const active = new Map<string, Exporting>();
const errors = new Map<string, string>();

export function cancelExports(): void {
  for (const job of active.values()) job.stop.abort();
  active.clear();
  errors.clear();
}

export function exportButton(login: Login, enabled: boolean): string {
  if (!feed.csv) return "";
  const job = active.get(login.id);
  const progress = job ? count(job.count) + (job.total === null ? "" : " / " + count(job.total)) : "";
  const failed = errors.get(login.id);
  const title = job ? text("取消导出", "Cancel export") : text("导出符合当前筛选条件的全部调用", "Export all matching calls");
  const label = job ? (job.choosing ? text("保存中…", "Saving…") : progress) : failed ? text("重新导出", "Retry export") : text("导出 CSV", "Export CSV");
  return `<button type="button" data-act="export-calls" class="lg-word lg-export" title="${title}" aria-label="${title}" ${(job ? job.choosing : !enabled) ? "disabled" : ""}>
    ${glyph(job && !job.choosing ? "close" : "save", 17)}<span>${label}</span>
  </button>${failed ? `<span role="alert" class="lg-export-error lg-wrong">${escape(failed)}</span>` : ""}`;
}

/** Keep the filter and reader fixed until the last chunk is staged. */
export async function exportCalls(login: Login, query: CallsQuery): Promise<void> {
  const running = active.get(login.id);
  if (running) {
    if (!running.choosing) running.stop.abort();
    return;
  }
  const csv = feed.csv;
  if (!csv) return;
  const reader = readerNow();
  const job: Exporting = { stop: new AbortController(), count: 0, total: null, choosing: false };
  errors.delete(login.id);
  active.set(login.id, job);
  draw();
  const verify = () => {
    if (job.stop.signal.aborted || readerNow() !== reader) throw new DOMException("Cancelled", "AbortError");
  };
  const chunks = async function* () {
    let before: CallCursor | null = null;
    do {
      verify();
      const part = await csv(login, query, before);
      verify();
      if (!before) job.total = part.total;
      job.count += part.count;
      before = part.next;
      draw();
      yield part.csv;
    } while (before);
    verify();
    if (job.total !== null && job.count !== job.total) throw new Error(text("导出时账本发生变化，请重试", "The ledger changed during export. Retry."));
    job.choosing = true;
    draw();
  };
  try {
    const name = `fastctx-calls-${login.family}-${new Date().toISOString().slice(0, 10)}.csv`;
    const outcome = await exportText(chunks(), name);
    if (active.get(login.id) !== job) return;
    if (outcome.kind === "failed") throw new Error(outcome.reason);
    if (outcome.kind === "saved") say(text(`已导出 ${count(job.count)} 条调用`, `Exported ${count(job.count)} calls`));
  } catch (error) {
    if (active.get(login.id) !== job || job.stop.signal.aborted || reader !== readerNow()) return;
    const reason = error instanceof Error ? error.message : String(error);
    errors.set(login.id, text("导出失败。", "Export failed. ") + reason);
  } finally {
    if (active.get(login.id) === job) {
      active.delete(login.id);
      draw();
    }
  }
}
