// Only an explicit action adds media to the shared draft. A picture uses
// the original that was decoded in the viewer; a sound has its own receipt.
import type { Attachment } from "../../world/attachments";
import { LetGo } from "../../world/reads";

interface Add {
  file(file: File): void;
  receipt(file: Attachment): Promise<void>;
  focus(words: string): void;
  failed(why: string): void;
}

export class ReuseMedia {
  private readonly life = new AbortController();

  constructor(root: Element, private readonly english: boolean, private readonly add: Add) {
    root.addEventListener("click", event => {
      const button = (event.target as Element).closest<HTMLButtonElement>('button[data-reuse="sound"]');
      if (!button || button.disabled) return;
      event.preventDefault();
      void this.sound(button);
    }, { signal: this.life.signal });
  }

  release(): void {
    this.life.abort();
  }

  picture(blob: Blob): void {
    if (this.life.signal.aborted) return;
    try {
      if (!/^image\/(png|webp|jpeg|gif)$/.test(blob.type)) throw new Error(this.english ? "Image unavailable" : "无法读取原图");
      this.withinLimit(blob.size);
      this.add.file(new File([blob], "reference." + blob.type.slice(6), { type: blob.type }));
      this.add.focus(this.english ? "Edit this image: " : "修改这张图片：");
    } catch (error) {
      this.add.failed(String(error));
    }
  }

  private withinLimit(size: number): void {
    if (size > 32 * 1024 * 1024) throw new Error(this.english ? "Use a reference no larger than 32 MiB." : "请选择不超过 32 MiB 的参考文件。");
  }

  private async sound(button: HTMLButtonElement): Promise<void> {
    const source = button.closest(".made-state")?.querySelector<HTMLElement>("a[data-attachment]");
    if (!source?.dataset.attachment) return;
    const { signal } = this.life;
    button.disabled = true;
    button.setAttribute("aria-busy", "true");
    try {
      const file: Attachment = JSON.parse(source.dataset.attachment);
      if (!file.id?.startsWith("sound-") || !file.name?.endsWith(".dat")) return;
      this.withinLimit(file.size);
      await this.add.receipt(file);
      if (!signal.aborted) this.add.focus(this.english ? "Extend this audio with Sound: " : "用 Sound 续写这段音频：");
    } catch (error) {
      if (!(signal.aborted || error instanceof LetGo)) this.add.failed(String(error));
    } finally {
      button.disabled = false;
      button.removeAttribute("aria-busy");
    }
  }
}
