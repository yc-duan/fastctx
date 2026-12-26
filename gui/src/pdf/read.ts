import { binary } from "../world/binary";
import { invoke } from "@tauri-apps/api/core";
import type { FileReadInfo } from "../world/file-read";
import type { HeldRead } from "../world/reads";

export interface PdfRead {
  info: FileReadInfo;
  /** A view into the IPC buffer. PdfView.load takes ownership of the buffer. */
  bytes: Uint8Array;
}

/** Reads once through the World, with the metadata and bytes from the same
 * stream. The existing base64 readBytes remains suitable for image data URLs. */
export async function readPdf(machine: string, path: string, held?: HeldRead): Promise<PdfRead> {
  const response = await invoke<ArrayBuffer>("read_binary", { machineName: machine, path, ...held?.args });
  return binary(response);
}
