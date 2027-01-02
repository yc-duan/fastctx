import * as vscode from "vscode";
import { createHash } from "node:crypto";
import { createReadStream, promises as fs } from "node:fs";
import * as path from "node:path";
import { label } from "./surface";

export interface Programs {
  bridge: string;
  kernel: string;
  release: string;
}

async function digest(file: string) {
  const hash = createHash("sha256");
  for await (const bytes of createReadStream(file)) hash.update(bytes);
  return hash.digest("hex");
}

/** Only the platform bundle installed by VS Code can supply this transport.
 * A workspace, tasks.json and PATH cannot select a native bridge. */
export async function packaged(ctx: vscode.ExtensionContext): Promise<Programs> {
  if (!vscode.workspace.isTrusted) throw new Error(label("请先信任工作区。", "Trust this workspace first."));
  const base = await fs.realpath(ctx.extensionPath);
  const directory = path.join(base, "native");
  const release = String(ctx.extension.packageJSON.fastctxRelease);
  const failure = () => new Error(label(
    "Fastctx 扩展缺少适合本机的组件，或文件已改变。请重新安装对应平台的扩展。",
    "Fastctx components are missing or changed. Reinstall the extension for this platform.",
  ));
  const suffix = process.platform === "win32" ? ".exe" : "";
  const program = "fastctx" + suffix;
  const ui = "fastctx-workbench" + suffix;
  const manifest = path.join(directory, "bundle.json");
  if (await fs.realpath(manifest) !== manifest) throw failure();
  const bundle = JSON.parse(await fs.readFile(manifest, "utf8"));
  if (bundle?.version !== release || bundle?.target !== process.platform + "-" + process.arch) throw failure();
  const verify = async (name: string) => {
    const target = path.join(directory, name);
    if (await fs.realpath(target) !== target || !(await fs.stat(target)).isFile()) throw failure();
    if (await digest(target) !== bundle.files?.[name]) throw failure();
    if (process.platform !== "win32" && !((await fs.stat(target)).mode & 0o100)) {
      await fs.chmod(target, 0o755);
    }
    return target;
  };
  const [bridge, kernel] = await Promise.all([verify(ui), verify(program)]);
  if (suffix && (bundle.files?.["fastctx.exe.sig"] !== undefined || ctx.extensionMode === vscode.ExtensionMode.Production)) {
    await verify("fastctx.exe.sig");
  }
  return { bridge, kernel, release };
}
