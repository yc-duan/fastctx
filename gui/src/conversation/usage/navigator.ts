// The overview never zooms. Use request offsets, not screen bins, so even
// a single request in a long conversation remains an addressable range.
import type { Interval, UsageReport } from "../../world/conversation-usage";
import { escape } from "../prose";
import { input, number, type Say } from "./labels";
import "./navigator.css";

type Sample = [number, number | null];
type Motion = "from" | "to" | "pan" | "new";
type Gesture = { id: number; x: number; start: Interval; mode: Motion; moved: boolean };
const limit = (n: number, a: number, b: number) => Math.max(a, Math.min(n, b));
const equal = (a: Interval, b: Interval) => a[0] === b[0] && a[1] === b[1];

function line(points: Sample[], track: 0 | 1, floor: number, ceiling: number, inset: number): string {
  let path = "", move = true;
  for (let i = 0; i < points.length; i++) {
    const value = points[i]![track];
    if (value === null) { move = true; continue; }
    const x = points.length === 1 ? 500 : 1000 * i / (points.length - 1);
    const y = ceiling === floor ? 50 : inset + (ceiling - value) / (ceiling - floor) * (100 - 2 * inset);
    path += (move ? "M" : "L") + x.toFixed(1) + " " + y.toFixed(1);
    if (move) path += "h.1";
    move = false;
  }
  return path;
}

function samples(report: UsageReport): Sample[] {
  if (report.overview?.length) return report.overview;
  if (report.range[0] || report.range[1] !== report.requests) return [];
  return report.bands.map(b => [input(b.tokens) / (b.range[1] - b.range[0]), b.hit?.[0] ?? null]);
}

export function navigatorHtml(report: UsageReport, say: Say): string {
  if (report.requests < 2) return "";
  const all = samples(report);
  const values = all.flatMap(p => p[1] === null ? [] : [p[1]]);
  const trace = values.length ? line(all, 1, Math.min(...values), Math.max(...values), 19)
    : line(all, 0, 0, Math.max(1, ...all.map(p => p[0])), 19);
  const tip = say("拖动两端调整范围，拖动中间平移。双击查看全部。", "Drag either end to resize or the middle to pan. Double-click to reset.");
  const grip = (part: string, label: string) => `<span class="cu-grip" tabindex="0" role="slider" data-grip="${part}" aria-label="${escape(label)}"></span>`;
  return `<div class="cu-navigator" title="${escape(tip)}">
    <span class="cu-nav-caption">${say("全程", "All")}</span>
    <div class="cu-brush">
      <div class="cu-brush-track">
        <svg viewBox="0 0 1000 100" preserveAspectRatio="none" aria-hidden="true"><path d="${trace}"/></svg>
        <span class="cu-window"></span>
      </div>
      ${grip("from", say("起始请求", "First request"))}
      ${grip("to", say("结束请求", "Last request"))}
    </div></div>`;
}

export class UsageNavigator {
  private readonly track: HTMLElement;
  private readonly grips: HTMLElement[];
  private readonly total: number;
  private readonly all: Sample[];
  private readonly visible: Interval;
  private drag: Gesture | null = null;
  private pending: Interval;

  constructor(
    private readonly root: HTMLElement, report: UsageReport, signal: AbortSignal,
    private readonly apply: (range: Interval | null) => void,
    private readonly preview: (range: Interval | null, inputLine: string, hitLine: string) => void,
  ) {
    this.total = report.requests;
    this.pending = this.visible = report.range;
    this.all = samples(report);
    this.track = root.querySelector(".cu-brush-track")!;
    this.grips = [...root.querySelectorAll<HTMLElement>(".cu-grip")];
    this.place(this.visible);
    root.addEventListener("pointerdown", e => {
      if (!e.isPrimary || e.button !== 0 || this.drag) return;
      const mode = this.mode(e);
      this.drag = { id: e.pointerId, x: e.clientX, start: this.pending, mode, moved: false };
      root.setPointerCapture(e.pointerId);
      root.dataset.motion = mode;
      e.preventDefault();
    }, { signal });
    root.addEventListener("pointermove", e => {
      if (!this.drag) { root.dataset.motion = this.mode(e); return; }
      this.move(e);
    }, { signal });
    root.addEventListener("pointerup", e => {
      const d = this.drag;
      if (!d || d.id !== e.pointerId) return;
      this.move(e);
      this.drag = null;
      if (root.hasPointerCapture(e.pointerId)) root.releasePointerCapture(e.pointerId);
      if (!d.moved && d.mode === "new") {
        const n = d.start[1] - d.start[0];
        const size = n === this.total ? Math.max(1, Math.ceil(n / 4)) : n;
        const start = limit(Math.round(this.at(e.clientX) - size / 2), 0, this.total - size);
        this.place([start, start + size]);
      }
      this.commit(this.pending);
    }, { signal });
    const cancel = () => {
      if (!this.drag) return;
      this.drag = null;
      this.place(this.visible);
      this.preview(null, "", "");
    };
    root.addEventListener("lostpointercapture", cancel, { signal });
    root.addEventListener("pointercancel", cancel, { signal });
    root.addEventListener("dblclick", () => this.commit([0, this.total]), { signal });
    root.addEventListener("keydown", e => {
      if (this.drag && e.key === "Escape") {
        e.preventDefault(); e.stopPropagation(); cancel(); return;
      }
      if (this.drag) return;
      const [a, b] = this.pending;
      const key = e.key;
      const left = (e.target as HTMLElement).dataset.grip === "from";
      let range: Interval;
      if (key === "Escape" && b - a === this.total) return;
      if (key === "Home" || key === "Escape") range = [0, this.total];
      else if (key === "End") range = [this.total - (b - a), this.total];
      else if (key === "ArrowLeft" || key === "ArrowRight" || key === "PageUp" || key === "PageDown") {
        const sign = key === "ArrowLeft" || key === "PageUp" ? -1 : 1;
        const step = sign * (key.startsWith("Page") ? Math.max(1, Math.floor((b - a) / 10)) : 1);
        if (e.shiftKey) {
          const by = limit(step, -a, this.total - b);
          range = [a + by, b + by];
        } else range = left ? [limit(a + step, 0, b - 1), b] : [a, limit(b + step, a + 1, this.total)];
      } else return;
      e.preventDefault(); e.stopPropagation();
      this.commit(range);
    }, { signal });
  }

