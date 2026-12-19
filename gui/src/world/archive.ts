import { Channel, invoke } from "@tauri-apps/api/core";
import { inShell, unwatch } from "./bridge";
import type { HistoryScope } from "./history";
import type { Saved } from "./files";

export type ArchiveSource =
  | {kind:"project"; project:string}
  | {kind:"notes"; scope:HistoryScope};

export type ArchiveProgress =
  | {kind:"preparing"; id:number; done:number; total:number}
  | {kind:"saving"};

/** The native picker owns cancellation once it opens. Until then the
 *  operation is a disposable watch, just like a long-running read. */
export async function exportArchive(source: ArchiveSource, report: (state: ArchiveProgress) => void, signal: AbortSignal): Promise<Saved> {
  if (!inShell()) throw new Error("The native destination picker is unavailable");
  const progress = new Channel<ArchiveProgress>();
  let watch: number | undefined;
  const stop = () => {
    if (watch !== undefined) void unwatch(watch).catch(() => {});
    watch = undefined;
  };
  progress.onmessage = (state) => {
    watch = state.kind === "preparing" ? state.id : undefined;
    if (signal.aborted) return stop();
    report(state);
  };
  signal.addEventListener("abort", stop, {once:true});
  try {
    return await invoke<Saved>("export_archive", {source, progress});
  } finally {
    signal.removeEventListener("abort", stop);
  }
}
