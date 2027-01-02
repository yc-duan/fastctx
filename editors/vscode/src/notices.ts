import * as vscode from "vscode";
import { randomUUID } from "node:crypto";
import { label, reveal, type Container } from "./surface";

/** Only an action on a current notification can reach the page. An old
 * notification left in the editor's notification center has no authority. */
export class Notices {
  private readonly active = new Set<string>();
  private readonly pending = new Map<string, object>();
  constructor(
    private readonly wake: (event: string) => void,
    private readonly panel: Container,
    private readonly responsible: (route: string) => boolean,
  ) {}

  handle(name: string, args: Record<string, unknown>) {
    switch (name) {
      case "window_presence":
        return { visible: this.panel.visible, minimized: false, focused: vscode.window.state.focused && this.panel.visible };
      case "dismiss":
        this.active.delete(String(args.notificationId));
        return;
      case "pending":
        return [...this.pending].map(([id, event]) => ({ id, event }));
      case "acknowledge":
        this.pending.delete(String(args.id));
        return;
      case "notify": {
        const notice = args.notice as { title: string; body: string; route: string; actions?: { title: string; id: string }[] };
        if (typeof notice?.title !== "string" || typeof notice.body !== "string" || !notice.route?.startsWith("#/"))
          throw new Error("Invalid notice.");
        const id = randomUUID();
        if (!this.responsible(notice.route)) return id;
        if (this.active.size >= 128) this.active.delete(this.active.values().next().value!);
        this.active.add(id);
        const choices = (notice.actions?.length ? notice.actions : [{ id: "open", title: label("打开", "Open") }])
          .slice(0, 5).map(({ id, title }) => ({ id, title: String(title).slice(0, 120) }));
        // Markdown links in notification text must not become editor commands.
        const message = [notice.title, notice.body].join(" · ").slice(0, 750).replace(/([\\\[\]()])/g, "\\$1");
        void vscode.window.showInformationMessage(message, ...choices).then((chosen) => {
          if (!this.active.delete(id) || !chosen) return;
          this.pending.set(id, { kind: "activation", route: notice.route, action: chosen.id, notificationId: id });
          reveal(this.panel, chosen.id !== "open");
          this.wake("desktop-presence-pending");
        });
        return id;
      }
      default:
        throw new Error("Unknown notification action.");
    }
  }

  clear() {
    this.active.clear();
    this.pending.clear();
  }
}
