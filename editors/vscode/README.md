# Fastctx

Work with your Fastctx agents alongside your code. Use the same workbench in the side bar or in an editor tab.

## Start from VS Code

1. Install this extension in **desktop VS Code 1.106 or newer**. Windows, macOS and Linux are supported on x64 and Arm64. If installing a VSIX manually, select the OS and CPU of the **local** editor. Neither the desktop app nor a separate CLI installation is required.
2. In a trusted workspace, click the Fastctx icon in the editor title bar or run **Fastctx: Open Fastctx**. Connect a local agent or join a network. Fastctx does not supply a model account. The machine hosting the agent needs the official program and an eligible login, or you can use a login shared with you.
3. Drag to resize the side bar. Its navigation menu opens on demand even when maximized. Choose **Open in Editor** in the view title to open the same page beside a file. **Fastctx: Open Workbench** opens the workbench tab directly.

Press Enter to send, Shift+Enter for a newline. Set **Fastctx: Send Key** to `modified` to send with Ctrl+Enter (⌘+Enter on macOS).

## Work alongside your code

- **Projects**: opening a VS Code folder never chooses a Fastctx project or restricts where your conversation can work. Select projects, machines and folders in Fastctx as usual.
- **Drafts**: use **Add Selection to Fastctx Draft** in the editor or **Add Path to Fastctx Draft** in Explorer. Review your choice before adding it. No message is sent. Once a conversation exists, its draft and queued messages are shared. For a new conversation, a draft with attachments stays in its original view. Opening a tab never replaces a draft already there.
- **Files**: open source links at the referenced line in VS Code. Files inside a trusted local workspace use its normal editor. Other files and attachments open as read-only snapshots, labelled by origin. A remote path never selects a same-named local file. Use the editor’s find and split commands as usual.
- **Changes**: inspect the hunks recorded for a particular edit, or compare a local working file with Git HEAD. The latter includes changes from outside this conversation. A hunk is not a complete earlier revision or an undo operation.
- **Workbench**: read and edit plans and notes, manage memory, goals and collaboration, or put a side panel in its own editor tab. Manage devices, agent logins, usage, sharing, data retention and settings here.
- Selections are limited to 96 KiB. Native in-memory file previews are limited to 64 MiB each. Use **Save As** for larger files.

## Local runtime

The extension includes a local Fastctx kernel and a native workbench bridge. It uses private standard streams, not an HTTP listener. On first use the kernel is placed in your Fastctx user directory. Compatible existing nodes are reused, not replaced. For an older node, update the kernel before using features that require this release.

A node started just for VS Code exits when idle after the last window closes. To keep this computer available to a phone, enable **Run in background** in local settings. This installs a system service and may require administrator approval. Closing a window does not stop a separately managed node or a remote agent.

Manage the extension in VS Code. **Uninstall local Fastctx** is a separate operation affecting all clients sharing the local node. Review the list before confirming. To return after keeping data, run **Fastctx: Reconnect to Fastctx** and review the recovery prompt.

The extension does not read your editor selection until you ask. The Fastctx node enforces account permissions and owns message delivery and storage. Model requests leave the computer hosting the agent. This extension sends no independent telemetry.

## 中文

桌面版 VS Code 1.106+ 安装本扩展即可，不必另装 Fastctx 桌面应用或命令行。手动安装时，选择与本机系统和处理器对应的 VSIX。打开受信任的工作区，运行「Fastctx: 打开 Fastctx」，接入本机智能体或加入已有网络。运行智能体的电脑仍需官方程序和可用登录。

点文件右上角的 Fastctx 图标打开侧栏，拖动边界调宽。侧栏内的导航按需展开；点标题的「在编辑区打开」，即可把当前页面开成标签页。两处共用一套工作台，能管理项目、计划、笔记、记忆、登录、设备和设置。

VS Code 打开的目录不决定 Fastctx 项目，也不限制会话的工作范围。选中代码（最多 96 KiB）或右键文件树里的路径，预览确认后才加入草稿，不会自动发送。已有对话共享草稿和队列。新对话含附件时请在原处继续，转到标签页也不会覆盖已有草稿。

文件和改动由 VS Code 原生编辑器打开。远端文件是只读快照。记录片段只比较当时保留的改动；Git 比较展示本机工作区相对 HEAD 的全部差异。

已有节点照旧运行。只为编辑器启动的节点在最后一个窗口关闭且空闲后退出。要让其他设备在关窗后继续使用本机，请在本机设置选择「允许后台运行」。仅移除扩展用 VS Code 的扩展管理；「卸载本机 Fastctx」会影响共用节点的其他客户端。

[Source and documentation](https://github.com/yc-duan/fastctx) · [Report an issue](https://github.com/yc-duan/fastctx/issues)
