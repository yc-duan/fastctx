// The pictures of a conversation. Small ones are drawn in their place as
// they come into view, made by the machine holding each and never kept
// there; pressed, one opens in a card over the page, where it is dragged,
// zoomed with Ctrl and the wheel or two fingers, and the conversation's
// other pictures are a key or a swipe away. A picture is named by what its
// element carries: a file the user sent (`data-attachment`), a file on a
// machine (`data-path`), or bytes already in the page (`src`). A picture
// the user sent waits in a frame of its own size until it has come
// (`picture-frame.ts`). A whole picture read for a closer look is let go of
// when the viewer moves on; one read to be saved goes on through breaks
// while the page is open, its bar saying how it comes.

import { SentImages } from "./sent-images";
import { PrintActions } from "./generated/viewer";
import { Previews, nearFirst, previewSide } from "./visual/previews";
import { album, unavailable } from "./visual/strip";
import { onShade, watchShade } from "../app/shade-press";
import { layerOpened } from "../app/back";
import { PictureStage } from "./picture-stage";
import type { MachineName } from "../world/events";
import type { AttachmentSource } from "../world/files";
import { HeldReads, LetGo, shareOf, type HeldRead, type ReadProgress } from "../world/reads";
import { glyph } from "./glyphs";
import { frameCame, frameFailed, pictureCame } from "./picture-frame";
import { escape, naturalPath } from "./prose";

/** The longer side of the small copy a conversation keeps of a picture
 *  sent from another machine. */
const PREVIEW = 320;

export interface PictureWords {
  close: string;
  previous: string;
  next: string;
  copyImage: string;
  reference: string;
  openCurrent: string;
  saveAs: string;
  copyPath: string;
  reveal: string;
  copied: string;
  saved: string;
  /** The original is nowhere to be had. */
  gone: string;
  retry: string;
  failed(why: string): string;
  /** Which of how many, over the picture. */
  counter(at: number, of: number): string;
  /** A picture being saved that takes a while to come. */
  fetching(share: number | null): string;
  /** Its way broke; it comes on once the way is back. */
  interrupted: string;
}

/** A picture as the seams are asked for it: a file the user sent (as the
 *  World kept it, or as its host recorded it), or a file on a machine. */
export interface PictureSource {
  name: string;
  machine: MachineName;
  path: string | null;
  attachment: AttachmentSource | null;
}

export interface PictureSeams {
  /** A file on `machine`, made at most `max` pixels on its longer side by
   *  the machine holding it, as an address an `<img>` takes. */
  thumbnail(machine: MachineName, path: string, max: number): Promise<string>;
  /** The same for a file the user sent, which an agent assisting the user
   *  may show too. A failure that carries `gone` says whether the picture
   *  is nowhere to be had. */
  attachmentThumbnail(attachment: AttachmentSource, max: number): Promise<string>;
  /** The whole picture, `max` pixels being what it is known to hold, for
   *  looking closer than a screen's worth, as the read `held`. */
  original(picture: PictureSource, max: number, held: HeldRead): Promise<Blob>;
  /** Saves a copy where the user picks on this device, brought here as
   *  the read `held`; false when they changed their mind. Absent where
   *  this device has no way to. */
  save?: ((picture: PictureSource, held: HeldRead) => Promise<boolean>) | undefined;
  /** Shows a file on this computer in its folder; absent on a phone. */
  reveal?: ((path: string) => Promise<void>) | undefined;
}

export interface PicturesOptions {
  words: PictureWords;
  /** This computer. */
  here: MachineName;
  /** The conversation's own machine, whose files the agent's words name
   *  where nothing else says. */
  machine: MachineName;
  /** The machine the file `path` that `element` shows is on, as the turn
   *  its words are in says; absent where it says nothing. */
  machineFor?: ((element: HTMLElement, path: string) => MachineName | null) | undefined;
  seams: PictureSeams;
  reference?: ((blob: Blob) => void) | undefined;
  openCurrent?: (machine: MachineName, path: string) => void;
  /** A line beside the composer; `detail`, the original of a failure, on
   *  hover. */
  say(text: string, detail?: string): void;
  /** For how long the way to a picture has been broken, since `since`
   *  (milliseconds since the epoch), and why. */
  broken(since: number, why: string): string;
}

