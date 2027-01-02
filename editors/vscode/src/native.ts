import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import * as os from "node:os";
import * as path from "node:path";
import * as vscode from "vscode";
import { packaged, type Programs } from "./platform";
import { label } from "./surface";

export interface NodeInfo {
  machine: string;
  node: string;
  version: string;
  pid?: number;
  program: string;
  service: boolean;
  window: boolean;
  protocol: number;
}

interface Packet {
  epoch: number;
  id: number;
  kind: "ready" | "node" | "access" | "locked" | "reply" | "error" | "binary" | "push" | "end" | "dialog";
  value: unknown;
}
type Pending = { epoch: number; resolve: (value: unknown) => void; reject: (error: unknown) => void };
export interface DocumentClient {
  machine: string;
  invoke(command: string, args: object): Promise<unknown>;
}
type FileSession = {
  epoch: number;
  locked: () => void;
  timer: NodeJS.Timeout;
  gate: PromiseWithResolvers<DocumentClient>;
};
const requestLimit = 16 << 20;
const headerLimit = 32 << 20;
const binaryLimit = 65 << 20;

export class Native implements vscode.Disposable {
  private readonly child: ChildProcessWithoutNullStreams;
  private readonly pending = new Map<number, Pending>();
  private serial = 0;
  private epoch = 0;
  private generation = 0;
  private files?: FileSession;
  private closed = false;
  private initial = Promise.withResolvers<void>();
  private timeout: NodeJS.Timeout;
  private diagnostic = "";
  info!: NodeInfo;
  push?: (packet: Packet) => Thenable<boolean>;
  changed?: (info: NodeInfo) => void;

  constructor(
    readonly programs: Programs,
    private readonly lost: (reason: Error) => void,
  ) {
    this.child = spawn(programs.bridge, ["--stdio"], {
      shell: false, cwd: os.homedir(), windowsHide: true, stdio: ["pipe", "pipe", "pipe"],
    });
    this.timeout = setTimeout(() => this.fail(new Error(label(
      "本机节点尚未就绪，请重试。", "The local node did not start. Try again.",
    ))), 90_000);
    for (const source of [this.child, this.child.stdin, this.child.stderr]) {
      source.on("error", (reason) => this.fail(reason));
    }
    this.child.stderr.on("data", (chunk: Buffer) => {
      this.diagnostic = (this.diagnostic + chunk.toString("utf8")).slice(-1024);
    });
    void this.consume();
  }

  async ready() {
    await this.initial.promise;
    return this;
  }

  get reading() { return !!this.files; }

  closePage() {
    delete this.push;
    delete this.changed;
    if (this.closed || !this.epoch) return;
    const epoch = this.epoch;
    this.epoch = 0;
    this.rejectAll(epoch);
    try { this.send({ kind: "close", epoch }); }
    catch (error) { this.fail(error as Error); }
  }

  reset() {
    this.closePage();
    if (this.closed) throw new Error("Fastctx disconnected.");
    this.epoch = ++this.generation;
    this.send({ kind: "open", epoch: this.epoch });
  }

  /** Native previews can outlive or precede a particular webview. */
  documents(locked: () => void): Promise<DocumentClient> {
    if (this.files) return this.files.gate.promise;
    const epoch = ++this.generation;
    const gate = Promise.withResolvers<DocumentClient>();
    const timer = setTimeout(() => {
      if (this.files?.epoch === epoch) {
        this.releaseDocuments();
        locked();
      }
    }, 30_000);
    this.files = { gate, epoch, locked, timer };
    try {
      this.send({ kind: "open", epoch, documents: true });
    } catch (error) {
      this.releaseDocuments();
    }
    return gate.promise;
  }

  releaseDocuments() {
    if (!this.files) return;
    const { epoch, gate, timer } = this.files;
    delete this.files;
    clearTimeout(timer);
    this.rejectAll(epoch);
    gate.reject(new Error(label("文件访问已结束。", "File access ended.")));
    if (!this.closed) {
      try { this.send({ kind: "close", epoch }); }
      catch (error) { this.fail(error as Error); }
    }
  }

  invoke(command: string, args: object = {}, epoch = this.epoch): Promise<unknown> {
    if (!epoch || (epoch !== this.epoch && epoch !== this.files?.epoch)) return Promise.reject(new Error("View closed."));
    if (!/^[a-z][a-z_0-9]{0,95}$/.test(command) || !this.info || this.closed || !vscode.workspace.isTrusted)
      return Promise.reject(new Error("Fastctx is not connected."));
    return new Promise((resolve, reject) => {
      const id = ++this.serial;
      this.send({ kind: "invoke", epoch, id, command, args });
      this.pending.set(id, { epoch, resolve, reject });
    });
  }

