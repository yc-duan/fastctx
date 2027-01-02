import * as vscode from "vscode";
import { createHash, randomUUID } from "node:crypto";
import * as path from "node:path";
import type { Destination } from "../../../gui/src/world/editor-api.js" with { "resolution-mode": "import" };
import { compareHead, contained } from "./context";
import { config, label } from "./surface";
import type { Runtime, Native, DocumentClient } from "./native";
import { Snapshots } from "./virtual";
import { choose } from "./history";
import { showFolder } from "./explorer";
import { promises as fs } from "node:fs";

type File = Extract<Destination, { kind: "file" }>;
type Fetched = File | Extract<Destination, { kind: "attachment" }>;
const leaf = (name: string) => name.split(/[\\/]/).pop() || "file";
const text = (s: unknown, max: number): s is string => typeof s === "string" && s.length > 0 && s.length <= max && !s.includes("\0");

function binary(value: unknown) {
  if (!(value instanceof ArrayBuffer) || value.byteLength < 4) throw new Error("Incomplete file.");
  const length = new DataView(value).getUint32(0, true);
  if (length > value.byteLength - 4 || length > (1 << 20)) throw new Error("Invalid file header.");
  const meta = JSON.parse(new TextDecoder().decode(new Uint8Array(value, 4, length)));
  const body = new Uint8Array(value, length + 4);
  if (meta.length !== body.length || meta.offset || !text(meta.machine, 1024)) throw new Error("Incomplete file.");
  return { meta, body };
}

function column() {
  return vscode.window.tabGroups.activeTabGroup.activeTab?.input instanceof vscode.TabInputWebview
    ? vscode.ViewColumn.Beside : vscode.ViewColumn.Active;
}

async function reveal(uri: vscode.Uri, place?: File) {
  const options = { preview: true, viewColumn: column() };
  if (!place?.line || !Number.isSafeInteger(place.line) || place.line <= 0) {
    await vscode.commands.executeCommand("vscode.open", uri, options);
    return;
  }
  const document = await vscode.workspace.openTextDocument(uri);
  const row = Math.min(document.lineCount, place.line) - 1;
  const col = place.column && Number.isSafeInteger(place.column) ? Math.max(0, place.column - 1) : 0;
  const last = place.last && Number.isSafeInteger(place.last) ? Math.min(document.lineCount, place.last) - 1 : row;
  const selection = document.validateRange(new vscode.Range(row, col, Math.max(row, last), last > row ? document.lineAt(last).text.length : col));
  await vscode.window.showTextDocument(document, { ...options, selection });
}

export class Documents implements vscode.Disposable {
  private readonly held = new Snapshots(() => this.releaseIdle());
  private connection?: Native;
  private generation = 0;
  private pending = 0;
  constructor(private readonly runtime: Runtime) {}

  disconnected(native: Native) {
    if (this.connection === native) this.clear();
  }

  private releaseIdle() {
    if (this.pending || this.held.size) return;
    this.connection?.releaseDocuments();
    delete this.connection;
    this.runtime.trim();
  }

  async open(source: Destination, view?: vscode.Webview) {
    if (!source || typeof source !== "object" || !vscode.workspace.isTrusted) return;
    const target = this.generation;
    if (this.pending >= 3) {
      void vscode.window.showWarningMessage(label("还有文件正在打开。", "Other files are still opening."));
      return;
    }
    this.pending++;
    try {
      const native = await this.runtime.get();
      if (this.generation !== target) return;
      this.connection = native;
      const client = await native.documents(() => this.clear());
      if (this.generation !== target) return;
      if (source.kind === "folder") {
        if (source.machine !== client.machine || typeof source.path !== "string" || source.path.length > 32768)
          throw new Error(label("只能在资源管理器中定位本机目录。", "Only local folders can be revealed in Explorer."));
        await showFolder(source.path, () => this.generation === target);
        return;
      }
      if (source.kind === "history" && view && text(source.path, 32768) && text(source.machine, 1024)) {
        await choose(source, view, () => this.generation === target);
        return;
      }
      if (source.kind === "unavailable" && text(source.path, 32768) && text(source.machine, 1024)) {
        const hint = source.reason === "large"
          ? label("这次改动过大，无法在编辑器里比较。", "This change is too large to compare in the editor.")
          : label("没有可用的历史改动片段。", "No historical hunks are available.");
        const current = label("打开当前文件", "Open current file");
        if (await vscode.window.showInformationMessage(hint, current) !== current || this.generation !== target) return;
        source = { kind: "file", machine: source.machine, path: source.path };
      }
      if (source.kind === "snapshot" || source.kind === "skill") {
        if (!text(source.title, 32768) || !text(source.source, 1024)) return;
        const contents = source.kind === "snapshot" ? source.text : source.data;
        if (typeof contents !== "string" || contents.length > (12 << 20))
          throw new Error(label("文档过大，无法预览。", "This document is too large to preview."));
        const bytes = source.kind === "snapshot" ? new TextEncoder().encode(contents) : new Uint8Array(Buffer.from(contents, "base64"));
        const { source: origin, title } = source;
        await this.held.present(add => reveal(add(origin, leaf(title), bytes)));
        return;
      }
      if (source.kind !== "attachment" && source.kind !== "file" && source.kind !== "changes") return;
      if (source.kind !== "attachment" && (!text(source.path, 32768) || !text(source.machine, 1024))) return;
      if (source.kind === "changes") {
        if (typeof source.before !== "string" || typeof source.after !== "string" ||
            source.before.length + source.after.length > (12 << 20)) throw new Error(label("改动片段过大。", "Changes too large."));
        const name = leaf(source.path);
        const from = source.machine + " · ";
        const { before, after, at } = source;
        await this.held.present(add => {
          const left = add(from + label("改前", "Before"), name, new TextEncoder().encode(before));
          const right = add(from + label("改后", "After"), name, new TextEncoder().encode(after));
          return vscode.commands.executeCommand("vscode.diff", left, right, from + name + label("（记录片段）", " (recorded hunks)") + " · " + new Date(at).toLocaleString(),
            { preview: true, viewColumn: column() });
        });
        return;
      }
      if (source.kind === "file" && source.machine === client.machine) {
        if (source.git) return compareHead(source.path, column(), config().lang === "zh");
        const local = await contained(source.path).catch(() => undefined);
        if (local && this.generation === target) {
          await reveal(vscode.Uri.file(local), source);
          return;
        }
      }
      if (source.kind === "file" && source.git) throw new Error(label(
        "只对本机工作区文件提供 Git 比较。", "Git comparisons require a file in your local workspace.",
      ));
      await this.read(client, source, target);
    } catch (error) {
      if (this.generation !== target) return;
      const why = error instanceof Error ? error.message : String(error);
      void vscode.window.showWarningMessage(label("未能打开文件：", "Cannot open file: ") + why);
    } finally {
      this.pending--;
      this.releaseIdle();
    }
  }