/** One picture as the viewer knows it. */
export interface Picture extends PictureSource {
  source: string;
  generatedWidth?: number | undefined;
  /** Where a generated result was saved. Not a source for image reads. */
  saved?: string | undefined;
}



/** Whether a failure says the picture is nowhere to be had: a file the user
 *  sent says so itself; a file on a machine is gone when the system says
 *  it is not there. */
const isGone = (error: unknown, message: string): boolean =>
  error && typeof error === "object" && "gone" in error
    ? error.gone === true
    : /not found|no such file|cannot find|does not exist|is gone|os error 2\b/i.test(message);

export class Pictures {
  readonly sent = new SentImages();
  private readonly previews = new Previews();
  private readonly watching: IntersectionObserver;
  private readonly arriving: MutationObserver;
  private readonly pending = new Set<HTMLImageElement>();
  private readonly drawing = new WeakSet<HTMLImageElement>();
  private active = 0;
  private viewer: PictureViewer | null = null;
  /** Pictures being saved, which outlive the viewer they were saved from. */
  readonly saves = new HeldReads();

  constructor(
    private readonly root: HTMLElement,
    private readonly options: PicturesOptions,
  ) {
    this.watching = new IntersectionObserver(
      (seen) => {
        for (const one of seen) {
          const image = one.target as HTMLImageElement;
          if (one.isIntersecting) this.pending.add(image);
          else this.pending.delete(image);
        }
        this.startPreviews();
      },
      // Asked for a little before they scroll in, so they are there when
      // they arrive.
      { root: root.closest(".talk-scroller"), rootMargin: "180px 0px" },
    );
    const look = (within: ParentNode) => {
      for (const frame of within.querySelectorAll<HTMLElement>(".bubble-picture.waiting:not([data-since])")) frameCame(frame);
      for (const image of within.querySelectorAll<HTMLImageElement>("img[data-picture]:not([src])")) {
        if (this.drawing.has(image) || image.closest(".visual-missed")) continue;
        const picture = this.pictureOf(image);
        const key = this.keyOf(picture, previewSide(picture));
        const ready = this.sent.get(picture.attachment) ?? (key ? this.previews.get(key) : undefined);
        if (ready) image.src = ready;
        else this.watching.observe(image);
      }
      // One whose bytes the page already held may have come before this looked.
      for (const image of within.querySelectorAll<HTMLImageElement>(".bubble-picture.waiting > img[src], img[data-generated][src]:not([data-ready])")) {
        if (image.complete && image.naturalWidth) pictureCame(image);
      }
    };
    this.arriving = new MutationObserver((changes) => {
      const added = new Set<ParentNode>();
      for (const change of changes) {
        for (const node of change.removedNodes) if (node instanceof Element && !this.root.contains(node)) {
          if (node instanceof HTMLImageElement) this.forget(node);
          for (const image of node.querySelectorAll<HTMLImageElement>("img[data-picture]")) this.forget(image);
        }
        for (const node of change.addedNodes) if (node instanceof Element && this.root.contains(node)) {
          added.add(node.matches("img[data-picture], .bubble-picture") ? node.parentElement ?? node : node);
        }
      }
      for (const within of added) look(within);
    });
    this.arriving.observe(root, { childList: true, subtree: true });
    // A picture's coming is heard on the way down: it does not rise.
    root.addEventListener(
      "load",
      (event) => {
        if (event.target instanceof HTMLImageElement && event.target.matches("img[data-picture]")) pictureCame(event.target);
      },
      true,
    );
    look(root);
    root.addEventListener("error", (event) => {
      const image = event.target;
      if (image instanceof HTMLImageElement && image.matches("img[data-picture]")) unavailable(image, this.options.words.failed(""));
    }, true);
    root.addEventListener("click", (event) => {
      const target = event.target as Element;
      const selected = album(target);
      if (selected) {
        event.preventDefault();
        const opener = target.closest<HTMLElement>("button[data-frame]");
        const pictures = selected.pictures();
        for (const picture of pictures) {
          const key = this.keyOf(picture, previewSide(picture));
          if (!picture.source && key) picture.source = this.previews.get(key) ?? "";
        }
        this.viewer?.close();
        this.viewer = new PictureViewer(pictures, selected.index, this, this.options, () => {
          this.viewer = null;
          opener?.focus({ preventScroll: true });
          // A late or retried full-screen read can succeed after the small
          // preview missed. Let the strip recover when it is visible again.
          const image = opener?.querySelector<HTMLImageElement>("img[data-picture]");
          if (opener?.isConnected && image && !image.src && opener.classList.contains("visual-missed")) {
            opener.classList.remove("visual-missed");
            this.watching.observe(image);
          }
        });
        return;
      }
      const print = target.closest<HTMLButtonElement>(".made-open");
      const image = print?.querySelector<HTMLImageElement>("img[data-generated]") ?? target.closest<HTMLImageElement>("img[data-picture]");
      if (!image || (!image.src && !(print && image.dataset.attachment))) return;
      event.preventDefault();
      this.open(image);
    });
  }

