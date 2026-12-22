import { Sheet } from "../app/confirm";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { english, t } from "../labels";
import { reducedMotion } from "../motion";
import { illustration } from "./pictures";
import data from "./release.json";
import "./carousel.css";

interface Copy {
  title: string;
  body: string;
}

interface Highlight {
  art: string;
  zh: Copy;
  en: Copy;
}

// Keep the type independent of this edition's page count, including zero.
const release: { pages: Highlight[]; version: string } = data;

function slide(page: Highlight, index: number): string {
  const copy = english() ? page.en : page.zh;
  const body = escape(copy.body).replace(/`([^`]+)`/g, "<code>$1</code>");
  return `<article class="news-page" aria-hidden="${index !== 0}">
    <div class="news-paper">${illustration(page.art)}</div>
    <h3>${escape(copy.title)}</h3>
    <p>${body}</p>
  </article>`;
}

function navigation(count: number): string {
  if (count < 2) return "";
  const steps = count > 7 ? "" : "<i></i>".repeat(count);
  return `<div class="news-navigation">
    <button type="button" class="icon-button news-prev" aria-label="${t("上一页", "Previous page")}">${glyph("back", 22)}</button>
    <span class="news-index" aria-hidden="true">${steps}</span>
    <button type="button" class="icon-button news-next" aria-label="${t("下一页", "Next page")}">${glyph("back", 22)}</button>
    <span class="spoken" role="status" aria-live="polite" aria-atomic="true"></span>
  </div>`;
}

/** Native horizontal scrolling preserves touch inertia, pinch zoom and vertical
 *  reading on a short display. All pages share the height of the longest one. */
export function present(): void {
  const { pages, version } = release;
  if (!pages.length || document.querySelector("dialog.news[open]")) return;
  const sheet = new Sheet("news", true);
  const title = t("本版本新功能", "What’s new");
  sheet.dialog.setAttribute("aria-label", `${title}　${version}`);
  sheet.body.innerHTML = `${sheet.head(title, t("关闭", "Close"))}
    <div class="news-pages">${pages.map(slide).join("")}</div>${navigation(pages.length)}`;
  sheet.body.querySelector(".sheet-title")!.insertAdjacentHTML("afterend", `<span class="news-version">${escape(version)}</span>`);
  const book = sheet.body.querySelector<HTMLElement>(".news-pages")!;
  sheet.show();
  sheet.body.querySelector<HTMLButtonElement>(".sheet-close")!.focus({ preventScroll: true });
  if (pages.length === 1) return;

  const prev = sheet.body.querySelector<HTMLButtonElement>(".news-prev")!;
  const next = sheet.body.querySelector<HTMLButtonElement>(".news-next")!;
  const meter = sheet.body.querySelector<HTMLElement>(".news-index")!;
  const voice = sheet.body.querySelector<HTMLElement>("[role=status]")!;
  const articles = Array.from(book.querySelectorAll<HTMLElement>(".news-page"));
  const end = pages.length - 1;
  const clamp = (index: number) => Math.min(end, Math.max(0, index));
  let current = -1;
  let target: number | null = null;
  const select = (index: number) => {
    if (index === current) return;
    current = index;
    for (const [i, article] of articles.entries()) {
      article.setAttribute("aria-hidden", String(i !== index));
      meter.children[i]?.classList.toggle("chosen", i === index);
    }
    if (!meter.children.length) meter.textContent = `${index + 1} / ${pages.length}`;
    const copy = english() ? pages[index]!.en : pages[index]!.zh;
    voice.textContent = `${index + 1} / ${pages.length}　${copy.title}`;
    prev.setAttribute("aria-disabled", String(index === 0));
    next.setAttribute("aria-disabled", String(index === end));
  };
  const go = (index: number) => {
    const to = clamp(index);
    if (to === (target ?? current)) return;
    target = to;
    book.scrollTo({ left: book.clientWidth * to, behavior: reducedMotion() ? "auto" : "smooth" });
  };
  const cancel = () => { target = null; };
  book.addEventListener("pointerdown", cancel);
  book.addEventListener("wheel", cancel, { passive: true });
  book.addEventListener("scroll", () => {
    if (!book.clientWidth) return;
    const index = clamp(Math.round(book.scrollLeft / book.clientWidth));
    select(index);
    if (target === index && Math.abs(book.scrollLeft - index * book.clientWidth) < 1) target = null;
  }, { passive: true });
  const resize = new ResizeObserver(() => {
    if (!book.clientWidth) return;
    book.scrollLeft = (target ?? current) * book.clientWidth;
    cancel();
  });
  resize.observe(book);
  sheet.dialog.addEventListener("close", () => resize.disconnect(), { once: true });
  prev.onclick = () => go((target ?? current) - 1);
  next.onclick = () => go((target ?? current) + 1);
  sheet.dialog.addEventListener("keydown", (event) => {
    if (event.altKey || event.metaKey || event.ctrlKey) return;
    const at = target ?? current;
    switch (event.key) {
      case "ArrowLeft": go(at - 1); break;
      case "ArrowRight": go(at + 1); break;
      case "Home": go(0); break;
      case "End": go(end); break;
      default: return;
    }
    event.preventDefault();
    event.stopPropagation();
  });
  select(0);
}
