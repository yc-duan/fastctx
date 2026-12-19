<p align="center"><img src="docs/readme/mark.png" width="84" alt="Fastctx"></p>

<h1 align="center">Fastctx</h1>

<p align="center">让你已经在用的智能体，在你指定的机器上工作。</p>

<p align="center"><a href="#安装与更新">安装</a> · <a href="#先接入一台电脑">快速上手</a> · <a href="README.md">English</a> · <a href="LICENSE-APACHE">Apache-2.0</a></p>

你在笔记本上和 Codex 说话，代码在另一台 Linux 机器 `builder` 上。让它去那里跑测试，它可以调用 Fastctx 提供的 MCP 工具 `run`，把命令写成 `on builder cargo test`。程序在 `builder` 上执行，结果回到原来的对话。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/hero-dark.png">
  <img src="docs/readme/zh/hero-light.png" alt="笔记本上的智能体调用 run，在 builder 上执行 uname -s，拿到 Linux" width="100%">
</picture>

**只接入**就可以在原来的智能体里用 `run`。单机可用，连起几台机器后还能跨机读写、复制和跑后台作业。需要在桌面、手机或终端里继续同一段对话时，再给相应的登录打开[工作台](#工作台)。

## 先接入一台电脑

从 [GitHub Releases](https://github.com/yc-duan/fastctx/releases) 下载 1.x 测试版。本文介绍当前源码，已发布的版本可能缺少部分功能。使用 Windows 请先安装 Git for Windows。

打开 **智能体 → 接入**，找到要用的登录。点「接入」会先显示改动预览。确认后，点「检查 run」验证，再在原来的智能体里新开一段对话。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/agents-dark.png">
  <img src="docs/readme/zh/agents-light.png" alt="智能体页按电脑和登录列出接入状态、工作台开关和检查 run 的入口" width="100%">
</picture>

只安装命令行也可以。下面以 Codex 为例，换成 `claude` 即可接入 Claude Code。

```bash
fastctx apply --target codex --dry-run
fastctx apply --target codex
fastctx doctor run
fastctx nodes
```

`doctor run` 会启动本机的 MCP 服务、列出工具、实际跑一条检查命令。检查本身不向模型厂商发请求。用 `nodes` 找到这台机器的名字，再请智能体用 `run` 运行 `on 机器名 pwd`，确认结果的首行写着预期的机器。

### 接入会改什么

Fastctx 按登录目录登记自己的 MCP 服务。依据智能体支持的配置，还会写一段工具说明、调整输出上限、停用自带 shell，或安装插件。指定非默认目录时，把 `--home` 放在对应的 `--target` 后面。请在预览里核对具体文件、改动和权限。接入后，`run` 调用可以免去逐次确认。智能体能以命令执行账号的权限读写文件。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/connect-dark.png">
    <img src="docs/readme/zh/connect-light.png" alt="接入前可逐项检查文件改动和权限" width="570">
  </picture>
</p>

| 接入后自带的 shell | 智能体 |
|---|---|
| 停用 | Codex、Claude Code、Antigravity（App 与 CLI）、OpenCode、Qwen Code、Cursor、Cline、Zed、Kiro、Auggie、Devin（Desktop 与 Local）、Qoder CLI、Amp |
| 保留 | GitHub Copilot CLI、Copilot（VS Code）、Roo Code（VS Code）、Trae、Continue、Claude Desktop、Qoder IDE、ZCode、DeepSeek Harness、Goose |

只接入时，Fastctx 读取本机登录信息来区分目录。原生工具仍可用的智能体可能自行选用它们，只有经 Fastctx 做的操作进入 Fastctx 的记录。接入不会自动开启工作台。

撤回前用 `fastctx --version` 确认正在运行 1.x。若显示 0.x，先按下文「从 0.x 升级或恢复混装」迁移，旧版撤回可能删除整个数据目录。确认版本后，先看 `fastctx unapply --target codex --dry-run`，再去掉 `--dry-run` 执行。Fastctx 按接入记录撤回自己写入的内容，已被你另行修改的部分会保留并说明。更新时如果需要改回被别的程序修改的接入项，会先保存副本。

## 在第二台机器上工作

选一台其他设备都能连到的电脑作为中枢。打开「机器」页，在这台电脑上新建网络，也可以从应用经 SSH 在服务器上建。普通节点主动连向中枢，无需各自拥有公网地址。

用终端建网时，在中枢机器上运行第一行，将示例地址换成实际可达的 IP 和端口。按提示设置管理员密码。在要加入的电脑上运行第二行并登录。

```bash
fastctx hub init --name lab --admin owner --public 192.0.2.20:7443 --service
fastctx login 192.0.2.20:7443 owner
```

- 建网中途停下时，可以给第一行加 `--resume`。只有网络、地址和管理员相符时才能继续。
- 在已登录的设备上点「机器 → 添加设备」或运行 `fastctx token new owner --hub lab` 生成入网码。另一台电脑可用 `fastctx login --token <入网码>`。把入网码只交给目标设备。
- 想装到一台 Linux 服务器，可用 `fastctx token new owner --hub lab --for server` 生成安装命令，按提示在那台机器上执行。
- 在发起操作的电脑上运行 `fastctx nodes`，确认第二台在线，再试 `fastctx doctor run builder`。下文中的机器名和路径都要换成你的。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/network-dark.png">
  <img src="docs/readme/zh/network-light.png" alt="笔记本、台式机和服务器加入同一网络，权限允许的设备可以直接传文件" width="100%">
</picture>

中枢管理网络、账号和权限，可以看到经它转发的内容。请选择你信任的机器和管理员。整机共享让对方在那台电脑上工作，协助只提供选定登录的能力。每次向模型厂商发请求的都是运行智能体的那台机器，走它自己的网络。使用共享或协助前，请确认机器、账号和服务条款允许这种用途。

### 写给智能体的脚本

`run` 接收一段 Bash 脚本，开头用一个 `on` 指定起点。每次调用从目标用户的家目录开始。下面让智能体在 `builder` 上运行测试，并把日志复制回笔记本，测试失败时也能取回日志。

```bash
on builder <<'TASK'
cd /srv/app || exit 1
cargo test >test.log 2>&1
result=$?
fastctx copy /srv/app/test.log laptop:/home/me/test.log || exit 1
exit "$result"
TASK
```

脚本里面可以继续用 `on`。管道直接传递数据，下面只有比较结果需要回到模型。

```bash
on laptop <<'TASK'
diff -u /home/me/app.ini <(on builder cat /srv/app/app.ini)
TASK
```

- `fastctx view` 可以看带行号的文本、图片、PDF 页面和 Office 文件。`edit` 替换指定块，`write` 写整份。文件命令使用绝对路径。Windows 路径可写成 `C:/work/app.ini`。
- Windows 用 Git Bash。原生程序接收以 `/` 开头的参数时，若被自动改写成路径，可对这条命令用 `MSYS_NO_PATHCONV=1`。
- `run` 的 `wait` 参数默认 15 秒，最长 600 秒，设成 0 立即转后台。时间到仍在运行的作业会继续，前提是执行机还在工作。用 `fastctx w` 查看，`fastctx wait <作业号>` 等待，`fastctx stop <作业号>` 停止。

## 看改动和管理数据

打开「活动」看智能体改过的文件，按对话或电脑分组，展开文件查看每次改动和保留下来的差异。直接写入和复制会记账。普通脚本中其他程序改的文件，能在相关 Git 仓库比较出来时才会出现。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/activity-dark.png">
  <img src="docs/readme/zh/activity-light.png" alt="活动页按对话列出文件改动、增删行数和可展开的历史" width="100%">
</picture>

执行机保存作业摘要、结果和改动明细。**90 天是活动页的筛选范围。** 明细没有按天自动清除的期限，删除相应会话或账号时清理可归属的记录。完整命令输出单独管理。执行机默认在回答送达七天后检查能否清理临时日志，跨机时还需确认会话所在机器收齐。可在「存储与同步 → 本机空间」调整。

## 工作台

要在 Fastctx 里和智能体对话，在「智能体」页为一个 Codex、Claude Code 或 Antigravity CLI 登录打开工作台。终端用户可用 `fastctx apply --target codex --workbench --dry-run` 先看增加的配置和权限，确认后去掉 `--dry-run` 执行，再运行 `fastctx ui`。

在「对话设置 → 模型」里可以为 Antigravity 新对话选择默认模型、思考强度和启动模式。模型和强度以登录实际提供的选项为准，首次开过对话后可见。单次选择优先。命令行用 `fastctx profile --antigravity '{"mode":"plan"}'` 将偏好设为计划模式，传 `'{}'` 清空偏好。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/workbench-dark.png">
  <img src="docs/readme/zh/workbench-light.png" alt="工作台里的阅读器示例。对话中有一张图文概览，右侧是完整计划。" width="100%">
</picture>

工作台会按需启动官方程序、读取这些对话和宿主提供的额度与用量。后台作业完成或同事交回答复时，对话可以继续工作。模型调用使用所选登录的额度。关闭工作台会保留现有对话和数据。

- **项目与协作**　把跨电脑的文件夹和对话归在同一个项目里。主代理在计划中保留交接材料，也可以请其他模型参与。
- **命令**　点开命令可以在只读窗口里查看输入和输出。运行中的输出会跟到最新一行，向上滚动可停在原处阅读。长行可以横向滚动。
- **目标**　点输入框旁的小旗或输入 `/goal` 设定目标。在目标页查看进展、暂停或继续。需要等命令完成时，可以让智能体用后台 `run`。
- **音视频**　开启 Codex 工作台后，`read_media` 能在文件所在机器用 `ffmpeg` 和 `ffprobe` 取画面和声音。音频还需模型支持。使用 Code Mode 时，请保留完整 Codex 安装中的 `codex-code-mode-host`。

### 在终端工作

运行 `fastctx ui`，用 `Tab` 或数字键切换页面。首页可以回到最近的对话。按 `n` 开新对话，按 `Tab` 选登录、项目、机器和附件。选择登录时再按 `Tab` 切换 Codex、Claude Code 和 Antigravity。宽屏右侧列出登录目录和可用的额度读数。

在对话里按 `↑` 进入记录，选中命令按 `Enter`。用 `Tab` 切换输入、留存的完整输出和当时返回给模型的文字。`←` `→` 横移，`/` 搜索，`n` 和 `N` 跳到下一处和上一处，`:` 按行号跳转，`G` 回到末尾继续跟随。`Esc` 回到原位置。

| 要做的事 | 命令行示例 |
|---|---|
| 附上两个本地文件 | `fastctx talk --file notes.txt --file chart.png codex-72bc@builder "核对图表"` |
| 查看队列、调整先后 | `fastctx conversation queue codex-72bc@builder --json`，再加 `--move ID --before OTHER_ID` |
| 查看这段对话改了哪些文件 | `fastctx conversation files codex-72bc@builder` |
| 看后台命令最后 30 行，接着跟随 | `fastctx output j-ab12cd@builder --tail 30 --follow` |
| 查等待交给对话的远端通知 | `fastctx conversation notices codex-72bc@builder` |
| 读取计划版本，按版本写入 | `fastctx plan read codex-72bc@builder --json`，再用 `fastctx plan write codex-72bc@builder --expected 42 --file plan.md` |
| 设定目标、查决策记录 | `fastctx goal --of codex-72bc@builder set "核对图表"`、`fastctx goal --of codex-72bc@builder history` |
| 查近期整理与第一处引文 | `fastctx memory activity --all --changes`、`fastctx memory search '#p42' --source 1` |

把示例里的编号、机器名和版本号换成实际值。计划已有更新时，重新读取再合并。给已有对话发消息时，若提示送达未确认，先查看对话。确认需要重试时，在原电脑用同一条命令和提示里的 `--request-id`，保留原文字和文件顺序。新消息用新编号，或省略编号自动生成。

执行失败的作业仍会报告退出结果。执行机的登记被移除，导致结果无法送达时，空闲对话保留通知，下次开口时一起收到。正在等待这项作业的目标会立即收到提醒。

### 计划概览与目标复核

在「对话设置 → 目标与计划」里配置这两项。也可以在对话右上角打开侧面板，手机上点「⋯ → 概览」。**计划概览和目标复核都默认关闭，开启后分别适用于当前网络账号下的对话。** 每项单独选择自己的电脑、已开工作台的登录、型号和推理强度。可选 Codex 或 Antigravity，Codex 支持登录中配置的第三方 API 模型。所选电脑会把相应材料发给模型服务商，使用该登录的额度。

- 开启「计划概览」后，从下次保存计划起，计划智能体会用最多五个步骤概括进度和接下来的安排。关掉「绘制插图」就只生成文字，省去绘图请求。需要插图时，可以沿用原图，或在文字就位后补上新图。概览写完后按完成时间插入对话，旧卡留在原处。稍后画好的插图会补到同一张卡上。长计划分段阅读、绘图和修正会增加用量。
- 在「目标」里开启「目标复核」。工作意外停下或智能体提出阻碍时，复核智能体会查看目标、可用的计划和近期工作记录，判断还能做什么。你和智能体都可以暂停或恢复目标。暂停直接生效，无需复核。设置目标无需启用复核或记忆。

每个对话的概览由单独的上下文处理。短时间内连续修改时可以沿用提炼线程，每次都提供新版计划。改了步骤但还在做同一件事时，也能沿用正在绘制的插图。

终端里用 `fastctx plan summary configure --help` 和 `fastctx goal reviewer --help` 查看选项。配置计划概览时，`--illustrations off` 只生成文字，`--illustrations on` 允许绘制插图。省略时保留已有选择，首次配置默认配图。

### 记忆

记忆默认关闭。在工作台侧栏打开「记忆」，选择自己的电脑、已开启工作台的登录、该登录提供的型号和可选的推理强度。迁移、日常整理和回复你的消息都会使用所选登录的额度。整理电脑离线时，前台对话可以继续。

**已有经典笔记时，由你决定是否迁移。** 可以继续用经典笔记，也可以两项都关。点「开始迁移」后无法切回经典笔记，原件保留，可单独导出。其他项目成员各自选择。没有使用过经典笔记的新账号只看到记忆。

整理器把迁移当作一个完整任务，自行查阅经典笔记、合并主题和修订文章。迁移不包含计划。你可以在迁移页进入对话、告诉它哪些内容值得保留，也可以暂停后再继续。已保存的文章会保留。整理器确认完成后才启用日常整理，并向主智能体提供记忆。

日常整理按个人和项目分开。在「记忆智能体」里可以查看谁在工作，点卡片进入对话，空闲时也能发消息。新消息和回复会提示智能体哪些对话有变化。它可以按需检索你以前和现在的私人工作台对话，阅读你的原话、公开进度和最终答复，临时查阅当前计划。不会把历史计划逐版交给智能体。

**所选电脑会把查阅的文字发给模型服务商。** 协助对话、共享给其他账号的电脑、工具调用、命令输出、内部推理和附件原件不参与。对话文字本身可能引用文件和命令结果。

- 在「设置」里选择默认记忆智能体。项目可以单独选择电脑、登录、模型和强度，也可以恢复默认。可以选择工作台上的 Codex 或 Antigravity。使用 Antigravity 整理档案时，登录中的全局 MCP 只启用 Fastctx。所选模型可以查阅本账号有权使用的私人工作台材料。
- 在新对话中点输入框上方的盾牌，或用 `fastctx talk --open codex --private`，让本次会话退出记忆整理。主智能体照常查阅档案。隐私选项不影响对话记录、文件同步、计划概览或目标复核。
- 主智能体收到个人介绍、个人和当前项目的完整篇名与描述。用 `fastctx memory files` 找到本机 Markdown 目录，用 `rg` 检索。直接编辑文件会自动同步，删篇请用记忆页或 `fastctx memory delete`。也可用 `fastctx memory note "一项进展"` 向记忆智能体提交建议。
- `fastctx memory search` 浏览目录，追加关键词查正文或用 `--page 2` 翻页。工作台对话还可用 `fastctx memory search '#p42'` 读个人文章，用 `'#t42'` 读项目文章。查询不调用模型。
- 「Dream」默认关闭，单独选择工作台登录、当地执行时间和间隔天数。它在记忆智能体都空闲时整理全部档案，只改写、合并和删减已有文章。等待期间跨过下一个计划点会跳过较早一次。整理期间的新消息会在结束后处理。
- 使用 `fastctx memory status`、`fastctx memory logins` 核对配置。用 `fastctx memory configure --help`、`fastctx memory dream --help` 查看设置。用 `fastctx memory organizer` 读对话，追加 `--project NAME` 选项目，追加 `--send "消息"` 发消息。
- 文章独立于原对话。旧档案启用后自动转为新格式，保留正文和篇号，所选智能体会补齐缺失或过长的篇名和描述。整理结果可能有误，可以直接修订或删除。关闭记忆会保留档案，停止自动整理和智能体查阅。

### 存储与同步

电脑发送的文件原件默认留在发送电脑，也可指定自有电脑保存。手机直接上传到选定的存储电脑。获准且能连通时设备间直传，必要时经中枢转发。更改默认位置影响之后的上传，已有原件可以单独移动。

每台设备可以按需读对话、保留近期或全部历史，也可以指定一台电脑长期保留全部可读历史。记忆、笔记和计划按各自的权限自动同步，附件原件不会随历史复制到所有设备。**删除最后一段引用某份原件的对话时，原件也会被回收。** 需要留用的先选「单独保留」，或另存到 Fastctx 之外。只想腾出本机空间时用清理缓存。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/zh/storage-dark.png">
  <img src="docs/readme/zh/storage-light.png" alt="设置原件位置、对话历史范围与本机空间" width="100%">
</picture>

| 要做的事 | 命令行示例 |
|---|---|
| 看存储设置、列出文件原件 | `fastctx data storage`、`fastctx data storage files` |
| 导出项目资料或当前笔记 | `fastctx project export --out project.zip`、`fastctx history export --out notes.zip` |
| 查自动记忆、导出个人条目 | `fastctx memory status`、`fastctx memory export memory.json` |
| 导出可见调用明细 | `fastctx agent calls builder --agent codex --home /home/me/.codex --csv calls.csv` |
| 诊断本机 | `fastctx doctor report --out report.json` |
| 查全部命令 | `fastctx --help`、`fastctx <命令> --help` |

## 安装与更新

应用和命令行可独立下载，见 [GitHub Releases](https://github.com/yc-duan/fastctx/releases)。测试版只在 GitHub 预发布。正式版才同步到 npm 的 `fastctx` 和 `codex-fastctx`，两者都提供 `fastctx` 命令，选一个安装即可。npm 上的 0.2.x 是旧版工具集。

| 平台 | 应用 | 1.x 测试版命令行压缩包 |
|---|---|---|
| Windows x64 | `_x64-setup.exe` | `fastctx-x86_64-pc-windows-msvc.zip` |
| Windows ARM64 | `_arm64-setup.exe` | 可运行 x64 版 |
| macOS Apple 芯片 | `_aarch64.dmg` | `fastctx-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `_x64.dmg` | `fastctx-x86_64-apple-darwin.tar.gz` |
| Linux x86_64 | `.AppImage` 或 `.deb` | `fastctx-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | — | `fastctx-aarch64-unknown-linux-gnu.tar.gz` |
| Android | `_arm64-v8a.apk` 等，无法确认架构时选 `_universal.apk` | — |

应用列按文件名后缀选。命令行压缩包可对照同版 `SHA256SUMS` 校验，解压后把程序所在目录加入 `PATH`。Windows 请保留旁边的签名文件。macOS 安装包未经公证，请先核实下载来源。

安装包优先从 GitHub 下载。使用 beta.33 及以后版本取包时，即使直连仍有进度，持续过慢也会同时向支持分发的中枢取包。先完成且验签通过的一份生效。中枢换版前会给传输留出时间，意外断开时客户端可从同一中枢续传。

**中枢升级前**，先把电脑和手机更新到 1.0.1-beta.31 或更高。自 beta.33 起，中枢拒绝更早的客户端连接，已有成员身份仍保留。无法访问 GitHub 的设备请趁旧中枢还在线时先升级。离线设备回来后可在本机安装新版再连接。更新页中的版本提醒不改变这条下限。

用 `fastctx update --check` 查看当前通道的新版本，用 `fastctx update` 更新。`fastctx update --auto on` 开启自动更新。从 GitHub 压缩包安装的 0.2.4–0.2.6 可在正式版发布后用原升级器更新。早于 0.2.4 的压缩包用户请直接安装新版本，保留数据目录。要试用测试版，请从 GitHub 下载并用新版本处理迁移。**不要运行 0.x 的 `fastctx unapply`**，它可能移除整个 `.fastctx` 目录，包括新版已经保存的数据。

### 从 0.x 升级或恢复混装

1. 保留旧数据目录。关闭仍在使用旧工具的编辑器，安装并打开新版应用。只用命令行时，在刚解压的目录运行 `./fastctx nodes`，Windows 用 `.\fastctx.exe nodes`。这样即使终端还记着旧入口，也能先运行新版。
2. 若提示「使用的是另一份 fastctx」，打开「设置 → 本机 → 版本 → 更新…」。识别出旧入口时，在「本机服务」旁选「修复终端命令」。重新打开终端和编辑器，运行 `fastctx --version` 核对。若终端仍选中其他程序，Windows 用 `where.exe fastctx`，macOS 或 Linux 用 `type -a fastctx` 查看实际路径，将新版目录放在前面。
3. 只启用过文件工具的登录，自动迁移后仍只提供文件工具。主动接入或更新接入可能会授予 `run` 命令权限。配置改过时，请在「智能体 → 接入」里核对差异。命令行可用新版 `fastctx apply --target codex --take-back --dry-run` 预览，只有同意开启命令执行时才去掉 `--dry-run` 执行。接管手改过的旧版登记前，Fastctx 会把原配置、说明和登记备份到数据目录的 `kept` 下。其他程序占用同名配置时保留原状。
4. 在「设置 → 本机 → 旧版作业」查看保留的作业，或用 `fastctx data legacy` 列出记录。运行 `fastctx data legacy 作业标识 --output 新文件` 另存输出。只有部分内容时会明确提示。

### 卸载

**卸载应用**可在「设置 → 本机」查看清单，选择保留数据或彻底移除。命令行用 `fastctx uninstall plan` 预览，`fastctx uninstall run` 执行。两条命令都加 `--everything` 才对应彻底移除。彻底移除会连同本机托管的中枢数据一起删除，请先处理该网络和需要保留的资料。接入更新前留存的个人设置备份可能包含私人信息，卸载时会列出并保留，请单独核对。npm 安装的入口需另用 npm 移除。

## 源码和许可

从 [工具入口](crates/fastctx-serve/src/tools.rs)、[跨机脚本](crates/fastctx-hands/src)、[节点](crates/fastctx-node/src)、[中枢](crates/fastctx-hub/src)、[图形界面](gui/src) 或 [终端](crates/fastctx-tui/src) 开始阅读。1.x 仍在测试，macOS 与 ARM64 的开机服务缺少真机验证。

采用 [Apache License 2.0](LICENSE-APACHE)。另见 [NOTICE](NOTICE) 和 [第三方声明](dist/THIRD_PARTY_LICENSES.md)。感谢 linux.do 社区。
