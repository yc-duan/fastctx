// Only the explicit open and save commands fetch file bytes. Cancelling
// the read also releases the native request if its source is offline.

import { HeldRead } from "../world/reads";
import { fetchAttachment, saveAs } from "../world/files";
import type { Attachment } from "../world/attachments";

async function fetch(attachment: Attachment, progress: (bytes: number) => void, signal: AbortSignal): Promise<string> {
  signal.throwIfAborted();
  const reading = new HeldRead((status) => progress(status.received));
  const stop = () => reading.release();
  signal.addEventListener("abort", stop, { once: true });
  try {
    const file = await fetchAttachment(attachment, reading);
    signal.throwIfAborted();
    return file.path;
  } finally {
    signal.removeEventListener("abort", stop);
  }
}

export async function download(attachment: Attachment, progress: (bytes: number) => void, signal: AbortSignal): Promise<boolean> {
  const path = await fetch(attachment, progress, signal);
  const result = await saveAs(path, attachment.name);
  if (result.kind === "failed") throw new Error(result.reason);
  return result.kind === "saved";
}

export function opener(open: (path: string) => Promise<void>) {
  return async (attachment: Attachment, progress: (bytes: number) => void, signal: AbortSignal): Promise<void> => {
    await open(await fetch(attachment, progress, signal));
  };
}
