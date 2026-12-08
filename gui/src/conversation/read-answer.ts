import { invoke } from "@tauri-apps/api/core";

let serial = Date.now() * 1000;
let active: AnswerReader | null = null;

export class AnswerReader {
  turn: string | null = null;
  error: string | null = null;

  constructor(private readonly element: () => HTMLElement, private readonly changed: () => void) {}

  static stopIn(page: HTMLElement): void {
    if (active && page.contains(active.element())) active.stop();
  }

  stop(): void {
    if (active !== this) return;
    active = null;
    this.turn = null;
    this.changed();
    void invoke("plugin:android-world|read_answer", { request: { serial: ++serial } }).catch(console.error);
  }

  async toggle(turn: string, words: () => Promise<string>, english: boolean): Promise<void> {
    const previous = this.turn;
    active?.stop();
    if (previous === turn) return;
    const id = ++serial;
    active = this;
    this.turn = turn;
    this.error = null;
    this.changed();
    try {
      const text = (await words()).trim();
      if (id !== serial) return;
      if (!text) throw new Error("empty answer");
      const language = /[\u3400-\u9fff]/u.test(text) ? "zh-CN" : /[a-z]/i.test(text) || english ? "en-US" : navigator.language;
      await invoke("plugin:android-world|read_answer", { request: { serial: id, text, language } });
    } catch (error) {
      if (id === serial) {
        console.warn("read aloud", error);
        this.error = turn;
      }
    } finally {
      if (id === serial) {
        this.turn = null;
        active = null;
        this.changed();
      }
    }
  }
}
