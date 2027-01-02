import { randomUUID } from "node:crypto";
import * as vscode from "vscode";

const budget = 128 << 20;
const scheme = "fastctx";
type Entry = { body: Uint8Array; created: number };

/** The only valid URI is one minted for an authorized, in-memory snapshot.
 * Never resolve a path, network or command from a URI brought by a workspace. */
export class Snapshots implements vscode.FileSystemProvider, vscode.Disposable {
  private readonly items = new Map<string, Entry>();
  private bytes = 0;
  private readonly changed = new vscode.EventEmitter<vscode.FileChangeEvent[]>();
  readonly onDidChangeFile = this.changed.event;
  private readonly registrations: vscode.Disposable[];

  constructor(private readonly empty: () => void) {
    this.registrations = [
      vscode.workspace.registerFileSystemProvider(scheme, this, { isReadonly: true, isCaseSensitive: true }),
      vscode.window.tabGroups.onDidChangeTabs((event) => {
        for (const tab of event.closed) {
          for (const uri of this.uris(tab.input)) this.forget(uri);
        }
      }),
    ];
  }

  private uris(input: unknown): vscode.Uri[] {
    if (input instanceof vscode.TabInputTextDiff || input instanceof vscode.TabInputNotebookDiff)
      return [input.original, input.modified];
    if (input instanceof vscode.TabInputText || input instanceof vscode.TabInputCustom || input instanceof vscode.TabInputNotebook)
      return [input.uri];
    return [];
  }

  private forget(uri: vscode.Uri) {
    if (uri.scheme !== scheme || !this.items.has(uri.toString())) return;
    const held = vscode.window.tabGroups.all.some((group) =>
      group.tabs.some((tab) => this.uris(tab.input).some((u) => u.toString() === uri.toString())),
    );
    if (!held) this.drop(uri.toString());
  }

  private drop(key: string) {
    const entry = this.items.get(key);
    if (entry) {
      this.bytes -= entry.body.byteLength;
      this.items.delete(key);
      if (!this.items.size) this.empty();
      this.changed.fire([{ type: vscode.FileChangeType.Deleted, uri: vscode.Uri.parse(key) }]);
    }
  }

  get size() { return this.items.size; }

  /** A failed open, including failure reserving the second half of a
   * diff, has no tab whose close event could release its allocation. */
  async present(open: (add: (source: string, name: string, body: Uint8Array) => vscode.Uri) => PromiseLike<unknown>) {
    const issued = new Set<string>();
    let opened = false;
    try {
      await open((source, name, body) => {
        const uri = this.add(source, name, body);
        issued.add(uri.toString());
        return uri;
      });
      opened = true;
    } finally {
      if (!opened || [...issued].some(key => !this.items.has(key))) this.close(issued);
    }
  }

  private add(source: string, name: string, body: Uint8Array): vscode.Uri {
    const clean = (s: string) => s.replace(/[/\\\x00-\x1f\x7f:?*<>|]/g, "_").slice(0, 192).replace(/^\.+$/, "_");
    if (this.bytes + body.byteLength > budget || this.items.size >= 200) {
      throw new Error("Close some Fastctx previews and try again.");
    }
    const uri = vscode.Uri.from({
      scheme, path: "/" + (clean(source) || "Fastctx") + "/" + (clean(name) || "file"), query: randomUUID(),
    });
    this.items.set(uri.toString(), { body: body.slice(), created: Date.now() });
    this.bytes += body.byteLength;
    return uri;
  }

  private entry(uri: vscode.Uri) {
    const entry = this.items.get(uri.toString());
    if (!entry || !vscode.workspace.isTrusted) throw vscode.FileSystemError.FileNotFound(uri);
    return entry;
  }

  stat(uri: vscode.Uri): vscode.FileStat {
    const { body, created } = this.entry(uri);
    return {
      type: vscode.FileType.File, size: body.byteLength, mtime: created, ctime: created,
      permissions: vscode.FilePermission.Readonly,
    };
  }

  readFile(uri: vscode.Uri) { return this.entry(uri).body.slice(); }
  watch() { return new vscode.Disposable(() => {}); }
  readDirectory(): never { throw vscode.FileSystemError.NoPermissions(); }
  createDirectory(): never { throw vscode.FileSystemError.NoPermissions(); }
  writeFile(): never { throw vscode.FileSystemError.NoPermissions(); }
  delete(): never { throw vscode.FileSystemError.NoPermissions(); }
  rename(): never { throw vscode.FileSystemError.NoPermissions(); }

  private close(keys: Set<string>) {
    const tabs = vscode.window.tabGroups.all.flatMap((group) => group.tabs.filter((tab) =>
      this.uris(tab.input).some((uri) => keys.has(uri.toString())),
    ));
    for (const key of keys) this.drop(key);
    if (tabs.length) void vscode.window.tabGroups.close(tabs, true);
  }

  clear() { this.close(new Set(this.items.keys())); }

  dispose() {
    this.clear();
    this.changed.dispose();
    for (const registration of this.registrations) registration.dispose();
  }
}