  get selecting(): boolean { return this.drag !== null; }

  private at(x: number): number {
    const box = this.track.getBoundingClientRect();
    return limit((x - box.left) / Math.max(1, box.width), 0, 1) * this.total;
  }

  private mode(e: PointerEvent): Motion {
    const rect = this.track.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const a = this.pending[0] * rect.width / this.total, b = this.pending[1] * rect.width / this.total;
    const near = e.pointerType === "touch" ? 21 : 11;
    // Keep the centre of very short windows draggable; their outer edges
    // still resize. The true selection never snaps to a minimum pixel width.
    if (b - a < 3 * near && Math.abs(x - (a + b) / 2) < Math.max(5, (b - a) / 4)) return "pan";
    if (Math.min(Math.abs(x - a), Math.abs(x - b)) <= near) return x <= (a + b) / 2 ? "from" : "to";
    return b - a < rect.width && x > a && x < b ? "pan" : "new";
  }

  private move(e: PointerEvent): void {
    const d = this.drag;
    if (!d || d.id !== e.pointerId) return;
    if (!d.moved && Math.abs(e.clientX - d.x) < 3) return;
    d.moved = true;
    const [a,b] = d.start;
    const pos = this.at(e.clientX);
    const first = this.at(d.x);
    const delta = Math.round((e.clientX - d.x) / Math.max(1, this.track.clientWidth) * this.total);
    let range: Interval;
    if (d.mode === "from") range = [limit(a + delta, 0, b - 1), b];
    else if (d.mode === "to") range = [a, limit(b + delta, a + 1, this.total)];
    else if (d.mode === "pan") {
      const by = limit(delta, -a, this.total - b);
      range = [a + by, b + by];
    } else {
      const begin = Math.min(this.total - 1, Math.floor(Math.min(pos,first)));
      range = [begin, Math.max(begin + 1, Math.ceil(Math.max(first,pos)))];
    }
    if (equal(this.pending,range)) return;
    this.place(range);
    // Only the two preview traces change during motion. Query exact
    // totals and individual tool rows once, when the pointer is released.
    const scale = this.all.length / this.total;
    const rows = this.all.slice(Math.floor(range[0] * scale), Math.ceil(range[1] * scale));
    this.preview(range, line(rows, 0, 0, Math.max(1,...rows.map(p => p[0])), 4), line(rows, 1, 0, 10000, 3));
  }

  private place(range: Interval): void {
    this.pending = range;
    this.root.style.setProperty("--from", range[0] * 100 / this.total + "%");
    this.root.style.setProperty("--to", range[1] * 100 / this.total + "%");
    this.root.classList.toggle("cu-whole", range[1] - range[0] === this.total);
    this.grips.forEach((el,i) => {
      const value = i ? range[1] : range[0] + 1;
      el.setAttribute("aria-valuenow",String(value));
      el.setAttribute("aria-valuetext","#" + number(value));
      el.setAttribute("aria-valuemin",String(i ? range[0] + 1 : 1));
      el.setAttribute("aria-valuemax",String(i ? this.total : range[1]));
    });
  }

  private commit(range: Interval): void {
    this.place(range);
    if (equal(range, this.visible)) { this.preview(null, "", ""); return; }
    this.apply(range[1] - range[0] === this.total ? null : range);
  }
}
