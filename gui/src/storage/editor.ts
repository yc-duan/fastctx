import { filterRows } from "./choices";
import { Sheet } from "../app/confirm";
import { detailOf } from "../app/problem";
import { escape } from "../conversation/prose";
import type { Context } from "./context";
import { sayError } from "./shared";

interface Form {
  title: string;
  text?: string;
  style?: string;
  fields: string;
  apply(): Promise<void>;
  action?: string;
  reset?: { label: string; run(): Promise<void> };
  disabled?: boolean;
}

/** Each editor is opened from one revision. A refresh while it is open
 *  must never silently rebase the choices shown to the user. */
export function edit(ctx: Context, form: Form): Sheet {
  const { t } = ctx;
  const version = ctx.view.version;
  const sheet = new Sheet(`stg-sheet ${form.style ?? ""}`);
  sheet.body.classList.add("stg-edit");
  sheet.body.innerHTML = `${sheet.head(form.title, t("关闭", "Close"))}
    <div class="stg-edit-main scroller">${form.text ? `<p class="stg-explain">${escape(form.text)}</p>` : ""}
    ${form.fields}
    <p class="sheet-note" role="alert" hidden></p></div>
    <footer class="sheet-foot">${form.reset ? `<button class="text-button" type="button" data-reset>${escape(form.reset.label)}</button>` : "<span></span>"}
      <button class="sheet-go" type="submit" ${form.disabled ? "disabled" : ""}>${escape(form.action ?? t("保存", "Save"))}</button></footer>`;
  const confirm = sheet.body.querySelector<HTMLButtonElement>(".sheet-go")!;
  const note = sheet.body.querySelector<HTMLElement>(".sheet-note")!;
  const act = async (apply: () => Promise<void>) => {
    if (sheet.busy) return;
    note.hidden = true;
    const was = confirm.textContent;
    sheet.busy = true;
    confirm.textContent = t("处理中…", "Working…");
    sheet.body.setAttribute("aria-busy", "true");
    sheet.body.inert = true;
    try {
      if (!ctx.current() || version !== ctx.view.version) throw new Error("changed elsewhere");
      await apply();
      sheet.busy = false;
      sheet.close();
    } catch (error) {
      note.textContent = sayError(error, t);
      note.title = detailOf(error);
      note.hidden = false;
      note.scrollIntoView({ block: "nearest" });
    } finally {
      sheet.busy = false;
      sheet.body.inert = false;
      sheet.body.removeAttribute("aria-busy");
      confirm.textContent = was;
    }
  };
  sheet.body.onsubmit = (e) => {
    e.preventDefault();
    if (!confirm.disabled) void act(form.apply);
  };
  const reset = form.reset;
  if (reset) sheet.body.querySelector("[data-reset]")!.addEventListener("click", () => void act(reset.run));
  filterRows(sheet.body, ".stg-picks label", t);
  sheet.show();
  return sheet;
}

export function value(sheet: Sheet, name: string): string {
  return String(new FormData(sheet.body as HTMLFormElement).get(name) ?? "");
}