  private async read(client: DocumentClient, source: Fetched, target: number) {
    const file = source.kind === "file";
    const read = "vs-" + randomUUID();
    const title = file ? source.machine + " · " + leaf(source.path) : label("读取附件", "Opening attachment");
    await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title, cancellable: true }, async (_, token) => {
      const stop = token.onCancellationRequested(() => void client.invoke("cancel_read", { read }).catch(() => {}));
      try {
        const payload = file
          ? await client.invoke("read_binary", { read, machineName: source.machine, path: source.path })
          : await client.invoke("attachment_document", { read, attachment: source.source });
        if (token.isCancellationRequested || this.generation !== target) return;
        const { body, meta } = binary(payload);
        if (!file) {
          const receipt = source.source as { sha256?: string; size?: number; id?: string };
          if (receipt.id && (receipt.size !== body.length || !receipt.sha256 ||
              createHash("sha256").update(body).digest("hex") !== receipt.sha256)) {
            throw new Error(label("附件与原件记录不一致。", "The attachment does not match its receipt."));
          }
        }
        const name = file ? leaf(source.path) : leaf(meta.attachment?.name ?? "attachment");
        const who = file ? source.machine : label("附件", "Attachment") + " · " + meta.machine;
        await this.held.present(add => reveal(add(who, name, body), file ? source : undefined));
      } catch (error) {
        if (token.isCancellationRequested || target !== this.generation) return;
        if (!String(error).includes("too large to preview")) throw error;
        const save = label("另存为…", "Save As…");
        if (await vscode.window.showInformationMessage(label("文件超过 64 MiB。", "File exceeds 64 MiB."), save) !== save) return;
        const data = file
          ? { path: await client.invoke("fetch_file", { read, machineName: source.machine, path: source.path }), name: leaf(source.path) }
          : await client.invoke("fetch_attachment", { read, attachment: source.source }) as { path: string; name: string };
        if (target !== this.generation || token.isCancellationRequested) return;
        const result = await client.invoke("save_as", { path: data.path, suggestedName: data.name }) as { kind: string; reason?: string };
        if (result.kind === "failed") throw new Error(result.reason);
      } finally {
        stop.dispose();
      }
    });
  }

  async local(file: unknown, show: boolean) {
    if (!text(file, 32768) || !path.isAbsolute(file) || /^[\\/]{2}/.test(file)) throw new Error("Invalid local file.");
    const owner = this.generation;
    const current = () => owner === this.generation && vscode.workspace.isTrusted;
    if (!current()) throw new Error("View closed.");
    const folder = (await fs.stat(file)).isDirectory();
    if (!current()) throw new Error("View closed.");
    if (show) {
      const inside = await contained(file, folder).catch(() => null);
      if (current()) return vscode.commands.executeCommand(inside ? "revealInExplorer" : "revealFileInOS", vscode.Uri.file(file));
      return;
    }
    if (folder) await showFolder(file, current);
    else await this.open({ kind: "file", machine: (await this.runtime.get()).info.machine, path: file });
    return { kind: "opened" };
  }

  clear() {
    this.generation++;
    this.connection?.releaseDocuments();
    delete this.connection;
    this.held.clear();
    this.runtime.trim();
  }
  dispose() {
    this.clear();
    this.held.dispose();
  }
}
