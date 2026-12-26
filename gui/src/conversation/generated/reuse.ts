// Only an explicit click adds an original to the shared draft. An image
// becomes a normal upload, while a state file already has a receipt here.
import type { Attachment, AttachmentSource } from "../../world/attachments";
import { attachmentMedia } from "../../world/files";
import { HeldReads, LetGo } from "../../world/reads";

interface Add {
  file(file: File): void;
  receipt(file: Attachment): Promise<void>;
  focus(words: string): void;
  failed(why: string): void;
}

export class ReuseMedia {
  private readonly reads = new HeldReads();
  private readonly life = new AbortController();

  constructor(root: Element, private readonly english: boolean, private readonly add: Add) {
    root.addEventListener("click", event => {
      const button = (event.target as Element).closest<HTMLButtonElement>("button.made-again");
      if (!button || button.disabled) return;
      event.preventDefault();
      void this.reuse(button);
    }, {signal:this.life.signal});
  }

  release(): void {
    this.life.abort();
    this.reads.release();
  }

  private async reuse(button: HTMLButtonElement): Promise<void> {
    const image = button.dataset.reuse === "picture";
    const source = image ? button.closest(".made-picture")?.querySelector<HTMLElement>("img[data-generated]")
      : button.closest(".made-state")?.querySelector<HTMLElement>("a[data-attachment]");
    if (!source?.dataset.attachment) return;
    const { signal } = this.life;
    button.disabled = true;
    button.setAttribute("aria-busy","true");
    try {
      const file: AttachmentSource = JSON.parse(source.dataset.attachment);
      const withinLimit = (size: number) => {
        if (size > 32 * 1024 * 1024) throw new Error(this.english ? "Use a reference no larger than 32 MiB." : "请选择不超过 32 MiB 的参考文件。");
      };
      if (image) {
        const blob = await this.reads.hold(read => attachmentMedia(file,read));
        if (signal.aborted) return;
        if (!/^image\/(png|webp|jpeg|gif)$/.test(blob.type)) throw new Error(this.english ? "Image unavailable" : "无法读取原图");
        withinLimit(blob.size);
        this.add.file(new File([blob], "reference." + blob.type.slice(6), { type: blob.type }));
      } else {
        if (!("id" in file && file.id.startsWith("sound-") && file.name.endsWith(".dat"))) return;
        withinLimit(file.size);
        await this.add.receipt(file);
      }
      if (!signal.aborted) this.add.focus(image ? (this.english ? "Edit this image: " : "修改这张图片：")
        : (this.english ? "Extend this audio with Sound: " : "用 Sound 续写这段音频："));
    } catch (error) {
      if (!(signal.aborted || error instanceof LetGo)) this.add.failed(String(error));
    } finally {
      button.disabled = false;
      button.removeAttribute("aria-busy");
    }
  }
}