  private pictureOf(element: HTMLImageElement): Picture {
    const attachment = element.dataset.attachment ? (JSON.parse(element.dataset.attachment) as AttachmentSource) : null;
    const kept = attachment && "path" in attachment ? attachment : null;
    return {
      source: element.src,
      generatedWidth: element.hasAttribute("data-generated") ? element.naturalWidth : undefined,
      saved: element.dataset.saved,
      name: element.alt || kept?.name || element.dataset.path?.split(/[\\/]/).pop() || "",
      machine: attachment?.owner.machine ?? element.dataset.machine ?? (element.dataset.path ? this.options.machineFor?.(element, element.dataset.path) : null) ?? this.options.machine,
      path: kept?.path ?? element.dataset.path ?? null,
      attachment,
    };
  }

  /** What a picture of `max` pixels is kept by; none for one the page
   *  itself holds. */
  private keyOf(picture: Picture, max: number): string | null {
    return picture.attachment ? `a:${JSON.stringify(picture.attachment)}:${max}` : picture.path ? `f:${picture.machine}:${picture.path}:${max}` : null;
  }

  /** A picture of `max` pixels, asked of the machine holding it once. */
  sized(picture: Picture, max: number): Promise<string> | null {
    const key = this.keyOf(picture, max);
    if (!key) return null;
    return this.previews.make(key, () => picture.attachment
      ? this.options.seams.attachmentThumbnail(picture.attachment, max)
      : this.options.seams.thumbnail(picture.machine, picture.path!, max));
  }

  /** A print still in flight when its viewer opens. Do not start a second
   *  download for a picture whose strip has not requested it. */
  arrivingPreview(picture: Picture): Promise<string> | undefined {
    const key = this.keyOf(picture, previewSide(picture));
    return key ? this.previews.existing(key) : undefined;
  }

  private forget(image: HTMLImageElement): void {
    this.watching.unobserve(image);
    this.pending.delete(image);
  }

  /** A burst of results must not compete with the picture the user opens.
   *  Drop queued reads that scroll out or leave the virtual list. */
  private startPreviews(): void {
    if (!this.pending.size || this.active >= 4) return;
    for (const image of nearFirst(this.pending, this.root.closest(".talk-scroller"))) {
      if (this.active >= 4) break;
      this.forget(image);
      if (this.drawing.has(image) || image.src || !this.root.contains(image)) continue;
      this.active++;
      this.drawing.add(image);
      void this.draw(image).finally(() => {
        this.drawing.delete(image);
        this.active--;
        this.startPreviews();
      });
    }
  }

