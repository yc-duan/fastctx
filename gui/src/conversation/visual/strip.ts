import type { Address } from "../../world/events";
import { glyph } from "../glyphs";
import { basename } from "../tool";
import { fromEvent, inline, stripOf, type Call } from "./evidence";
import type { Picture } from "../pictures";

export const tiles = 4;

interface Album {
  pictures: () => Picture[];
  index: number;
}

const shots = new WeakMap<HTMLButtonElement, Album>();
export const album = (target: Element): Album | undefined => {
  const button = target.closest<HTMLButtonElement>("button[data-frame]");
  return button ? shots.get(button) : undefined;
};

export function bindStrip(root: HTMLElement, call: Call, owner: Address | undefined, english: boolean): void {
  const grid = root.querySelector<HTMLElement>(".visual-grid");
  const frames = stripOf(call.tool)?.frames;
  if (!grid || !frames?.length) return;
  const label = (index: number): string => {
    const { origin, time } = frames[index]!;
    if (time) return time;
    if (!origin) return english ? `Image ${index + 1}` : `图片 ${index + 1}`;
    const file = basename(origin.path);
    return origin.page == null ? file : file + (english ? `, page ${origin.page}` : ` 第 ${origin.page} 页`);
  };
  const picture = (index: number): Picture => {
    const frame = frames[index]!;
    const block = frame.block;
    const attachment = block?.type === "image_ref" ? block.source : !block ? fromEvent(call, owner, frame.index) : null;
    return {
      name: label(index), source: inline(block),
      machine: attachment?.owner.machine ?? call.tool.machine ?? owner?.machine ?? "",
      path: null, attachment,
    };
  };
  const pictures = () => {
    const all = frames.map((_, i) => picture(i));
    for (const item of grid.querySelectorAll<HTMLButtonElement>("button[data-frame]")) {
      const image = item.querySelector<HTMLImageElement>("img[src]");
      if (image) all[Number(item.dataset.frame)]!.source = image.src;
    }
    return all;
  };
  const buttons = root.querySelectorAll<HTMLButtonElement>("button[data-strip-step]");
  const range = root.querySelector<HTMLElement>(".visual-range");
  let start = 0;
  function paint(): void {
    if (!grid || !frames) return;
    const end = Math.min(frames.length, start + tiles);
    if (range) range.textContent = `${start + 1}–${end} / ${frames.length}`;
    for (const button of buttons) button.disabled = button.dataset.stripStep === "-1" ? start === 0 : end === frames.length;
    const children: HTMLButtonElement[] = [];
    for (let i = start; i < end; i++) {
      const item = picture(i);
      const button = document.createElement("button");
      button.type = "button";
      button.className = "visual-shot";
      button.dataset.frame = String(i);
      button.setAttribute("aria-label", (english ? "Open image: " : "打开图片：") + item.name);
      button.title = frames[i]!.origin?.path ?? item.name;
      const holder = document.createElement("span");
      holder.className = "visual-mat";
      holder.innerHTML = `<span class="visual-state">${glyph("image", 19)}<span></span></span>`;
      const image = document.createElement("img");
      image.dataset.picture = "";
      image.draggable = false;
      image.alt = item.name;
      if (item.attachment) image.dataset.attachment = JSON.stringify(item.attachment);
      if (item.source) image.src = item.source;
      holder.append(image);
      button.append(holder);
      if (frames.length > 1 || frames[i]!.time || frames[i]!.origin) {
        const caption = document.createElement("span");
        caption.className = "visual-caption";
        caption.textContent = item.name;
        button.append(caption);
      }
      if (!item.attachment && !item.source) {
        button.disabled = true;
        unavailable(image, english ? "No image in this record" : "未留存当时的图片");
      } else shots.set(button, { index: i, pictures });
      children.push(button);
    }
    grid.replaceChildren(...children);
  }
  for (const button of buttons) button.onclick = () => {
    start += Number(button.dataset.stripStep) * tiles;
    paint();
    if (button.disabled) root.querySelector<HTMLButtonElement>("button[data-strip-step]:enabled")?.focus({ preventScroll: true });
  };
  paint();
}

export function unavailable(image: HTMLImageElement, message: string): boolean {
  const parent = image.closest<HTMLElement>(".visual-shot, .made-open");
  const label = parent?.querySelector<HTMLElement>(".visual-state span, .made-wait");
  if (!parent || !label) return false;
  parent.classList.add("visual-missed");
  parent.title = message;
  label.textContent = message;
  return true;
}
