import { escape } from "../conversation/prose";
import { picture } from "../film/picture";
import { markOf, programName } from "./agent-picker";
import type { Line, Option } from "./new-agents";
import type { NewTalkWords } from "./words";
import { link } from "./places";
import "./new-stage.css";

type Host = "desktop" | "laptop" | "server" | "assistant" | "unknown";

/** The mark belongs to the selected agent. The outline tells where it will
 *  run without disclosing the name of a machine providing assistance. */
function illustration(agent: string | null, host: Host): string {
  return picture("new-talk-origin", 164, 104, (r) => {
    if (host === "assistant" || host === "unknown") {
      r.block(65, 12, 72, 50, "panel", 13);
      r.scribble([91, 30], 32, "graphite", undefined, undefined, 2.4);
      r.block(31, 28, 76, 60, "page", 13);
      r.block(31, 28, 76, 60, "raised", 13);
      r.pen([[39, 87], [34, 96], [48, 89]], 2.3, "graphite");
      r.mark(agent ? markOf(agent) : "plus", [49, 38], 40, "clay");
      return;
    }

    const server = host === "server";
    const left = server ? 39 : 26;
    const width = 164 - 2 * left;
    const height = server ? 77 : 68;
    r.block(left, 12, width, height, "raised", 10);
    r.block(left + 5, 17, width - 10, height - 10, "page", 7);
    r.curve([left + 5, 14], [80, 10], [left + width - 8, 13], 2, "graphite");
    r.line([left + 1, 22], [left + 1, 58], 1.8, "graphite");
    r.layer("origin-agent", () => r.mark(markOf(agent!), [58, 22], 48, "clay"));
    if (server) {
      r.line([51, 77], [89, 77], 2.7, "graphite");
      r.blot([109, 77], 2.7, "ink");
      r.line([50, 94], [114, 94], 2.1, "graphite");
    } else if (host === "laptop") {
      r.block(16, 80, 132, 11, "raised", 6);
      r.line([16, 81], [148, 81], 2.4, "ink");
      r.curve([70, 83], [82, 88], [94, 83], 2, "ink");
    } else {
      r.line([82, 80], [82, 94], 4, "graphite");
      r.line([60, 94], [104, 94], 3, "ink");
      r.blot([129, 77], 1.7, "clay");
    }
    r.layer("origin-echo", () => {
      r.line([143, 29], [153, 21], 2.5, "clay");
      r.line([145, 39], [159, 38], 2.7, "clay");
    });
  });
}

export class NewStage {
  private readonly mark: HTMLButtonElement;
  private readonly title: HTMLElement;
  private readonly note: HTMLElement;
  private last = "";
  private status = "";

  constructor(root: HTMLElement, private readonly words: NewTalkWords, choose: () => void) {
    root.innerHTML = `<button type="button" class="new-talk-mark" aria-haspopup="dialog"></button>
      <h1 class="new-talk-title"></h1>
      <div class="new-talk-about" role="status" hidden></div>`;
    this.mark = root.querySelector("button")!;
    this.title = root.querySelector("h1")!;
    this.note = root.querySelector(".new-talk-about")!;
    this.mark.addEventListener("click", choose);
    this.note.addEventListener("click", (event) => {
      if ((event.target as HTMLElement).closest("button")) choose();
    });
  }

  draw(name: string, option: Option | null, line: Line | null, form: string | undefined, show: {
    author: string | null; checking: boolean; ready: boolean; alternatives: boolean; choosing: boolean;
  }): void {
    if (this.title.textContent !== name) this.title.textContent = name;
    const host: Host = !option ? "unknown" : line?.hold === "assist" ? "assistant" :
      form === "laptop" || form === "server" ? form : "desktop";
    const key = `${option?.agent ?? ""}/${host}`;
    if (this.last !== key) {
      this.last = key;
      this.mark.innerHTML = illustration(option?.agent ?? null, host);
    }
    const english = this.words.english;
    const who = option?.assistant ? this.words.assistFrom(option.assistant.owner ?? "") : option?.written;
    const label = [english ? "Choose agent" : "选择智能体", option ? programName(option.agent) : "", who].filter(Boolean).join("　");
    this.mark.setAttribute("aria-expanded", String(show.choosing));
    this.mark.setAttribute("aria-label", label);
    this.mark.title = label;
    let status = show.author ? `<button type="button">${escape(show.author)}</button>` : "";
    if (!show.checking && !show.ready) {
      if (show.alternatives) {
        const why = line?.online === false ? (english ? "Machine offline" : "这台机器离线了") :
          (english ? "Login unavailable" : "此登录暂时不可用");
        status = `${why} <button type="button">${english ? "Choose another" : "换一个智能体"}</button>`;
      } else {
        const agents = link({ kind: "agents", machine: null });
        status = `<a href="${escape(agents)}">${english ? "Check agents and workbench access" : "查看智能体和工作台开关"}</a>`;
      }
    }
    if (this.status !== status) {
      this.status = status;
      this.note.innerHTML = status;
      this.note.hidden = !status;
    }
  }
}
