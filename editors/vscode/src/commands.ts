import * as vscode from "vscode";
import * as os from "node:os";
import type { Boards } from "./boards";
import type { FirstWords } from "./first-words";
import type { Documents } from "./documents";
import type { Maintenance } from "./maintenance";
import type { Native, Runtime } from "./native";
import type { Notices } from "./notices";
import { label, type Container } from "./surface";

export interface Services {
  first: FirstWords;
  runtime: Runtime;
  documents: Documents;
  maintenance: Maintenance;
}

interface Target {
  panel: Container;
  notices: Notices;
  boards: Boards;
}

/** Operations owned by the editor rather than the shared app command registry. */
export async function invoke(
  services: Services,
  tab: Target,
  native: Native,
  current: () => boolean,
  frame: (value: unknown) => void,
  command: string,
  args: Record<string, unknown>,
): Promise<unknown> {
  if (command.startsWith("plugin:desktop-presence|")) return tab.notices.handle(command.split("|")[1], args);
  switch (command) {
    case "removal_plan": return services.maintenance.plan(native.programs.kernel, args.everything as boolean);
    case "removal_run": {
      const channel = (args.events as { channel?: number })?.channel;
      if (!Number.isSafeInteger(channel) || !channel || channel < 1) throw new Error("Invalid progress channel.");
      const post = (kind: string, value?: unknown) => {
        if (current()) frame({ kind, id: channel, value });
      };
      try {
        return await services.maintenance.run(native.programs, args.reviewed, event => post("push", event), current);
      } finally { post("end"); }
    }
    case "removal_finish": {
      await services.maintenance.finish(args.everything as boolean);
      if (current() && "dispose" in tab.panel) tab.panel.dispose();
      return;
    }
    case "allow_privacy": {
      if (process.platform !== "darwin") throw new Error("This setting is only available on macOS.");
      await vscode.commands.executeCommand("revealFileInOS", vscode.Uri.file(native.info.program));
      await vscode.env.openExternal(vscode.Uri.parse("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"));
      return;
    }
    case "board_open": return tab.boards.open(args, native.info);
    case "board_front": return tab.boards.front(String(args.key));
    case "reveal": return services.documents.local(args.path, true);
    case "open_local": return services.documents.local(args.path, false);
    case "extension_update": return vscode.commands.executeCommand("workbench.extensions.search", "@id:Fastctx.fastctx");
    case "extension_settings": return vscode.commands.executeCommand("workbench.action.openSettings", "@ext:Fastctx.fastctx");
    case "workbench_status": return { ...native.info, version: native.programs.release, extension: services.runtime.version };
    case "attach_here": {
      if (typeof args.residentId !== "string" || !/^[a-zA-Z][a-zA-Z0-9_-]{1,127}$/.test(args.residentId))
        throw new Error("Invalid conversation.");
      const terminal = vscode.window.createTerminal({
        name: "Fastctx · " + args.residentId, shellPath: native.info.program,
        shellArgs: ["attach", args.residentId], cwd: os.homedir(),
      });
      terminal.show();
      return;
    }
  }
  const confirm = Object.hasOwn(confirmations, command) ? confirmations[command] : undefined;
  if (confirm) {
    const apply = label("继续", "Continue");
    const choice = await vscode.window.showWarningMessage(label(...confirm), { modal: true }, apply);
    if (choice !== apply || !current()) throw new Error(label("已取消。", "Cancelled."));
  }
  const result = await native.invoke(command, args);
  if (command === "account_change" && (args.change as { change?: string })?.change === "logout") services.documents.clear();
  return result;
}

const confirmations: Record<string, [string, string]> = {
  keep_here: [
    "安装本机 Fastctx 系统服务？关闭 VS Code 后，这台电脑仍能响应其他设备。系统可能要求管理员权限。",
    "Install the Fastctx service so this computer stays available after VS Code closes? The system may ask for administrator privileges.",
  ],
  release_here: [
    "移除本机 Fastctx 系统服务？登录和对话会保留，其他设备可能暂时无法连接这台电脑。",
    "Remove this computer’s Fastctx service? Logins and conversations are kept, but other devices may lose access.",
  ],
  place_fastctx: [
    "使用扩展随附的内核更新本机 Fastctx，并将命令加入 PATH？",
    "Update local Fastctx from the extension and put its command on PATH?",
  ],
  restart_local_service: [
    "重新启动本机节点服务？正在进行的操作可能短暂中断。",
    "Restart the local node service? Running operations may be interrupted.",
  ],
  create_world: [
    "在本机建立 Fastctx 网络并安装中枢服务？系统可能同时安装节点服务。",
    "Create a Fastctx network here and install the hub service? The node service may also be installed.",
  ],
};
