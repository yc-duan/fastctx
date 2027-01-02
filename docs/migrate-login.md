# Move one Workbench login

`fastctx migrate-login` moves one Codex or Claude Code login and the
conversations that run in it. Use it when retiring a Linux host or
consolidating several logins on one computer. It is not a way to copy a
machine, start a second writer, or switch the provider account behind a
conversation.

### 从第三台电脑发起

在同一网络里，用机主自己的第三台电脑操作。可以由常驻在这台电脑的机主智能体
直接执行，无需人逐条敲命令。不要从正在迁出的对话里远程借另一台电脑发起；
那段对话本身需要停下来。选登录时用 `fastctx logins` 显示的**源机绝对目录**，
不是邮箱、显示名或目标上的默认登录。示例中的机器名和目录需要替换：

```sh
fastctx migrate-login move --from cedar --to pine --agent codex --home /srv/workbenches/codex-main --direct --check
fastctx migrate-login move --from cedar --to pine --agent codex --home /srv/workbenches/codex-main --direct --yes --wait 3600
```

用 Windows Git Bash 作控制端时，在命令前加 `MSYS_NO_PATHCONV=1`，避免把 Linux
路径转换成 Windows 路径。在 Fastctx 的 `run` 里，`on` 后面写的是主持迁移的
第三台电脑名，且智能体本身也要在这台电脑上。无需把登录资料发给模型。

一次只选一个登录。预检不搬东西。执行前让两台机器结束正在进行的会话轮次和
作业，别再开新任务。正式执行会让源节点暂时离线，目标节点接收时正常工作，
安装时也要短暂离线。传输只走直连，不自动走中转。`--wait` 单位为秒，不带它就
只等待两端受理。等到两端都是 `finished` 才算交接完成，途中掉线按操作号查，
不要重新发起。源机关机、目标冷启动后再验收。迁一个登录不代表整台机器可以
销毁；先查 `remaining`，包括未关联工作台的会话。其他登录、全机存储偏好、
外部项目目录及该机承担的其他职责必须另行处理。

目标机的完成回执用 `received_home` 标明接管后的私有登录目录。对照 `rooms`、
`archived`、`guests` 和两端相同的操作号，逐个登录核对。退机前再用
`fastctx data storage --json`、`fastctx data storage files --json`、
`fastctx data storage history --json` 检查账号仍指定的存储位置、原件和会话来源。
若还有别的登录、无法归属的旧会话、外部工作目录或独一份的资料，不要直接退机。

多份登录并到同一台电脑时，**逐份预检、逐份迁移**。先看每份的 `estimate`，
通常先处理体积大的登录，每完成一份再查下一份。这个值含登录目录、会话目录、
账本和它们在本机持有的原件，不含导出时才生成的数据库快照和历史流。
`free` 是查询时的剩余空间，不是已为本次操作预留的容量。源机确认交接后仍保留
私有备份，不能指望刚迁完一份就腾出下一份的空间。

### 退机前核对存储

若源机还承担**机主账号**的指定上传位置或历史归档职责，单次迁登录不会擅自修改
所有设备的偏好。确认两端交接完成后，可在第三台电脑对接收端执行以下命令。
第一条只检查；第二条将仍指向旧设备的这两项职责换到接收端。只有核对后确实要
退机时才执行第二条。用实际操作号和第一条返回的 `storage.version` 替换占位符：

```sh
fastctx migrate-login storage pine OPERATION --check
fastctx migrate-login storage pine OPERATION --expected VERSION --yes
fastctx migrate-login storage pine OPERATION --check
```

若 `uploads` 和 `history_archive` 都为 false，无需修改。并发改动按版本拒绝，
不能覆盖别人的选择。检查返回的 `remaining_files` 和 `remaining_bytes` 是仍由
旧设备保存的机主原件统计，`more` 为 true 时尚未查全。它不清除或转移其他登录
的文件，也不保证已经备齐全网的历史。不能因一次操作完成而注销还有原件的机器。

## Prerequisites

* Use a private third computer signed into the same owner account. An
  owner agent **resident on that controller** can run the same command.
  Using another person's login by assistance, being an administrator, or
  forwarding a shell command from another resident is not this authority.
  Do not run the controller in a conversation being moved.
* Use an updated hub with login handoff support. Use matching Fastctx
  releases. The source and receiver must be standalone Linux nodes on one
  network, with the same single owner, no whole-machine shares and no
  outstanding handoff or integration change. The destination needs the
  appropriate official host executable. The operation does not install
  software, authorize a new provider account or bypass a provider login.
* The receiver must be able to reach the **source** at an address registered
  for direct links. The operation checks the device, not just the port.
  `--direct` is the default. `--address IP:PORT` chooses one of the
  registered source addresses. The transfer never enables networking,
  asks for an SSH password, or quietly sends login data via the hub.
* Schedule an idle interval. Do not upgrade, rename, remove a device or
  change logins during the handoff. Close independent host sessions
  using this login. Resolve unsynchronized edits, outstanding deliveries,
  unsupported links, missing native records and storage conflicts first.
  A risk-sealed conversation cannot be moved.

