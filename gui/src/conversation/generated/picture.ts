import type { Address } from "../../world/events";
import type { Entry } from "../model";
import { escape } from "../prose";
import { basename } from "../tool";
import { glyph } from "../glyphs";
import { fromEvent } from "../visual/evidence";

/** A timeline preview can omit every byte but still names the native item.
 *  Use its authorized tool-image selector, never open a host-supplied path
 *  automatically. Opaque file IDs are not public download URLs. */
export function picture(entry: Extract<Entry, { kind: "tool" }>, owner: Address | undefined, english: boolean): string {
  const { tool } = entry;
  const path = tool.does.as === "image" ? tool.does.path : null;
  const result = tool.output.find((c) => c.type === "image" || c.type === "image_ref");
  const id = tool.output.find((c) => c.type === "text")?.text;
  const mime = result?.mime ?? (path?.toLowerCase().endsWith(".gif") ? "image/gif" : "image/png");
  const name = path ? basename(path) : `image.${mime.split("/")[1] || "png"}`;
  const source = result?.type === "image_ref" ? result.source : !id ? fromEvent(entry, owner, 0) : null;
  const inline = result?.type === "image" && /^image\/(png|gif|jpeg|webp)$/.test(mime)
    ? ` src="data:${mime};base64,${escape(result.base64)}"` : "";
  const label = english ? "Generated image" : "生成的图片";
  const file = path ? `<a data-file="${escape(path)}" href="#">${escape(name)}</a>` : escape(id || name);
  const image = source || inline
    ? `<img data-picture data-generated tabindex="0" role="button" alt="${escape(name)}"${inline}${source ? ` data-attachment="${escape(JSON.stringify(source))}"` : ""}>`
    : "";
  const reuse = source && image ? `<button type="button" class="made-again" data-reuse="picture">${english ? "Use as reference" : "用作参考"}</button>` : "";
  return `<figure class="made-picture"><div class="group-head" aria-disabled="true"><span class="group-title">${label}</span></div>${image}<figcaption>${glyph("image", 16)}<span class="made-path">${file}</span>${reuse}</figcaption></figure>`;
}
