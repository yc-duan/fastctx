import * as vscode from "vscode";
import type { Destination } from "../../../gui/src/world/editor-api.js" with { "resolution-mode": "import" };
import { label } from "./surface";

type Change = Extract<Destination, { kind: "history" }>;
type Item = vscode.QuickPickItem & { offset: number | "current" | "older" | "newer" };

export async function choose(source: Change, view: vscode.Webview, current: () => boolean) {
  if (typeof source.request !== "string" || source.request.length > 64 ||
      !Array.isArray(source.items) || source.items.length > 80) return;
  const items: Item[] = [];
  if (source.start > 0) items.push({ label: label("较新的改动", "Newer changes"), offset: "newer" });
  for (const [offset, item] of source.items.entries()) {
    const when = new Date(item.at).toLocaleString();
    items.push({
      label: when,
      description: item.kept ? "+" + item.added + " / −" + item.removed : label("未保留片段", "No recorded hunks"),
      offset,
    });
  }
  if (source.start + source.items.length < source.total) items.push({ label: label("更早的改动", "Earlier changes"), offset: "older" });
  items.push({ label: label("打开当前文件", "Open current file"), offset: "current" });
  const seen = await vscode.window.showQuickPick(items, {
    title: source.machine + " · " + (source.path.split(/[\\/]/).pop() || source.path),
    placeHolder: label("选择一次改动，比较当时记录的片段", "Compare the recorded hunks of one change"),
  });
  if (current()) await view.postMessage({ event: "selectChange", request: source.request, offset: seen?.offset });
}