  private async draw(image: HTMLImageElement): Promise<void> {
    const picture = this.pictureOf(image);
    const local = this.sent.get(picture.attachment);
    if (local) { image.src = local; return; }
    const made = this.sized(picture, previewSide(picture));
    if (!made) return;
    try {
      const source = await made;
      if (this.root.contains(image)) image.src = source;
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      if (unavailable(image, isGone(error, message) ? this.options.words.gone : this.options.words.failed(message))) return;
      // Said where the picture would be: in its own frame, or in a note
      // put where the picture was.
      let place = image.closest<HTMLElement>(".bubble-picture, .prose-picture, .dd-picture");
      if (!place) {
        place = document.createElement("span");
        image.replaceWith(place);
      }
      if (place.classList.contains("bubble-picture")) frameFailed(place);
      place.classList.add("picture-missing");
      place.title = message;
      place.innerHTML = `${glyph("image", 16)}<span>${escape(picture.name)}</span><span class="picture-why">${escape(isGone(error, message) ? this.options.words.gone : this.options.words.failed(message))}</span>`;
    }
  }

  /** The page is gone for good: what it watched and the pictures it made
   *  are let go. */
  release(): void {
    this.viewer?.close();
    this.saves.release();
    this.pending.clear();
    this.watching.disconnect();
    this.arriving.disconnect();
    this.sent.close();
    this.previews.clear();
  }

  /** Opens the viewer on a picture the conversation names by its path, as
   *  a row's name does: among the conversation's pictures where it is one
   *  of them, else alone, asked of the machine holding it. */
  showFile(machine: MachineName, path: string): void {
    const shown = [...this.root.querySelectorAll<HTMLImageElement>("img[data-picture][src]")].find((image) => image.dataset.path === path && this.pictureOf(image).machine === machine);
    if (shown) return this.open(shown);
    const element = document.createElement("img");
    element.alt = path.split(/[\\/]/).pop() ?? path;
    element.dataset.path = path;
    element.dataset.machine = machine;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.viewer?.close();
    this.viewer = new PictureViewer([this.pictureOf(element)], 0, this, this.options, () => {
      this.viewer = null;
      opener?.focus({ preventScroll: true });
    });
  }

  private open(image: HTMLImageElement): void {
    const all = [...this.root.querySelectorAll<HTMLImageElement>("img[data-picture][src]")].filter((element) => !element.closest(".visual-result"));
    const index = all.indexOf(image);
    this.viewer?.close();
    this.viewer = new PictureViewer(
      (index === -1 ? [image] : all).map((element) => this.pictureOf(element)),
      Math.max(0, index),
      this,
      this.options,
      () => {
        this.viewer = null;
        const print = image.closest<HTMLButtonElement>(".made-open");
        (print ?? image).focus({ preventScroll: true });
        if (print?.isConnected && image.dataset.attachment && print.classList.contains("visual-missed")) {
          print.classList.remove("visual-missed");
          print.removeAttribute("title");
          delete image.dataset.ready;
          image.removeAttribute("src");
          this.watching.observe(image);
        }
      },
    );
  }
}

/** Pictures the page itself holds, being attached and not sent yet, in the
 *  same viewer: `index` of `images` first, the others a key or a swipe
 *  away. Nothing of them is on a machine yet, so the viewer only shows. */
export function viewPictures(images: HTMLImageElement[], index: number, words: PictureWords): void {
  const nowhere = (): Promise<never> => Promise.reject(new Error("a picture being attached is not on a machine yet"));
  const options: PicturesOptions = {
    words,
    here: "",
    machine: "",
    seams: { thumbnail: nowhere, attachmentThumbnail: nowhere, original: nowhere },
    say: () => {},
    broken: () => "",
  };
  const pictures = images.map((element) => ({ source: element.src, name: element.alt, machine: "", path: null, attachment: null }));
  const opener = images[index];
  new PictureViewer(pictures, index, null, options, () => opener?.focus({ preventScroll: true }));
}

const quality = { preview: 0, screen: 1, original: 2 } as const;

