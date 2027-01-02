// Only the result and its status appear here. File actions belong to
// the viewer, where the original and the current path remain distinct.
import type { Address } from "../../world/events";
import type { Words } from "../../words";
import { waitingInline } from "../../app/waiting";
import { escape } from "../prose";
import { basename } from "../tool";
import { glyph } from "../glyphs";
import { fromEvent, inline, recordedImages, type Call } from "../visual/evidence";
import { sketch } from "./sketch";
import "./picture.css";

function frame({ tool }: Call) {
  return tool.output.find((part) => part.type === "image" || part.type === "image_ref" || part.type === "image_url");
}

export function picture(call: Call, owner: Address | undefined, words: Words, open: boolean): string {
  const { tool, ended, began } = call;
  const en = words.english;
  const cut = ended?.use === "cut" || tool.status === "cut";
  const failed = tool.status === "failed" || tool.status === "declined";
  if (!cut && tool.status === "running") {
    return `<div class="made-working" role="status">${sketch}<span>${escape(words.act("generateImage", "running"))}</span></div>`;
  }
  const path = tool.does.as === "image" ? tool.does.path : null;
  const part = frame(call);
  const data = part?.type === "image" ? /^image\/(?:png|jpeg|gif|webp|avif|bmp)$/i.test(part.mime) && !!part.base64
    : part?.type === "image_url" && !!inline(part);
  // Deferred history may omit every byte. A file ID or an external URL
  // alone is not a preview and must never be fetched as one.
  const retained = recordedImages(tool) > 0 || (tool.status === "done" && !tool.output.length);
  const source = part?.type === "image_ref" ? part.source : data || retained ? fromEvent(call, owner, 0) : null;
  const shown = !!source || data;
  const label = cut ? (en ? "Image generation stopped" : "图片生成已停止")
    : failed ? words.act("generateImage", "failed")
    : tool.status !== "done" ? (en ? "Image generation status unknown" : "图片生成状态未知")
    : shown ? (en ? "Generated image" : "已生成图片")
    : (en ? "No preview for this image" : "这张图片没有预览");
  const elapsed = tool.duration_ms ?? (ended ? ended.at - began : 0);
  const time = elapsed >= 500 ? `<span class="group-time">${escape(words.took(elapsed))}</span>` : "";
  const title = `<span class="group-title">${escape(label)}</span>${time}`;
  const explain = (failed || cut || tool.status === "unknown") && tool.output.some(p => p.type === "text" && p.text.trim());
  const heading = explain
    ? `<button type="button" class="group-head" data-open="${escape(call.key)}" aria-expanded="${open}">${title}${glyph("chevron", 16)}</button>`
    : `<div class="group-head" aria-disabled="true">${title}</div>`;
  const fold = explain
    ? `<div class="fold-box"${open ? "" : ' style="height:0" inert'}><div class="fold-content"></div></div>` : "";
  const mime = part && "mime" in part ? part.mime : "image/png";
  const name = path ? basename(path) : `image.${mime.split("/")[1] || "png"}`;
  const action = en ? "Open generated image" : "打开生成的图片";
  const saved = path ? ` data-saved="${escape(path)}"` : "";
  const print = shown
    ? `<button type="button" class="made-open" aria-label="${action}">
        <img data-picture data-generated draggable="false" alt="${escape(name)}"${saved}${source ? ` data-attachment="${escape(JSON.stringify(source))}"` : ""}>
        <span class="made-wait">${waitingInline(en ? "Loading image" : "正在读取图片")}</span>
      </button>` : "";
  const current = !shown && path
    ? `<button class="made-current" type="button" data-name-path="${escape(path)}" title="${escape(path)}">${en ? "Open current file" : "打开当前文件"}${glyph("launch", 16)}</button>` : "";
  return `<div class="made-result"><figure data-row="${escape(call.key)}" class="made-picture${failed ? " made-failed" : ""}">
    <figcaption>${heading}${current}</figcaption>${fold}${print}</figure></div>`;
}

/** Build a data URL only for a mounted image, never for search or layout. */
export function mountPicture(element: HTMLElement, call: Call): void {
  const image = element.querySelector<HTMLImageElement>("img[data-generated]");
  if (!image) return;
  const source = inline(frame(call));
  if (source) image.src = source;
}
