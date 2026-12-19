import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { ActsMenu } from "./acts-menu";
import "./choice-field.css";

interface Option {
  value: string;
  label: string;
  disabled?: boolean;
}

export function choiceField(name: string, label: string): string {
  return `<button type="button" name="${escape(name)}" class="choice-field" data-label="${escape(label)}"
    aria-haspopup="menu" aria-expanded="false" data-menu-align="start" disabled>
    <span dir="auto"></span>${glyph("chevron", 14)}</button>`;
}

/** A form field backed by the same anchored menu and phone sheet as other
 * choices. Replacing the options invalidates the open menu as well. */
export class ChoiceField {
  private readonly menu = new ActsMenu();
  private readonly button: HTMLButtonElement;
  private options: Option[] = [];

  constructor(body: HTMLElement, name: string, changed?: (value: string) => void) {
    const button = this.button = body.querySelector<HTMLButtonElement>(`.choice-field[name="${name}"]`)!;
    button.onclick = () => {
      const entries = this.options.map(({ label, value, disabled }, at) => ({
        act: String(at), label, checked: value === button.value, disabled: !!disabled,
      }));
      this.menu.open(button, button.dataset.label!, entries, (key) => {
        const option = this.options[Number(key)];
        if (!button.isConnected || button.disabled || !option || option.disabled || option.value === button.value) return;
        this.display(option);
        changed?.(option.value);
      });
    };
    button.onkeydown = (event) => {
      if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
      event.preventDefault();
      button.click();
    };
  }

  get value(): string { return this.button.value; }

  set(options: Option[], selected?: string, enabled = true): void {
    this.menu.close();
    this.options = options;
    this.button.disabled = !enabled || !options.some((option) => !option.disabled);
    this.display(options.find((option) => option.value === selected) ?? options[0]);
  }

  private display(option?: Option): void {
    const label = option?.label ?? "";
    this.button.value = option?.value ?? "";
    this.button.querySelector("span")!.textContent = label;
    this.button.setAttribute("aria-label", `${this.button.dataset.label}  ${label}`);
    this.button.title = label;
  }
}
