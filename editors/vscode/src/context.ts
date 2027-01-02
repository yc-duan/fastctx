import * as path from "node:path";
import { promises as fs } from "node:fs";
import * as vscode from "vscode";

import type { ContextPiece } from "../../../gui/src/world/editor-api.js" with { "resolution-mode": "import" };

/** Capture on an explicit editor command only. No selection-change listener
 * and no automatic attachment of the open file or its unsaved contents. */
export function capture(selection: boolean, zh: boolean): ContextPiece | undefined {
  if (!vscode.workspace.isTrusted) return;
  const editor = vscode.window.activeTextEditor;
  const warn = (s: string) => {
    void vscode.window.showInformationMessage(s);
    return undefined;
  };
  if (!editor || (selection && editor.selection.isEmpty)) {
    return warn(zh ? "先在编辑器中选中一段代码。" : "Select code in the editor first.");
  }
  const doc = editor.document;
  if (!selection && doc.uri.scheme !== "file") {
    return warn(
      zh
        ? "只能带入本机文件路径。远程文件可选取代码片段。"
        : "Use a local path or select a snippet in the remote file.",
    );
  }
  const file = doc.uri.scheme === "file" ? doc.uri.fsPath : doc.uri.path.split("/").pop() || "untitled";
  const label = path.basename(file);
  if (!selection) return { label, body: file };
  const range = editor.selection;
  if (doc.offsetAt(range.end) - doc.offsetAt(range.start) > 96 * 1024)
    return warn(zh ? "选区超过 96 KiB，请选取更短的片段。" : "Select a smaller excerpt (96 KiB maximum).");
  const code = doc.getText(range);
  if (Buffer.byteLength(code) > 96 * 1024)
    return warn(zh ? "选区超过 96 KiB，请选取更短的片段。" : "Select a smaller excerpt (96 KiB maximum).");
  const to = range.end.character === 0 ? range.end.line : range.end.line + 1;
  const loc = "L" + (1 + range.start.line) + (to > range.start.line + 1 ? "–L" + to : "");
  let width = 3;
  for (const run of code.matchAll(/`+/g)) width = Math.max(width, run[0].length + 1);
  const fence = "`".repeat(width);
  const language = doc.languageId.replace(/[^a-z0-9+#.-]/gi, "");
  return {
    label: label + "  /  " + loc,
    preview: { file, code },
    body: file + ":" + loc + "\n" + fence + language + "\n" + code + (code.endsWith("\n") ? "" : "\n") + fence,
  };
}

export async function contained(file: string, directory = false): Promise<string> {
  if (
    !vscode.workspace.isTrusted ||
    !path.isAbsolute(file) ||
    file.includes("\0") ||
    file.startsWith("\\\\") ||
    file.startsWith("//")
  )
    throw new Error("outside");
  const folder = vscode.workspace.getWorkspaceFolder(vscode.Uri.file(file));
  if (!folder || folder.uri.scheme !== "file") throw new Error("outside");
  const root = await fs.realpath(folder.uri.fsPath);
  const actual = await fs.realpath(file);
  const relative = path.relative(root, actual);
  if (
    (!directory && !relative) ||
    relative === ".." ||
    relative.startsWith(".." + path.sep) ||
    path.isAbsolute(relative) ||
    !(directory ? (await fs.stat(actual)).isDirectory() : (await fs.stat(actual)).isFile())
  )
    throw new Error("outside");
  // Validate the canonical path, but keep the URI of an existing editor
  // when the workspace root itself is a symbolic link.
  return file;
}

interface Git {
  getAPI(version: 1): {
    getRepository(uri: vscode.Uri): unknown;
    toGitUri(uri: vscode.Uri, ref: string): vscode.Uri;
  };
}

export async function compareHead(file: string, viewColumn: vscode.ViewColumn, zh: boolean): Promise<void> {
  try {
    const uri = vscode.Uri.file(await contained(file));
    const ext = vscode.extensions.getExtension<Git>("vscode.git");
    const api = ext && (await ext.activate()).getAPI(1);
    if (!api || !api.getRepository(uri)) throw new Error("not in Git");
    const before = api.toGitUri(uri, "HEAD");
    await vscode.workspace.openTextDocument(before);
    await vscode.commands.executeCommand(
      "vscode.diff", before, uri,
      path.basename(file) + "  /  HEAD ↔ " + (zh ? "工作区" : "Working Tree"),
      { preview: true, viewColumn },
    );
  } catch {
    void vscode.window.showWarningMessage(zh
      ? "无法比较：需要本机工作区中有 HEAD 版本的 Git 文件。"
      : "A local Git file with a HEAD version is required.");
  }
}
