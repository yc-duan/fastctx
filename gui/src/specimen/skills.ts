// The specimen's account skills, each a folder called by its name, kept for
// the page's life with the hub's own rules on names and versions, every
// version kept; a folder to import, as one picked on this device; and the
// skills found where hosts keep their own on the specimen's computers, each
// used or not. `?skills=none` is an account with nothing yet, `?skills=many`
// one with dozens of its own and hundreds found on five computers, one of
// them offline.

import { SKILL_FILE, readSkillText, skillKey, skillText, textFile, fileText, type PickedFolder, type SkillCalls, type SkillFile, type SkillFolder, type SkillFolders, type SkillFound, type SkillHead, type SkillSource, type SkillSources } from "../world/skills";

/** How many times as long the specimen takes to answer (`?skillsSlow`). */
let slowed = 1;
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms * slowed));

/** A small picture, as a skill's folder may hold one beside its words. */
const PICTURE = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAJ0lEQVR4nGP8z8DwnwEJMDEwMDAyMDAwMv5nYGBiQAP/kRUwMDAAAMIZBQ1g2GV8AAAAAElFTkSuQmCC";

export type SpecimenSkillsSize = "none" | "few" | "many";

function skill(name: string, description: string, instructions: string, files: SkillFile[] = []): SkillFolder {
  return { name, description, version: 1, files: [textFile(SKILL_FILE, skillText(name, description, instructions)), ...files] };
}

/** A folder as kept: called by its name, described by its SKILL.md. */
function folder(name: string, version: number, files: SkillFile[]): SkillFolder {
  const said = readSkillText(fileText(files.find((file) => file.path === SKILL_FILE) ?? { path: SKILL_FILE, data: null }) ?? "");
  return { name, description: said.description ?? "", version, files };
}

const RELEASE_NOTES = skill(
  "release-notes",
  "写发版说明、更新日志时：先列用户看得见的变化，再列修好的问题",
  "## 发版说明\n\n1. 用 `scripts/changelog.py` 列出这一版与上一版之间的提交。\n2. 先写用户看得见的变化，一条一句。\n3. 再写修好的问题，写清以前怎样、现在怎样。\n4. 照 `templates/notes.md` 的样子排。不写内部重构。\n\n## 不写什么\n\n- 只改了测试、文档或格式的提交。\n- 用户感觉不到的重构。\n\n> 拿不准一条变化算不算「看得见」，就问：用户不读这一条，会不会被吓一跳。",
  [
    textFile("scripts/changelog.py", 'import subprocess\nimport sys\n\n\ndef commits(since: str) -> list[str]:\n    out = subprocess.check_output(["git", "log", "--format=%s", f"{since}..HEAD"], text=True)\n    return [line for line in out.splitlines() if line]\n\n\nif __name__ == "__main__":\n    for subject in commits(sys.argv[1]):\n        print(f"- {subject}")\n'),
    textFile("templates/notes.md", "# {版本}\n\n## 看得见的变化\n\n- \n\n## 修好的问题\n\n- \n"),
    { path: "templates/header.png", data: PICTURE },
  ],
);

const PAPER_REVIEW = skill(
  "paper-review",
  "审一篇论文或技术报告时用：按贡献、证据、复现三件事给意见",
  "## 审稿\n\n照 `checklist.md` 逐条过：\n\n- 贡献：它声称做成了什么，和已有的比新在哪里。\n- 证据：每个结论由哪张图、哪组实验支撑。\n- 复现：数据、代码、超参数是否给全。",
  [
    textFile("checklist.md", "- [ ] 贡献说清了吗\n- [ ] 每个结论都有证据\n- [ ] 数据、代码、超参数给全了\n"),
    // A file long enough to scroll in its card, and one past what is drawn
    // whole.
    textFile("rubric.md", `# 评分细则\n\n${Array.from({ length: 48 }, (_, n) => `${n + 1}. 第 ${n + 1} 条：结论是否由对应的图表与实验支撑，表述有没有超出证据能说明的范围，复现所需的材料是否齐备。`).join("\n")}\n`),
    textFile("data/venues.csv", `venue,year,accepted\n${Array.from({ length: 2600 }, (_, n) => `venue-${n + 1},${2019 + (n % 7)},${(n * 37) % 400}`).join("\n")}\n`),
  ],
);

