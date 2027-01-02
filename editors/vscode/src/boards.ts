import * as vscode from "vscode";
import { config, page } from "./surface";
import type { Documents } from "./documents";
import type { NodeInfo } from "./native";

/** Webviews have separate origins. Route only messages between a desk and
 * cards it opened in the same editor window, never on a public channel. */
export class Boards implements vscode.Disposable {
  private readonly panels = new Map<string, vscode.WebviewPanel>();
  constructor(
    private readonly root: vscode.Uri,
    private readonly desk: Pick<vscode.WebviewPanel, "webview">,
    private readonly documents: Documents,
    private readonly changed: () => void,
  ) {}

  get active() { return this.panels.size > 0; }

  refresh() {
    for (const panel of this.panels.values()) void panel.webview.postMessage({ event: "config", config: config() });
  }

  announce(value: string) {
    if (typeof value !== "string" || value.length > 16 * 1024 * 1024) return;
    const message = JSON.parse(value);
    for (const [key, panel] of this.panels) {
      if (message.kind === "bye" && key.slice(key.indexOf(":") + 1) === message.talk) {
        panel.dispose();
      } else if (message.kind === "who" || message.board === key) {
        void panel.webview.postMessage({ event: "board", value });
      }
    }
  }

  front(key: string) {
    this.panels.get(key)?.reveal();
  }

  open(args: Record<string, unknown>, info: NodeInfo) {
    const { key, title, path } = args;
    if (typeof key !== "string" || typeof path !== "string" || !path.startsWith("index.html?") || path.length > (1 << 20))
      throw new Error("Invalid panel path.");
    const url = new URL(path, "https://fastctx.invalid/");
    const board = url.searchParams.get("board");
    if (!board || !["plan", "files", "colleagues", "agents"].includes(board) ||
        !url.hash.startsWith("#/talk/") || key !== board + ":" + decodeURIComponent(url.hash.slice(7)))
      throw new Error("Invalid panel owner.");
    if (this.panels.has(key)) return this.front(key);
    const panel = vscode.window.createWebviewPanel("fastctx.card", String(title ?? "Fastctx").slice(0, 128), vscode.ViewColumn.Beside, {
      retainContextWhenHidden: true, enableFindWidget: true, enableScripts: true,
      enableCommandUris: false, localResourceRoots: [this.root],
    });
    this.panels.set(key, panel);
    this.changed();
    const ask = new URLSearchParams({ board });
    if (url.searchParams.has("open")) ask.set("open", url.searchParams.get("open")!);
    const listener = panel.webview.onDidReceiveMessage((message) => {
      if (this.panels.get(key) !== panel) return;
      if (message?.event === "ready") {
        void panel.webview.postMessage({
          event: "started", epoch: 1, info, config: config(), card: ask.toString(), route: url.hash,
        });
      }
      if (message?.event === "board" && typeof message.value === "string" && message.value.length < (16 << 20)) {
        try {
          const data = JSON.parse(message.value);
          if (data?.board === key) void this.desk.webview.postMessage({ event: "board", value: message.value });
        } catch { /* Not a board frame. */ }
      }
      if (message?.event === "closeCard") panel.dispose();
      if (message?.event === "document") void this.documents.open(message.source, panel.webview);
    });
    panel.onDidDispose(() => {
      listener.dispose();
      if (this.panels.get(key) !== panel) return;
      this.panels.delete(key);
      this.changed();
      void this.desk.webview.postMessage({ event: "board", value: JSON.stringify({ kind: "gone", board: key }) });
    });
    panel.webview.html = page(panel.webview, this.root, "card");
  }

  dispose() {
    for (const panel of [...this.panels.values()]) panel.dispose();
    this.panels.clear();
  }
}
