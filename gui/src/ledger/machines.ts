// Pick the computer whose installed logins are shown. A long list can be
// filtered without closing the menu or replacing the focused input.
import { keepMachine } from "../app/agent-machines";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { machines, type Machine } from "./data";
import { t } from "../labels";
import { goTo, on, state } from "./state";
import { chevron, menu } from "./ui";

export function selected(): Machine | undefined {
  const named = machines.find((machine) => machine.id === state.machine);
  if (named || state.place.kind === "attach") return named;
  return machines.find((machine) => machine.here) ?? machines[0];
}

function name(m: Machine): string {
  return m.owner ? t(`${m.owner} 的智能体`, `${m.owner}’s agents`) : m.id;
}

export function machineButton(m?: Machine): string {
  const shown = m ? name(m) : state.machine;
  const detail = m?.here ? t("本机", "This computer") : m?.online === false ? t("离线", "Offline") : "";
  return `<button type="button" class="at-picker" data-act="machines" data-menu-key="agent-machines" data-menu-align="start" aria-haspopup="menu" title="${escape(shown)}">
    ${glyph(m?.owner ? "colleague" : (m?.kind ?? "desktop"), 18)}<strong dir="auto">${escape(shown)}</strong>${detail ? `<span>${detail}</span>` : ""}${chevron()}
  </button>`;
}

function choose(id: string) {
  if (!machines.some((m) => m.id === id)) return;
  keepMachine(id);
  goTo({ kind: "attach", machine: id });
}

on("machines", (anchor) => {
  const heading = t("选择电脑", "Choose computer");
  const active = selected()?.id;
  const panel = document.createElement("div");
  panel.className = "at-computers";
  const find = machines.length > 7;
  const prompt = t("搜索电脑或分组", "Find a computer or group");
  panel.innerHTML = `${find ? `<label>${glyph("search",16)}<input type="search" tabindex="0" aria-label="${prompt}" placeholder="${prompt}"></label>` : ""}<div class="at-list"></div>`;
  const list = panel.querySelector<HTMLElement>(".at-list")!;
  const field = panel.querySelector<HTMLInputElement>("input");
  const draw = () => {
    const query = field?.value.trim().toLowerCase() ?? "";
    let previous = "";
    const rows: string[] = [];
    for (const machine of machines) {
      const text = name(machine);
      const group = machine.group ?? "";
      if (query && ![text, group, machine.sharedBy].some((s) => s?.toLowerCase().includes(query))) continue;
      const section = machine.owner ? t("协助我的", "Helping me") : machine.sharedBy ? t("共享给我的", "Shared with me") : t("我的电脑", "My computers");
      const title = group ? `${section} / ${group}` : section;
      if (title !== previous) {
        previous = title;
        rows.push(`<div class="at-list-label">${escape(title)}</div>`);
      }
      const hint = machine.here ? t("本机","Here") : !machine.online ? t("离线","Offline") : machine.sharedBy ?? "";
      rows.push(`<button role="menuitemradio" aria-checked="${machine.id === active}" class="talk-menu-item${machine.online ? "" : " at-offline"}" type="button" data-computer="${escape(machine.id)}">
        ${glyph(machine.owner ? "colleague" : machine.kind, 16)}
        <span dir="auto" title="${escape(text)}">${escape(text)}</span>${hint ? `<small>${escape(hint)}</small>` : ""}
        ${machine.id === active ? glyph("check", 16) : ""}
      </button>`);
    }
    list.innerHTML = rows.join("") || `<p>${t("没有匹配的电脑", "No matching computer")}</p>`;
    list.scrollTop = 0;
  };
  field?.addEventListener("input", draw);
  panel.addEventListener("click", (e) => {
    const button = (e.target as Element).closest<HTMLButtonElement>("[data-computer]");
    if (button) {
      menu.close();
      choose(button.dataset.computer!);
    }
  });
  panel.addEventListener("keydown", (event) => {
    if (event.isComposing || event.key === "Escape") return;
    event.stopPropagation();
    const buttons = [...list.querySelectorAll<HTMLButtonElement>("button")];
    if (event.target === field && event.key === "Enter") {
      event.preventDefault();
      buttons[0]?.click();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const at = buttons.indexOf(event.target as HTMLButtonElement);
    const next = event.key === "ArrowDown" ? at + 1 : at - 1;
    if (field && (next === -1 || next === buttons.length)) field.focus();
    else if (buttons.length) {
      const target = buttons[(next + buttons.length) % buttons.length];
      target?.focus({preventScroll:true});
      target?.scrollIntoView({block:"nearest"});
    }
  });
  draw();
  menu.openWith(anchor, heading, panel);
  list.querySelector('[aria-checked="true"]')?.scrollIntoView({block:"nearest"});
});