const LAB_SAFETY = skill("lab-safety", "动机房的机器之前：先看有没有人在用，晚上十点后不重启", "先 `w` 看谁在线、跑着什么作业；有人在用就别动。晚上十点之后不重启任何一台。");

const named = (names: string, path: (name: string) => string, text: (name: string) => string): SkillFile[] => names.split(" ").map((name) => textFile(path(name), text(name)));

/** A folder of dozens of files in folders of their own, as a skill that
 *  carries its tools and schemas is: more names than its strip holds, two
 *  of them alike. */
const DOCX_REPORT = skill(
  "docx-report",
  "写 Word 报告时：套组里的模板，图表编号与交叉引用照规范来",
  "## Word 报告\n\n1. 用 `scripts/unpack.py` 拆开模板，改 `word/document.xml`。\n2. 图表编号与交叉引用照 `reference.md`。\n3. `scripts/validate.py` 通过后再用 `scripts/pack.py` 合上。",
  [
    textFile("README.md", "# docx-report\n\n组里写 Word 报告的做法：模板、脚本与校验用的规范。\n"),
    textFile("reference.md", "# 编号与引用\n\n- 图：图 1-1，按章编号。\n- 表：表 1-1，表题在上。\n- 交叉引用一律用域，不手写编号。\n"),
    textFile("forms.md", "# 表单\n\n封面、签字页与修订记录各用模板里的对应节。\n"),
    ...named("unpack pack validate accept_changes comment add_figure number_figures cross_refs toc to_pdf", (name) => `scripts/${name}.py`, (name) => `"""${name}"""\n\nimport sys\n\n\ndef main(path: str) -> int:\n    return 0\n\n\nif __name__ == "__main__":\n    sys.exit(main(sys.argv[1]))\n`),
    ...named("__init__", (name) => `scripts/${name}.py`, () => ""),
    ...named("__init__ xml styles", (name) => `scripts/helpers/${name}.py`, (name) => `"""helpers.${name}"""\n`),
    ...["report", "thesis", "memo"].map((name) => ({ path: `templates/${name}.docx`, data: PICTURE })),
    { path: "templates/cover.png", data: PICTURE },
    ...named(
      "wml dml-main dml-chart dml-picture dml-diagram shared-math shared-commonSimpleTypes shared-relationshipReference shared-documentPropertiesExtended shared-customXmlDataProperties vml-main vml-officeDrawing vml-wordprocessingDrawing sml pml xml",
      (name) => `ooxml/schemas/${name}.xsd`,
      (name) => `<?xml version="1.0" encoding="UTF-8"?>\n<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema">\n  <!-- ${name} -->\n</xsd:schema>\n`,
    ),
    ...named("quarterly lab-report thesis-ch1 meeting proposal handover postmortem survey", (name) => `examples/${name}.md`, (name) => `# ${name}\n\n照 \`reference.md\` 排好的一份样例。\n`),
  ],
);

/** More of the account's own, for a shelf that scrolls. */
const MORE: [string, string][] = [
  ["bench-report", "跑完基准测试之后：把结果整理成对照表，标出退步超过 3% 的项"],
  ["can-trace", "分析 CAN 总线录包时：先按帧号对时间戳，再找丢帧与乱序"],
  ["commit-message", "写提交说明时：一句话说清这一笔改了什么行为，不写过程"],
  ["csv-cleanup", "清洗实验导出的 CSV：统一列名、单位与时区，丢弃重复行"],
  ["deploy-checks", "上线之前：跑一遍冒烟检查，看监控有没有报警"],
  ["experiment-log", "做一轮实验时：开头记假设与参数，结尾记结论与下一步"],
  ["figure-style", "给论文画图时：统一字体、线宽与配色，导出矢量图"],
  ["firmware-flash", "给控制板刷固件之前：核对板号与版本，先备份现有固件"],
  ["grant-writing", "写基金申请书时：先列评审标准，再逐条对应着写"],
  ["incident-notes", "线上出问题时：边处理边记时间线，事后写成复盘"],
  ["interview-notes", "整理访谈录音的转写：按话题分段，标出原话与待确认处"],
  ["latex-tables", "把数据表排成 LaTeX：三线表、小数点对齐、单位写在表头"],
  ["meeting-minutes", "整理会议纪要：结论、负责人、期限各一行，不记闲谈"],
  ["motor-tuning", "调电机控制参数时：先定电流环，再定速度环，每步留曲线"],
  ["onboarding", "带新同学入组时：按清单开账号、配环境、指定第一件小事"],
  ["pid-notes", "改 PID 参数之前：先看上一次的阶跃响应记录"],
  ["proofread-zh", "校对中文稿：标点、的地得、数字与单位之间的空格"],
  ["purchase-request", "写采购申请：型号、数量、用途、三家比价各一栏"],
  ["reading-list", "读一篇新论文之后：把它记进组里的阅读清单，写三句摘要"],
  ["refactor-plan", "动一块旧代码之前：先写清它现在的行为与要保住的东西"],
  ["sensor-calibration", "标定传感器时：按温度分段取点，拟合后把残差画出来"],
  ["slides-outline", "准备组会报告：先列提纲与每页的一句话，再做页面"],
  ["telemetry-dashboard", "给遥测数据加一块看板：先定要回答的问题，再选图"],
  ["thesis-format", "排学位论文：照学校模板核目录、页眉、参考文献格式"],
  ["translation-en", "把中文技术文档译成英文：术语先对表，句子不逐字硬译"],
  ["weekly-report", "写周报：本周做完的、卡住的、下周要做的，各不超过三条"],
];

