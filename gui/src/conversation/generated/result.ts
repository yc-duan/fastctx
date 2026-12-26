// Generated files are receipts, not user messages or new model turns.
import type { Attachment } from "../../world/attachments";
import type { JsonValue } from "../../world/wire";
import type { Tool } from "../../world/events";

export interface Wave {
  ms: number;
  peaks: number[];
}

export interface Sound {
  id: string;
  files: Attachment[];
  missing: string[];
  waves: Record<string, Wave>;
}

export function soundResult(metadata: JsonValue): Sound | null {
  const value = (metadata as { fastctx_generated?: unknown } | null)?.fastctx_generated;
  if (!value || typeof value !== "object") return null;
  const result = value as Partial<Sound> & { kind?: string };
  if (result.kind !== "sound" || typeof result.id !== "string" || !result.id.startsWith("sound-result-") || !Array.isArray(result.files)) return null;
  const files = result.files.filter((file) => file && typeof file.name === "string" && typeof file.path === "string"
    && typeof file.owner?.machine === "string" && typeof file.owner?.resident === "string"
    && typeof file.id === "string" && file.id.startsWith("sound-")
    && Number.isSafeInteger(file.size) && file.size > 0 && typeof file.sha256 === "string" && /^[0-9a-f]{64}$/.test(file.sha256)
    && (file.media_type === "audio/wav" || file.media_type === "application/octet-stream"));
  const missing = Array.isArray(result.missing) ? result.missing.filter((name) => typeof name === "string") : [];
  return files.length || missing.length ? { id: result.id, files, missing, waves: result.waves ?? {} } : null;
}

export function imageGeneration(tool: Tool): boolean {
  return tool.name === "image_generation" && !tool.server && tool.does.as === "image";
}

export function generatedPicture(tool: Tool): boolean {
  return imageGeneration(tool) && tool.status === "done";
}
