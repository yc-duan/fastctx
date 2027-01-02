// Only a captured block identifies the historical pixels. A view step can
// name the file but must never cause a silent read of today's version.
import type { Address, Content, SessionEvent, Tool } from "../../world/events";
import type { AttachmentSource } from "../../world/files";
import type { StepPicture } from "../../world/run-facts";
import { imageGeneration } from "../generated/result";
import type { Entry } from "../model";

export type Call = Extract<Entry, { kind: "tool" }>;

const snapshot = Symbol("tool pictures");
type Snapshot = { object: string; count: number };
type Recorded = Tool & { [snapshot]?: Snapshot };

/** Carry the object of this exact notification through the fold. Looking
 *  up just the row key can instead find the start of the same operation. */
export function recorded(event: SessionEvent, object: string): SessionEvent {
  if (event.event !== "finished" && event.event !== "updated" && event.event !== "began") return event;
  if (event.item.kind !== "tool" || !/^[0-9a-f]{64}$/.test(object)) return event;
  const count = (event.item.detail as { fastctx_images?: number } | undefined)?.fastctx_images;
  const mark = { object, count: count && Number.isSafeInteger(count) && count > 0 ? Math.min(4096, count) : 0 };
  const item = { ...event.item, [snapshot]: mark };
  return { ...event, item };
}

export const recordedImages = (tool: Recorded): number => tool[snapshot]?.count ?? 0;
export const recordOf = (tool: Recorded): string | undefined => tool[snapshot]?.object;

export function fromEvent(call: Call, owner: Address | undefined, image: number): AttachmentSource | null {
  const { turn, item, tool } = call;
  const record = recordOf(tool);
  if (!owner || !item || (!turn && !record)) return null;
  return { owner, tool_image: { ...(turn ? { turn } : {}), item, image, ...(record ? { record } : {}) } };
}

type Photo = Extract<Content, { type: "image" | "image_url" | "image_ref" }>;
const photo = (part: Content): part is Photo =>
  part.type === "image" || part.type === "image_ref" || part.type === "image_url" && /^data:image\//i.test(part.url);

export interface Origin {
  path: string;
  machine: string | null;
  page?: number;
}

interface Frame {
  block?: Photo;
  origin?: Origin;
  /** Presentation time of a returned video frame, not a guessed cadence. */
  time?: string;
  index: number;
}

interface Strip {
  frames: Frame[];
  /** A view may be recorded without any of the pixels being kept. */
  sources: Origin[];
}

const known = new WeakMap<Tool, { run: Tool["run"]; output: Content[]; size: number; strip: Strip | null }>();

export function stripOf(tool: Recorded): Strip | null {
  if (imageGeneration(tool)) return null;
  const hit = known.get(tool);
  if (hit && hit.run === tool.run && hit.output === tool.output && hit.size === tool.output.length) return hit.strip;
  const strip = collect(tool);
  known.set(tool, { run: tool.run, output: tool.output, size: tool.output.length, strip });
  return strip;
}

function collect(tool: Recorded): Strip | null {
  const frames: Frame[] = [];
  const times: string[] = [];
  for (const part of tool.output) {
    if (photo(part)) frames.push({ block: part, index: frames.length });
    if (tool.name === "read_media" && part.type === "text") {
      const seconds = /^Frame at ([0-9]+(?:\.[0-9]+)?) seconds:$/i.exec(part.text.trim())?.[1];
      if (seconds && Number.isFinite(Number(seconds))) times.push(Number(seconds).toFixed(2) + " s");
    }
  }
  const spans = tool.run?.spans.filter((s) => s.piece.kind === "image") ?? [];
  if (!frames.length && tool[snapshot]) {
    const count = tool[snapshot].count;
    if (count) {
      for (let i = 0; i < count; i++) frames.push({ index: i });
    } else {
      for (const { piece } of spans) {
        if (piece.kind === "image") frames.push({ index: piece.image });
      }
    }
  }
  const names: (StepPicture & Origin)[] = [];
  for (const step of tool.run?.steps ?? []) {
    if (step.kind === "view") for (const p of step.pictures ?? []) names.push({ ...p, machine: step.machine });
  }
  const sources: Origin[] = [...names];
  if (!sources.length && tool.does.as === "image" && tool.does.path) sources.push({ path: tool.does.path, machine: tool.machine });
  if (!frames.length && !sources.length && tool.does.as !== "image" && !spans.length) return null;
  // Commands can emit their own images alongside views. Do not assign a
  // filename to the wrong block when a command or a budget changed order.
  const paired = sources.length === frames.length && (!spans.length || spans.length === frames.length && spans.every(({ piece }, index) => {
    const p = names[index];
    return piece.kind === "image" && p && piece.image === index && p.width === piece.width && p.height === piece.height;
  }));
  for (const frame of frames) {
    if (paired) frame.origin = sources[frame.index]!;
    if (times.length === frames.length) frame.time = times[frame.index]!;
  }
  return { frames, sources };
}

export function standalone(tool: Tool): boolean {
  return imageGeneration(tool) || stripOf(tool) !== null;
}

export function inline(block: Photo | undefined): string {
  if (block?.type === "image" && /^image\/(?:png|jpeg|gif|webp|avif|bmp)$/i.test(block.mime)) {
    return "data:" + block.mime + ";base64," + block.base64;
  }
  return block?.type === "image_url" && /^data:image\/(?:png|jpeg|gif|webp|avif|bmp);base64,/i.test(block.url) ? block.url : "";
}
