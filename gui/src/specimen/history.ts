// A history, as the specimen holds it: a project's documents, one kept in
// three versions and one taken down; the history of a conversation outside
// any project; and what a conversation of the project wrote in its own
// before it joined. They are kept in memory, so what is written in the
// specimen is read back: a new document, another version, one taken down or
// deleted. `?notes=many` gives the project some sixty of them and a long
// one; `?notes=none`, none.

import { splitHeader, type HistoryCatalog, type HistoryDocument, type HistoryRevision, type HistoryScope } from "../world/history";

const day = 86_400_000;
const hour = 3_600_000;

type By = HistoryRevision["author"]["by"];
const claude: By = { kind: "resident", address: { resident: "claude-9a01", machine: "laptop" } };
const codex: By = { kind: "resident", address: { resident: "codex-7f3a", machine: "lab" } };
const user: By = { kind: "user" };

interface Version {
  at: number;
  by: By;
  on: string;
  model: string | null;
  body: string;
  /** What the document covered as this version was written, where that
   *  differs from what it covers now. */
  about?: string;
  retired?: true;
}

interface Kept {
  description: string;
  /** The versions of this life of the name. */
  versions: Version[];
  /** The version the name was last deleted for good at: this life's
   *  versions are counted on from it. */
  base: number;
}

interface Held {
  documents: Map<string, Kept>;
  /** The version each document deleted for good was deleted at. */
  deleted: Record<string, number>;
  watching: Set<() => void>;
}

const histories = new Map<string, Held>();

const byClaude = (ago: number, body: string) => ({ ago, by: claude, on: "laptop", model: "claude-opus-5-5", body });
const byCodex = (ago: number, body: string) => ({ ago, by: codex, on: "lab", model: "gpt-6.1-sol", body });
const byUser = (ago: number, body: string, retired = false) => ({ ago, by: user, on: "desktop", model: null, body, ...(retired ? { retired: true as const } : {}) });

type Told = Record<string, { description: string; versions: ReturnType<typeof byUser | typeof byClaude>[] }>;

const Q16_FIRST = `这篇讲控制环里的定点数格式 Q16：乘法与累加怎样做才不丢精度。

## 现在的做法

- 控制环里的数一律用 Q16（16 位小数）。
- 两个 Q16 相乘，先放大到 64 位，乘完再右移 16 位收窄。`;

const Q16_SECOND = `${Q16_FIRST}
- 积分项先在 64 位里累加，整段算完才收窄一次，哪一步都不许先舍入（用户定）。`;

const Q16_THIRD = `${Q16_SECOND}
- \`limits.rs\` 的比较也先放大到 64 位：\`clamp()\` 在两个都接近上限的数上溢出过一次，\`step_response\` 跳到 -0.98，改在 \`a41c9e2\`。

\`\`\`rust
fn mul(a: Q16, b: Q16) -> Q16 {
    Q16(((a.0 as i64 * b.0 as i64) >> 16) as i32)
}
\`\`\`

## 还开着的

- 采样率从 1 kHz 提到 4 kHz 之后，Q16 的分辨率还够不够，没量过。`;

