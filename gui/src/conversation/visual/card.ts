// A result is a break in the activity rail. The pictures live here once;
// expanding the small heading reveals only the accompanying work and text.
import type { Address } from "../../world/events";
import type { Words } from "../../words";
import { imageGeneration } from "../generated/result";
import { glyph } from "../glyphs";
import { escape } from "../prose";
import { basename } from "../tool";
import { stripOf, type Call, type Origin } from "./evidence";
import { bindStrip, tiles } from "./strip";
import "./visual.css";

function position(file: Origin, english: boolean): string {
  return basename(file.path) + (file.page != null ? (english ? ", page " : " 第 ") + file.page + (english ? "" : " 页") : "");
}

function linked(file: Origin, english: boolean): string {
  const label = english ? "Open current file" : "查看当前文件";
  const where = file.machine ? ` data-name-machine="${escape(file.machine)}"` : "";
  const machine = file.machine ? `<span class="visual-location">${escape(file.machine)}</span>` : "";
  return `<button type="button" class="visual-link" data-name-path="${escape(file.path)}"${where} title="${escape(file.path)}">${glyph("launch", 14)}<span>${escape(position(file, english))}</span>${machine}<span>${label}</span></button>`;
}

export function card(call: Call, words: Words, open: boolean): string {
  const { key, tool } = call;
  const { english } = words;
  const strip = stripOf(tool);
  const generation = imageGeneration(tool);
  const cut = tool.status === "cut" || call.ended?.use === "cut";
  const running = !cut && tool.status === "running";
  const failed = tool.status === "failed" || tool.status === "declined";
  const count = strip?.frames.length ?? 0;
  const files = strip?.sources ?? [];
  let label: string;
  if (generation) {
    label = cut ? (english ? "Image generation stopped" : "图片生成已停止")
      : running || failed ? words.act("generateImage", running ? "running" : "failed")
      : english ? "Image generation status unknown" : "图片生成状态未知";
  } else if (tool.name === "read_media" && count) {
    label = english ? (count === 1 ? "Read a video frame" : `Read ${count} video frames`) : `读取 ${count} 帧画面`;
  } else if (tool.name === "computer_use" && count) {
    label = english ? "Screen capture" : "电脑画面";
  } else if (failed && !count) label = english ? "Image read failed" : "图片读取失败";
  else if (running && !count) label = english ? "Reading image" : "正在读取图片";
  else if (cut && !count) label = english ? "Image read stopped" : "图片读取已停止";
  else if (tool.does.as === "image" || files.length) {
    label = count > 1 ? (english ? `Read ${count} images` : `读取 ${count} 张图片`) : (english ? "Read image" : "读取图片");
  } else label = english ? (count === 1 ? "Image returned" : count > tiles ? "Tool images" : `${count} images returned`) : `返回 ${count} 张图片`;
  const details = tool.does.as === "command" || tool.does.as === "edit" || !!tool.input && (typeof tool.input !== "object" || Object.keys(tool.input).length > 0)
    || tool.output.some((part) => part.type === "text" && !!part.text);
  const elapsed = tool.duration_ms ?? (call.ended ? call.ended.at - call.began : 0);
  const time = !running && elapsed >= 500 ? words.took(elapsed) : "";
  const status = count && (failed || cut) ? (cut ? (english ? "Stopped" : "已停止") : words.rowFailed) : "";
  const heading = `<span class="group-title"><span class="group-part${failed ? " failed" : ""}">${escape(label)}</span></span>`
    + (status ? `<span class="visual-failure">${escape(status)}</span>` : "") + `<span class="group-time">${escape(time)}</span>`;
  const action = english ? "Details" : "详情";
  const button = details
    ? `<button class="group-head visual-detail" type="button" data-open="${escape(key)}" aria-expanded="${open}" aria-label="${escape(label)}: ${action}" title="${action}">${heading}${glyph("chevron", 16)}</button>`
    : `<div class="group-head" aria-disabled="true">${heading}${running ? '<span class="pulse" aria-hidden="true"></span>' : ""}</div>`;
  const fold = details ? `<div class="fold-box"${open ? "" : ' style="height:0" inert'}><div class="fold-content"></div></div>` : "";
  const missing = !generation && !count && !running && !failed && !cut
    ? `<span class="visual-absent">${english ? "No image in this record" : "未留存当时的图片"}</span>` : "";
  const original = !count && files.length ? files.map((file) => linked(file, english)).join("") : "";
  const line = missing || original ? `<div class="visual-empty">${missing}${original}</div>` : "";
  const pages = count > tiles ? `<div class="visual-pages">
    <button type="button" data-strip-step="-1" aria-label="${escape(words.pictures.previous)}" disabled>${glyph("back", 15)}</button>
    <span aria-live="polite" class="visual-range"></span>
    <button type="button" data-strip-step="1" aria-label="${escape(words.pictures.next)}">${glyph("back", 15)}</button></div>` : "";
  const grid = count ? `<div class="visual-grid" data-size="${Math.min(count, tiles)}"></div>` : "";
  return `<section data-row="${escape(key)}" class="visual-result${failed ? " visual-error" : ""}${generation ? " visual-making" : ""}">
    <div class="visual-line">${button}${pages}</div>${grid}${line}${fold}</section>`;
}

/** Bind bytes only for a mounted result. Search and layout use the light
 *  heading and never turn base64 data into markup. */
export function mount(element: HTMLElement, call: Call, owner: Address | undefined, english: boolean): void {
  const reel = element.querySelector<HTMLElement>(".visual-result");
  if (reel) bindStrip(reel, call, owner, english);
}