/** A card over the page given to one picture at a time. */
class PictureViewer {
  private readonly stage: PictureStage;
  private readonly image: HTMLImageElement;
  private readonly copy: HTMLButtonElement | null;
  private readonly prints?: PrintActions;
  private resolution = -1;
  private index: number;
  /** Which picture the loads under way are for: one that comes back after
   *  the user moved on is let go. */
  private shown = 0;
  private original: string | null = null;
  /** The whole picture read for a closer look, let go of with the picture. */
  private readonly looks = new HeldReads();
  /** How the save under way comes, said in the bar. */
  private readonly note: HTMLElement;
  private broken: { since: number; why: string } | null = null;
  private readonly keys: (event: KeyboardEvent) => void;
  private readonly element: HTMLDialogElement;

  constructor(
    private readonly pictures: Picture[],
    index: number,
    /** Where a larger picture is asked for; none for pictures the page holds. */
    private readonly maker: Pictures | null,
    private readonly options: PicturesOptions,
    private readonly closed: () => void,
  ) {
    this.index = index;
    const { words } = options;
    // A card over the page, as long text is viewed: the window's own bar and
    // the page's edges stay where they are, and a press beside it closes it.
    this.element = document.createElement("dialog");
    this.element.className = "picture-viewer";
    this.element.setAttribute("aria-label", words.close);
    const button = (act: string, icon: Parameters<typeof glyph>[0], label: string) =>
      `<button class="icon-button pv-act" type="button" data-pv="${act}" aria-label="${escape(label)}" title="${escape(label)}">${glyph(icon, 18)}</button>`;
    this.element.innerHTML = `<div class="pv-card">
      <div class="pv-bar"><span class="pv-name"></span><span class="pv-counter"></span><span class="pv-note" aria-live="polite" hidden></span><span class="pv-acts">${
        typeof ClipboardItem === "undefined" ? "" : button("copy-image", "copy", words.copyImage)
      }${options.seams.save ? button("save", "save", words.saveAs) : ""}${button("copy-path", "link", words.copyPath)}${
        options.seams.reveal ? button("reveal", "folder", words.reveal) : ""
      }${button("close", "close", words.close)}</span></div>
      <div class="pv-stage"><img class="pv-image" alt="" draggable="false">
      <div class="pv-message" role="status" hidden><span></span><button type="button" data-pv="retry" hidden>${escape(words.retry)}</button></div>
      <button class="pv-side pv-previous" type="button" data-pv="previous" aria-label="${escape(words.previous)}" title="${escape(words.previous)}">${glyph("back", 22)}</button>
      <button class="pv-side pv-next" type="button" data-pv="next" aria-label="${escape(words.next)}" title="${escape(words.next)}">${glyph("back", 22)}</button></div>
    </div>`;
    this.image = this.element.querySelector(".pv-image")!;
    this.copy = this.element.querySelector("[data-pv=copy-image]");
    if (pictures.some(p => p.generatedWidth !== undefined)) {
      this.prints = new PrintActions(this.element, options, () => this.close());
    }
    this.stage = new PictureStage(this.element, this.image, (step) => this.go(step), () => this.closer());
    this.note = this.element.querySelector(".pv-note")!;
    // How long it has been broken is as of when the pointer comes to it.
    this.note.addEventListener("pointerover", () => {
      if (this.broken) this.note.title = this.options.broken(this.broken.since, this.broken.why);
    });
    document.body.append(this.element);
    watchShade(this.element);
    this.element.addEventListener("click", (event) => {
      // The dialog itself is pressed only beside the card.
      if (onShade(this.element, event)) {
        this.close();
        return;
      }
      const act = (event.target as Element).closest<HTMLElement>("[data-pv]")?.dataset.pv;
      if (act) void this.act(act);
    });
    this.element.addEventListener("cancel", (event) => {
      event.preventDefault();
      this.close();
    });
    this.keys = (event) => {
      if (event.key === "Escape") this.close();
      else if (event.key === "ArrowLeft") this.go(-1);
      else if (event.key === "ArrowRight") this.go(1);
      else if (event.key === "+" || event.key === "=") this.stage.zoom(1.25);
      else if (event.key === "-") this.stage.zoom(0.8);
      else if (event.key === "0") this.stage.fit();
      else return;
      event.preventDefault();
      event.stopPropagation();
    };
    document.addEventListener("keydown", this.keys, true);
    this.element.showModal();
    // The system back closes it, as Esc does.
    layerOpened({ isOpen: () => this.element.isConnected, close: () => this.close() });
    this.show();
    this.element.querySelector<HTMLElement>("[data-pv=close]")!.focus({ preventScroll: true });
  }

