// Two traces on the same request axis. Bins carry the extremes as well
// as the mean, so a single cold request never disappears on a long run.

import type { Interval, UsageBand, UsageReport } from "../../world/conversation-usage";
import { escape } from "../prose";
import { tokensShort } from "../usage-badge";
import { navigatorHtml, UsageNavigator } from "./navigator";
import { clock, input, number, type Say } from "./labels";

const fixed = (n: number) => Math.round(n * 10) / 10;
const clamp = (n: number, end: number) => Math.max(0, Math.min(end, n));
const ordinal = ([start, end]: Interval) => start === end - 1 ? "#" + number(end) : `#${number(start + 1)}–${number(end)}`;
const short = (lo: number, hi: number, show: (n: number) => string) => lo === hi ? show(lo) : show(lo) + "–" + show(hi);
const percent = (n: number) => (n / 100).toFixed(n % 100 === 0 ? 0 : 2) + "%";

interface Drag { pointer: number; from: number; over: number; x: number }

export class UsageChart {
  private readonly navigator: UsageNavigator | null;
  private readonly bands: UsageBand[];
  private drag: Drag | null = null;
  private pinned: number | null = null;
  private index = 0;
  private readonly plot: HTMLElement;
  private readonly marker: HTMLElement;
  private readonly span: HTMLElement;
  private readonly readout: HTMLButtonElement;
  private readonly resize: ResizeObserver;
  private readonly signal = new AbortController();

