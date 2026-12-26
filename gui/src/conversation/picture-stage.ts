// Turning a page is the outcome of one uninterrupted, single-finger
// swipe on a fitted picture. A pinch owns the whole contact sequence,
// including the interval after one of its fingers has lifted.
import { CanvasCamera, type Point, type View } from "../map-canvas";

interface Pinch {
  view: View;
  middle: Point;
  distance: number;
}

function pair(a: Point, b: Point): Pick<Pinch, "middle" | "distance"> {
  return {
    middle: [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2],
    distance: Math.hypot(a[0] - b[0], a[1] - b[1]),
  };
}

export class PictureStage {
  private readonly stage: HTMLElement;
  private readonly resize: ResizeObserver;
  private readonly stop = new AbortController();
  private readonly contacts = new Map<number, Point>();
  private turn: Point | null = null;
  private pinch: Pinch | null = null;
  private camera: CanvasCamera | null = null;
  private fitted = 1;
  private framed = true;
  private width = 1;
  private height = 1;

  constructor(
    dialog: HTMLDialogElement,
    private readonly image: HTMLImageElement,
    private readonly go: (step: number) => void,
    private readonly closer: () => void,
  ) {
    const stage = image.parentElement!;
    this.stage = stage;
    // An extra finger can land on the frame or toolbar, not just the image.
    dialog.addEventListener("pointerdown", (e) => this.down(e), true);
    stage.addEventListener("pointermove", (e) => this.move(e));
    stage.addEventListener("pointerup", (e) => this.up(e));
    stage.addEventListener("pointercancel", () => this.cancel());
    stage.addEventListener("lostpointercapture", (e) => {
      if (e.target === stage && this.contacts.has(e.pointerId)) this.cancel();
    });
    const { signal } = this.stop;
    window.addEventListener("blur", () => this.cancel(), { signal });
    document.addEventListener("visibilitychange", () => this.cancel(), { signal });
    window.visualViewport?.addEventListener("resize", () => { this.turn = null; }, { signal });
    stage.addEventListener("wheel", (e) => {
      e.preventDefault();
      if (!this.camera) return;
      this.turn = null;
      if (e.deltaY || e.ctrlKey) this.zoom(Math.exp(-e.deltaY / 240), this.local(e));
      else if (e.deltaX) {
        this.framed = false;
        this.camera.pan(-e.deltaX, 0);
        this.paint();
      }
    }, { passive: false });
    stage.addEventListener("dblclick", (e) => {
      if ((e.target as Element).closest("button") || this.contacts.size) return;
      if (this.framed) this.zoom(2.5, this.local(e));
      else this.fit();
    });
    this.resize = new ResizeObserver(() => this.resized());
    this.resize.observe(stage);
  }

  dispose(): void {
    this.stop.abort();
    this.resize.disconnect();
    this.clear();
  }

  clear(): void {
    this.cancel();
    this.camera = null;
    this.stage.classList.remove("pv-closer");
    this.image.removeAttribute("src");
  }

  // Higher resolution copies use the original drawing's coordinates.
  place(width: number, height: number): void {
    if (this.camera) return;
    this.width = width || 1;
    this.height = height || 1;
    this.image.style.width = `${this.width}px`;
    this.image.style.height = `${this.height}px`;
    this.camera = new CanvasCamera({ minScale: 0.000001, maxScale: 64, levels: [1] });
    this.framed = true;
    this.resized();
  }

  get drawnWidth(): number { return this.camera ? this.camera.view.scale * this.width : 0; }

  private resized(): void {
    if (!this.camera) return;
    const width = this.stage.clientWidth;
    const height = this.stage.clientHeight;
    const view = this.camera.view;
    if (!width || !height || (view.width === width && view.height === height)) return;
    this.cancel();
    const before = this.fitted;
    const padding = Math.max(12, Math.min(40, Math.min(width, height) * 0.04));
    this.fitted = Math.min(Math.max(1, width - padding * 2) / this.width, Math.max(1, height - padding * 2) / this.height, 4);
    this.camera.resize(width, height);
    if (this.framed) this.fit();
    else {
      // Keep both the point under the centre and the zoom relative to fit.
      this.camera.zoom(this.fitted / before);
      this.paint();
    }
  }

  fit(): void {
    if (!this.camera) return;
    this.turn = null;
    this.framed = true;
    const view = this.camera.view;
    const scale = this.fitted;
    this.camera.set({ ...view, scale, x: (view.width - this.width * scale) / 2, y: (view.height - this.height * scale) / 2 });
    this.paint();
  }