  private send(packet: unknown) {
    if (this.closed) throw new Error("Fastctx disconnected.");
    const line = JSON.stringify(packet) + "\n";
    if (Buffer.byteLength(line) >= requestLimit || this.child.stdin.writableLength >= requestLimit)
      throw new Error(label("请求过大或写入繁忙，请稍后再试。", "Request too large or busy. Try again."));
    this.child.stdin.write(line);
  }

  private async choose({ value, epoch, id }: Packet) {
    const picker = value as { kind: "files" | "folder" | "save"; name?: string };
    let paths: string[] = [];
    let error: string | undefined;
    try {
      const options = { availableFileSystems: ["file"] };
      if (picker.kind === "save") {
        const name = picker.name;
        if (!name || /[\\/\0]/.test(name) || name === ".." || name === ".") throw new Error("Invalid filename.");
        const dest = await vscode.window.showSaveDialog({
          ...options, defaultUri: vscode.Uri.file(path.join(os.homedir(), name)),
        });
        if (dest?.scheme === "file") paths = [dest.fsPath];
      } else if (picker.kind === "folder" || picker.kind === "files") {
        const files = picker.kind === "files";
        const list = await vscode.window.showOpenDialog({
          ...options, canSelectFolders: !files, canSelectFiles: files, canSelectMany: files,
        });
        if (list?.some((uri) => uri.scheme !== "file")) throw new Error(label(
          "请选择本机文件。", "Select a file on this computer.",
        ));
        paths = list?.map((uri) => uri.fsPath) ?? [];
      }
    } catch (e) {
      error = String(e);
    }
    if (!this.closed && (epoch === this.epoch || epoch === this.files?.epoch)) this.send({ kind: "chosen", epoch, id, paths, error });
  }

  private async accept(packet: Packet) {
    const { epoch, id, kind, value } = packet;
    if ((kind === "ready" || kind === "node") && epoch === 0 && id === 0) {
      const current = value as NodeInfo;
      if (current?.protocol !== 1 || current.version !== this.programs.release ||
        !current.machine || !path.isAbsolute(current.program)) throw new Error("Fastctx runtime mismatch.");
      this.info = current;
      if (kind === "ready") {
        clearTimeout(this.timeout);
        this.initial.resolve();
      }
      this.changed?.(current);
      return;
    }
    if (this.closed || (epoch !== this.epoch && epoch !== this.files?.epoch)) return;
    if (this.files && epoch === this.files.epoch && id === 0) {
      if (kind === "access" && typeof value === "string" && value) {
        clearTimeout(this.files.timer);
        this.info.machine = value;
        this.files.gate.resolve({ machine: value, invoke: (name, args) => this.invoke(name, args, epoch) });
      } else if (kind === "locked") {
        const { locked } = this.files;
        this.releaseDocuments();
        locked();
      }
      return;
    }
    if (kind === "dialog") {
      void this.choose(packet).catch((error) => this.fail(error));
    } else if (kind === "push" || kind === "end") {
      const push = this.push;
      if (push && !(await push(packet)) && epoch === this.epoch && push === this.push) {
        throw new Error("The workbench stopped accepting updates.");
      }
    } else {
      const pending = this.pending.get(id);
      if (pending?.epoch === epoch) {
        this.pending.delete(id);
        if (kind === "error") pending.reject(value);
        else pending.resolve(value);
      }
    }
  }

  private async consume(): Promise<void> {
    let pieces: Buffer[] = [];
    let bytes = 0;
    let raw: { header: Packet; body: Buffer; at: number } | undefined;
    try {
      for await (const part of this.child.stdout as AsyncIterable<Buffer>) {
        if (this.closed) return;
        let offset = 0;
        while (offset < part.length) {
          if (raw) {
            const count = Math.min(part.length - offset, raw.body.length - raw.at);
            part.copy(raw.body, raw.at, offset, offset + count);
            raw.at += count;
            offset += count;
            if (raw.at === raw.body.length) {
              await this.accept({ ...raw.header, value: raw.body.buffer });
              raw = undefined;
            }
            continue;
          }
          const newline = part.indexOf(10, offset);
          const piece = part.subarray(offset, newline < 0 ? part.length : newline);
          bytes += piece.length;
          if (bytes > headerLimit) throw new Error("Oversized native message.");
          pieces.push(piece);
          if (newline < 0) break;
          const header: Packet = JSON.parse(Buffer.concat(pieces, bytes).toString("utf8"));
          offset = newline + 1;
          pieces = [];
          bytes = 0;
          if (header.kind === "binary") {
            const length = header.value;
            if (typeof length !== "number" || !Number.isSafeInteger(length) || length < 4 || length > binaryLimit)
              throw new Error("Invalid binary response.");
            raw = { header, body: Buffer.alloc(length), at: 0 };
          } else await this.accept(header);
        }
      }
      const removed = /(?:^|\n)Fastctx Workbench: (LOCAL_INSTALLATION_REMOVED(?::(?:keep|erase))?)$/.exec(this.diagnostic.trim());
      this.fail(new Error(removed?.[1] ?? (this.info ? "Fastctx disconnected." : this.diagnostic.trim() || "Fastctx did not start.")));
    } catch (error) {
      this.fail(error instanceof Error ? error : new Error(String(error)));
    }
  }