interface Place {
  machine: string;
  kind: SkillSource["kind"];
  location: string;
  label: string;
  items: SkillFound[];
  enabled?: boolean;
  off?: string[];
}

const found = (name: string, description: string, path = `skills/${name}/SKILL.md`, by_name = false): SkillFound => ({ name, description, path, ...(by_name ? { by_name } : {}) });

const OFFICE: SkillFound[] = [
  found("docx", "读写 Word 文档：改正文与修订、套模板、导出 PDF", "docx/SKILL.md"),
  found("pdf", "读写 PDF：抽取文字与表格、合并拆分、填表", "pdf/SKILL.md"),
  found("pptx", "做演示文稿：先列提纲，再逐页成稿", "pptx/SKILL.md"),
  found("xlsx", "读写 Excel 表格：公式、透视表、图表", "xlsx/SKILL.md"),
];

const SUPERPOWERS: SkillFound[] = [
  ["brainstorming", "动手做新功能之前：先把要求问清，列出几种做法"],
  ["dispatching-parallel-agents", "有几件互不相干的事时：分给几个子代理同时做"],
  ["executing-plans", "照写好的计划分批执行，每批之后停下来给人看"],
  ["finishing-a-development-branch", "一条分支做完之后：合并、提请求还是丢弃，列给人选"],
  ["receiving-code-review", "收到审查意见之后：逐条核实再改，不照单全收"],
  ["requesting-code-review", "做完一块要紧的改动之后：请人审查再往下走"],
  ["root-cause-tracing", "错误出在调用链深处时：一层层往回找最初的触发处"],
  ["subagent-driven-development", "照计划逐项实现，每项交给一个新的子代理并审查"],
  ["systematic-debugging", "遇到缺陷或测试失败时：先查清根因，再动手修"],
  ["test-driven-development", "写功能或修缺陷时：先写一个会失败的测试"],
  ["using-git-worktrees", "要和手上的活隔开做一件事时：另开一棵工作树"],
  ["verification-before-completion", "说「做完了」之前：把验证的命令跑一遍，拿出输出"],
  ["writing-plans", "有了定稿的设计之后：写成一步步可执行的计划"],
  ["writing-skills", "新写或修改一个技能时：先试它不在时模型会怎样做"],
].map(([name, description]) => found(`superpowers:${name}`, description!, `skills/${name}/SKILL.md`));

/** A plugin of a hundred and twenty commands, as some are. */
const GIT_FLOW: SkillFound[] = Array.from({ length: 120 }, (_, at) => {
  const verbs = ["feature", "release", "hotfix", "support", "bugfix", "chore"];
  const steps = ["start", "finish", "publish", "track", "rebase", "delete", "list", "diff", "checkout", "pull", "rename", "squash", "tag", "sync", "status", "abort", "continue", "review", "merge", "cleanup"];
  const verb = verbs[at % verbs.length]!;
  const step = steps[Math.floor(at / verbs.length)]!;
  return found(`git-flow:${verb}-${step}`, `${verb} 分支的 ${step}：照 git-flow 的约定执行并检查工作区是否干净`, `commands/${verb}/${step}.md`, at % 3 !== 0);
});