function project(): Told {
  return {
    "q16-fixed-point": {
      description: "控制环里的定点数格式 Q16：乘法、累加怎样做才不丢精度。Q16、fixed point、定点、溢出、舍入、fixed.rs、step()",
      versions: [byClaude(9 * day, Q16_FIRST), byUser(4 * day, Q16_SECOND), byCodex(3 * hour, Q16_THIRD)],
    },
    "step-response-stall": {
      description: "step_response 停在 0.9612 到不了 1 的排查。稳态误差、积分饱和、step()、0.9612、steady state、不收敛",
      versions: [
        byClaude(
          2 * day,
          "这篇讲 `step_response` 为什么停在 0.9612、到不了 1，以及怎样修的。\n\n## 现象\n\n`cargo test -p ctrl step_response` 的稳态值是 0.9612。\n\n## 原因\n\n`fixed.rs` 的 `step()` 先在 Q16 里累加积分再乘 Ki，误差小于 2⁻¹⁶ 时整步被舍掉。\n\n## 修法\n\n在 64 位里累加、乘完再收窄（见 `q16-fixed-point`），稳态值 0.9999。",
        ),
      ],
    },
    "joint-model-training": {
      description: "关节模型在 lab 上的训练：设置、损失曲线、为什么停在第 280 轮。训练、train.py、learning rate、验证损失、过拟合",
      versions: [
        byCodex(
          5 * day,
          "这篇讲关节模型在 lab 上怎样训练，以及这一轮为什么停在第 280 轮。\n\n## 设置\n\n- 命令：`python train.py --epochs 400`，学习率 3e-4，lab 上两张卡。\n- 输出在 lab 的 `/data/mark50-sim/runs/0412/`。\n\n## 结果\n\n第 280 轮之后验证损失不再降，停在 0.041。",
        ),
      ],
    },
    "webrtc-weak-network": {
      description: "电脑走 4G 时控制链路的延迟实测。弱网、4G、WebRTC、延迟、抖动、往返时间、RTT",
      versions: [byUser(12 * day, "这篇记电脑走 4G 时控制链路的延迟。\n\n- 往返 180 ms 上下，偶尔 600 ms。\n- 控制环要能扛 600 ms 的抖动。")],
    },
    "can-timestamps": {
      description: "CAN 帧的时间戳在哪一层打。CAN、时间戳、timestamp、驱动层、帧",
      versions: [byClaude(6 * day, "时间戳在驱动层打，取收到帧的那一刻，应用层只读不改（用户定）。"), byUser(1 * day, "时间戳在驱动层打，取收到帧的那一刻，应用层只读不改（用户定）。", true)],
    },
  };
}

/** A long document: a dozen sections of a few paragraphs, a list and a
 *  block of code among them. */
function long(): string {
  const parts = ["这篇讲控制环从采样到输出的全过程，按信号走的次序分节；每节先说现在的做法，再说为什么。"];
  const stages = ["采样", "滤波", "误差", "比例", "积分", "微分", "限幅", "前馈", "输出", "看门狗", "遥测", "标定"];
  for (const [at, stage] of stages.entries()) {
    parts.push(
      `## ${stage}`,
      `${stage}这一步在每个控制周期里只做一次，周期是 1 ms。它读上一步留下的量，写下一步要用的量，中间不碰别的状态；这样任何一步都可以单独拿到台架上测。`,
      `- 输入：上一步的输出，Q16。\n- 输出：这一步的结果，Q16，溢出时饱和。\n- 耗时：不超过 ${6 + at * 2} µs，在 \`bench/${at + 1}.rs\` 里量。`,
      at % 4 === 1 ? "```rust\nlet value = input.saturating_mul(gain);\nstate.push(value);\n```" : `定这样做的原因是台架上量到的抖动：这一步晚 ${at + 2} µs，输出的相位就落后一个采样点。`,
    );
  }
  return parts.join("\n\n");
}

