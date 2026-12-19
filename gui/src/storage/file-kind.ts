import type { UploadFile } from "../world/attachments";
import { picture } from "../film/picture";
import type { Words } from "./shared";

export type FileKind = "video" | "audio" | "image" | "document" | "other";
export function kind(file: UploadFile): FileKind {
  const name = file.name.toLowerCase();
  if (file.media_type.startsWith("video/") || /\.(mp4|mov|mkv|webm|avi|m4v)$/.test(name)) return "video";
  if (file.media_type.startsWith("audio/") || /\.(mp3|wav|flac|m4a|aac|opus|ogg)$/.test(name)) return "audio";
  if (file.media_type.startsWith("image/") || /\.(png|jpeg|jpg|gif|avif|heic|webp|bmp|svg)$/.test(name)) return "image";
  if (file.media_type.startsWith("text/") || /\.(pdf|docx?|xlsx?|pptx?|csv|pages|epub|md|html?)$/.test(name)) return "document";
  return "other";
}

export function typeName(t: Words, which: FileKind): string {
  return {
    video: t("视频", "Video"),
    image: t("图片", "Images"),
    audio: t("音频", "Audio"),
    document: t("文档", "Documents"),
    other: t("其他", "Other"),
  }[which];
}

/** Draw the same media at either end of a transfer and in the directory. */
function symbol(type: FileKind): string {
  return picture(`stg-type stg-${type}`, 100, 88, (r) => {
    if (type === "audio") {
      r.block(2, 8, 96, 72, "raised", 12);
      for (const [i, height] of [13, 29, 53, 22, 39, 16, 26].entries()) {
        const x = 20 + 10 * i;
        r.line([x, 44 - height / 2], [x, 44 + height / 2], 5.3, i === 2 ? "clay" : "ink");
      }
    } else if (type === "video" || type === "image") {
      r.block(2, 10, 96, 68, "raised", 10);
      if (type === "video") r.mark("resume", [16, 11], 66, "ink");
      else {
        r.blot([36, 32], 7, "clay");
        r.pen(
          [
            [12, 65],
            [33, 46],
            [51, 60],
            [69, 37],
            [90, 64],
          ],
          5,
          "ink"
        );
      }
    } else {
      r.block(17, 3, 66, 82, "raised", 9);
      r.scribble([26, 24], 50, "ink");
      r.scribble([26, 43], 45, "ink");
      if (type === "document") r.scribble([26, 63], 35, "graphite");
      else r.line([27, 63], [54, 63], 4, "graphite");
    }
  });
}

const icons = new Map<FileKind, string>();
export function fileIcon(file: UploadFile): string {
  const which = kind(file);
  let icon = icons.get(which);
  if (!icon) {
    icon = symbol(which);
    icons.set(which, icon);
  }
  return icon;
}