function places(size: SpecimenSkillsSize): Place[] {
  if (size === "none") return [{ machine: "desktop", kind: "claude", location: "C:/Users/me/.claude", label: "Claude Code C:/Users/me/.claude", items: [] }];
  const few: Place[] = [
    {
      machine: "desktop",
      kind: "claude",
      location: "C:/Users/me/.claude",
      label: "Claude Code C:/Users/me/.claude",
      items: [found("pdf", "读写 PDF：抽取文字与表格、合并拆分、填表"), found("slides", "做演示文稿：先列提纲，再逐页成稿"), found("review-pr", "审一个合并请求：读差异、跑测试、逐条给意见", "commands/review-pr.md", true)],
      enabled: true,
      off: ["slides"],
    },
    { machine: "desktop", kind: "claude-plugin", location: "C:/Users/me/.claude/plugins/cache/superpowers/4.0.3", label: "Claude Code plugin superpowers", items: SUPERPOWERS },
    { machine: "desktop", kind: "codex", location: "C:/Users/me/.agents/skills", label: "Codex C:/Users/me/.agents/skills", items: [found("frontend-design", "做新界面或重做旧界面时：先定视觉方向，再写代码", "frontend-design/SKILL.md"), found("release-notes", "写发版说明：按用户看得见的变化与修好的问题分两节", "release-notes/SKILL.md")] },
    { machine: "desktop", kind: "codex", location: "C:/Users/me/.codex/skills", label: "Codex C:/Users/me/.codex/skills", items: OFFICE, enabled: true },
    { machine: "laptop", kind: "claude", location: "C:/Users/me/.claude", label: "Claude Code C:/Users/me/.claude", items: [found("blender-scene", "在 Blender 里搭场景：先摆相机与灯，再放物体"), found("unity-build", "打 Unity 包之前：核对场景列表、平台与版本号")] },
    // Places that hold nothing are found too, and are not shown.
    { machine: "laptop", kind: "codex", location: "C:/Users/me/.codex/skills", label: "Codex C:/Users/me/.codex/skills", items: [] },
    { machine: "server", kind: "claude", location: "/root/.claude", label: "Claude Code /root/.claude", items: [] },
    { machine: "lab", kind: "claude", location: "/home/me/.claude", label: "Claude Code /home/me/.claude", items: [] },
  ];
  if (size === "few") return few;
  return [
    ...few,
    { machine: "desktop", kind: "folder", location: "D:/work/team-skills", label: "D:/work/team-skills", items: [found("lab-booking", "预约实验台之前：先查共享日历，避开别人的时段", "lab-booking/SKILL.md"), found("sample-labels", "给样品贴标签：编号、日期、经手人，三样都要", "sample-labels/SKILL.md"), found("waste-disposal", "处理实验废液：按类别分桶，登记后再送走", "waste-disposal/SKILL.md")], enabled: true },
    { machine: "laptop", kind: "claude-plugin", location: "C:/Users/me/.claude/plugins/cache/git-flow/2.1.0", label: "Claude Code plugin git-flow", items: GIT_FLOW, enabled: true, off: GIT_FLOW.slice(3).map((item) => item.name) },
    { machine: "lab", kind: "claude", location: "/home/me/.claude-train", label: "Claude Code /home/me/.claude-train", items: [found("slurm-jobs", "交训练作业之前：查队列与配额，写好检查点路径"), found("gpu-triage", "显卡报错或掉卡时：先看 dmesg 与 nvidia-smi，再决定重启"), found("dataset-card", "新增一份数据集时：写清来源、许可、切分与已知问题"), found("wandb-report", "一轮训练跑完之后：把曲线与超参数整理成一页报告")], enabled: true },
    { machine: "lab", kind: "codex", location: "/home/me/.codex/skills", label: "Codex /home/me/.codex/skills", items: OFFICE },
    { machine: "server", kind: "claude", location: "/root/.claude-ops", label: "Claude Code /root/.claude-ops", items: [found("nginx-reload", "改 nginx 配置之后：先 `nginx -t`，再平滑重载"), found("backup-verify", "每周核一次备份：随机抽一份恢复到临时库比对")] },
    { machine: "studio", kind: "claude", location: "C:/Users/me/.claude", label: "Claude Code C:/Users/me/.claude", items: [found("color-grade", "给成片调色：先统一白平衡，再做风格"), found("subtitle-timing", "对字幕时间轴：按语音起止对齐，单条不超过两行"), found("render-queue", "提交渲染队列之前：核对分辨率、帧率与输出路径")], enabled: true },
  ];
}

