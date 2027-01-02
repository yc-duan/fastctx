import * as vscode from "vscode";
import type { ContextPiece, Destination, Location } from "../../../gui/src/world/editor-api.js" with { "resolution-mode": "import" };
import { Boards } from "./boards";
import type { Endpoint } from "./first-words";
import { invoke, type Services } from "./commands";
import type { Native } from "./native";
import { Notices } from "./notices";
import { config, label, page, preference, reveal, webLink, type Container } from "./surface";

const viewId = "fastctx.workbench";
type Mount = { panel: Container; boards: Boards; notices: Notices; bindings: vscode.Disposable[] };

function locationOf(raw: unknown): Location | undefined {
  if (!raw || typeof raw !== "object") return;
  const { route, hub } = raw as Record<string, unknown>;
  if (typeof route !== "string" || !route.startsWith("#/") || route.length > 8192 || /[\x00-\x1f]/.test(route)) return;
  return { route, ...(typeof hub === "string" && hub.length <= 512 ? { hub } : {}) };
}

const safe = (reason: unknown) => reason instanceof Error ? reason.message : reason;

/** One workbench host for both kinds of VS Code container. Each mount owns
 * its own subscriptions. Navigation and draft transfers are explicit. */
export class Studio implements vscode.Disposable {
  private tab?: Mount;
  private client?: Native;
  private epoch = 0;
  private loaded = false;
  private retry?: NodeJS.Timeout;
  private failures = 0;
  private removing = false;
  private requested: Location | undefined;
  private excerpt: ContextPiece | undefined;
  private readonly disconnected: vscode.Disposable;
  private last: Location | undefined;

  constructor(
    private readonly root: vscode.Uri,
    private readonly services: Services,
    private readonly placement: "sidebar" | "editor",
    private readonly responsible: (route: string) => boolean,
  ) {
    this.disconnected = services.runtime.onDisconnect(({ native, reason }) => {
      if (this.client === native) this.failed(reason);
    });
  }

  private readonly endpoint: Endpoint = {
    epoch: () => this.epoch,
    location: () => this.location,
    send: value => this.send(value),
  };

  get visible() { return !!this.tab?.panel.visible; }
  get active() { return !!this.tab && "active" in this.tab.panel && this.tab.panel.active; }
  get available() { return !!this.client; }
  get location() { return this.requested ?? this.last; }

  follow(source: Studio) {
    const where = source.location;
    this.services.first.follow(source.endpoint, this.endpoint);
    return this.show(where, undefined, true);
  }

  async show(where?: Location, excerpt?: ContextPiece, following = false) {
    if (!following && (where || excerpt)) this.services.first.cancel();
    if (where) this.requested = where;
    if (excerpt) this.excerpt = excerpt;
    if (this.placement === "sidebar") {
      await vscode.commands.executeCommand(viewId + ".focus");
    } else if (this.tab) {
      reveal(this.tab.panel);
    } else {
      const panel = vscode.window.createWebviewPanel(
        "fastctx.studio", label("Fastctx 工作台", "Fastctx Workbench"), vscode.ViewColumn.Active,
        // The app finder searches paged history, not just the visible DOM.
        { retainContextWhenHidden: true },
      );
      this.mount(panel);
    }
    this.flush();
  }

  mount(panel: Container, state?: unknown) {
    this.unmount();
    this.last = locationOf(state) ?? this.last;
    panel.webview.options = { enableScripts: true, enableCommandUris: false, localResourceRoots: [this.root] };
    const boards = new Boards(this.root, panel, this.services.documents, () => this.exposure());
    const wake = (name: string) => void this.send({ event: "wake", name });
    const notices = new Notices(wake, panel, this.responsible);
    const presence = () => {
      this.exposure();
      wake("desktop-presence-changed");
      if (panel.visible) this.flush();
    };
    const bindings = [
      panel.webview.onDidReceiveMessage((value) => {
        if (this.tab?.panel === panel) void this.message(value).catch((error) => {
          void vscode.window.showWarningMessage(String(safe(error)));
        });
      }),
      vscode.window.onDidChangeWindowState(presence),
      "onDidChangeViewState" in panel ? panel.onDidChangeViewState(presence) : panel.onDidChangeVisibility(presence),
      panel.onDidDispose(() => {
        if (this.tab?.panel === panel) this.unmount();
      }),
    ];
    this.tab = { panel, boards, notices, bindings };
    panel.webview.html = page(panel.webview, this.root, this.placement);
  }

  private unmount() {
    const tab = this.tab;
    delete this.tab;
    ++this.epoch;
    clearTimeout(this.retry);
    this.loaded = false;
    delete this.client;
    this.services.runtime.detach(this);
    if (!tab) return;
    this.services.first.cancel();
    this.excerpt = undefined;
    tab.notices.clear();
    tab.boards.dispose();
    for (const binding of tab.bindings) binding.dispose();
  }

  private send(value: unknown): Thenable<boolean> {
    return this.tab?.panel.webview.postMessage(value) ?? Promise.resolve(false);
  }

  private exposure() {
    const tab = this.tab;
    if (tab && this.client) void this.send({
      event: "visibility", epoch: this.epoch, visible: tab.panel.visible || tab.boards.active,
    });
  }

