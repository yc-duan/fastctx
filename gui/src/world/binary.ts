import type { FileReadInfo } from "./file-read";

/** One checked IPC buffer shared by the PDF, picture and audio readers. */
export function binary(response: ArrayBuffer) {
  if (!(response instanceof ArrayBuffer) || response.byteLength < 4) throw new Error("Invalid binary file response");
  const length = new DataView(response).getUint32(0, true);
  const start = 4 + length;
  if (start > response.byteLength) throw new Error("Incomplete binary file metadata");
  const info: FileReadInfo = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(new Uint8Array(response, 4, length)));
  const bytes = new Uint8Array(response, start);
  if (info.length !== bytes.byteLength) throw new Error("Incomplete binary file content");
  return { info, bytes };
}