/** A source's number, as the node makes one: sixteen hexadecimal digits. */
function numberOf(place: Place): string {
  let hash = 0x811c9dc5;
  for (const char of `${place.machine}\n${place.kind}\n${place.location}`) hash = Math.imul(hash ^ char.charCodeAt(0), 0x01000193) >>> 0;
  return `${hash.toString(16).padStart(8, "0")}${(Math.imul(hash, 0x9e3779b1) >>> 0).toString(16).padStart(8, "0")}`;
}

/** What a found skill's file says, as its computer would give it. */
function foundText(item: SkillFound): string {
  const name = item.name.split(":").pop()!;
  return `---\nname: ${name}\ndescription: ${item.description}\n---\n\n# ${name}\n\n${item.description}。\n\n## 步骤\n\n1. 先看清要做的事属于哪一种情形。\n2. 照下面的清单逐项做，每一项做完留下证据。\n3. 做完后用一句话说明结果与没做到的地方。\n\n## 注意\n\n- 拿不准时先问，不要猜。\n- 改动别人的东西之前先说一声。\n`;
}

export interface SpecimenSkills {
  calls: SkillCalls;
  /** A found skill's file, read on its computer; fails for one offline. */
  read(machine: string, path: string): Promise<string>;
}

/** `way`: `old`, as a computer of the release before answers, which picks
 *  no skill alone; `phone`, as a device that changes none of the account's
 *  own skills and has no folders. `slow`: how many times as long it takes
 *  to answer, for looking at what the page does meanwhile. */
