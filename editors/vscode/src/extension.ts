import * as vscode from "vscode";
import { config } from "./surface";
import { Runtime } from "./native";
import { Studio } from "./studio";
import { FirstWords } from "./first-words";
import { Documents } from "./documents";
import { Maintenance } from "./maintenance";
import { capture } from "./context";
import { fromExplorer } from "./explorer";

export function activate(ctx: vscode.ExtensionContext) {
  const root = vscode.Uri.joinPath(ctx.extensionUri, "out", "web");
  const runtime = new Runtime(ctx);
  const documents = new Documents(runtime);
  const maintenance = new Maintenance(runtime);
  const services = { runtime, documents, maintenance, first: new FirstWords() };
  const sidebar: Studio = new Studio(root, services, "sidebar", (route) => notify(sidebar, route));
  const editor: Studio = new Studio(root, services, "editor", (route) => notify(editor, route));

  function notify(from: Studio, route: string) {
    const hub = from.location?.hub;
    const views = [editor, sidebar].filter((view) => view.available && view.location?.hub === hub);
    if (vscode.window.state.focused && views.some((view) => view.visible && view.location?.route === route)) return false;
    return (views.find((view) => view.visible) ?? views[0]) === from;
  }

  const refresh = () => { sidebar.refresh(); editor.refresh(); };
  const bind = (name: string, fn: () => unknown) => vscode.commands.registerCommand("fastctx." + name, fn);
  const context = (selection: boolean) => {
    const piece = capture(selection, config().lang === "zh");
    if (piece) return sidebar.show(undefined, piece);
    return undefined;
  };
  ctx.subscriptions.push(
    sidebar, editor, documents, runtime,
    runtime.onDisconnect(({ native }) => documents.disconnected(native)),
    runtime.onActive((on) => {
      documents.clear();
      sidebar.activation(on);
      editor.activation(on);
    }),
    vscode.window.registerWebviewPanelSerializer("fastctx.studio", {
      async deserializeWebviewPanel(panel, state) { editor.mount(panel, state); },
    }),
    vscode.window.registerWebviewViewProvider("fastctx.workbench", {
      resolveWebviewView(view, context) { sidebar.mount(view, context.state); },
    }, { webviewOptions: { retainContextWhenHidden: true } }),
    bind("show", () => editor.active ? sidebar.follow(editor) : sidebar.show()),
    bind("openInEditor", () => editor.follow(sidebar)),
    bind("openWorkbench", () => editor.show()),
    bind("new", () => sidebar.show({ route: "#/new" })),
    bind("conversations", () => sidebar.show({ route: "#/talks" })),
    bind("agents", () => editor.show({ route: "#/agents" })),
    bind("login", () => editor.show({ route: "#/login" })),
    bind("machines", () => editor.show({ route: "#/machines" })),
    bind("projects", () => editor.show({ route: "#/projects" })),
    bind("preferences", () => editor.show({ route: "#/settings" })),
    bind("selection", () => context(true)),
    bind("currentFile", () => context(false)),
    vscode.commands.registerCommand("fastctx.addPath", (uri: vscode.Uri, selected?: vscode.Uri[]) => {
      const piece = fromExplorer(uri, selected);
      if (piece) return sidebar.show(undefined, piece);
      return undefined;
    }),
    bind("reconnect", async () => {
      if (runtime.paused) return maintenance.recover(await runtime.programs(), runtime.erase);
      if (editor.active) editor.reload();
      else if (sidebar.visible) sidebar.reload();
      else await sidebar.show();
    }),
    vscode.workspace.onDidChangeConfiguration((e) => {
      if (e.affectsConfiguration("fastctx")) refresh();
    }),
    vscode.window.onDidChangeActiveColorTheme(refresh),
  );
}
