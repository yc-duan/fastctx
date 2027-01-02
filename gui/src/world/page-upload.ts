import { Channel, invoke } from "@tauri-apps/api/core";
import type { Attachment, SentUploadTarget } from "./attachments";
import type { ComposerAttachmentAdded, ComposerUploadScope } from "./composer";

/** A local file path on desktop or an opaque provider reference on Android. */
export interface PickedDocument {
  document: string;
  name: string;
  size: number;
  type: string;
  preview?: string;
}

export type SelectedFile = File | PickedDocument;

export function picture(file: SelectedFile): string | null {
  return "document" in file ? (file.preview ?? null) : URL.createObjectURL(file);
}

interface Slice {
  ticket: number;
  offset: number;
  length: number;
  hashing: boolean;
}

type Destination = { kind: "new"; target: SentUploadTarget } | { kind: "composer"; resident: string; scope: ComposerUploadScope };

export type Progress = (bytes: number, hashing?: boolean) => void;

/** Android serializes raw Tauri bodies as arrays of JSON numbers. */
function encoded(piece: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const data = String(reader.result);
      resolve(data.slice(data.indexOf(",") + 1));
    };
    reader.onerror = () => reject(reader.error);
    reader.onabort = () => reject(new Error("The file read was interrupted"));
    reader.readAsDataURL(piece);
  });
}

/** The native reader requests one slice as it needs it. It may read the
 *  file again for a retry using the original draft operation. */
export function uploadFile(
  machine: string,
  source: SelectedFile,
  destination: Extract<Destination, { kind: "composer" }>,
  progress?: Progress,
  signal?: AbortSignal
): Promise<ComposerAttachmentAdded>;
export function uploadFile(
  machine: string,
  source: SelectedFile,
  destination: Extract<Destination, { kind: "new" }>,
  progress?: Progress
): Promise<{ attachment: Attachment }>;
export async function uploadFile(
  machine: string,
  source: SelectedFile,
  destination: Destination,
  progress?: Progress,
  signal?: AbortSignal
): Promise<{ attachment: Attachment }> {
  const android = /Android/i.test(navigator.userAgent);
  const take = new Channel<Slice>();
  let active = true;
  take.onmessage = async ({ ticket, offset, length, hashing }) => {
    if (!active || signal?.aborted) return;
    if ("document" in source) {
      progress?.(offset + length, hashing);
      return;
    }
    try {
      if (signal?.aborted) throw new Error("The attachment was removed");
      const piece = source.slice(offset, offset + length);
      if (piece.size !== length) throw new Error("The selected file changed");
      if (android) {
        await invoke("upload_slice", { ticket, data: await encoded(piece) });
      } else {
        const bytes = new Uint8Array(await piece.arrayBuffer());
        await invoke("upload_slice", bytes, { headers: { ticket: String(ticket) } });
      }
      if (active && !signal?.aborted) progress?.(offset + length, hashing);
    } catch (error) {
      await invoke("upload_slice", { ticket, error: String(error) }).catch(() => {});
    }
  };
  signal?.throwIfAborted();
  const attempt = crypto.randomUUID();
  const stop = () => {
    void invoke("cancel_upload", { attempt }).catch(() => {});
  };
  signal?.addEventListener("abort", stop, { once: true });
  try {
    return await invoke("upload_file", {
      file: {
        attempt,
        machine: machine || null,
        name: source.name || "file",
        media_type: source.type,
        size: source.size,
        destination,
        ...("document" in source ? { document: source.document } : {}),
      },
      take,
    });
  } finally {
    active = false;
    signal?.removeEventListener("abort", stop);
  }
}

export async function sendFile(machine: string, source: SelectedFile, target: SentUploadTarget, progress?: Progress): Promise<Attachment> {
  try {
    const result = await uploadFile(machine, source, { kind: "new", target }, progress);
    return result.attachment;
  } catch (error) {
    if (error && typeof error === "object" && "message" in error) throw String(error.message);
    throw error;
  }
}
