// The specimen's account skills, each a folder called by its name, kept for
// the page's life with the hub's own rules on names and versions, every
// version kept; a folder to import, as one picked on this device.

import { SKILL_FILE, readSkillText, skillKey, skillText, textFile, fileText, type PickedFolder, type SkillCalls, type SkillFile, type SkillFolder, type SkillFolders, type SkillSource } from "../world/skills";

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** A small picture, as a skill's folder may hold one beside its words. */
const PICTURE = "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAJ0lEQVR4nGP8z8DwnwEJMDEwMDAyMDAwMv5nYGBiQAP/kRUwMDAAAMIZBQ1g2GV8AAAAAElFTkSuQmCC";

function skill(name: string, description: string, instructions: string, files: SkillFile[] = []): SkillFolder {
  return { name, description, version: 1, files: [textFile(SKILL_FILE, skillText(name, description, instructions)), ...files] };
}

/** A folder as kept: called by its name, described by its SKILL.md. */
function folder(name: string, version: number, files: SkillFile[]): SkillFolder {
  const said = readSkillText(fileText(files.find((file) => file.path === SKILL_FILE) ?? { path: SKILL_FILE, data: null }) ?? "");
  return { name, description: said.description ?? "", version, files };
}

export function specimenSkills(): SkillCalls {
  const kept: SkillFolder[] = [
    skill(
      "release-notes",
      "写发版说明、更新日志时：先列用户看得见的变化，再列修好的问题",
      "## 发版说明\n\n1. 用 `scripts/changelog.py` 列出这一版与上一版之间的提交。\n2. 先写用户看得见的变化，一条一句。\n3. 再写修好的问题，写清以前怎样、现在怎样。\n4. 照 `templates/notes.md` 的样子排。不写内部重构。",
      [
        textFile("scripts/changelog.py", 'import subprocess\nimport sys\n\n\ndef commits(since: str) -> list[str]:\n    out = subprocess.check_output(["git", "log", "--format=%s", f"{since}..HEAD"], text=True)\n    return [line for line in out.splitlines() if line]\n\n\nif __name__ == "__main__":\n    for subject in commits(sys.argv[1]):\n        print(f"- {subject}")\n'),
        textFile("templates/notes.md", "# {版本}\n\n## 看得见的变化\n\n- \n\n## 修好的问题\n\n- \n"),
        { path: "templates/header.png", data: PICTURE },
      ],
    ),
    skill(
      "paper-review",
      "审一篇论文或技术报告时用：按贡献、证据、复现三件事给意见",
      "## 审稿\n\n照 `checklist.md` 逐条过：\n\n- 贡献：它声称做成了什么，和已有的比新在哪里。\n- 证据：每个结论由哪张图、哪组实验支撑。\n- 复现：数据、代码、超参数是否给全。",
      [textFile("checklist.md", "- [ ] 贡献说清了吗\n- [ ] 每个结论都有证据\n- [ ] 数据、代码、超参数给全了\n")],
    ),
    skill("lab-safety", "动机房的机器之前：先看有没有人在用，晚上十点后不重启", "先 `w` 看谁在线、跑着什么作业；有人在用就别动。晚上十点之后不重启任何一台。"),
  ];
  /** Every version of each skill, by its name, the oldest first. */
  const history = new Map<string, { version: number; at: number; files: SkillFile[] }[]>();
  const begun = Date.now() - 3 * 86_400_000;
  for (const one of kept) history.set(one.name, [{ version: 1, at: begun, files: one.files }]);
  const keep = (made: SkillFolder) => history.set(made.name, [...(history.get(made.name) ?? []), { version: made.version, at: Date.now(), files: made.files }]);
  /** Skills found where Claude Code keeps its own, on the specimen's
   *  computers. */
  const found: SkillSource[] = [
    {
      id: "3f2a9c1e5b7d0a41",
      machine: "书房的电脑",
      kind: "claude",
      location: "C:/Users/me/.claude",
      label: "Claude Code C:/Users/me/.claude",
      items: [
        { name: "pdf", description: "读写 PDF：抽取文字与表格、合并拆分、填表", path: "skills/pdf/SKILL.md" },
        { name: "slides", description: "做演示文稿：先列提纲，再逐页成稿", path: "skills/slides/SKILL.md" },
      ],
      enabled: false,
    },
  ];
  /** The specimen account's skills as folders, this computer's here. */
  const folders: SkillFolders = {
    here: /Windows/i.test(navigator.userAgent) ? "C:\\Users\\me\\.fastctx\\skills" : "/home/me/.fastctx/skills",
  };
  const picked: PickedFolder = {
    folder: "Deploy-Checks",
    files: [
      textFile(SKILL_FILE, "---\ndescription: 上线之前：跑一遍冒烟检查，看监控有没有报警\n---\n\n先跑 `run.sh`，全绿再上线；有报警先找值班的人。\n"),
      { ...textFile("run.sh", "#!/bin/sh\nset -e\ncurl -fsS http://localhost:8080/health\n"), executable: true },
    ],
  };
  return {
    list: async () => {
      await pause(120);
      return kept.map(({ name, description }) => ({ name, description }));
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
      kept.splice(at, 1);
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
      return (history.get(name) ?? []).map(({ version, at }) => ({ version, at, by: null, retired: false })).reverse();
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
    sources: async () => {
      await pause(120);
      return { sources: structuredClone(found), off: [], folders: structuredClone(folders) };
    },
    useSource: async (_hub, _account, source, enabled) => {
      await pause(200);
      for (const one of found) if (one.id === source) one.enabled = enabled;
      return { sources: structuredClone(found), off: [], folders: structuredClone(folders) };
    },
    // A plain browser opens no folder: the button is there to be seen.
    open: async () => {
      await pause(80);
    },
    pick: async () => {
      await pause(200);
      return structuredClone(picked);
    },
  };
}
