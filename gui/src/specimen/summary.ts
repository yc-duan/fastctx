import type { SourceOf, Assignment } from "../side/task-source";
import type { Brief, Publication, Role, View } from "../world/background";
import type { Runner, Reader } from "../world/memories";
import type { Address } from "../world/wire";

function phone(english: boolean, selected: string): Brief {
  return {
    title: english ? "Keep my place" : "换字号后留在原句",
    picture: selected === "phone" ? {
      scene: english ? "A bookmark anchored to a sentence" : "手机书签在字号放大后仍贴着原句",
      strokes: [
        { brush: "oval", color: "mist", args: [122, 153, 90, 7] },
        { brush: "box", color: "paper", args: [48, 12, 148, 138, 22] },
        { brush: "box", color: "ash", args: [58, 24, 128, 114, 12] },
        { brush: "oval", color: "ink", args: [122, 19, 11, 3] },
        { brush: "line", color: "soft", args: [74, 45, 168, 45] },
        { brush: "line", color: "soft", args: [74, 55, 168, 55] },
        { brush: "box", color: "apricot", args: [68, 63, 104, 42, 8] },
        { brush: "flow", color: "bold", args: [79, 75, 98, 76, 118, 75, 140, 76, 162, 75] },
        { brush: "flow", color: "bold", args: [79, 89, 97, 89, 115, 90, 132, 89, 150, 90] },
        { brush: "poly", color: "clay", args: [157, 62, 173, 62, 173, 102, 165, 94, 157, 102] },
        { brush: "line", color: "soft", args: [74, 117, 168, 117] },
        { brush: "line", color: "soft", args: [74, 127, 168, 127] },
        { brush: "poly", color: "paper", args: [172, 138, 186, 138, 186, 124] },
      ],
    } : selected,
    steps: [
      { state: "done", text: english ? "Check what bookmarks save" : "查清书签保存了什么" },
      { state: "done", text: english ? "Reproduce the shift" : "复现调大字号后的偏移" },
      { state: "focus", text: english ? "Save the sentence position" : "改用段落和句子定位" },
      { state: "next", text: english ? "Reopen two old bookmarks" : "用两种字号打开旧书签" },
      { state: "waiting", text: english ? "Test rotation on the tablet" : "等平板到手再测横竖屏切换" },
    ],
  };
}

/** The preview uses one in-memory assignment per account. Opening the
 * settings and a conversation must show the same independent choices. */
const samples = new Map<string, Assignment>();

export function sampleTasks(reader: Reader): Assignment {
  const key = JSON.stringify([reader.hub, reader.account]);
  const existing = samples.get(key);
  if (existing) return existing;
  // Restoring a previously visible conversation can precede loading the
  // requested sample. The setting belongs to the page's account either way.
  const params = new URLSearchParams(location.search);
  const enabled = params.get("s") === "summary" || !!params.get("summary");
  const illustrate = params.get("summary") !== "text";
  const runner: Runner = { machine: "desktop", device: "desktop", dir: "C:\\Users\\me\\.codex", model: "gpt-5.5", effort: "low" };
  const now = new Date().toISOString();
  const views: Record<Role, View> = {
    plan: enabled ? { version: 1, settings: { on: true, runner, since: now, illustrate } } : { version: null, settings: null },
    goal: { version: null, settings: null },
  };
  const listeners = new Set<Parameters<Assignment["follow"]>[0]>();
  const sample: Assignment = {
    reader,
    ask: async (action) => {
      if (action.action === "logins") return {
        kind: "logins",
        choices: [
          { name: "me@example.com", runner, models: ["gpt-5.5", "gpt-5.4-mini"], efforts: { "gpt-5.5": ["low", "medium", "high"] } },
          { name: "work@example.com", runner: { ...runner, dir: runner.dir + "-work" }, models: ["gpt-5.4-mini"] },
          { name: "studio@example.com", runner: { machine: "desktop", device: "desktop", dir: "C:\\Users\\me\\.gemini", host: "antigravity", model: null }, models: ["Gemini Flash"], efforts: { "Gemini Flash": ["low", "high"] } },
          { name: "Studio API", runner: { ...runner, dir: "/Users/me/.codex-api" }, models: ["studio/text-v2:fast", "studio/chat"], efforts: { "studio/text-v2:fast": ["low", "high", "max"], "studio/chat": [] } },
          {
            name: "cy@example.com", runner: {
              machine: "cy-mac", device: "cy-mac", dir: "/Users/cy/.codex", model: null,
              via: { owner: "cy", keeper: { machine: "desktop", device: "desktop" }, grant: "sample", default_login: true },
            },
            models: ["gpt-5.5"], efforts: { "gpt-5.5": ["low", "medium", "high"] },
          },
          { name: "studio@example.com", runner: { ...runner, machine: "laptop", device: "laptop", dir: "/Users/me/.codex" }, models: ["gpt-5.5"] },
        ],
      };
      if (action.action === "view") return { kind: "view", view: views[action.role] };
      if (action.action === "brief_page") return { kind: "brief_page", page: { settings: views.plan.version ?? 0, cards: [], before: null } };
      const old = views[action.role];
      if (old.version !== action.expected) throw new Error("assignment changed");
      const settings = action.action === "configure"
        ? { runner: action.runner, on: true, since: now,
            ...(action.role === "plan" ? { illustrate: action.illustrate ?? old.settings?.illustrate ?? true } : {}) }
        : { ...old.settings!, on: action.on };
      const next = { version: (old.version ?? 0) + 1, settings };
      views[action.role] = next;
      for (const draw of listeners) draw(action.role, next);
      return { kind: "saved" };
    },
    follow(render) {
      listeners.add(render);
      render("plan", views.plan);
      render("goal", views.goal);
      return () => listeners.delete(render);
    },
    retry() {},
  };
  samples.set(key, sample);
  return sample;
}

export function taskSample(owner: Address, version: number, english: boolean, selected: string | null): SourceOf {
  const card: Publication = {
    owner, version, settings: 1, at: new Date().toISOString(),
    brief: selected ? phone(english, selected === "text" ? "phone" : selected) : null,
  };
  return (show) => {
    const account = sampleTasks({ account: "me", hub: "home" });
    show({
      ...account,
      brief: (take) => account.follow((role, view) => {
        if (role !== "plan") return;
        if (!view?.settings?.on) return take(null);
        const brief = card.brief && view.settings.illustrate === false ? { ...card.brief, picture: null } : card.brief;
        const settings = view.version ?? 1;
        take({ page: { settings, cards: brief ? [{ ...card, published: card.at, revision: 1, settings, brief }] : [], before: null } });
      }),
    });
    return () => show(null);
  };
}
