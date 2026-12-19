// Reusing a stored original adds a new attachment to an existing draft.
// It never sends the draft. A new conversation uses the same operation
// once its agent and computer have been chosen.

import { Sheet } from "../app/confirm";
import { link } from "../app/places";
import { residentsOf } from "../app/store";
import { agentGlyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { actsFor } from "../world/accounts";
import { composing } from "../world/composing";
import { titleOf } from "../world/names";
import { attachStored, type FileEntry, type PickedFile } from "../world/storage";
import type { Context } from "./context";
import { byName } from "./directory";
import { busy, searchBox, sayError } from "./shared";

let first: PickedFile | null = null;
export function forNew(): PickedFile | null {
  const picked = first;
  first = null;
  return picked;
}

export function addToDraft(ctx: Context, entry: FileEntry, changed: () => void): Sheet {
  const { t, login, options } = ctx;
  const sheet = new Sheet("stg-sheet stg-to-draft");
  const all = !options.canStart()
    ? []
    : residentsOf(options.store.world.peek()).filter((r) => actsFor(r.about.acting, login) && !r.removed && !r.sealed);
  const name = (r: (typeof all)[number]) => titleOf(r) ?? r.about.id;
  sheet.body.innerHTML = `${sheet.head(t("添加到对话", "Add to a conversation"), t("关闭", "Close"))}
    <p class="stg-explain">${t(`将“${escape(entry.file.file.name)}”添加到草稿，不会立即发送。`, `Add “${escape(entry.file.file.name)}” to the draft without sending it.`)}</p>
    ${searchBox(t("查找对话", "Find a conversation"), "")}
    <div class="stg-choose scroller"></div>
    <div class="sheet-note" role="status" hidden></div>`;
  const list = sheet.body.querySelector<HTMLElement>(".stg-choose")!;
  const render = (query: string) => {
    list.innerHTML =
      (options.canStart()
        ? `<button type="button" class="stg-add-new" data-new>${t("＋ 新对话", "+ New conversation")}</button>`
        : `<p class="stg-help">${t("开启工作台后可以添加到对话。", "Enable the workbench to attach files.")}</p>`) +
      all
        .map((r, i) =>
          byName(`${name(r)} ${r.about.machine}`, query)
            ? `<button type="button" data-conversation="${i}">${agentGlyph(r.about.host.agent, 18)}<span>${escape(name(r))}</span><small>${escape(r.about.machine)}</small></button>`
            : ""
        )
        .join("");
  };
  render("");
  const note = sheet.body.querySelector<HTMLElement>(".sheet-note")!;
  sheet.body.querySelector<HTMLInputElement>("input")!.oninput = (e) => render((e.target as HTMLInputElement).value);
  sheet.body.onsubmit = (e) => e.preventDefault();
  list.onclick = async (e) => {
    const target = (e.target as Element).closest<HTMLElement>("button");
    if (!target || sheet.busy || !ctx.current()) return;
    if (!options.canStart()) return;
    if (target.hasAttribute("data-new")) {
      first = { login, entry };
      sheet.close();
      location.hash = link({ kind: "new", town: null });
      return;
    }
    const r = all[Number(target.dataset.conversation)];
    if (!r) return;
    const { id: resident, machine } = r.about;
    const operation = crypto.randomUUID();
    sheet.busy = true;
    note.hidden = false;
    note.innerHTML = busy(t);
    try {
      const epoch = options.live ? (await composing({ resident, machine }).read()).composer.draft.epoch : 0;
      if (!ctx.current()) return;
      const reply = await attachStored(options.ask, login, entry, {
        kind: "attach",
        home: machine,
        target: { kind: "resident", resident },
        operation,
        composer: { operation, target: { kind: "draft" }, epoch },
      });
      if (!reply.composer && options.live) throw new Error("the draft did not confirm the attachment");
      if (!ctx.current()) return;
      note.hidden = true;
      sheet.busy = false;
      sheet.close();
      changed();
      location.hash = link({ kind: "talk", address: { resident, machine } });
    } catch (error) {
      note.textContent = sayError(error, t);
      note.title = String(error);
    } finally {
      sheet.busy = false;
    }
  };
  sheet.show();
  return sheet;
}