  constructor(
    private readonly box: HTMLElement,
    report: UsageReport,
    private readonly say: Say,
    private readonly narrow: (range: Interval | null) => void,
    selection: number | null = null,
  ) {
    const bands = this.bands = report.bands;
    this.plot = box.querySelector<HTMLElement>(".cu-plot")!;
    this.marker = box.querySelector<HTMLElement>(".cu-marker")!;
    this.span = box.querySelector<HTMLElement>(".cu-selection")!;
    this.readout = box.querySelector<HTMLButtonElement>(".cu-readout")!;
    this.resize = new ResizeObserver(() => this.draw());
    this.resize.observe(this.plot);
    const signal = this.signal.signal;
    const plot = this.plot;
    const rail = box.querySelector<HTMLElement>(".cu-brush");
    this.navigator = rail && new UsageNavigator(rail,report,signal,narrow,(r,upper,lower) => {
      this.box.classList.toggle("cu-brushing", !!r);
      if (!r) { this.show(this.pinned ?? bands.length - 1); return; }
      const count = number(r[1] - r[0]);
      this.readout.textContent = ordinal(r) + "　" + say(count + " 次请求", count + " requests");
      plot.querySelectorAll(".cu-ghost path").forEach((p,i) => p.setAttribute("d", i ? lower : upper));
    });
    const at = (x: number) => {
      const bounds = plot.getBoundingClientRect();
      return clamp(Math.round(((x - bounds.left) / Math.max(1, bounds.width)) * (bands.length - 1)), bands.length - 1);
    };
    plot.addEventListener("pointerdown", (event) => {
      if (!event.isPrimary || event.button !== 0 || this.navigator?.selecting) return;
      plot.setPointerCapture(event.pointerId);
      const i = at(event.clientX);
      this.drag = { pointer: event.pointerId, from: i, over: i, x: event.clientX };
      this.show(i);
    }, { signal });
    plot.addEventListener("pointermove", (event) => {
      const i = at(event.clientX);
      if (!this.drag) {
        if (event.pointerType === "mouse") this.show(i);
        return;
      }
      if (this.drag.pointer !== event.pointerId) return;
      this.drag.over = i;
      this.show(i);
      this.select(this.drag.from, i);
    }, { signal });
    plot.addEventListener("pointerleave", () => {
      if (!this.drag) this.show(this.pinned ?? bands.length - 1);
    }, { signal });
    plot.addEventListener("pointerup", (event) => {
      const drag = this.drag;
      if (!drag || drag.pointer !== event.pointerId) return;
      drag.over = at(event.clientX);
      this.drag = null;
      this.span.hidden = true;
      if (Math.abs(event.clientX - drag.x) > 6 && drag.from !== drag.over) {
        this.narrow(this.interval(drag.from, drag.over));
      } else {
        this.pinned = drag.over;
        this.show(drag.over);
      }
    }, { signal });
    plot.addEventListener("lostpointercapture", () => {
      if (!this.drag) return;
      this.drag = null;
      this.span.hidden = true;
      this.show(this.pinned ?? bands.length - 1);
    }, { signal });
    plot.addEventListener("keydown", (event) => {
      const next = event.key === "ArrowLeft" || event.key === "ArrowDown" ? this.index - 1 : event.key === "ArrowRight" || event.key === "ArrowUp" ? this.index + 1 :
        event.key === "Home" ? 0 : event.key === "End" ? bands.length - 1 : null;
      if (next === null) {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          if (bands.length > 1) this.narrow(bands[this.index]!.range);
        }
        return;
      }
      event.preventDefault();
      this.pinned = clamp(next, bands.length - 1);
      this.show(this.pinned);
    }, { signal });
    this.readout.addEventListener("click", () => this.narrow(bands[this.index]!.range), { signal });
    if (selection !== null) {
      const found = bands.findIndex((band) => band.range[0] <= selection && selection < band.range[1]);
      if (found >= 0) this.pinned = found;
    }
    this.show(this.pinned ?? bands.length - 1);
    this.draw();
  }

  get selecting(): boolean { return !!this.drag || !!this.navigator?.selecting; }
  get selected(): number | null { return this.pinned === null ? null : this.bands[this.pinned]!.range[0]; }

  destroy(): void {
    this.signal.abort();
    this.resize.disconnect();
  }

  private fraction(i: number): number {
    return this.bands.length === 1 ? 0.5 : i / (this.bands.length - 1);
  }

  private interval(i: number, j: number): Interval {
    return [this.bands[Math.min(i, j)]!.range[0], this.bands[Math.max(i, j)]!.range[1]];
  }

  private select(i: number, j: number): void {
    this.span.hidden = i === j;
    if (i === j) return;
    const start = this.fraction(Math.min(i, j));
    this.span.style.left = start * 100 + "%";
    this.span.style.width = (this.fraction(Math.max(i, j)) - start) * 100 + "%";
    this.readout.textContent = this.say("选取 ", "Select ") + ordinal(this.interval(i,j));
  }

  private show(i: number): void {
    const band = this.bands[i]!;
    this.index = i;
    this.marker.style.left = this.fraction(i) * 100 + "%";
    const range = ordinal(band.range);
    const stamp = clock(band.at[1], new Date(band.at[1]).toDateString() !== new Date(this.bands[0]!.at[0]).toDateString());
    const read = band.hit ? short(band.hit[0], band.hit[1], percent) : "—";
    const used = short(band.input[0], band.input[1], tokensShort);
    const label = `${range}   ${stamp}   ${this.say("输入", "Input")} ${used}   ${this.say("命中", "Hit")} ${read}`;
    this.plot.setAttribute("aria-valuenow", String(i + 1));
    this.plot.setAttribute("aria-valuetext", label);
    this.readout.innerHTML = `<b>${range}</b><span>${stamp}</span><span>${this.say("输入", "Input")} ${used}</span><span>${this.say("命中", "Hit")} ${read}</span>`;
    if (band.compactions) {
      const count = document.createElement("i");
      count.className = "cu-flag";
      count.title = this.say("上下文压缩", "Context compactions") + ": " + band.compactions;
      count.setAttribute("aria-label", count.title);
      this.readout.firstElementChild!.append(count);
    }
    this.readout.title = label + "\n" + this.say("点击查看这段用量", "Click for this range");
    this.readout.disabled = this.bands.length < 2;
    this.dots();
  }

  private draw(): void {
    const { bands, plot, say } = this;
    const w = plot.clientWidth, h = plot.clientHeight;
    if (!w || !h) return;
    const x = (i: number) => fixed(w * this.fraction(i));
    const peak = Math.max(1, ...bands.map(row => row.input[1]));
    const h1 = Math.round(h * 0.54), h2 = h - h1 - 21;
    const top = (n: number) => fixed(h1 - n / peak * (h1 - 6));
    const bottom = (n: number) => fixed(h - n / 10000 * h2);
    const track = (a: number) => `<path class="cu-grid" d="M0 ${a}H${w}"/>`;
    let ticks = "";
    const spread: [number, number, number][] = [], ratios: [number, number, number][] = [];
    const folded = bands.filter(band => band.compactions).length;
    const many = folded > Math.floor(w / 22);
    this.box.classList.toggle("cu-dense", bands.some((band) => band.range[1] - band.range[0] > 1));
    const a: string[] = [], b: string[] = [];
    this.points = [];
    for (const [i,row] of bands.entries()) {
      const across = x(i);
      const high = top(row.input[1]), low = top(row.input[0]);
      const y = top(input(row.tokens) / Math.max(1, row.range[1] - row.range[0]));
      const cache = input(row.tokens) ? bottom((row.tokens.read * 10000) / input(row.tokens)) : null;
      this.points.push([across, y, cache]);
      spread.push([across, high, low]);
      if (row.hit) ratios.push([across, bottom(row.hit[1]), bottom(row.hit[0])]);
      if (row.compactions) ticks += many
        ? `<path class="cu-tick" d="M${across} -1v4"/>`
        : `<g class="cu-fold"><path d="M${across} 4V${h}"/><path d="M${across-4} 0h8l-4 5Z"/></g>`;
      a.push(`${across} ${y}`);
      if (cache !== null) b.push(`${b.length && this.points[i - 1]?.[2] !== null ? "L" : "M"}${across} ${cache}`);
    }
    const ribbon = (bounds: [number, number, number][], name: string) => {
      if (!bounds.some(([,high,low]) => high !== low)) return "";
      const top = bounds.map(([x,high]) => x + " " + high);
      const bottom = bounds.map(([x,,low]) => x + " " + low).reverse();
      return `<path class="cu-ribbon ${name}" d="M${top.join("L")}L${bottom.join("L")}Z"/>`;
    };
    const extremes = ribbon(spread, "cu-input-band") + ribbon(ratios, "cu-cache-band");
    const shape = bands.length > 1 ? `<path class="cu-area" d="M0 ${h1} L${a.join("L")} V${h1}Z"/>
      <path class="cu-trace" d="M${a.join("L")}"/><path class="cu-trace cu-cached" d="${b.join("")}"/>` : "";
    plot.querySelector("svg")!.innerHTML = `${track(6)}${track(h1)}${track(h - h2)}${track(h)}
      ${ticks}${extremes}${shape}<circle class="cu-dot" r="3.3"/><circle class="cu-dot cu-cached" r="3.3"/>`;
    this.box.querySelector<HTMLElement>(".cu-axis")!.innerHTML = `<span>${say("输入", "Input")}</span><b>${tokensShort(peak)}</b>
      <span>${say("命中率", "Hit rate")}</span><b>100%</b>`;
    this.dots();
  }

  private points: [number, number, number | null][] = [];
  private dots(): void {
    const p = this.points[this.index];
    if (!p) return;
    this.plot.querySelectorAll("circle").forEach((dot, i) => {
      const y = p[i + 1];
      dot.setAttribute("cx", String(p[0]));
      dot.setAttribute("cy", String(y ?? 0));
      dot.style.display = y === null ? "none" : "";
    });
  }
}