/** Some sixty documents, as a project a few months old has. */
function many(): Told {
  const parts: [string, string][] = [
    ["joint-drive", "关节驱动"],
    ["imu", "惯性测量单元"],
    ["can-bus", "CAN 总线"],
    ["power-stage", "功率级"],
    ["thermal", "散热"],
    ["encoder", "编码器"],
    ["gripper", "夹爪"],
    ["telemetry", "遥测"],
    ["bootloader", "引导程序"],
    ["safety-monitor", "安全监视"],
    ["sim", "仿真"],
  ];
  const sides: [string, string, string][] = [
    ["calibration", "的标定：步骤、夹具与验收的数", "标定、calibration、零点、夹具、验收"],
    ["failure-modes", "出过的故障与各自的原因", "故障、failure、现象、原因、复现"],
    ["test-rig", "的台架：接线、脚本、怎样读结果", "台架、test rig、接线、脚本、读数"],
    ["tuning", "的参数怎样调、调到哪里为止", "调参、tuning、增益、阶跃、超调"],
    ["wiring-and-pinout", "的接线与引脚定义", "接线、pinout、引脚、连接器、线色"],
  ];
  const told: Told = { "control-loop-overview": { description: "控制环从采样到输出的全过程，按信号走的次序分节。控制环、control loop、采样、滤波、限幅、前馈、看门狗", versions: [byClaude(30 * hour, long())] } };
  let at = 0;
  for (const [part, partSaid] of parts) {
    for (const [side, sideSaid, found] of sides) {
      at += 1;
      const write = at % 3 === 0 ? byCodex : at % 3 === 1 ? byClaude : byUser;
      told[`${part}-${side}`] = {
        description: `${partSaid}${sideSaid}。${found}、${part}`,
        versions: [write((at * 7 + 5) * hour, `这篇讲${partSaid}${sideSaid}。\n\n## 现在的做法\n\n- 先看 \`docs/${part}.md\`，再动手。\n- 每次改动之后在台架上跑一遍，结果写在这里。\n\n## 还开着的\n\n- 没有。`)],
      };
    }
  }
  return told;
}

function conversation(resident: string): Told {
  if (resident === "claude-2b1c") {
    return {
      "q16-overflow-first-seen": {
        description: "Q16 积分第一次溢出时的现场，进项目之前记下的。积分溢出、overflow、step 测试、ki",
        versions: [byClaude(9 * day, "`step_response` 跑到第 4 秒，积分项越过 `i32::MAX`，输出从 0.98 跳成 -1。")],
      },
    };
  }
  if (resident !== "codex-6b19") return {};
  return {
    "printer-setup": {
      description: "书房那台打印机在家里网络上的设置。打印机、printer、IPP、驱动、局域网地址",
      versions: [byClaude(1 * day, "打印机走 IPP，地址是 `ipp://192.0.2.40/ipp/print`，系统自带的驱动就够，不装厂商的。")],
    },
  };
}

const keyOf = (scope: HistoryScope) => (scope.kind === "project" ? `project:${scope.project}` : `conversation:${scope.resident}@${scope.machine}`);

/** The history of `scope`, made as of `at` the first time it is asked for. */
function held(scope: HistoryScope, at: Date): Held {
  const key = keyOf(scope);
  let history = histories.get(key);
  if (history) return history;
  const asked = new URLSearchParams(location.search).get("notes");
  const told = scope.kind === "project" ? (asked === "none" ? {} : asked === "many" ? { ...project(), ...many() } : project()) : conversation(scope.resident);
  const now = at.getTime();
  history = {
    documents: new Map(Object.entries(told).map(([name, one]) => [name, { description: one.description, base: 0, versions: one.versions.map(({ ago, ...version }) => ({ ...version, at: now - ago })) }])),
    deleted: {},
    watching: new Set(),
  };
  histories.set(key, history);
  return history;
}

function revision(name: string, one: Kept, index: number): HistoryRevision {
  const version = one.versions[index]!;
  const host = version.by.kind === "resident" ? { agent: version.by.address.resident.startsWith("codex") ? "codex" : "claude" } : null;
  return {
    name,
    description: version.about ?? one.description,
    version: one.base + index + 1,
    ...(version.retired ? { retired: true as const } : {}),
    author: { by: version.by, on: version.on, at: new Date(version.at).toISOString(), model: version.model, host },
  };
}

/** Another version came first: said as the World says it. */
function stale(): Error {
  return Object.assign(new Error("the document changed; another version came first"), { code: "stale" });
}

function changed(history: Held): void {
  for (const told of history.watching) told();
}