  close(): void {
    if (!this.element.isConnected) return;
    this.looks.release();
    document.removeEventListener("keydown", this.keys, true);
    this.shown++;
    this.stage.dispose();
    if (this.original && this.original !== "asked") URL.revokeObjectURL(this.original);
    this.element.close();
    this.element.remove();
    this.closed();
  }

  private get picture(): Picture {
    return this.pictures[this.index]!;
  }

  private go(step: number): void {
    const next = this.index + step;
    if (next < 0 || next >= this.pictures.length) return;
    this.index = next;
    this.show();
  }

  /** The picture as it is in the page at once, then one the size of the
   *  screen from the machine holding it. */
  private show(): void {
    const picture = this.picture;
    const shown = ++this.shown;
    this.looks.release();
    if (this.original && this.original !== "asked") URL.revokeObjectURL(this.original);
    this.original = null;
    this.stage.clear();
    this.resolution = -1;
    this.waiting(shown);
    if (this.copy) this.copy.disabled = true;
    const name = this.element.querySelector<HTMLElement>(".pv-name")!;
    name.textContent = picture.name;
    name.hidden = !!(picture.saved && this.options.openCurrent);
    this.prints?.select(picture);
    this.element.querySelector(".pv-counter")!.textContent = this.pictures.length > 1 ? this.options.words.counter(this.index + 1, this.pictures.length) : "";
    this.element.querySelector<HTMLElement>(".pv-previous")!.hidden = this.index === 0;
    this.element.querySelector<HTMLElement>(".pv-next")!.hidden = this.index === this.pictures.length - 1;
    for (const act of ["copy-path", "save", "reveal"]) {
      const button = this.element.querySelector<HTMLElement>(`[data-pv=${act}]`);
      // Saving takes a file the user sent even where only its host's record
      // holds it; its path and folder are the World's copy's.
      if (button) button.hidden = act === "save" ? !picture.path && !picture.attachment : !picture.path || (act === "reveal" && picture.machine !== this.options.here);
    }
    if (!picture.source && !picture.attachment && !picture.path) {
      this.waiting(shown, { gone: true });
      return;
    }
    this.place(picture.source, shown, "preview");
    if (!picture.source) {
      void this.maker?.arrivingPreview(picture)?.then(
        (source) => this.place(source, shown, "preview"),
        () => { /* The screen-sized request reports its own failure. */ },
      );
    }
    // Thumbnails do not play animations. Fetch the actual result on opening.
    if (picture.generatedWidth !== undefined && picture.attachment) {
      this.whole(picture.generatedWidth);
      return;
    }
    const screen = Math.round(Math.max(screen_.width, screen_.height) * devicePixelRatio);
    // Without the larger one the picture stays as the page had it.
    void this.maker?.sized(picture, screen)?.then(
      (larger) => this.place(larger, shown, "screen", screen),
      (error: unknown) => this.waiting(shown, error),
    );
  }

  private waiting(shown: number, failure?: unknown): void {
    if (shown !== this.shown || this.resolution >= 0) return;
    const message = this.element.querySelector<HTMLElement>(".pv-message")!;
    const why = failure instanceof Error ? failure.message : String(failure ?? "");
    const { words } = this.options;
    message.querySelector("span")!.textContent = failure === undefined ? words.fetching(null)
      : isGone(failure, why) ? words.gone : words.failed(why);
    message.querySelector("button")!.hidden = failure === undefined || !this.picture.attachment && !this.picture.path;
    message.hidden = false;
  }