export function specimenSkills(size: SpecimenSkillsSize = "few", way: "old" | "phone" | null = null, slow = 1): SpecimenSkills {
  slowed = slow;
  const kept: SkillFolder[] =
    size === "none" ? [] : [RELEASE_NOTES, PAPER_REVIEW, LAB_SAFETY, DOCX_REPORT, ...(size === "many" ? MORE.map(([name, description]) => skill(name, description, `## ${name}\n\n${description}。\n\n1. 先核对前提。\n2. 照清单逐项做。\n3. 记下结果。`)) : [])].map((one) => structuredClone(one));
  /** Every version of each skill, by its name, the oldest first. */
  const history = new Map<string, { version: number; at: number; files: SkillFile[] }[]>();
  /** When each was last written, and where. */
  const written = new Map<string, { at: number; by: string }>();
  const begun = Date.now() - 3 * 86_400_000;
  kept.forEach((one, at) => {
    history.set(one.name, [{ version: 1, at: begun, files: one.files }]);
    written.set(one.name, { at: begun - at * 5_400_000, by: at % 3 === 0 ? "laptop" : "desktop" });
  });
  const keep = (made: SkillFolder) => {
    history.set(made.name, [...(history.get(made.name) ?? []), { version: made.version, at: Date.now(), files: made.files }]);
    written.set(made.name, { at: Date.now(), by: "desktop" });
  };
  /** Those taken down, kept with their versions. */
  const gone: SkillFolder[] = size === "none" ? [] : [skill("old-changelog", "写更新日志的旧做法，已并入 release-notes", "见 release-notes。"), skill("draft-poster", "做学术海报时的版式草稿", "标题、三栏、结论放右下。")];
  for (const one of gone) written.set(one.name, { at: begun - 20 * 86_400_000, by: "laptop" });

  const sources: SkillSource[] = places(size).map((place) => ({ id: numberOf(place), machine: place.machine, kind: place.kind, location: place.location, label: place.label, items: place.items, enabled: !!place.enabled }));
  let off: string[] = places(size).flatMap((place) => (place.off ?? []).map((name) => `${numberOf(place)}/${name}`));
  /** The skills picked one by one of sources not used whole. */
  let picks: string[] = [];
  /** A folder the account named is a source while it is named. */
  const used = (one: SkillSource) => one.enabled || one.kind === "folder";
  /** The specimen account's skills as folders, this computer's here. */
  const folders: SkillFolders = {
    here: /Windows/i.test(navigator.userAgent) ? "C:\\Users\\me\\.fastctx\\skills" : "/home/me/.fastctx/skills",
  };
  const said = (): SkillSources => ({ sources: structuredClone(sources).map((one) => ({ ...one, enabled: used(one) })), off: [...off], picks: way === "old" ? null : [...picks], folders: structuredClone(folders) });
  const picked: PickedFolder = {
    folder: "Deploy-Checks",
    files: [
      textFile(SKILL_FILE, "---\ndescription: 上线之前：跑一遍冒烟检查，看监控有没有报警\n---\n\n先跑 `run.sh`，全绿再上线；有报警先找值班的人。\n"),
      { ...textFile("run.sh", "#!/bin/sh\nset -e\ncurl -fsS http://localhost:8080/health\n"), executable: true },
    ],
  };
  const headOf = (one: SkillFolder, retired: boolean): SkillHead => ({
    name: one.name,
    title: "",
    description: one.description,
    version: one.version,
    files: one.files.length,
    bytes: one.files.reduce((sum, file) => sum + (file.data ? Math.floor((file.data.length * 3) / 4) : 0), 0),
    at: written.get(one.name)?.at ?? null,
    by: written.get(one.name)?.by ?? null,
    retired,
  });
  const calls: SkillCalls = {
    list: async () => {
      await pause(120);
      return kept.map(({ name, description }) => ({ name, description }));
    },
    heads: async () => {
      await pause(140);
      return [...kept.map((one) => headOf(one, false)), ...gone.map((one) => headOf(one, true))];
    },
    read: async (_hub, _account, name) => {
      await pause(80);
      const one = kept.find((skill) => skill.name === name);
      return one ? structuredClone(one) : null;
    },
    write: async (_hub, _account, name, expected, files) => {
      await pause(300);
      const at = kept.findIndex((one) => one.name === name);
      const standing = at < 0 ? null : kept[at]!.version;
      if (expected !== standing) return { current: standing === null ? null : { version: standing, deleted: false } };
      if (at < 0 && kept.some((one) => skillKey(one.name) === skillKey(name))) throw new Error(`a skill named ${name} already exists`);
      const made = folder(name, (standing ?? history.get(name)?.at(-1)?.version ?? 0) + 1, files);
      if (at < 0) kept.push(made);
      else kept[at] = made;
      keep(made);
      return true;
    },
    edit: async (_hub, _account, name, expected, changes) => {
      await pause(300);
      const at = kept.findIndex((one) => one.name === name);
      if (at < 0) return { current: null };
      if (kept[at]!.version !== expected) return { current: { version: kept[at]!.version, deleted: false } };
      let files = kept[at]!.files;
      for (const change of changes) {
        files = files.filter((file) => file.path !== (change.change === "put" ? change.file.path : change.path));
        if (change.change === "put") files.push(change.file);
      }
      const made = folder(name, expected + 1, files);
      kept[at] = made;
      keep(made);
      return true;
    },
    remove: async (_hub, _account, name, expected) => {
      await pause(200);
      const at = kept.findIndex((one) => one.name === name);
      if (at < 0) return { current: null };
      if (kept[at]!.version !== expected) return { current: { version: kept[at]!.version, deleted: false } };
      gone.push(...kept.splice(at, 1));
      return true;
    },
    rename: async (_hub, _account, name, to) => {
      await pause(200);
      const at = kept.findIndex((one) => one.name === name);
      if (at < 0) return { current: null };
      if (kept.some((one, index) => index !== at && skillKey(one.name) === skillKey(to))) throw new Error(`a skill named ${to} already exists`);
      const made = { ...kept[at]!, name: to, version: kept[at]!.version + 1 };
      kept[at] = made;
      history.set(to, history.get(name) ?? []);
      if (to !== name) history.delete(name);
      keep(made);
      return true;
    },
    versions: async (_hub, _account, name) => {
      await pause(120);
      return (history.get(name) ?? []).map(({ version, at }, index) => ({ version, at, by: index % 2 ? "laptop" : "desktop", retired: false })).reverse();
    },
    restore: async (_hub, _account, name, version) => {
      await pause(200);
      const at = kept.findIndex((one) => one.name === name);
      const found = history.get(name)?.find((one) => one.version === version);
      if (at < 0 || !found) return { current: null };
      const made = folder(name, kept[at]!.version + 1, found.files);
      kept[at] = made;
      keep(made);
      return true;
    },
    revive: async (_hub, _account, name) => {
      await pause(200);
      const at = gone.findIndex((one) => one.name === name);
      if (at < 0) return { current: null };
      if (kept.some((one) => skillKey(one.name) === skillKey(name))) throw new Error(`a skill named ${name} already exists`);
      const [back] = gone.splice(at, 1);
      kept.push({ ...back!, version: back!.version + 1 });
      written.set(name, { at: Date.now(), by: "desktop" });
      return true;
    },
    forget: async (_hub, _account, name, version) => {
      await pause(200);
      const at = gone.findIndex((one) => one.name === name);
      const standing = at >= 0 ? gone[at]! : kept.find((one) => one.name === name);
      if (standing && version > 0 && standing.version !== version) return { current: { version: standing.version, deleted: at >= 0 } };
      if (at >= 0) gone.splice(at, 1);
      return true;
    },
    sources: async () => {
      await pause(160);
      return said();
    },
    setSource: async (_hub, _account, source, enabled, names) => {
      await pause(220);
      for (const one of sources) if (one.id === source) one.enabled = enabled;
      off = [...off.filter((key) => !key.startsWith(`${source}/`)), ...names.map((name) => `${source}/${name}`)];
      picks = picks.filter((key) => !key.startsWith(`${source}/`));
      return said();
    },
    setSkill: async (_hub, _account, source, name, on) => {
      await pause(220);
      const one = sources.find((held) => held.id === source);
      if (!one?.items.some((item) => item.name === name)) throw new Error(`the source holds no skill named ${name}`);
      const key = `${source}/${name}`;
      if (!used(one)) picks = [...picks.filter((held) => held !== key), ...(on ? [key] : [])];
      else {
        off = [...off.filter((held) => held !== key), ...(on ? [] : [key])];
        // A source none of whose skills is left on is used no longer.
        if (one.kind !== "folder" && one.items.every((item) => off.includes(`${source}/${item.name}`))) {
          one.enabled = false;
          off = off.filter((held) => !held.startsWith(`${source}/`));
        }
      }
      return said();
    },
    edits: way !== "phone",
    ...(way === "phone" ? {} : device(sources, () => said(), (id) => (off = off.filter((key) => !key.startsWith(`${id}/`))), size, picked)),
  };
  return {
    calls,
    read: async (machine, path) => {
      await pause(260);
      if (machine === "studio") throw new Error("studio is offline");
      const source = sources.find((one) => one.machine === machine && path.startsWith(one.location));
      const item = source?.items.find((one) => path === `${source.location}/${one.path}`);
      if (!item) throw new Error(`${path}: no such file`);
      return foundText(item);
    },
  };
}