## Check, move, follow

Use the two commands above, or replace `codex` and its directory with
`claude` and that login's directory. Check both reports. `rooms` includes
archived rooms; `guests` refers to assisted conversations, not extra logins.
Each preflight measures the login, room directories, usage and the
referenced originals held on the source. `estimate` excludes the new record
snapshots and exported history. Neither that lower bound nor the current
`free` reading reserves space. For several logins, start with the largest
and check again before each move. Private backups still occupy source space.

The receiver checks the signed inventory before downloading and checks
free space again before installing. Once the installation has its own
durable journal and files, it can drop an automatic download before importing
the records. A manually supplied packet is never removed for you. A smaller
packet or a high byte count is not proof of successful activation.

Only `--yes` starts the operation. The CLI prints the operation ID before
asking either endpoint to commit work. If the reply is lost, check the
same ID. `--wait SECONDS` follows both endpoints; a timeout stops watching,
not the transfer. Without it, a successful return means **scheduled**.
The ordinary node cannot report while it owns its offline maintenance
lock. During bulk transfer follow the receiver.

```sh
fastctx migrate-login progress pine OPERATION
fastctx migrate-login progress pine OPERATION --wait 3600
fastctx migrate-login progress cedar OPERATION
```

* The source drains, saves an exclusive snapshot and seals it for this
  receiver. The receiver authenticates the sender over the registered
  direct port. TLS proofs bind both device keys, directions and this
  operation. A durable byte checkpoint lets it resume within a large file.
  The signed manifest, file digests and stream checkpoints, not a byte
  counter, decide whether the transfer is complete.
* The receiver checks collisions and installs in a new private home. It
  never replaces its own default, including when both source and receiver
  used defaults. It confirms the imported conversation records and moves
  the existing grants and stream writers. An assisted room does not give
  the destination permission to act for its opener merely by arriving.
  Only a current authorized use can do that.
* The receiver signs its decision. The source verifies the exact receipt
  before retiring the selected registration and setting the originals
  aside. A private backup is sensitive: it can contain transcripts and
  sign-in material. Never start the old copy, distribute the packet or
  publish either of them in logs or a repository.

## Recovery

```sh
fastctx migrate-login progress pine OPERATION --retry --yes
fastctx migrate-login progress pine OPERATION --cancel --yes
```

Retry the same operation after fixing a reported problem. Cancellation
is a request to the **receiver before installation commits**, not permission
to restart the old writer. Check the terminal result on both ends. A
signed refusal releases the source without installing the login. A move
which has committed to installation can only finish forwards. If a
service restarts it reads its journal. Do not delete its locks, erase
a staged installation, or restore a source backup over an accepted login.

For an operator carrying an offline packet instead, see
`fastctx migrate-login --help`. The offline commands run outside an agent
shell with the relevant node stopped. Use `plan`, then `export --yes`
into a **new** directory under a private parent. Carry the complete
packet via a trusted private channel without following links. Run
`import --check` and `import --yes` at the receiver, start it and
use `activate --yes`. Bring back the resulting signed receipt and use
`finish --yes` at the still-stopped source. `status` is local and
`resume --yes` recovers an interrupted offline step. To refuse before
installing, use `decline --yes` on the receiver's copy of `offer.json`
and bring that receipt to `finish` instead. Neither a copied directory
nor a successful check is an acceptance receipt.

## What to verify before retiring a computer

1. The original Fastctx conversation IDs, native context, archive status,
   drafts and queued words remain with the selected login. Codex rebuilds
   its path-dependent local index from the original rollouts. Claude Code
   may issue a new native session ID when continuing the prior transcript.
   No model-generated summary substitutes for that transcript.
2. With the original computer **offline** and the destination restarted,
   reopen the same conversations. Check a prior exchange and a new turn,
   edit the existing plan or note at its next version, check the personal
   and project memory folders and retrieve original attachments. Do this
   only as the authorized user. Check an unrelated destination login too.
3. Account and project documents keep their existing owners and versions.
   The transfer carries the local data of the selected login, not another
   account's private archive. Shared file references keep their IDs;
   originals stored independently on third computers remain there.
   A fork may still reference local files of a deleted parent. Check these
   as well. Such a file must continue to be readable through the surviving
   fork; it does not bring the parent conversation back.
4. The optional `storage DESTINATION OPERATION --check` command reports
   whether the owner's designated upload computer or history archive
   still points to the former device. After acceptance,
   `--expected VERSION --yes` replaces only those two references and
   requires the exact storage version. It does not relocate unrelated
   files. Check again afterwards; `more: true` means the original-file
   inventory is incomplete.
5. Inspect the source report's `remaining` counts. A room without an open
   workbench may require separate recovery. A count of zero does not audit
   unrelated files or services on the computer. Review storage settings
   and the file list, project folders, custom executables and any other
   jobs still assigned to the source. No operating-system files or
   arbitrary paths mentioned in a conversation are cloned; the CLI never
   shuts down, unenrolls or deletes the machine.