  // Arrival and decode order can differ. Never paint a previous page or
  // replace the original with a late preview of the same picture.
  private place(source: string, shown: number, tier: keyof typeof quality, screen = 0, original?: Blob): void {
    const stale = () => shown !== this.shown || quality[tier] <= this.resolution;
    if (!source || stale()) return;
    const probe = new Image();
    probe.onload = () => {
      if (stale()) return;
      this.resolution = quality[tier];
      this.element.querySelector<HTMLElement>(".pv-message")!.hidden = true;
      this.stage.place(probe.naturalWidth, probe.naturalHeight);
      this.image.src = source;
      this.image.dataset.natural = String(probe.naturalWidth);
      if (this.copy) this.copy.disabled = false;
      if (original) this.prints?.decoded(original);
      // A remote sender may have left only a small preview here.
      const longer = Math.max(probe.naturalWidth, probe.naturalHeight);
      if (screen > PREVIEW && longer <= PREVIEW) this.whole(longer);
    };
    probe.onerror = () => this.waiting(shown, new Error("The returned image could not be displayed"));
    probe.src = source;
  }

  private closer(): void {
    const natural = Number(this.image.dataset.natural);
    if (this.stage.drawnWidth * devicePixelRatio > natural * 1.05) this.whole(natural);
  }

  /** The whole picture, asked for once; `natural` pixels being what the
   *  one shown holds. */
  private whole(natural: number): void {
    const picture = this.picture;
    if (this.original || (!picture.path && !picture.attachment)) return;
    const shown = this.shown;
    this.original = "asked";
    this.looks.hold((held) => this.options.seams.original(picture, natural, held)).then(
      (blob) => {
        // Come after the viewer closed, it is shown nowhere and made into
        // no URL that none would let go.
        if (shown !== this.shown || !this.element.isConnected) return;
        this.original = URL.createObjectURL(blob);
        this.place(this.original, shown, "original", 0, blob);
      },
      // An account an agent assists may not read the original itself;
      // the screen-sized one stays.
      (error: unknown) => {
        if (shown === this.shown) {
          this.original = null;
          this.prints?.failed();
        }
        this.waiting(shown, error);
      },
    );
  }

  private async act(act: string): Promise<void> {
    const { words, seams, say } = this.options;
    const picture = this.picture;
    try {
      if (act === "close") this.close();
      else if (act === "retry") this.show();
      else if (act === "previous") this.go(-1);
      else if (act === "next") this.go(1);
      else if (act === "copy-path" && picture.path) {
        await navigator.clipboard.writeText(naturalPath(picture.path));
        say(words.copied);
      } else if (act === "reveal" && picture.path && seams.reveal) await seams.reveal(picture.path);
      else if (act === "save" && this.maker && (picture.path || picture.attachment) && seams.save) {
        const [save, saves] = [seams.save, this.maker.saves];
        try {
          if (await saves.hold((held) => save(picture, held), (progress) => this.tell(progress))) say(words.saved);
        } finally {
          this.tell(null);
        }
      } else if (act === "copy-image") {
        await navigator.clipboard.write([new ClipboardItem({ "image/png": pngOf(this.image) })]);
        say(words.copied);
      }
    } catch (error) {
      if (error instanceof LetGo) return;
      const why = error instanceof Error ? error.message : String(error);
      say(words.failed(why), why);
    }
  }

  /** How a picture being saved comes, in the bar: once it is large enough
   *  to take a while, or its way broke. */
  private tell(progress: ReadProgress | null): void {
    const { words } = this.options;
    this.broken = progress?.interrupted ?? null;
    const share = shareOf(progress);
    const text = this.broken ? words.interrupted : share === null ? "" : words.fetching(share);
    this.note.textContent = text;
    this.note.hidden = !text;
    if (!this.broken) this.note.removeAttribute("title");
  }
}

/** The screen the window is on; named so it does not stand for the
 *  viewer's own sizes. */
const screen_ = window.screen;

/** A picture as PNG, the one kind every clipboard takes. */
function pngOf(image: HTMLImageElement): Promise<Blob> {
  const canvas = document.createElement("canvas");
  canvas.width = image.naturalWidth;
  canvas.height = image.naturalHeight;
  canvas.getContext("2d")!.drawImage(image, 0, 0);
  return new Promise((resolve, reject) => canvas.toBlob((blob) => (blob ? resolve(blob) : reject(new Error("the picture could not be copied"))), "image/png"));
}