export function specimenHistory(scope: HistoryScope, at: Date): HistoryCatalog {
  const history = held(scope, at);
  const documents = [...history.documents].map(([name, one]) => revision(name, one, one.versions.length - 1));
  documents.sort((a, b) => Date.parse(b.author.at) - Date.parse(a.author.at));
  return { documents, deleted: { ...history.deleted } };
}

/** Tells `told` whenever the history of `scope` changes; returns how to
 *  stop. */
export function specimenHistoryWatch(scope: HistoryScope, at: Date, told: () => void): () => void {
  const history = held(scope, at);
  history.watching.add(told);
  return () => history.watching.delete(told);
}

export function specimenHistoryDocument(scope: HistoryScope, name: string, version: number | null, at: Date): HistoryDocument {
  const one = held(scope, at).documents.get(name);
  if (!one) throw new Error("no such document");
  const index = version === null ? one.versions.length - 1 : Math.min(Math.max(version - one.base - 1, 0), one.versions.length - 1);
  return {
    revision: revision(name, one, index),
    text: `---\nname: ${name}\ndescription: ${one.versions[index]!.about ?? one.description}\n---\n\n${one.versions[index]!.body}`,
    versions: one.versions.map((_, each) => revision(name, one, each)),
  };
}

/** Writes the next version after `expected`, or a new document where it is
 *  null, as the user on this device. */
export function specimenHistorySave(scope: HistoryScope, name: string, text: string, expected: number | null, at: Date): HistoryRevision {
  const history = held(scope, at);
  const { description, body } = splitHeader(text);
  let one = history.documents.get(name);
  if (expected === null ? one !== undefined : !one || one.base + one.versions.length !== expected) throw stale();
  if (!one) {
    one = { description: description ?? "", versions: [], base: history.deleted[name] ?? 0 };
    history.documents.set(name, one);
    delete history.deleted[name];
  }
  // Each earlier version keeps what the document covered then.
  if (description !== null && description !== one.description) {
    for (const earlier of one.versions) earlier.about ??= one.description;
    one.description = description;
  }
  one.versions.push({ at: at.getTime(), by: user, on: "desktop", model: null, body });
  changed(history);
  return revision(name, one, one.versions.length - 1);
}

/** Takes a version's text as the newest. */
export function specimenHistoryRestore(scope: HistoryScope, name: string, version: number, at: Date): HistoryRevision {
  const history = held(scope, at);
  const one = history.documents.get(name);
  const from = one?.versions[version - (one?.base ?? 0) - 1];
  if (!one || !from) throw new Error("no such version");
  // A version taken as the newest brings what it covered with it.
  if (from.about !== undefined && from.about !== one.description) {
    for (const earlier of one.versions) earlier.about ??= one.description;
    one.description = from.about;
  }
  one.versions.push({ at: at.getTime(), by: user, on: "desktop", model: null, body: from.body });
  changed(history);
  return revision(name, one, one.versions.length - 1);
}

/** Takes the document down, as it stands at `expected`. */
export function specimenHistoryRetire(scope: HistoryScope, name: string, expected: number, at: Date): HistoryRevision {
  const history = held(scope, at);
  const one = history.documents.get(name);
  if (!one || one.base + one.versions.length !== expected) throw stale();
  one.versions.push({ at: at.getTime(), by: user, on: "desktop", model: null, body: one.versions[one.versions.length - 1]!.body, retired: true });
  changed(history);
  return revision(name, one, one.versions.length - 1);
}

/** Deletes the document for good, as it stands at `expected`. */
export function specimenHistoryRemove(scope: HistoryScope, name: string, expected: number, at: Date): HistoryRevision {
  const history = held(scope, at);
  const one = history.documents.get(name);
  if (!one || one.base + one.versions.length !== expected) throw stale();
  const last = revision(name, one, one.versions.length - 1);
  history.documents.delete(name);
  // The deletion is a version of its own, as the World counts it.
  history.deleted[name] = expected + 1;
  changed(history);
  return { ...last, version: expected + 1, deleted: true };
}
