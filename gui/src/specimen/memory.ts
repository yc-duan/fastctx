// Preview-only account state. No model, local files or Tauri IPC are involved.
import type { Endpoint } from "../memories/page";
import type { Choice, Collection, Dialogue, Entry, Overview, Reader, Settings, Status } from "../world/memories";

const samples = new Map<string, Endpoint>();
const choices: Choice[] = [
  ["desktop", "me@example.com", "C:\\Users\\me\\.codex"],
  ["desktop", "work@example.com", "C:\\Users\\me\\.codex-work"],
  ["laptop", "studio@example.com", "/Users/me/.codex"],
].map(([machine, name, dir]) => ({
  runner: { machine: machine!, device: machine!, dir: dir!, model: null },
  name: name!, models: ["gpt-6-luna", "gpt-6.1-sol", "gpt-5.4-mini"],
  efforts: { "gpt-6-luna": ["low", "medium", "high"], "gpt-6.1-sol": ["low", "medium", "high", "xhigh"], "gpt-5.4-mini": ["low", "medium", "high"] },
}));

choices.push({ runner: { machine: "laptop", device: "laptop", dir: "/Users/me/.gemini", host: "antigravity", model: null },
  name: "studio@example.com", models: ["Gemini Flash"], efforts: { "Gemini Flash": ["low", "high"] } });

choices.push({
  runner: {
    machine: "cy-mac", device: "cy-mac", dir: "/Users/cy/.codex", model: null,
    via: { owner: "cy", keeper: { machine: "desktop", device: "desktop" }, grant: "sample", default_login: true },
  },
  name: "cy@example.com", models: ["gpt-5.5"], efforts: { "gpt-5.5": ["low", "medium", "high"] },
});

export function sampleMemory(params: URLSearchParams, english: boolean): Endpoint {
  function find(reader: Reader) {
    const key = JSON.stringify([reader, english, params.get("memory")]);
    let found = samples.get(key);
    if (!found) {
      found = specimen(params.get("memory"), english);
      samples.set(key, found);
    }
    return found;
  }
  return {
    ask: (reader, action) => find(reader).ask(reader, action),

  };
}