/** What a computer adds to the calls: naming a folder of it, picking and
 *  opening one. */
function device(sources: SkillSource[], said: () => SkillSources, forgotten: (id: string) => void, size: SpecimenSkillsSize, picked: PickedFolder): Pick<SkillCalls, "nameFolder" | "pickPath" | "open" | "pick"> {
  return {
    nameFolder: async (_hub, _account, path, named) => {
      await pause(260);
      const place: Place = { machine: "desktop", kind: "folder", location: path, label: path, items: [found("lab-booking", "预约实验台之前：先查共享日历，避开别人的时段", "lab-booking/SKILL.md"), found("sample-labels", "给样品贴标签：编号、日期、经手人，三样都要", "sample-labels/SKILL.md")] };
      const id = numberOf(place);
      const at = sources.findIndex((one) => one.id === id);
      if (at >= 0) sources.splice(at, 1);
      forgotten(id);
      if (named) sources.push({ id, machine: place.machine, kind: place.kind, location: place.location, label: place.label, items: place.items, enabled: true });
      return said();
    },
    pickPath: async () => {
      await pause(200);
      return "D:/work/team-skills";
    },
    // A plain browser opens no folder: the button is there to be seen.
    open: async () => {
      await pause(80);
    },
    // The larger specimen picks a folder of several skills, one of them by
    // a name the account's skills have already.
    pick: async () => {
      await pause(200);
      if (size !== "many") return structuredClone(picked);
      const one = (folder: string, description: string): SkillFile[] => [textFile(`${folder}/${SKILL_FILE}`, `---\ndescription: ${description}\n---\n\n照清单逐项做。\n`), textFile(`${folder}/checklist.md`, "- [ ] 第一项\n")];
      return { folder: "team-skills", files: [...one("lab-booking", "预约实验台之前：先查共享日历，避开别人的时段"), ...one("sample-labels", "给样品贴标签：编号、日期、经手人，三样都要"), ...one("release-notes", "写发版说明"), textFile("README.md", "组里的技能。\n")] };
    },
  };
}
