<p align="center"><img src="docs/readme/mark.png" width="84" alt="Fastctx"></p>

<h1 align="center">Fastctx</h1>

<p align="center">Give your existing agent a shell on the machines you choose.</p>

<p align="center"><a href="#installation-and-updates">Download</a> · <a href="#connect-one-computer">Quick start</a> · <a href="README.zh-CN.md">中文</a> · <a href="LICENSE-APACHE">Apache-2.0</a></p>

You’re talking to Codex on a laptop. Your checkout is on a Linux machine named `builder`. Ask Codex to test it there. With Fastctx’s `run` MCP tool, the agent can write `on builder cargo test`. The process runs on `builder` and the results come back to your conversation.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/hero-dark.png">
  <img src="docs/readme/en/hero-light.png" alt="An agent on a laptop calls run with on builder uname -s and receives Linux" width="100%">
</picture>

**Connect an agent** to use `run` from its usual interface. Start on one machine, then add others for remote commands, file transfers and background jobs. To continue a conversation from a desktop, phone or terminal, turn on the optional [Workbench](#workbench) for that login.

## Connect one computer

Download a 1.x pre-release from [GitHub Releases](https://github.com/yc-duan/fastctx/releases). This guide describes the current source tree. Some features may be newer than the latest download. On Windows, install Git for Windows first.

Open **Agents → Connect** and find the login you want. Choose **Connect** to review the changes, then confirm. Use **Check run** and open a fresh session in your agent.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/agents-dark.png">
  <img src="docs/readme/en/agents-light.png" alt="Agents shows which logins are connected, with a Workbench switch and a Check run action" width="100%">
</picture>

For a CLI-only setup, run these commands for Codex. For Claude Code, substitute `claude` for `codex`.

```bash
fastctx apply --target codex --dry-run
fastctx apply --target codex
fastctx doctor run
fastctx nodes
```

`doctor run` starts the local MCP server, lists its tools and runs a real check command without calling a model. Look up this computer’s name in `nodes`, then ask your agent to run `on MACHINE pwd` with that name. The first line of the result identifies the execution machine.

### What changes on disk

Fastctx registers a local MCP server in the selected login’s configuration. Depending on the host, it may add instructions, adjust output limits, disable the built-in shell or install a plugin. To use a non-default directory, place `--home` after the corresponding `--target`. Review the specific files and permissions in the preview. Once connected, calls to `run` can execute without a separate prompt. The agent can read and modify files with the permissions of the account running the command.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/connect-dark.png">
    <img src="docs/readme/en/connect-light.png" alt="Review proposed file and permission changes before connecting" width="570">
  </picture>
</p>

| Built-in shell after connection | Agents |
|---|---|
| Disabled | Codex, Claude Code, Antigravity (App and CLI), OpenCode, Qwen Code, Cursor, Cline, Zed, Kiro, Auggie, Devin (Desktop and Local), Qoder CLI, Amp |
| Available | GitHub Copilot CLI, Copilot (VS Code), Roo Code (VS Code), Trae, Continue, Claude Desktop, Qoder IDE, ZCode, DeepSeek Harness, Goose |

Fastctx reads local login information to distinguish accounts. Hosts that retain their own tools can still choose them. Fastctx records only work done through Fastctx. Connecting a login leaves the Workbench off until you enable it.

Before disconnecting, check `fastctx --version`. If it shows 0.x, follow **Moving from 0.x or fixing a mixed installation** below first. The old disconnect command can remove the entire data directory. On 1.x, preview with `fastctx unapply --target codex --dry-run` and repeat without `--dry-run`. Fastctx uses the original connection record to restore the settings it changed. It preserves and reports later edits you made. When an upgrade needs to replace a modified Fastctx entry, it keeps a copy first.

## Add another machine

Pick a computer the other devices can reach as your hub. Use **Machines** to create a network on that computer or set up a server over SSH. Ordinary nodes connect out to the hub and need no public IP of their own.

To use the terminal, run the first command on the hub, replacing the example IP and port with a reachable address. Set the administrator password when prompted. Run the second command on the computer you want to join.

```bash
fastctx hub init --name lab --admin owner --public 192.0.2.20:7443 --service
fastctx login 192.0.2.20:7443 owner
```

- If setup was interrupted, add `--resume` to the first command. The network, addresses and administrator must match.
- On a signed-in device, choose **Machines → Add device** or run `fastctx token new owner --hub lab`. Share the code only with the intended device. On another computer, use `fastctx login --token <code>`.
- To install on a Linux server, generate an installation command with `fastctx token new owner --hub lab --for server` and follow its instructions on that server.
- Run `fastctx nodes` on the originating machine and look for the second computer online. Try `fastctx doctor run builder`. Substitute your own names and paths throughout this guide.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/network-dark.png">
  <img src="docs/readme/en/network-light.png" alt="A laptop, desktop and server connected to a hub can transfer files directly when allowed" width="100%">
</picture>

The hub manages accounts and permissions and can see content it relays. Choose a machine and administrator you trust. Sharing a whole machine lets another account work there. Assistance grants access to a selected agent login. Model requests always leave from the machine running the agent, over its own network. Check the permissions and service terms for each account before sharing.

### Scripts your agent can run

The `run` tool accepts Bash. One outer `on` names the starting machine. Each call begins in the target user’s home directory. This example runs tests on `builder` and copies the log back to the laptop, even if the tests fail.

```bash
on builder <<'TASK'
cd /srv/app || exit 1
cargo test >test.log 2>&1
result=$?
fastctx copy /srv/app/test.log laptop:/home/me/test.log || exit 1
exit "$result"
TASK
```

Inside a script, `on` also works in pipelines and process substitutions. Here, the model receives just the diff.

```bash
on laptop <<'TASK'
diff -u /home/me/app.ini <(on builder cat /srv/app/app.ini)
TASK
```

- `fastctx view` reads numbered text, images, PDF pages and Office files. `edit` replaces a matching block and `write` writes an entire file. Use absolute paths, including on Windows, such as `C:/work/app.ini`.
- Windows runs Git Bash. If a native program sees a slash-prefixed argument rewritten as a path, prefix that command with `MSYS_NO_PATHCONV=1`.
- The `wait` parameter defaults to 15 seconds, with a maximum of 600. Set it to zero to return immediately. Unfinished jobs keep running in the background while the execution machine is running. Inspect them with `fastctx w`, wait with `fastctx wait <job>`, or stop one with `fastctx stop <job>`.

## Review changes and manage data

**Activity** groups changed files by conversation or computer. Open a file to see individual changes and available diffs. Fastctx records direct writes and copies. Changes by other programs in a script can appear when Fastctx can compare the relevant Git working trees.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/activity-dark.png">
  <img src="docs/readme/en/activity-light.png" alt="Activity lists files, added and removed lines, and expandable history for each conversation" width="100%">
</picture>

The execution machine keeps job summaries, outcomes and file changes. **The 90-day selector filters the view.** Activity details have no automatic age limit. Deleting a conversation or account clears the records attributable to it. Full command output has a separate policy. By default, temporary logs are eligible for cleanup seven days after delivery. Remote jobs also require confirmation that the conversation’s computer received the complete output. See **Storage & sync** for local space settings.

## Workbench

Enable the Workbench on a Codex, Claude Code or Antigravity CLI login under **Agents**. From a terminal, preview the additional settings and permissions with `fastctx apply --target codex --workbench --dry-run`. Repeat without `--dry-run` to proceed, then run `fastctx ui`.

Under **Conversation settings → Models**, set the model, thinking level and startup mode for new Antigravity chats. Available models and levels come from the login after you open a conversation. Explicit choices take precedence. From a terminal, `fastctx profile --antigravity '{"mode":"plan"}'` replaces your preferences with Plan mode. Pass `'{}'` to clear them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/workbench-dark.png">
  <img src="docs/readme/en/workbench-light.png" alt="An example Workbench conversation about e-book bookmarks, with an illustrated summary and the full plan side by side" width="100%">
</picture>

The Workbench starts official agent programs as needed and reads their Workbench conversations, usage and available limits. A finished background job or a colleague’s reply can wake a conversation. Model calls use the selected login’s allowance. Turning the Workbench off keeps existing conversations and data.

- **Projects and collaboration.** Group conversations and folders across machines in a project. Agents keep a plan for handoffs and can ask other models to help.
- **Commands.** Select a command to see its input and output in a read-only window. Live output follows the latest line until you scroll up to read. Scroll horizontally to see the ends of long lines.
- **Goals.** Use the flag beside the message field or type `/goal`. Open the goal to see progress, pause or resume. For work that takes time, the agent can use a background `run` job.
- **Video and audio.** With the Codex Workbench on, `read_media` extracts frames and sound on the machine holding the file. That machine needs `ffmpeg` and `ffprobe`. The model must support audio to hear the clips. Keep `codex-code-mode-host` with your full Codex installation for Code Mode.

### Working in a terminal

Run `fastctx ui`. Switch pages with `Tab` or a number key. The home page lists recent conversations. Press `n` to start a conversation, then `Tab` to choose a login, project, computers and attachments. In the login picker, `Tab` switches between Codex, Claude Code and Antigravity. A wide terminal shows the login directory and available quota readings on the right.

In a conversation, press `↑` to browse the transcript and `Enter` on a command. Use `Tab` to switch between input, the full retained log and the text returned to the model. Pan with `←` and `→`, search with `/`, move between matches with `n` and `N`, jump to a line with `:` and follow the end with `G`. Press `Esc` to return to the same item.

| Task | Example |
|---|---|
| Attach two local files | `fastctx talk --file notes.txt --file chart.png codex-72bc@builder "Check the chart"` |
| Inspect and reorder queued messages | `fastctx conversation queue codex-72bc@builder --json`, then append `--move ID --before OTHER_ID` |
| List files changed in the conversation | `fastctx conversation files codex-72bc@builder` |
| Read the last 30 lines and follow new output | `fastctx output j-ab12cd@builder --tail 30 --follow` |
| Check pending delivery notices | `fastctx conversation notices codex-72bc@builder` |
| Read a plan and save against its version | `fastctx plan read codex-72bc@builder --json`, then `fastctx plan write codex-72bc@builder --expected 42 --file plan.md` |
| Set a goal and inspect its decisions | `fastctx goal --of codex-72bc@builder set "Check the chart"` and `fastctx goal --of codex-72bc@builder history` |
| Inspect recent changes and the first citation | `fastctx memory activity --all --changes` and `fastctx memory search '#p42' --source 1` |

Use your actual IDs, machine names and revision numbers. If the plan changed, read it again and merge your edits. If delivery to an existing conversation is unconfirmed, check the conversation first. To retry on the original computer, repeat the same message and files in the same order with the `--request-id` from the error. For a new message, use a new ID or let Fastctx generate one.

Failed jobs still report their exit status. If a computer’s registration is removed and the result cannot arrive, an idle conversation receives the notice with its next turn. A goal waiting for that job gets an immediate notification.

### Plan summaries and goal reviews

Open **Conversation settings → Goals & plans**. You can also use the side panel at the top right of a conversation, or **⋯ → Overview** on a phone. **Plan summaries and goal reviews are both off by default. Each applies across your account on this network.** Each has its own choice of computer, Workbench login, model and reasoning effort. Choose Codex or Antigravity. Codex also supports third-party providers configured in that login. Your chosen computer sends the relevant material to the model provider using that login’s allowance.

- Enable **Plan summary**. Starting with the next saved revision, the plan agent summarizes progress and next steps in up to five lines. Turn off **Draw illustrations** for text only, with no drawing requests. Otherwise, it can reuse the illustration or add a new one after the text appears. Each finished summary appears at its publication time in the conversation. An illustration added later updates that card in place. Long plans, drawings and corrections can take additional model calls.
- Under **Goal**, enable **Goal review**. If work stops unexpectedly or the agent reports a blocker, the reviewer checks the goal, the plan if available and recent work for a next step. You and the agent can pause and resume the goal. A pause takes effect without review. Goals work with both reviews and memory turned off.

Each conversation has its own summary context. Edits close together can reuse the summary thread. Each revision supplies the updated plan. If the steps change but the work has the same focus, an illustration in progress can finish on the latest card.

In a terminal, see `fastctx plan summary configure --help` and `fastctx goal reviewer --help`. When configuring summaries, use `--illustrations off` for text only or `--illustrations on` to allow drawings. Omitting the flag keeps your previous choice. The first setup defaults to illustrations.

### Memory

Memory is off by default. In the Workbench sidebar, open **Memory**. Choose a computer you own, a Workbench login, one of its models and a reasoning effort if supported. Migration, ongoing work and replies to your messages use that login’s allowance. You can keep working while the selected computer is offline.

**If you have classic notes, choose whether to migrate.** You can keep using classic notes or leave both features off. **Start migration** makes the switch permanent. The originals remain available for export. Other project members make their own choice. New accounts without classic notes see only memory.

One organizer handles the migration. It chooses how to review the notes, combine topics and revise articles. Plans are excluded. Open the chat on the migration page to give the organizer guidance. You can pause and resume without losing saved articles. Once the organizer marks the assignment complete, regular processing starts and your workbench agents can consult memory.

Personal work and each project have separate memory agents. **Memory agents** shows who is working. Open a card to talk to an agent, even when it is idle. Notifications point to changed conversations. Agents can search earlier and current private Workbench conversations for your messages, public progress updates and final replies. They can look up the current plan on demand. They do not receive an archive of plan revisions.

**The selected computer sends the text it retrieves to the model provider.** Assisted conversations, computers shared with another account, tool calls, command output, internal reasoning and attachment contents are excluded. Messages may quote files or command results.

- Choose the default memory agent in **Settings**. Each project can override its computer, login, model and effort independently or inherit the default again. Choose Codex or Antigravity. For archive tasks, use an Antigravity login with only Fastctx enabled in the global MCP settings. The selected agent can consult private Workbench material available to this account.
- Select the shield above the input in a new chat, or use `fastctx talk --open codex --private`, to exclude that conversation from memory intake. Its agent can consult existing memories. This option leaves conversation history, sync, plan summaries and goal reviews unchanged.
- The main agent receives the personal introduction and the full directory of personal and current project articles. Locate the Markdown folder with `fastctx memory files` and search with `rg`. Direct file edits sync automatically. Delete articles in the Archive or use `fastctx memory delete`. Send a useful finding to the memory agent with `fastctx memory note "a finding"`.
- Run `fastctx memory search` to browse, add keywords to search the text or use `--page 2` to continue. From a Workbench chat use `fastctx memory search '#p42'` for personal articles or `'#t42'` for project articles. Lookups make no model calls.
- **Dream** is off by default. Choose a separate login, local time and interval in days. Once all memory agents are idle it reviews all archives and revises, merges or removes existing articles. A later due time supersedes a pending one. New messages wait until Dream finishes.
- Check `fastctx memory status` and `fastctx memory logins`. See `fastctx memory configure --help` and `fastctx memory dream --help`. Use `fastctx memory organizer` to read the chat, `--project NAME` to select a project and `--send "message"` to write to the agent.
- Articles are independent of the original chats. Upgrading an enabled archive preserves article IDs and text. The selected agent repairs missing or overlong headings. Organizers can make mistakes. You can edit or remove any article. Disabling memory retains the archive and stops automatic organization and agent access.

### Storage & sync

A file uploaded from a computer stays there by default. You can choose another computer you own as the storage destination. Phones upload to a storage computer. Devices transfer directly when allowed and reachable, otherwise the hub can relay the transfer. A change of default applies to future uploads. You can move existing originals separately.

Choose on-demand, recent or full conversation history on each device, or designate a computer to keep all readable history. Plans and notes sync automatically. Attachments stay on their storage computers. **Deleting the last conversation that uses a file also releases its original.** Mark it to keep separately or save a copy outside Fastctx first. To free local disk space, use cache cleanup.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/storage-dark.png">
  <img src="docs/readme/en/storage-light.png" alt="Choose the location of originals, history coverage and local space settings" width="100%">
</picture>

| Task | Example |
|---|---|
| Review storage preferences and originals | `fastctx data storage` and `fastctx data storage files` |
| Export project material or current notes | `fastctx project export --out project.zip` and `fastctx history export --out notes.zip` |
| Inspect automatic memory and export personal entries | `fastctx memory status` and `fastctx memory export memory.json` |
| Export visible model calls | `fastctx agent calls builder --agent codex --home /home/me/.codex --csv calls.csv` |
| Inspect this computer | `fastctx doctor report --out report.json` |
| Explore the CLI | `fastctx --help` and `fastctx <command> --help` |

## Installation and updates

Download the app or the standalone CLI from [GitHub Releases](https://github.com/yc-duan/fastctx/releases). Beta releases are GitHub pre-releases only. Stable releases publish to npm as both `fastctx` and `codex-fastctx`. Both provide the `fastctx` command, so install just one. The 0.2.x versions on npm provide the earlier toolset.

| Platform | App | 1.x beta CLI archive |
|---|---|---|
| Windows x64 | `_x64-setup.exe` | `fastctx-x86_64-pc-windows-msvc.zip` |
| Windows ARM64 | `_arm64-setup.exe` | Can run the x64 archive |
| macOS, Apple silicon | `_aarch64.dmg` | `fastctx-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `_x64.dmg` | `fastctx-x86_64-apple-darwin.tar.gz` |
| Linux x86_64 | `.AppImage` or `.deb` | `fastctx-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | — | `fastctx-aarch64-unknown-linux-gnu.tar.gz` |
| Android | Choose the matching APK or `_universal.apk` | — |

Match the app filename by suffix. Check the CLI archive against the release’s `SHA256SUMS`, extract it and add the program directory to `PATH`. On Windows, keep the signature beside the executable. The macOS packages are not notarized. Verify the download source before opening them.

Downloads start with GitHub. Starting with beta.33, sustained slow progress can also start a transfer from a hub that distributes updates. The first complete package with a valid signature wins. A hub allows time for active transfers before restarting. Clients can resume an interrupted transfer from the same hub.

**Before upgrading the hub**, update computers and phones to 1.0.1-beta.31 or later. Starting with beta.33 the hub declines connections from older clients without removing their membership. Devices that cannot reach GitHub should update through the old hub first. Devices returning from offline can install a current release locally and reconnect. The network’s advisory version setting does not change this minimum.

Use `fastctx update --check` to see newer releases on your channel, `fastctx update` to install one, or `fastctx update --auto on` to enable automatic updates. Users of the 0.2.4–0.2.6 GitHub archives can use the old updater once a stable release is available. If you installed an earlier archive, install the new version directly and keep your existing data directory. To try a beta, download it from GitHub and use the new version to migrate. **Do not run `fastctx unapply` from 0.x.** It can remove the entire `.fastctx` directory, including data already written by newer versions.

### Moving from 0.x or fixing a mixed installation

1. Keep your data directory. Close editors still using the old tools, then install and open the new app. With the standalone CLI, run `./fastctx nodes` from the extracted directory or `.\fastctx.exe nodes` on Windows. This runs the new program even if the terminal still finds the old one.
2. If the app reports another copy of `fastctx`, choose **Updates…** on the Version row in Settings → This device. If Fastctx recognizes a legacy command, choose **Repair terminal command** next to Local service. Reopen your terminal and editor and check `fastctx --version`. If the terminal still starts another program, use `where.exe fastctx` on Windows or `type -a fastctx` on macOS and Linux. Put the new directory first on the search path.
3. Automatic migration preserves a files-only integration. An explicit **Connect** or **Update** can grant access to `run`. Review the changes under **Agents → Connect**. To preview recovery of an edited Codex configuration, run `fastctx apply --target codex --take-back --dry-run` with the new CLI. Remove `--dry-run` only if you want to connect the login with command execution enabled. Fastctx backs up the edited 0.x registration, settings and instructions under `kept` in the data directory. A same-named entry belonging to another program stays untouched.
4. Find retained jobs in **Settings → This device → 0.x jobs** or run `fastctx data legacy`. Use `fastctx data legacy JOB --output NEW_FILE` to save the output. Partial output is marked.

### Uninstalling

**To uninstall the app**, review the removal list under **Settings**. The CLI equivalents are `fastctx uninstall plan` to preview and `fastctx uninstall run` to proceed. Both retain data by default. Include `--everything` in both commands for full removal. This also deletes any hub hosted on that computer. Move the hub and save anything you need first. Backups of your edited agent settings can contain private information. The removal list identifies those backups for you to review separately. Remove npm-managed entry points separately with npm.

## Source and license

Start with the [agent tools](crates/fastctx-serve/src/tools.rs), [shell and file operations](crates/fastctx-hands/src), [node](crates/fastctx-node/src), [hub](crates/fastctx-hub/src), [GUI](gui/src) or [terminal UI](crates/fastctx-tui/src). Fastctx 1.x is in beta. Boot services on macOS and ARM64 still need physical-device verification.

Released under the [Apache License 2.0](LICENSE-APACHE). See [NOTICE](NOTICE) and [third-party licenses](dist/THIRD_PARTY_LICENSES.md). Thanks to the linux.do community.
