// Locally sent images belong to this page. Never serialize a browser URL
// in a draft, in a message, or in the cross-device thumbnail cache.
import type { Attachment, AttachmentSource } from "../world/attachments";

export class SentImages {
  private readonly recent = new Map<string, { url: string; bytes: number }>();
  private bytes = 0;
  private closed = false;

  get(file: AttachmentSource | null): string | undefined {
    return file && "sha256" in file ? this.recent.get(file.sha256)?.url : undefined;
  }

  remember(file: Attachment, picture: Blob | string): void {
    const bytes = typeof picture === "string" ? file.size : picture.size;
    if (!file.sha256 || this.closed || this.recent.has(file.sha256)) {
      if (typeof picture === "string" && picture !== this.get(file)) this.release(picture);
      return;
    }
    const url = typeof picture === "string" ? picture : URL.createObjectURL(picture);
    this.bytes += bytes;
    this.recent.set(file.sha256, {url,bytes});
    for (const [key, prior] of this.recent) {
      if (this.recent.size === 1 || (this.recent.size <= 24 && this.bytes <= 48 * 1024 * 1024)) break;
      this.release(prior.url);
      this.bytes -= prior.bytes;
      this.recent.delete(key);
    }
  }

  private release(url: string): void {
    if (url.startsWith("blob:")) URL.revokeObjectURL(url);
  }

  close(): void {
    this.closed = true;
    for (const value of this.recent.values()) this.release(value.url);
    this.recent.clear();
    this.bytes = 0;
  }
}
