import * as vscode from "vscode";
import * as path from "node:path";
import { promises as fs } from "node:fs";
import { contained } from "./context";
import { label } from "./surface";
import type { ContextPiece } from "../../../gui/src/world/editor-api.js" with { "resolution-mode": "import" };

function local(uri: vscode.Uri) {
  return uri.scheme === "file" && !uri.authority && path.isAbsolute(uri.fsPath) && !/^[\\/]{2}/.test(uri.fsPath);
}

/** Explorer supplies the selection explicitly. It need not be the active
 * document. Read neither the files nor the directory's contents. */
export function fromExplorer(chosen: vscode.Uri, group?: readonly vscode.Uri[]): ContextPiece | undefined {
  if (!vscode.workspace.isTrusted || !(chosen instanceof vscode.Uri)) return;
  const items: readonly vscode.Uri[] = Array.isArray(group) && group.some(it => it instanceof vscode.Uri && it.toString() === chosen.toString())
    ? group : [chosen];
  if (!items.every((item) => item instanceof vscode.Uri && local(item))) {
    void vscode.window.showInformationMessage(label("请选择本机文件或文件夹。", "Select local files or folders."));
    return;
  }
  const files = [...new Set(items.map(item => item.fsPath))];
  const body = files.join("\n");
  if (files.length > 128 || Buffer.byteLength(body) > 96 * 1024) {
    void vscode.window.showInformationMessage(label("选中的路径过多，请分次添加。", "Select fewer paths and add them in batches."));
    return;
  }
  return {
    label: files.length === 1 ? path.basename(files[0]!) || files[0]! : label(`${files.length} 个路径`, `${files.length} paths`),
    body,
  };
}

/** Never replace the user's workspace or add a folder to it. Folders
 * outside the current window can open in a new one with explicit consent. */
export async function showFolder(folder: string, current: () => boolean) {
  if (!current() || !vscode.workspace.isTrusted) return;
  if (!folder) return vscode.commands.executeCommand("workbench.view.explorer");
  if (folder.includes("\0") || !local(vscode.Uri.file(folder)) || !path.isAbsolute(folder)) throw new Error("Invalid folder.");
  if (!(await fs.stat(folder)).isDirectory()) throw new Error(label("找不到文件夹。", "Folder not found."));
  const inside = await contained(folder, true).catch(() => null);
  if (!current()) return;
  if (inside) return vscode.commands.executeCommand("revealInExplorer", vscode.Uri.file(inside));
  const action = label("在新窗口打开", "Open in New Window");
  const choice = await vscode.window.showInformationMessage(
    label("此文件夹不在当前工作区。", "This folder is outside this workspace."),
    { modal: true, detail: folder }, action,
  );
  if (choice === action && current()) {
    await vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(folder), { forceNewWindow: true });
  }
}