  private rejectAll(epoch?: number) {
    for (const [id, handler] of this.pending) {
      if (epoch !== undefined && handler.epoch !== epoch) continue;
      this.pending.delete(id);
      handler.reject({ message: "Fastctx disconnected.", unconfirmed: true });
    }
  }

  private fail(reason: Error) {
    if (this.closed) return;
    this.initial.reject(reason);
    this.dispose();
    this.lost(reason);
  }

  dispose() {
    if (this.closed) return;
    this.closed = true;
    this.releaseDocuments();
    this.initial.reject(new Error("Fastctx closed."));
    clearTimeout(this.timeout);
    this.rejectAll();
    delete this.push;
    delete this.changed;
    const child = this.child;
    child.stdin.end();
    const timer = setTimeout(() => {
      if (child.exitCode == null && child.signalCode == null) child.kill();
    }, 3000);
    child.once("close", () => clearTimeout(timer));
    timer.unref();
  }
}

interface Link {
  owner: object | undefined;
  opening: Promise<Native>;
  native?: Native;
}

/** A window keeps its node alive while in use. Two open pages use independent
 * pipes to the same workbench program, so a stalled or restarting page
 * cannot discard the other page’s subscriptions or unconfirmed input. */
export class Runtime implements vscode.Disposable {
  private readonly links = new Set<Link>();
  private readonly disconnected = new vscode.EventEmitter<{ native: Native; reason: Error }>();
  readonly onDisconnect = this.disconnected.event;
  constructor(private readonly ctx: vscode.ExtensionContext) {}

  private readonly active = new vscode.EventEmitter<boolean>();
  readonly onActive = this.active.event;
  private removed = false;
  private interruptedErase = false;
  get version(): string { return this.ctx.extension.packageJSON.version; }
  get paused() { return this.removed || this.ctx.globalState.get("localRemoval") !== undefined; }
  get erase() { return this.interruptedErase || this.ctx.globalState.get("localRemoval") === "erase"; }
  get mustFinish() { return this.interruptedErase; }
  programs() { return packaged(this.ctx); }

  async pause(erase: boolean) {
    await this.ctx.globalState.update("localRemoval", erase ? "erase" : "keep");
    this.removed = true;
    this.release();
    this.active.fire(false);
  }

  removalFinished() { this.interruptedErase = false; }

  async resume() {
    await this.ctx.globalState.update("localRemoval", undefined);
    this.removed = this.interruptedErase = false;
    this.active.fire(true);
  }

  get(owner?: object): Promise<Native> {
    if (this.paused) return Promise.reject(new Error("LOCAL_INSTALLATION_REMOVED"));
    const links = [...this.links];
    const held = owner ? links.find((link) => link.owner === owner) : links.find((link) => link.native?.reading);
    if (held) return held.opening;
    const spare = owner ? links.find((link) => !link.owner) : links[0];
    if (spare) {
      if (owner) spare.owner = owner;
      return spare.opening;
    }
    // Serialize first launch. Only one connection can provision a fresh node.
    const existing = links[0]?.opening;
    const opening = Promise.resolve(existing).catch(() => {}).then(async () => {
      const programs = await this.programs();
      if (!this.links.has(link)) throw new Error("Fastctx closed.");
      const native = new Native(programs, (reason) => {
        if (!this.links.delete(link)) return;
        if (reason.message.startsWith("LOCAL_INSTALLATION_REMOVED")) {
          this.removed = true;
          this.interruptedErase = reason.message === "LOCAL_INSTALLATION_REMOVED:erase";
          this.release();
          this.active.fire(false);
        }
        if (native.info) this.disconnected.fire({ native, reason });
      });
      link.native = native;
      return native.ready();
    });
    const link: Link = { opening, owner };
    this.links.add(link);
    void opening.catch(() => this.links.delete(link));
    return opening;
  }

  detach(owner: object) {
    const held = [...this.links].find((link) => link.owner === owner);
    if (!held) return;
    held.owner = undefined;
    held.native?.closePage();
    this.trim();
  }

  trim() {
    for (const link of this.links) {
      if (this.links.size <= 1) break;
      if (link.owner || link.native?.reading) continue;
      this.links.delete(link);
      link.native?.dispose();
    }
  }

  private release() {
    for (const link of this.links) link.native?.dispose();
    this.links.clear();
  }

  dispose() {
    this.release();
    this.disconnected.dispose();
    this.active.dispose();
  }
}