function specimen(mode: string | null, english: boolean): Endpoint {
  const t = (zh: string, en: string) => english ? en : zh;
  const at = (minutes = 0) => new Date(Date.now() - minutes * 60_000).toISOString();
  const projects = [{ id: "sample-mark50", name: "mark50" }, { id: "sample-ingest", name: "ingest" }];
  const status: Status = {
    settings: 1, stage: mode === "busy" ? "running" : "ready", day: at().slice(0, 10),
    can_message: true, requests: 34, input: 54318, cached: 48461, output: 1640,
    at: at(2), completed: at(2), requested: null, import: null,
    model: "gpt-6-luna", problem: null, retry: null, changed: 2, pending: 0,
  };
  const settings: Settings = {
    runner: { ...choices[0]!.runner, model: status.model, effort: "medium" },
    on: mode !== "paused", since: at(8640), requested: null,
  };
  const fresh = mode === "off" || mode === "classic" || mode === "past";
  const view: Overview = { routing: true, dream: {version:null,schedule:null}, version: fresh ? null : 1, projects, settings: fresh ? null : settings,
    status: fresh ? null : status, collections: [], intake: fresh ? {
      used_classic: mode !== "off", notes: mode === "classic" ? 68 : 0,
      projects: mode === "classic" ? 7 : 0,
    } : null };
  const books = new Map<string, Collection>();
  let serial = 0;
  function book(key: string) {
    if (!books.has(key)) books.set(key, { key, project: projects.find((p) => p.id === key) ?? null, entries: [], version: null });
    return books.get(key)!;
  }
  function add(key: string, title: string, text: string, category: Entry["category"], quote: string, minutes: number) {
    const b = book(key);
    const changed = at(minutes);
    const id = ++serial;
    b.entries.push({ id, title, text, category, terms: [], pinned: !quote, changed });
    b.version = serial;
  }
  if (!fresh && mode !== "empty") {
    add("personal", t("采访录音的整理方式", "Transcribing interviews"),
      t("整理访谈时，保留受访者的原话。删去停顿或调整语序的地方，另放一份编辑稿。", "Keep the original words of an interview intact. Use a separate edited copy for cuts or changes in phrasing."),
      "preference", t("这份原样留下，剪掉停顿的单独放一份。", "Keep this original and make the cuts in a separate copy."), 23);
    add("personal", t("看图时的标注", "Annotations on drawings"),
      t("交付设计图时，尺寸用毫米，打印比例放在图纸右下角。", "Use millimeters for dimensions, with print scale in the lower right corner."),
      "preference", "", 1720);
    add("personal", t("周末徒步", "Weekend walks"),
      t("上次到北坡时手机没信号，事先下载的等高线地图派上了用场。", "On the last trip up the north slope there was no signal. The downloaded contour map worked offline."),
      "lesson", t("北坡全程离线，用了之前存的地图。", "The entire north slope was offline. We used the saved map."), 5700);
    add("sample-mark50", t("控制板第二版", "Controller, revision two"),
      t("第二版保留原接口，传感器的接线方向与第一版相同。", "The second version kept the original connector and sensor orientation."),
      "decision", t("按第一版的方向，接口也留下。", "Keep the first version’s orientation and connector."), 650);
  }

  if (mode === "many") {
    const subjects = [
      ["河岸鸟类观察", "Riverside bird survey", "按清晨、傍晚分开记录鸟群数量。", "Count morning and evening flocks separately."],
      ["旧地图数字化", "Digitizing old maps", "扫描图边缘保留原版的比例尺和图例。", "Keep the original scale and legend in each scan."],
      ["暗房冲洗记录", "Developing film", "水温和显影时间都写在底片袋上。", "Write temperature and development time on the sleeve."],
      ["口述史访谈", "Oral history", "保留方言原词，在页边补上释义。", "Keep dialect terms and add margin notes."],
      ["社区菜园", "Community gardens", "每周记录浇水量，雨天单独标注。", "Record watering by week and note rain separately."],
      ["手工书装订", "Bookbinding", "封面先压折痕，再穿蜡线。", "Score the cover before stitching with waxed thread."],
      ["山路采风", "Field recordings", "收声时避开迎风坡，保留一段环境音。", "Shelter the mic and keep a minute of ambience."],
      ["展厅布光", "Gallery lighting", "纸本作品要避开窗边直射光。", "Keep works on paper away from direct sunlight."],
    ] as const;
    const kinds = ["lesson", "decision", "preference", "handoff"] as const;
    for (let i = 0; i < 500; i++) {
      const [zh, en, note, text] = subjects[i % subjects.length];
      const no = Math.floor(i / subjects.length) + 1;
      const name = t(`${zh} · 第 ${no} 次`, `${en} · ${no}`);
      const summary = t(note, text);
      const quote = t(`${zh}第 ${no} 次，${note}`, `${en} session ${no}. ${text}`);
      add("personal", name, summary, kinds[(i + no) % kinds.length], quote, 6100 + i * 630);
      const entry = book("personal").entries.at(-1)!;
      entry.description = summary;
      entry.text = `# ${name}\n\n${summary}\n\n## ${t("整理方法", "Field notes")}\n\n${t("保留日期和现场记录。当天的修订与原件分开归档。", "Keep the date and the original notes. File same-day revisions separately.")}`;
      entry.terms = [t(zh, en)];
    }
    book("personal").entries.sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.changed.localeCompare(a.changed));
  }
  if (mode !== "empty" && !fresh) status.recent = [
    { at: at(2), source: { project: null, kind: "conversation" }, added: 0, updated: 1, removed: 0, topics: [1] },
    { at: at(17), source: { project: "sample-mark50", kind: "conversation" }, added: 0, updated: 0, removed: 0, topics: [] },
    { at: at(650), source: { project: "sample-mark50", kind: "conversation" }, added: 1, updated: 0, removed: 0, topics: [4] },
    { at: at(5700), source: { project: null, kind: "conversation" }, added: 1, updated: 0, removed: 0, topics: [3] },
  ];
  if (mode === "many" && status.recent) {
    const read = (minutes: number, kind: "conversation", project: string | null = null) => ({
      at: at(minutes), source: { project, kind }, added: 0, updated: 0, removed: 0, topics: [],
    });
    status.recent.splice(2, 0, read(21, "conversation", "sample-mark50"), read(37, "conversation"),
      { ...read(110, "conversation"), updated: 1, topics: [5] },
      { ...read(290, "conversation"), added: 1, topics: [6] });
    status.recent.splice(7, 0, { ...read(1650, "conversation"), updated: 1, removed: 1, topics: [7] },
      read(1970, "conversation"), { ...read(3150, "conversation"), added: 2, topics: [8, 9] },
      read(4170, "conversation", "sample-mark50"));
  }
  if (mode === "busy") {
    status.active = { project: "sample-mark50", kind: "conversation" };
    status.active_agents = [status.active, { project: null, kind: "conversation", direct: true }];
  }
  if (mode === "migrating" || mode === "waiting" || mode === "failed") {
    status.import = settings.import = at(12);
    if (mode === "migrating") {
      status.active = { project: "sample-ingest", kind: "note" };
      status.stage = "running";
      const source = status.active;
      const changes = [[3, 1], [1, 4], [0, 3], [2, 2], [4, 0], [2, 1]] as const;
      status.recent = Array.from({ length: 24 }, (_, i) => {
        const [added, updated] = changes[i % changes.length]!;
        return { at: at(4 * i + 1), source, added, updated, removed: 0, topics: [] };
      });
      status.work = { revisions: 2 };
    } else if (mode === "waiting") {
      status.awaiting_completion = true;
    } else {
      status.stage = "failed";
      status.problem = "The organizer did not confirm the source. Saved changes are kept.";
    }
    for (const row of status.recent ?? []) row.source.kind = "note";
  }

  const dialogues = new Map<string, Dialogue>();
  const current = settings.import ? "personal" : status.active?.project ?? "personal";
  dialogues.set(current, { earlier: false, letters: [{
    id: "sample-1", sent: at(21), received: at(21),
    text: t("同一个问题的资料尽量合在一篇里。", "Keep material about the same question together."),
    reply: { at: at(20), text: t("会放在同一篇里，用小节保留不同方案和最后的选择。", "I’ll keep the alternatives and the final choice in sections of the same article.") },
  }] });
  return { ask: async (_, change) => {
    if (change.action === "dream") {
      const dream = view.dream!;
      if (dream.version !== change.expected) throw new Error("memory assignment changed");
      const op = change.change;
      if (op.action === "configure") {
        const next = new Date();
        next.setHours(Math.floor(op.calendar.minute / 60), op.calendar.minute % 60, 0, 0);
        if (next.getTime() <= Date.now()) next.setDate(next.getDate()+1);
        dream.schedule = { on:true, runner:op.runner, calendar:op.calendar, next:next.toISOString(), requested:null, active:null, skipped:0, last:null };
      } else if (dream.schedule) {
        if (op.action === "enable") dream.schedule.on = op.on;
        dream.schedule.requested = op.action === "request" ? at() : null;
      }
      dream.version = (dream.version ?? 0) + 1;
      return {kind:"saved"};
    }
    if (change.action === "dialogue") {
      return { kind: "dialogue", key: change.key, dialogue: structuredClone(dialogues.get(change.key) ?? { earlier: false, letters: [] }) };
    }
    if (change.action === "tell") {
      if (!settings.on || change.expected !== view.version) throw new Error("memory assignment changed");
      const dialogue: Dialogue = dialogues.get(change.key) ?? { earlier: false, letters: [] };
      if (!dialogue.letters.some(l => l.id === change.id)) {
        dialogue.letters.push({ id: change.id, text: change.text, sent: at(), received: at(),
          reply: { at: at(), text: t("这是离线样例，消息只在当前预览中显示。", "This is a local preview. Your message stays in this demo.") } });
      }
      dialogues.set(change.key, dialogue);
      return { kind: "saved" };
    }
    if (mode === "unavailable") throw new Error("The hub is offline");
    if (change.action === "logins") return { kind: "logins", choices: mode === "no-logins" ? [] : structuredClone(choices) };
    if (change.action === "overview") {
      view.dialogues = [...dialogues].map(([key, log]) => ({ key, at: log.letters.at(-1)?.sent ?? at(), version: log.letters.length }));
      view.collections = [...books.values()].filter((b) => b.version !== null).map((b) => ({ key: b.key, version: b.version ?? 0, at: at() }));
      return { kind: "overview", view: structuredClone(view) };
    }
    if (change.action === "directory") {
      const collection = structuredClone(book(change.key));
      for (const e of collection.entries) {
        if (!e.pinned) e.description ??= e.text;
        e.reference = { digest: String(e.changed), bytes: new TextEncoder().encode(JSON.stringify(e)).length };
        e.text = "";
      }
      return { kind: "collection", collection };
    }
    if (change.action === "page") {
      const b = book(change.key);
      if (b.version !== change.version) throw new Error("memories changed elsewhere");
      const byId = new Map(b.entries.map((e) => [e.id, e]));
      const collection = { ...b, entries: structuredClone(change.ids.map((id) => byId.get(id)!)) };
      return { kind: "collection", collection };
    }
    if ("key" in change) {
      const b = book(change.key);
      if (change.expected !== b.version) throw new Error("memories changed elsewhere");
      switch (change.action) {
        case "clear": b.entries = []; break;
        case "delete": b.entries = b.entries.filter((e) => e.id !== change.id); break;
        case "save":
          b.entries = b.entries.filter((e) => e.id !== change.id);
          b.entries.unshift({ id: change.id ?? ++serial, category: "preference", title: change.title,
            text: change.text, terms: [], changed: at(), description: change.description ?? "", pinned: true });
      }
      b.version = (b.version ?? 0) + 1;
    } else {
      if ((change.action === "migrate" ? null : change.expected) !== view.version) throw new Error("memory assignment changed");
      if (change.action === "configure" || change.action === "migrate") {
        if (!view.settings) Object.assign(status, { requests: 0, input: 0, output: 0, cached: 0, completed: null });
        Object.assign(settings, { runner: change.runner, on: true });
        view.intake = null;
      }
      if (change.action === "project_runner") {
        settings.by_project ??= {};
        if (change.runner) settings.by_project[change.project] = change.runner;
        else delete settings.by_project[change.project];
      }
      if (change.action === "enable") settings.on = change.on;
      if (change.action === "migrate") {
        if (!status.import) {
          add("personal", t("画展交接", "Exhibition handover"), t("原画和装裱后的尺寸分两列记录。", "Original and framed dimensions are recorded separately."),
            "lesson", t("尺寸保留两列。", "Keep both dimensions."), 52);
        }
        status.import = settings.import = at();
        status.stage = "running";
        status.active = { project: null, kind: "note" };
        status.recent = [{ at: at(), source: status.active, added: 1, updated: 0, removed: 0, topics: [serial] }];
      }
      if (change.action === "run" || (settings.import && change.action === "enable" && change.on)) {
        status.completed = at();
        if (settings.import) {
          status.import_complete = true;
          status.active = null;
          status.stage = "ready";
          status.problem = null;
          status.awaiting_completion = false;
          settings.import = null;
        }
      }
      status.settings = view.version = (view.version ?? 0) + 1;
      view.settings = settings;
      view.status = status;
    }
    return { kind: "saved" };
  }};
}
