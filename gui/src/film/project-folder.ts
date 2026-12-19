import { picture } from "./picture";

// Reuse four small drawings across the list. A raised sheet means the
// project has conversations. A clay mark means a reply is waiting.
function folder(pages: number, waiting: boolean) {
  return picture("project-folder", 68, 52, r => {
    r.block(5, 6, 26, 18, "raised", 4);
    r.block(5, 12, 58, 34, "raised", 4);
    if (pages > 1) r.block(15, 6, 43, 32, "panel", 3);
    if (pages) r.layer("pf-paper", () => {
      r.block(10, 10, 43, 30, "page", 3);
      r.scribble([16, 16], 26, "graphite", undefined, undefined, 1.4);
    });
    r.block(4, 21, 60, 26, "panel", 4);
    r.line([9, 22], [58, 22], 1.45, "graphite");
    if (waiting) r.blot([53, 34], 4.2, "clay");
  });
}

const folders = [folder(0, false), folder(1, false), folder(2, false), folder(2, true)];
export function projectFolder(talks: number, waiting: number): string {
  return folders[waiting ? 3 : Math.min(2, talks)]!;
}
