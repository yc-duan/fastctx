<p align="center"><img src="docs/readme/mark.png" width="76" alt=""></p>
<h1 align="center">Fastctx</h1>
<p align="center"><strong>One world, many machines.</strong></p>
<p align="center">让智能体在你的几台机器上工作，换个设备，接着聊。</p>
<p align="center"><a href="#安装">安装</a> · <a href="#第一段对话">第一段对话</a> · <a href="#连接另一台机器">连接另一台机器</a> · <a href="#数据和权限">数据和权限</a> · <a href="README.md">English</a></p>

在笔记本上和 Codex 讨论一个问题，让它去 Linux 服务器复现，在 Windows 电脑上验证修复。出门后，你可以在手机上打开原来的对话，看看命令跑到哪一步，补一句「先保留失败的样本」。

Fastctx 把你已有的智能体、文件和计算机连在一起。你可以继续用原来的编辑器或命令行，也可以用 Fastctx 的桌面应用、Android 应用和终端界面。单机就能开始，多台设备通过你自己搭建的中枢连接。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/workbench-dark.png">
  <img src="docs/readme/zh/workbench-light.png" width="100%" alt="工作台示例。左边是项目和对话，中间是排查过程，右边是随时可以修改的计划">
</picture>

## 安装

先在运行智能体的电脑上安装并登录你要用的官方程序。Fastctx 使用你自己的登录和额度。Windows 电脑要执行命令，还需要 [Git for Windows](https://gitforwindows.org/) 提供的 Git Bash。

### 桌面和 Android

在 [GitHub Releases](https://github.com/yc-duan/fastctx/releases) 选择一个 **1.x** 版本，展开 Assets。电脑应用带有命令行程序。手机连接已有网络，智能体仍在电脑上运行。

| 设备 | 选择的安装文件 |
| --- | --- |
| Windows | Intel 或 AMD 选 `_x64-setup.exe`，ARM 选 `_arm64-setup.exe` |
| macOS | Apple 芯片选 `_aarch64.dmg`，Intel 选 `_x64.dmg`。安装包未经 Apple 公证，请核实来源 |
| Linux x86_64 | `.AppImage` 或 `.deb` |
| Android | 常见的 64 位 ARM 手机选 `_arm64-v8a.apk`，不确定时选 `_universal.apk` |

### VS Code

桌面版 VS Code 1.106+ 只需安装扩展，**不必另装 Fastctx 应用或 CLI**。在扩展中搜索 `@id:Fastctx.fastctx`，选择预发布版；也可以从 GitHub Release 下载与本机系统和处理器匹配的 `.vsix`，使用「从 VSIX 安装」。

在受信任的工作区，点文件右上角的 **Fastctx** 图标，或在命令面板运行「Fastctx: 打开 Fastctx」。可以直接在侧栏接入智能体或加入网络。拖动分界线调宽，或点侧栏标题的「在编辑区打开」，把当前页面开成标签页。两处是同一套 Fastctx。

在 VS Code 打开文件夹，不会选中或切换 Fastctx 项目，也不会把对话限制在这个目录。仍在 Fastctx 里选择项目、机器和文件夹。右键文件树里的路径或编辑器里的选区，先预览，确认后才加入草稿，不会自动发送。文件链接用 VS Code 打开，远端文件是只读快照。对话记录中的改动片段，与本机工作区相对 Git HEAD 的差异分开查看。

已有本机节点会被复用。扩展首次启动的节点默认在最后一个窗口关闭且空闲后退出。要让手机在关窗后也能使用本机，在「设置 → 本机」选择「允许后台运行」。智能体仍由实际运行它的电脑上的官方程序和登录提供。[扩展使用说明](editors/vscode/README.md)

### 终端和服务器

终端界面（TUI）可独立使用。通过 npm 安装需要 Node.js 18 或更新版本，并启用可选依赖。Windows、macOS 和 Linux 均支持 x64 和 ARM64。

**先确认发布渠道。** `npm view fastctx dist-tags` 会列出已发布的版本。`latest` 仍为 0.x 时，默认安装得到的是旧工具，不含工作台。要使用 1.x，请选已发布的 `beta` 标签，或从上面的 GitHub 页面下载。两个渠道选一个。

| 渠道 | 安装命令 |
| --- | --- |
| 正式版（`latest` 已进入 1.x 时） | `npm install -g fastctx` |
| 测试版（已列出 `beta` 时） | `npm install -g fastctx@beta` |

```sh
fastctx --version
fastctx ui
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/terminal-dark.png">
  <img src="docs/readme/zh/terminal-light.png" width="100%" alt="终端界面示例。用笔记本打开 builder 上的对话，查看测试结果">
</picture>

*在笔记本的终端里打开另一台电脑上的对话。图中是演示数据。*

<details>
<summary>不装 Node.js，直接使用命令行压缩包</summary>

在同一版的 Assets 里选下表中的文件。对照 `SHA256SUMS` 校验，解压后把程序所在目录加入 `PATH`。Windows 请保留随包提供的签名文件。

| 平台 | 文件 |
| --- | --- |
| Linux x64 | `fastctx-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `fastctx-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple 芯片 | `fastctx-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `fastctx-x86_64-apple-darwin.tar.gz` |
| Windows x64，ARM64 可用 x64 兼容模式 | `fastctx-x86_64-pc-windows-msvc.zip`，若有 `.signed.zip` 优先选它 |

`codex-fastctx` 为兼容旧安装保留，和 `fastctx` 提供同一个命令。只安装一个入口。

</details>

## 第一段对话

你可以分两步决定交给 Fastctx 的权限。

| 你想做什么 | 需要开启什么 |
| --- | --- |
| 在原来的智能体里运行命令、查看和编辑文件、跨机复制 | 为对应登录**接入**工具 |
| 在 Fastctx 里开对话，切换设备继续，使用项目、计划和模型协作 | 再为该登录打开**工作台**。支持 Codex、Claude Code 和 Antigravity CLI |

**桌面应用**　打开「智能体」，找到要用的登录，点「接入」。预览会列出具体文件和权限。确认后点「检查 run」。选择「打开工作台」，再点「新对话」，选定登录和电脑。

**终端界面**　运行 `fastctx ui`，按 `Tab` 到「智能体」，选中登录按 `Enter`。没有找到时按 `s` 扫描。先预览并确认「接入」，再回到登录页打开「工作台」。回「世界」，如果底栏提示开启工作台，先按 `c`，再按 `n` 新建对话。按 `Tab` 选择登录和机器，回到输入区按 `Enter` 发送。

试着发一句话，验证智能体确实在你选的电脑上工作。

> 请用 run 告诉我这台电脑的名字和当前目录。只查看，不改动文件。

点开命令即可核对执行机、输入和实际输出。只需要工具时，到「检查 run」就可以停下，回原来的智能体**新开一段会话**。已经打开的会话可能还没加载新工具。

<details>
<summary>从命令行接入，或只给原来的智能体添加工具</summary>

以下用 Codex 举例。可把 `codex` 换成 `claude` 或 `antigravity`。有多个登录目录时，在 `--target codex` 后加 `--home 路径`。先看预览，认可权限后再执行第二条。

```sh
fastctx apply --target codex --dry-run
fastctx apply --target codex
fastctx doctor run
fastctx nodes
```

`doctor run` 会启动本机 MCP 服务，列出工具并实际执行检查命令，不请求模型。需要工作台时，再运行 `fastctx apply --target codex --workbench --dry-run`，确认后去掉 `--dry-run`。

可接入的工具还包括 OpenCode、Qwen Code、Cursor、Cline、Zed、Kiro、Auggie、Devin、Qoder、Amp、GitHub Copilot、Roo Code、Trae、Continue、Claude Desktop、ZCode、DeepSeek Harness 和 Goose。不同宿主允许的改动有差异，接入预览会写明自带 shell 是否保留。

</details>

## 连接另一台机器

选一台大家都能连到、你也信任的电脑作为**中枢**。它维护账号、机器和权限。其他电脑主动连向中枢，无需各自有公网地址。

1. 打开「机器 → 新建网络」，在本机创建，或通过 SSH 在服务器上创建。
2. 在「添加设备」选择电脑，查看中枢地址和账号。在另一台电脑选择「加入网络」，用这个地址、账号和密码登录。添加手机时，选择手机并扫码。
3. 在 `fastctx nodes` 中确认两台机器在线。假设第二台叫 `builder`，运行 `fastctx doctor run builder`，再请智能体去那里执行测试。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/hero-dark.png">
  <img src="docs/readme/zh/hero-light.png" width="100%" alt="笔记本上的智能体调用 run，在 builder 上执行 uname -s，拿到 Linux">
</picture>

<details>
<summary>从终端建网，给另一台电脑发入网码</summary>

把示例地址换成实际可达的地址和端口。在中枢运行下列命令，按提示设置管理员密码。安装系统服务需要相应权限。中途停止可在相同参数后加 `--resume` 继续。

```sh
fastctx hub init --name lab --admin owner --public 192.0.2.20:7443 --service
```

在每台要作为工作节点的电脑上分别登录，包括兼作工作节点的中枢电脑。

```sh
fastctx login 192.0.2.20:7443 owner
```

也可以在已登录的机器运行 `fastctx token new owner --hub lab`，在另一台运行 `fastctx login --token 入网码`。只把码交给目标设备。给 Linux 服务器安装时，加 `--for server` 生成安装命令。

</details>

### 一次跨机测试

假设源代码在 `builder` 的 `/srv/app`。你可以让智能体在服务器运行测试，把日志送回笔记本。下面是智能体交给 `run` 的脚本，`on` 由 Fastctx 提供。

```bash
on builder <<'TASK'
cd /srv/app || exit 1
cargo test >test.log 2>&1
result=$?
fastctx copy /srv/app/test.log laptop:/home/me/test.log || exit 1
exit "$result"
TASK
```

`run` 每次从目标用户的家目录开始。文件工具使用绝对路径，Windows 可写成 `C:/work/app.ini`。`fastctx view` 能看带行号的文本、图片、PDF 和 Office 文件。`edit` 替换指定内容，`write` 整写文件。

长命令可以转入后台，智能体能等它结束再继续。执行机须保持运行。关闭查看界面不等于停止作业，重启执行机则可能中断作业。

## 换个设备，接着工作

**世界**把等待你回复的请求、正在工作的对话和后台命令放在同一页。你可以从这里回到对话，或检查还在运行的命令。任务完成提醒可以在本机设置里开关。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/world-dark.png">
  <img src="docs/readme/zh/world-light.png" width="100%" alt="世界概览示例。查看在线机器、待处理的请求和当前工作">
</picture>

- **项目**把不同电脑上的文件夹、对话和说明放在一起。源代码仍留在原来的目录，版本合并可以继续用 Git。
- **计划与目标**让你看见进展、修改安排。点输入框旁的小旗，或输入 `/goal`，为一段对话设目标。需要时暂停或恢复。计划概览和目标复核可在「对话设置」里分别开启。
- **模型协作**支持在左侧栏按发起对话分组查看派生代理，按任务查找并直接对话。派生代理有独立的计划和目标，遵循普通会话的记忆规则，继承发起会话的隐私设置，不能继续派生。
- **电脑操作**：Codex 可按任务选择本人的 Windows 电脑，在前台操作应用。目标电脑须解锁，ChatGPT 桌面应用须运行、已登录并开启「任意应用」（Any App）。符合条件的电脑默认可用，应用名称、窗口标题和操作画面可能发送给模型。在 Codex 对话顶部的「操作电脑」中可按设备停用，作用于本账号的所有对话。操作期间也可在目标电脑按 `Ctrl+Alt+F9` 停用。
- **发送快捷键**：在设置中选择 `Enter` 或 `Ctrl+Enter`（macOS 可用 `⌘+Enter`）发送。后一种模式下，`Enter` 换行，终端界面也可用 `Ctrl+S` 发送。
- **活动**按机器或对话查看文件改动。通过文件工具写入和复制会记账。其他程序改的文件，只有在相关 Git 仓库能比较出来时才会出现。
- **记忆**默认关闭。开启后，个人和项目资料按主题保存为 Markdown，能用 `fastctx memory files` 找到，用 `rg` 检索或直接编辑。可按项目指定整理者。可选的 Dream 会定期整理已有文章。

<details>
<summary>常用终端操作</summary>

在对话里按 `↑` 查看历史。选中命令按 `Enter`，用 `Tab` 切换输入、留存的输出和当时返回给模型的内容。`/` 搜索，`G` 跟到末尾，`Esc` 返回。`F1` 查看当前页面的帮助。

| 操作 | 示例 |
| --- | --- |
| 看机器和工作近况 | `fastctx w` |
| 查看后台输出 | `fastctx output j-ab12cd@builder --tail 30 --follow` |
| 给对话发文件 | `fastctx talk --file chart.png codex-72bc@builder "核对图表"` |
| 查看排队消息或文件改动 | `fastctx conversation queue codex-72bc@builder --json` · `fastctx conversation files codex-72bc@builder` |
| 读取计划及版本 | `fastctx plan read codex-72bc@builder --json` |
| 查找记忆 | `fastctx memory search 书签` |
| [在 Linux 电脑间迁移单个工作台登录](docs/migrate-login.md) | `fastctx migrate-login move --help` |
| 查看本机诊断 | `fastctx doctor report --out report.json` |

请替换示例中的机器名、编号和路径。发消息提示送达未确认时先检查对话。确需重试，用原电脑、原内容和原文件顺序，带上提示的 `--request-id`。

</details>

## 数据和权限

**接入前要看清命令权限。** 智能体能以执行账号的权限读写文件和运行程序，`run` 可能无需逐次批准。部分宿主会停用自带 shell，Fastctx 不可用时这条命令路径也不可用。只接入工具不会让 Fastctx 启动智能体或读取原有对话。

**工作台会使用模型额度。** 它能用选定的登录开启、唤醒和命名对话，记录宿主提供的用量。请求从实际运行智能体的电脑经自己的网络发给模型服务商。中枢能看到经它转发的工作内容。整机共享允许他人在那台电脑上工作，协助只提供选定登录的能力。请只向可信对象授权，并确认符合所用服务的条款。

**协助可以按周分配。** 支持的 Codex 个人订阅可在「智能体 → 登录 → 协助」中按人设置份额。普通协助者只看自己的用量。共管者还可以看官方额度、各人本周合计并调整已有份额，不能查看他人的逐笔调用或对话。由持有者指定共管，取消上限不会自动授予共管权。

Codex 周额度是 Fastctx 的本地估算。Plus、Pro 100、Pro 200、Pro 500 从 110、1100、2200、5500 起算，默认按周读数在上下 10% 内校准。输入、缓存命中和输出按标准 API 价格折算，6.3 Astra 取 1 倍，其他型号取 3 倍，加速另计。运行工作台的电脑会向 GitHub 检查 [LiteLLM 公开价表](https://github.com/BerriAI/litellm/blob/main/model_prices_and_context_window.json)，离线沿用本机价格。更新不重算旧记录。折算值只用于分配，实际可用量以提供商为准。

**后台智能体按需开启。** 记忆整理、Dream、计划概览和目标复核会把相关材料交给所选的模型服务商。整理者可以查阅符合条件的私人对话文字。新建时点盾牌选择隐私会话，可以查阅已有记忆，本次内容不参与记忆整理。对话记录、文件同步、计划概览和目标复核仍按各自设置处理。

**文件原件和对话历史分开管理。** 电脑上传的原件默认保存在发送电脑，手机上传到指定的存储电脑。「存储与同步」可调整原件位置和各设备保留的历史范围。删除最后一段引用某份原件的对话时，原件也会被回收。要留用请先选「单独保留」或另存。删除对话不会删除已经整理的记忆文章。

## 更新、迁移与卸载

升级后，有新功能的版本会在本机首次打开时介绍变化。可随时关闭，也能从「设置 → 本机 → 本版本新功能」重新查看。

在「设置 → 本机」查看版本，或用 `fastctx update --check` 检查、`fastctx update` 更新。正式版自动更新只选正式版。测试版可更新到后续测试版或更高的正式版。升级旧网络时先更新客户端，再更新中枢。自 1.0.1-beta.33 起，中枢要求客户端至少为 1.0.1-beta.31。

<details>
<summary>从 0.x 迁移或修复多个安装入口</summary>

**不要运行 0.x 的 `fastctx unapply`，它可能删除整个数据目录。** 保留 `.fastctx`，退出仍在使用旧工具的编辑器，安装 1.x。从压缩包安装时，在解压目录先执行 `./fastctx nodes`，Windows 用 `.\fastctx.exe nodes`。

重新打开终端，用 `fastctx --version` 确认。若仍命中旧版，Windows 用 `where.exe fastctx`，其他系统用 `type -a fastctx` 查路径。应用识别出旧入口时可在本机更新页修复终端命令。

迁移保留原权限。原来只允许文件工具时，主动重新接入可能增加命令执行权。用新版 `fastctx apply --target codex --take-back --dry-run` 看差异，确认后再决定。用 `fastctx data legacy` 查旧作业。0.2.4 以前的 GitHub 压缩包需手动安装新版。

</details>

关闭某个登录的工作台，当前轮结束后对话暂停，记录保留。只想撤回接入时，确认正在使用 1.x，运行 `fastctx unapply --target codex --dry-run` 查看，再去掉 `--dry-run`。

卸载应用可在「设置 → 本机」查看清单。命令行先用 `fastctx uninstall plan` 预览，再用 `fastctx uninstall run`。默认保留数据。彻底移除会删除本机托管的中枢数据，先备份并处理网络。另行核对保留下来的配置备份，里面可能有私人信息。npm 入口用 `npm uninstall -g fastctx` 单独移除。

## 源码与许可

从 [工具](crates/fastctx-serve/src/tools.rs)、[执行机](crates/fastctx-hands/src)、[节点](crates/fastctx-node/src)、[中枢](crates/fastctx-hub/src)、[图形界面](gui/src) 或 [终端界面](crates/fastctx-tui/src) 开始阅读。遇到问题可在 [Issues](https://github.com/yc-duan/fastctx/issues) 提供版本、系统和复现步骤，提交日志前请移除凭据和私人内容。

[Apache License 2.0](LICENSE-APACHE) · [NOTICE](NOTICE) · [第三方声明](dist/THIRD_PARTY_LICENSES.md)

感谢 linux.do 社区。
