import type { Line } from "./data";

export type Edit =
  | { kind: "grant"; person: string; limit: number | null; manages?: boolean | undefined; direct?: boolean | undefined }
  | { kind: "lines"; line: Line }
  | { kind: "pause"; person: string | null; paused: boolean }
  | { kind: "auto"; off: boolean };

interface Update {
  edit: Edit;
  apply: () => Promise<void>;
}

interface Writing {
  latest: Update;
  done: Promise<void>;
}

function replaces(previous: Edit, edit: Edit): boolean {
  if (previous.kind === "lines" && edit.kind === "lines") return true;
  return previous.kind === "grant" && edit.kind === "grant"
    && previous.person === edit.person && previous.manages === edit.manages
    && previous.direct === undefined && edit.direct === undefined;
}

/** Only replaceable edits to the same field can coalesce. Each login has
 *  its own queue; a paused or unreachable machine does not block another. */
export class LoginChanges {
  private readonly writing = new Map<string, Writing>();

  constructor(private readonly draw: () => void) {}

  pending(id: string): Edit | undefined {
    return this.writing.get(id)?.latest.edit;
  }

  submit(id: string, edit: Edit, apply: () => Promise<void>): Promise<void> {
    const item = { edit, apply };
    const writing = this.writing.get(id);
    if (writing) {
      if (!replaces(writing.latest.edit, edit)) {
        return Promise.reject(new Error(document.documentElement.lang === "en" ? "This login is still saving a change." : "这项登录正在保存其他更改"));
      }
      writing.latest = item;
      this.draw();
      return writing.done;
    }
    const queued: Writing = {
      latest: item,
      done: Promise.resolve().then(async () => {
        for (;;) {
          const current = queued.latest;
          await current.apply();
          if (current === queued.latest) break;
        }
      }).finally(() => {
        this.writing.delete(id);
        this.draw();
      }),
    };
    this.writing.set(id, queued);
    this.draw();
    return queued.done;
  }
}