export function graph(report: UsageReport, say: Say): string {
  const { bands } = report;
  if (!bands.length) return "";
  const label = say("每次请求的输入与缓存命中率。左右键查看，回车选取。", "Input and cache hits by request. Use arrow keys to inspect and Enter to select.");
  const grouped = bands.some(band => band.range[1] - band.range[0] > 1);
  const legend = grouped ? `<span class="cu-key">${say("实线为均值，色带为范围", "Line: mean, band: range")}</span>` : "";
  return `<div class="cu-chart">
    <div class="cu-axis" aria-hidden="true"></div>
    <div class="cu-plot" tabindex="0" role="slider" aria-label="${escape(label)}" aria-valuemin="1" aria-valuemax="${bands.length}">
      <svg width="100%" height="100%" aria-hidden="true"></svg><div class="cu-marker"></div><div class="cu-selection" hidden></div>
      ${'<svg class="cu-ghost" width="100%" viewBox="0 0 1000 100" preserveAspectRatio="none" aria-hidden="true"><path/></svg>'.repeat(2)}
    </div>
    <div class="cu-xaxis"><span>#${number(bands[0]!.range[0] + 1)}</span><span class="cu-brush-hint">${legend}</span><span>${bands.length > 1 ? "#" + number(bands.at(-1)!.range[1]) : ""}</span></div>
    ${navigatorHtml(report, say)}
    <button type="button" class="cu-readout"></button>
  </div>`;
}
