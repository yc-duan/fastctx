import { t } from "../labels";
import type { LineViewport } from "../longview";

/** Some WebViews only show a scrollbar during a gesture. Give long
 * output a persistent handle there. Native panning, selection and
 * keyboard scrolling stay on the viewport in either case. */
export class Horizontal {
  private readonly bar = document.createElement("input");
  private readonly observer = new ResizeObserver(() => this.measure());

  constructor(private readonly view: LineViewport) {
    const { bar } = this;
    bar.className = "term-pan";
    bar.type = "range";
    bar.min = "0";
    bar.hidden = true;
    bar.setAttribute("aria-label", t("横向滚动输出", "Scroll output horizontally"));
    bar.oninput = () => { view.element.scrollLeft = bar.valueAsNumber; };
    view.element.after(bar);
    this.observer.observe(view.element);
    this.observer.observe(view.track);
    view.element.addEventListener("scroll", this.sync, { passive: true });
  }

  private measure(): void {
    const { element } = this.view;
    const { clientWidth, scrollWidth } = element;
    const max = scrollWidth - clientWidth;
    this.bar.hidden = max < 1 || clientWidth < 1 || element.offsetHeight > element.clientHeight;
    if (this.bar.hidden) return;
    this.bar.max = String(max);
    this.bar.style.width = `${clientWidth}px`;
    this.bar.style.setProperty("--thumb-width", `${Math.max(26, Math.floor(clientWidth * clientWidth / scrollWidth))}px`);
    this.sync();
  }

  private sync = (): void => {
    if (!this.bar.hidden) this.bar.valueAsNumber = this.view.element.scrollLeft;
  };

  destroy(): void {
    this.observer.disconnect();
    this.view.element.removeEventListener("scroll", this.sync);
    this.bar.remove();
  }
}