  zoom(factor: number, at?: Point): void {
    if (!this.camera) return;
    this.turn = null;
    this.magnify(this.camera.view.scale * factor, at);
    this.closer();
  }

  private magnify(scale: number, at?: Point): void {
    if (!this.camera) return;
    if (Math.abs(scale - this.fitted) < this.fitted * 1e-8) return this.fit();
    this.framed = false;
    const bounded = Math.max(this.fitted / 2, Math.min(scale, Math.max(this.fitted * 16, 8)));
    this.camera.zoom(bounded / this.camera.view.scale, at);
    this.paint();
  }

  private paint(): void {
    if (!this.camera) return;
    const view = this.camera.view;
    const { scale } = view;
    // Keep both edges reachable even after repeated drags of a very
    // wide or tall image. The shorter dimension can move within the frame.
    const bound = (position: number, room: number, size: number) => {
      const inset = Math.min(12, room / 2);
      const far = room - size * scale - inset;
      return Math.max(Math.min(inset, far), Math.min(position, Math.max(inset, far)));
    };
    const x = bound(view.x, view.width, this.width);
    const y = bound(view.y, view.height, this.height);
    if (x !== view.x || y !== view.y) this.camera.set({ ...view, x, y });
    this.image.style.transform = `translate(${x}px, ${y}px) scale(${scale})`;
    this.stage.classList.toggle("pv-closer", !this.framed);
  }

  private local(e: MouseEvent): Point {
    const box = this.stage.getBoundingClientRect();
    return [e.clientX - box.left, e.clientY - box.top];
  }

  private down(e: PointerEvent): void {
    this.turn = null;
    if (!this.camera || e.button !== 0) return;
    const target = e.target as Element;
    const inside = this.stage.contains(target) && !target.closest("button");
    const point = this.local(e);
    if (!inside && !(e.pointerType === "touch" && target === this.stage.parentElement &&
        point[1] >= 0 && point[1] <= this.stage.clientHeight)) return;
    this.stage.setPointerCapture(e.pointerId);
    if (e.pointerType === "mouse") this.stage.classList.add("pv-dragging");
    this.contacts.set(e.pointerId, point);
    if (inside && this.contacts.size === 1 && e.isPrimary && e.pointerType === "touch" && this.canTurn()) {
      this.turn = [e.clientX, e.clientY];
    }
    this.pairUp();
  }

  private canTurn(): boolean {
    return this.framed && (window.visualViewport?.scale ?? 1) <= 1;
  }

  private pairUp(): void {
    this.pinch = null;
    if (!this.camera || this.contacts.size !== 2) return;
    const [a, b] = this.contacts.values();
    this.pinch = { view: this.camera.view, ...pair(a, b) };
  }

  private move(e: PointerEvent): void {
    const before = this.contacts.get(e.pointerId);
    if (!this.camera || !before) return;
    const now = this.local(e);
    this.contacts.set(e.pointerId, now);
    if (this.pinch) {
      const [a, b] = this.contacts.values();
      const { middle, distance } = pair(a, b);
      const start = this.pinch;
      // Both fingers report separately. Measure from the same initial
      // span, even when one update briefly reaches a zoom limit.
      if (start.distance < 1) return this.pairUp();
      this.camera.set(start.view);
      this.camera.pan(middle[0] - start.middle[0], middle[1] - start.middle[1]);
      this.magnify(Math.max(this.fitted, start.view.scale * (distance / start.distance)), middle);
    } else if (this.contacts.size === 1 && !this.framed) {
      this.camera.pan(now[0] - before[0], now[1] - before[1]);
      this.paint();
    }
  }

  private up(e: PointerEvent): void {
    if (!this.contacts.delete(e.pointerId)) return;
    const start = this.turn;
    this.turn = null;
    this.pairUp();
    if (this.contacts.size) return;
    this.stage.classList.remove("pv-dragging");
    if (start && this.canTurn()) {
      const dx = e.clientX - start[0];
      const dy = e.clientY - start[1];
      if (Math.abs(dx) > 64 && Math.abs(dx) > Math.abs(dy) * 1.5) return this.go(dx < 0 ? 1 : -1);
    }
    if (!this.framed) this.closer();
  }

  private cancel(): void {
    this.turn = null;
    this.pinch = null;
    this.contacts.clear();
    this.stage.classList.remove("pv-dragging");
  }
}
