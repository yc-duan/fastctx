<p align="center"><img src="docs/readme/mark.png" width="76" alt=""></p>
<h1 align="center">Fastctx</h1>
<p align="center"><strong>One world, many machines.</strong></p>
<p align="center">Give your agents access to your computers. Pick up the same conversation on any of your devices.</p>
<p align="center"><a href="#install">Install</a> · <a href="#start-a-conversation">Quick start</a> · <a href="#connect-a-second-machine">Add a machine</a> · <a href="#data-and-permissions">Data and permissions</a> · <a href="README.zh-CN.md">简体中文</a></p>

Start a conversation with Codex on your laptop. Ask it to reproduce a bug on a Linux server and check the fix on Windows. On your way out, open the conversation on your phone, check the test output and add “Keep the failing sample.”

Fastctx connects the agents, files and machines you already use. Stay in your editor or agent CLI, or work from the Fastctx desktop, Android and terminal interfaces. Start on a single computer. When you need a second one, connect your devices through a hub you host.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/workbench-dark.png">
  <img src="docs/readme/en/workbench-light.png" width="100%" alt="A Workbench conversation with projects on the left and an editable plan on the right">
</picture>

## Install

Install and sign in to your agent’s official application or CLI on the computer where it will run. Fastctx uses your existing login and model allowance. Windows machines that run commands need Git Bash from [Git for Windows](https://gitforwindows.org/).

### Desktop and Android

Choose a **1.x** build on [GitHub Releases](https://github.com/yc-duan/fastctx/releases) and expand Assets. Desktop downloads include the command-line program. The Android app joins an existing network and uses agents running on your computers.

| Device | Download |
| --- | --- |
| Windows | `_x64-setup.exe` for Intel or AMD, `_arm64-setup.exe` for Arm |
| macOS | `_aarch64.dmg` for Apple silicon, `_x64.dmg` for Intel. Check the source before opening these unnotarized builds |
| Linux x86_64 | `.AppImage` or `.deb` |
| Android | `_arm64-v8a.apk` for most 64-bit Arm phones, `_universal.apk` if unsure |

### VS Code

On desktop VS Code 1.106 or later, install just the extension. **No separate Fastctx app or CLI is required.** Search Extensions for `@id:Fastctx.fastctx` and select the pre-release. For offline installation, choose the GitHub release’s `.vsix` for your local OS and CPU, then **Install from VSIX…**.

In a trusted workspace, click the **Fastctx** icon in a file's title bar or run **Fastctx: Open Fastctx**. Connect an agent or join your network in the sidebar. Drag to resize it, or use **Open in Editor** in its title bar to open the current page in an editor tab. Both use the same Fastctx interface.

Opening a VS Code folder never selects a Fastctx project or limits a conversation to that folder. Choose projects and machines in Fastctx as usual. Right-click an Explorer path or a selection in the editor to review it before adding it to a draft. Nothing is sent automatically. File links open in VS Code. Remote snapshots are read-only. Recorded changes and a local Git comparison against HEAD are separate actions.

An existing local node keeps its original lifetime. A node started for the editor exits when idle after the last window closes. To keep it available to your phone, choose **Run in background** in local settings. The computer hosting an agent still needs its official program and a login. [Extension guide](editors/vscode/README.md)

### Terminal and servers

The terminal UI (TUI) works on its own. To install via npm, use Node.js 18 or later and keep optional dependencies enabled. Windows, macOS and Linux support both x64 and ARM64.

**Check the release channel first.** Run `npm view fastctx dist-tags`. While `latest` points to 0.x, a default install gives you the older tools without the Workbench. For 1.x, use the `beta` tag when listed, or download a GitHub build above. Choose one channel.

| Channel | Install |
| --- | --- |
| Stable, once `latest` is 1.x | `npm install -g fastctx` |
| Preview, when `beta` is listed | `npm install -g fastctx@beta` |

```sh
fastctx --version
fastctx ui
```

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/terminal-dark.png">
  <img src="docs/readme/en/terminal-light.png" width="100%" alt="An example conversation on builder, open in a terminal on the laptop">
</picture>

*The TUI on a laptop, showing a sample conversation running on another computer.*

<details>
<summary>Download a standalone binary without Node.js</summary>

Use the files under Assets for the same release. Check the archive against `SHA256SUMS`, extract it and add its directory to `PATH`. On Windows keep the signature file beside the binary when supplied.

| Platform | Archive |
| --- | --- |
| Linux x64 | `fastctx-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `fastctx-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple silicon | `fastctx-aarch64-apple-darwin.tar.gz` |
| macOS Intel | `fastctx-x86_64-apple-darwin.tar.gz` |
| Windows x64, also under x64 emulation on ARM64 | `fastctx-x86_64-pc-windows-msvc.zip`. Prefer the `.signed.zip` variant when available |

The older npm name `codex-fastctx` provides the same command as `fastctx`. Install only one.

</details>

## Start a conversation

Choose what Fastctx can do for each agent login.

| What you want | What to enable |
| --- | --- |
| Run commands, inspect and edit files, or copy them between machines from your usual agent | **Connect** the login to add the tools |
| Start conversations in Fastctx, switch devices, work on projects and ask other models for help | Also open the **Workbench** for that login. Available for Codex, Claude Code and Antigravity CLI |

**Desktop** · Open **Agents**, find the login and choose **Connect**. Review the proposed edits and permissions. Confirm, then choose **Check run**. Open the Workbench for that login, choose **New conversation** and select a computer and login.

**Terminal** · Run `fastctx ui`. Press `Tab` to reach **Agents**, select a login and press `Enter`. Press `s` to scan if it’s missing. Review and confirm **Connect**, then return to the login and turn on **Workbench**. Back in **World**, press `c` if the footer offers to enable the Workbench. Press `n` to start a conversation. Use `Tab` to pick a login and machine, return to the input and press `Enter` to send.

Try a request that lets you verify where the agent is working.

> Use run to show me the computer’s name and your working directory. Leave the files untouched.

Open the command to inspect its destination, input and actual output. If you only want tools in your existing agent, stop after **Check run** and **open a fresh session** there. An existing session may still have its previous tool list.

<details>
<summary>Connect from a shell or add tools to your existing agent</summary>

For Claude Code or Antigravity CLI, substitute `claude` or `antigravity` for `codex`. To select a login directory, put `--home PATH` after `--target codex`. Review the preview before running the second command.

```sh
fastctx apply --target codex --dry-run
fastctx apply --target codex
fastctx doctor run
fastctx nodes
```

`doctor run` starts the local MCP server, lists tools and runs a real check command without making a model request. To add the Workbench, preview `fastctx apply --target codex --workbench --dry-run`, then omit `--dry-run` to confirm.

Other tool integrations include OpenCode, Qwen Code, Cursor, Cline, Zed, Kiro, Auggie, Devin, Qoder, Amp, GitHub Copilot, Roo Code, Trae, Continue, Claude Desktop, ZCode, DeepSeek Harness and Goose. Each host supports different changes. The preview tells you whether its built-in shell stays enabled.

</details>

## Connect a second machine

Pick a computer you trust that all your devices can reach. It will be your **hub**, managing accounts, machines and access. Other computers connect out to it and can stay behind NAT.

1. Go to **Machines → New network** to create one here or on a server over SSH.
2. Under **Add device**, choose a computer to see the hub address and account. On the second computer, join the network with that address, account and password. To add a phone, choose the phone option and scan the QR code.
3. Run `fastctx nodes` and check that both machines are online. If the second one is named `builder`, try `fastctx doctor run builder`. Then ask your agent to run a test there.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/hero-dark.png">
  <img src="docs/readme/en/hero-light.png" width="100%" alt="An agent on a laptop calls run to execute uname -s on builder and receives Linux">
</picture>

<details>
<summary>Create the network from a terminal and issue a join code</summary>

Replace the example address and port with a reachable endpoint. Run the following on the hub and set an administrator password when prompted. Installing a system service requires the appropriate privileges. If setup stops, repeat with the same parameters and `--resume`.

```sh
fastctx hub init --name lab --admin owner --public 192.0.2.20:7443 --service
```

Log in on each computer that should work as a node, including the hub computer if you also want to run tasks there.

```sh
fastctx login 192.0.2.20:7443 owner
```

Alternatively, run `fastctx token new owner --hub lab` on a signed-in machine and `fastctx login --token CODE` on the new one. Give the code only to the intended device. Add `--for server` to the first command for Linux server installation instructions.

</details>

### Run a test and bring back its log

Suppose your checkout lives in `/srv/app` on `builder`. Ask the agent to test it there and send the log back to your laptop. Here’s the script the agent can give to `run`. Fastctx supplies `on` inside that tool.

```bash
on builder <<'TASK'
cd /srv/app || exit 1
cargo test >test.log 2>&1
result=$?
fastctx copy /srv/app/test.log laptop:/home/me/test.log || exit 1
exit "$result"
TASK
```

Each `run` starts in the target user’s home directory. File commands take absolute paths such as `C:/work/app.ini` on Windows. `fastctx view` reads numbered text, images, PDFs and Office files. `edit` replaces selected blocks and `write` writes a whole file.

Long commands can run in the background. The agent can continue when they finish. Closing a viewer leaves the job running. Keep the execution machine on, as a reboot can interrupt the job.

## Pick up where you left off

**Home** brings requests that need your attention, active conversations and background commands together. Open a conversation or inspect a running command from there. You can turn completion notifications on or off in device settings.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/en/world-dark.png">
  <img src="docs/readme/en/world-light.png" width="100%" alt="Home showing connected machines, pending requests and work in progress">
</picture>

- **Projects** group conversations, instructions and folders across machines. Code stays in its original directories. Keep using Git to merge changes.
- **Plans and goals** let you review progress and change direction. Use the flag by the input or type `/goal` to set a goal. Pause or resume it when needed. Plan summaries and goal reviews are separate options in conversation settings.
- **Model collaboration** groups delegated agents under the conversation that started them. Find an agent by task, open its conversation or review its plan and goal. Delegated agents follow the same memory rules as regular conversations, inherit the original privacy setting and cannot delegate further.
- **Computer Use** lets Codex choose among your eligible Windows PCs and operate apps in the foreground. This requires the ChatGPT desktop app running and signed in with Any App enabled and Windows unlocked. Eligible PCs are enabled by default; app names, window titles and screen contents may reach the model. Open **Computer Use** in a Codex conversation to turn a PC off for all your conversations, or press `Ctrl+Alt+F9` on that PC during use.
- **Send shortcuts** in Settings let you choose between `Enter` and `Ctrl+Enter` (`⌘+Enter` on macOS). In the second mode, `Enter` inserts a new line. The terminal UI also accepts `Ctrl+S` in this mode.
- **Activity** groups changes by machine or conversation. Fastctx records writes and copies through its file tools. Changes by other programs appear when Fastctx can compare them in a relevant Git repository.
- **Memory** is off by default. When enabled, it keeps personal and project topics in Markdown. Locate them with `fastctx memory files`, search with `rg` or edit them directly. Choose an organizer per project. Optional Dream sessions periodically review existing entries.

<details>
<summary>Terminal shortcuts and command examples</summary>

Press `↑` to read conversation history. Select a command and press `Enter`. Use `Tab` to compare its input, saved output and what the model saw. Press `/` to search, `G` to follow the end and `Esc` to go back. `F1` opens help for the current page.

| Task | Example |
| --- | --- |
| Check recent work and machines | `fastctx w` |
| Follow a background command | `fastctx output j-ab12cd@builder --tail 30 --follow` |
| Send a file to a conversation | `fastctx talk --file chart.png codex-72bc@builder "Check the chart"` |
| Inspect the queue or changes | `fastctx conversation queue codex-72bc@builder --json` · `fastctx conversation files codex-72bc@builder` |
| Read the plan and its version | `fastctx plan read codex-72bc@builder --json` |
| Search memories | `fastctx memory search bookmarks` |
| [Move one Workbench login between Linux computers](docs/migrate-login.md) | `fastctx migrate-login move --help` |
| Save a diagnostic report | `fastctx doctor report --out report.json` |

Substitute your own machine names, IDs and paths. If delivery is uncertain, check the conversation first. To retry, keep the same computer, message and file order and use the `--request-id` from the warning.

</details>

## Data and permissions

**Review command access before connecting.** Agents can read files, write files and run programs with the execution account’s permissions. `run` may work without per-command approval. Some hosts disable their built-in shell on connection, so commands then depend on Fastctx being available. Connecting tools alone does not start an agent or read your existing conversations.

**The Workbench uses model allowance.** It can start, resume and name conversations with the selected login and record usage reported by the host. Model requests leave from the computer running the agent, over that computer’s own network. A hub can see work it relays. Sharing a machine gives someone access to work on it. Offering assistance grants use of a selected login. Choose trusted recipients and check your provider’s terms.

**Share a weekly allowance.** For supported personal Codex subscriptions, go to **Agents → login → Access** to set a percentage for each person. Members see only their own usage. Managers can also see reported limits and weekly totals per person and adjust existing shares. They cannot inspect other people's calls or conversations. Only a holder can grant management. Removing a limit does not grant it.

Fastctx estimates weekly Codex usage locally. Plus, Pro 100, Pro 200 and Pro 500 start at 110, 1100, 2200 and 5500 respectively. Weekly readings calibrate these estimates within ±10% by default. Fastctx weights fresh input, cached input and output at standard API rates, with a factor of 1 for 6.3 Astra and 3 for other models. Speed factors apply separately. The computer running the workbench checks [LiteLLM’s public price list](https://github.com/BerriAI/litellm/blob/main/model_prices_and_context_window.json) on GitHub and keeps local rates for offline use. New prices apply only to new requests. These figures are for allocation only. The provider determines actual availability.

**Background features are optional.** Memory organization, Dream, plan summaries and goal reviews send relevant material to the chosen model providers. An organizer can read eligible private conversation text. Use the shield when starting a conversation to exclude it from memory organization while keeping access to existing memories. History, file sync, plan summaries and goal reviews retain their own settings.

**File originals and history have separate controls.** Files sent from a computer stay there by default. Phones upload to a designated storage computer. In **Storage & sync**, choose where originals live and how much history each device keeps. Deleting the last conversation referencing an original can remove that file. Retain it separately or save a copy first. Deleting a conversation leaves its existing memory entries intact.

## Updates, migration and removal

After an upgrade, releases with highlights introduce them once on this device. Dismiss the panel at any time or reopen **What’s new** in local settings.

Check the version in local settings or run `fastctx update --check`. Use `fastctx update` to update. Stable installations automatically follow stable releases only. Betas can take a newer beta or a newer stable build. On an older network, update clients before the hub. Since 1.0.1-beta.33, hubs require clients at version 1.0.1-beta.31 or later.

<details>
<summary>Move from 0.x or fix a mixed installation</summary>

**Avoid running `fastctx unapply` from 0.x. It can remove the entire data directory.** Keep `.fastctx`, close editors using the old tools and install 1.x. For a standalone archive, first run `./fastctx nodes` from the extracted directory, or `.\fastctx.exe nodes` on Windows.

Reopen the terminal and check `fastctx --version`. If the old version still wins, inspect paths with `where.exe fastctx` on Windows or `type -a fastctx` elsewhere. The app can repair the terminal command from local update settings when it recognizes an old entry.

Migration preserves existing permissions. Reconnecting a files-only login can add command access. Review changes with the new `fastctx apply --target codex --take-back --dry-run` before proceeding. Use `fastctx data legacy` to find older jobs. Users of GitHub archives before 0.2.4 need a manual installation.

</details>

Close a login’s Workbench to pause its conversations after the current turn and retain their history. To disconnect the tools, verify you’re running 1.x, preview `fastctx unapply --target codex --dry-run` and omit `--dry-run` to confirm.

Review removal in the app’s local settings or run `fastctx uninstall plan` followed by `fastctx uninstall run`. The default keeps your data. Complete removal also deletes locally hosted hub data, so deal with the network and backups first. Review any retained configuration backups for private information. Remove an npm launcher separately with `npm uninstall -g fastctx`.

## Source and license

Explore the [agent tools](crates/fastctx-serve/src/tools.rs), [command and file handling](crates/fastctx-hands/src), [node](crates/fastctx-node/src), [hub](crates/fastctx-hub/src), [desktop and mobile UI](gui/src) or [terminal UI](crates/fastctx-tui/src). When [reporting an issue](https://github.com/yc-duan/fastctx/issues), include your version, operating system and reproduction steps. Remove credentials and personal content from logs first.

[Apache License 2.0](LICENSE-APACHE) · [NOTICE](NOTICE) · [Third-party notices](dist/THIRD_PARTY_LICENSES.md)

Thanks to the linux.do community.