  private flush() {
    if (!this.loaded || !this.visible) return;
    if (this.requested) {
      void this.send({ event: "navigate", epoch: this.epoch, ...this.requested });
      this.requested = undefined;
    }
    if (this.excerpt) {
      void this.send({ event: "excerpt", epoch: this.epoch, piece: this.excerpt });
      this.excerpt = undefined;
    }
  }

  refresh() {
    if (this.client) void this.send({ event: "config", config: config() });
    this.tab?.boards.refresh();
  }

  private async start() {
    const tab = this.tab;
    if (!tab) return;
    const epoch = ++this.epoch;
    this.loaded = false;
    clearTimeout(this.retry);
    try {
      const native = await this.services.runtime.get(this);
      if (this.epoch !== epoch || tab !== this.tab) return;
      native.reset();
      this.client = native;
      native.push = (frame) => this.send({ event: "frame", epoch, frame });
      native.changed = (info) => void this.send({ event: "node", epoch, info });
      const initial = this.location;
      this.requested = undefined;
      await this.send({ event: "started", epoch, info: native.info, config: config(), visible: tab.panel.visible, ...initial });
      this.failures = 0;
    } catch (error) {
      if (epoch === this.epoch) this.failed(error);
    }
  }

  private failed(reason: unknown) {
    if (!this.tab) return;
    this.services.first.cancel();
    this.loaded = false;
    delete this.client;
    this.services.runtime.detach(this);
    const epoch = ++this.epoch;
    const paused = this.services.runtime.paused;
    void this.send({ event: "failed", paused, why: String(safe(reason)) });
    this.tab.boards.dispose();
    this.tab.notices.clear();
    clearTimeout(this.retry);
    if (!paused && this.failures++ < 4) {
      this.retry = setTimeout(() => {
        if (epoch === this.epoch && !this.services.runtime.paused) this.reload();
      }, 1200 * 2 ** this.failures);
    }
  }

  activation(on: boolean) {
    if (on) this.reload();
    else {
      this.excerpt = this.requested = this.last = undefined;
      this.tab?.boards.dispose();
      this.tab?.notices.clear();
      if (!this.removing) this.failed("LOCAL_INSTALLATION_REMOVED");
    }
  }

  reload() {
    if (!this.tab || this.removing) return;
    this.loaded = false;
    ++this.epoch;
    clearTimeout(this.retry);
    this.tab.boards.dispose();
    this.tab.notices.clear();
    this.tab.panel.webview.html = page(this.tab.panel.webview, this.root, this.placement);
  }

  private async message(v: Record<string, unknown>) {
    const tab = this.tab;
    if (!v || !tab || !vscode.workspace.isTrusted) return;
    const { runtime, documents, maintenance } = this.services;
    if (v.event === "ready") return this.start();
    if (v.event === "retry") return runtime.paused ? maintenance.recover(await runtime.programs(), runtime.erase) : this.reload();
    const client = this.client;
    const epoch = this.epoch;
    if (!client || v.epoch !== epoch) return;
    if (v.event === "loaded" || v.event === "route") {
      this.last = locationOf(v) ?? this.last;
      if (v.event === "loaded") this.loaded = true;
      if (!this.requested) this.services.first.arrived(this.endpoint, this.last);
      this.flush();
      return;
    }
    if (v.event === "first") return this.services.first.reply(this.endpoint, v);
    if (v.event === "document") return documents.open(v.source as Destination, tab.panel.webview);
    if (v.event === "link") return webLink(v.url);
    if (v.event === "manageExtension") return vscode.commands.executeCommand("workbench.extensions.search", "@id:Fastctx.fastctx");
    if (v.event === "board" && typeof v.value === "string") return tab.boards.announce(v.value);
    if (v.event === "preference") return preference(v.key, v.value);
    if (v.event === "lock") {
      this.services.first.cancel();
      this.excerpt = this.requested = this.last = undefined;
      tab.boards.dispose();
      documents.clear();
      tab.notices.clear();
      return;
    }
    if (v.event !== "invoke" || typeof v.id !== "number" || !Number.isSafeInteger(v.id) ||
        typeof v.command !== "string" || !v.args || typeof v.args !== "object") return;
    const id = v.id;
    if (runtime.paused && !["removal_plan", "removal_run", "removal_finish"].includes(v.command)) {
      return this.send({ event: "result", id, epoch, ok: false, value: "LOCAL_INSTALLATION_REMOVED" });
    }
    const current = () => epoch === this.epoch && this.client === client && this.tab === tab;
    const reply = (ok: boolean, value: unknown) => {
      if (current()) void this.send({ event: "result", id, epoch, ok, value });
    };
    const push = (frame: unknown) => void this.send({ event: "frame", epoch, frame });
    const removing = v.command === "removal_run";
    if (removing && this.removing) return reply(false, "Another uninstall is in progress.");
    if (removing) this.removing = true;
    try {
      const value = await invoke(this.services, tab, client, current, push, v.command, v.args as Record<string, unknown>);
      reply(true, value);
      if (v.command === "removal_finish" && current()) this.failed("LOCAL_INSTALLATION_REMOVED");
    } catch (error) {
      reply(false, safe(error));
    } finally {
      if (removing) this.removing = false;
    }
  }

  dispose() {
    this.disconnected.dispose();
    const panel = this.tab?.panel;
    this.unmount();
    if (panel && "dispose" in panel) panel.dispose();
  }
}
