import type { PlanSample } from "../plan/specimen-samples";
import { run, Script } from "./script";
import type { SessionEvent } from "../world/events";
import type { Specimen } from "./sessions";

/** A single saved revision, shown in the plan reader and beside its answer. */
export function reopening(english: boolean, stage?: string | null): {
  plan: PlanSample;
  conversation: Specimen & { later?: SessionEvent[]; rate?: number };
} {
  const s = new Script("2026-11-08T15:30:00Z");
  const t = (zh: string, en: string) => english ? en : zh;
  const user = { kind: "user" as const, machine: "desktop" };
  const title = t("阅读器没有回到上次读的位置", "Reader loses my place");
  s.heard("t1", user, t(
    "手机上把字号调大，再打开这本书，就找不到昨天读到的那句话了。帮我看看。",
    "After I made the text bigger, the book stopped opening at the sentence I was reading. Can you check?",
  ));
  s.started("t1");
  s.say("t1", "message", t(
    "我先查书签里保存了什么，再用两种字号打开同一章。",
    "I’ll check what the bookmark stores and reopen the same chapter at two font sizes.",
  ));
  s.say("t1", "message", t(
    "书签记住了第 32 页。调大字号以后，那句话排到了第 47 页。可以把书签改成记住那句话的位置。",
    "The bookmark saved page 32. With larger type, that sentence moved to page 47. I can anchor the bookmark to the text instead.",
  ), 41);
  s.ended("t1", "completed");
  s.heard("t2", user, t("就这样改，原来的书签也要能用。明天我拿平板来试。", "Go ahead. Keep my old bookmarks working too. I’ll bring a tablet tomorrow."), 36);
  s.started("t2");
  s.say("t2", "message", t(
    "新书签会记下段落和句子的位置。我会把旧书签的页码留着，等你下次打开那一页再转换。",
    "New bookmarks will store the paragraph and sentence. I’ll keep the page number on old bookmarks until you open that page again.",
  ), 4);
  const start = s.events.length;
  if (stage === "tool") {
    s.tool("t2", run("npm run test:bookmarks", "", ""), 2, true);
  } else if (stage === "midchat" || stage === "group" || stage === "answer" || stage === "flow") {
    steps(s, stage, t);
  } else {
    s.say("t2", "thinking", "", 5, true);
  }
  const events = s.recent();
  const later = stage === "flow" ? events.splice(start) : undefined;
  return {
    plan: {
      version: 4, when: t("1 分钟前", "1 min ago"), facts: {},
      source: t(
        "# 换字号后留在原句\n\n同一章里，原来第 32 页的句子在大字号下排到了第 47 页。书签只存页码，重新排版就会偏。\n\n新书签保存段落和句子的位置。旧书签先按原页码打开，能找到正文才转换，找不到就保留页码。\n\n用两种字号和两份旧书签检查重开结果。明天在平板上再测横竖屏切换。",
        "# Keep the reader’s place\n\nThe sentence on page 32 moved to page 47 in large type. Bookmarks store page numbers, so they drift when the text reflows.\n\nSave the paragraph and sentence for new bookmarks. Open old bookmarks by page and convert them only when we can find the text. Keep the page number otherwise.\n\nReopen two old bookmarks at both font sizes. Test rotation on the tablet tomorrow.",
      ),
    },
    conversation: {
      title, agent: "codex", resident: "codex-b61e", machine: "laptop", model: "gpt-5.5", town: "mark50",
      here: "desktop", events, ...(later ? { later, rate: 1.25 } : {}),
    },
  };
}

/** The static examples and the replay share the same events. Each
 * command can be inspected and the actual activity group can be folded. */
function steps(s: Script, stage: string, t: (zh: string, en: string) => string): void {
  const check = (command: string, output: string) =>
    s.tool("t2", run(command, "=== run on laptop (exited 0) ===", output, { duration_ms: 950 }));
  s.say("t2", "thinking", "");
  check("git status --short", " M src/bookmarks.ts");
  check("node scripts/locate.mjs chapter-3", "page 32   paragraph 18   sentence 4");
  const message = t("旧书签指向第 18 段第 4 句。我会调大字号，检查它还能不能回到这句话。",
    "The old bookmark points to paragraph 18, sentence 4. I’ll enlarge the type and check that it still opens there.");
  s.say("t2", "message", message);
  if (stage === "midchat") return;
  s.say("t2", "thinking", "");
  check("node scripts/reopen.mjs --size 16", "page 32   paragraph 18   sentence 4");
  check("node scripts/reopen.mjs --size 22", "page 47   paragraph 18   sentence 4");
  s.say("t2", "thinking", "");
  check("npm run check:positions", "2 positions checked, 0 mismatches");
  check("git diff --stat", "src/bookmarks.ts | 18 +++++++++++++-----");
  if (stage === "group") {
    s.tool("t2", run("npm run test:bookmarks", "", ""), 3, true);
    return;
  }
  check("npm run test:bookmarks", "2 cases passed");
  s.say("t2", "message", t(
    "两种字号都回到了同一句话。旧书签仍能打开，平板横竖屏要等你拿到设备后再验证。",
    "Both font sizes reopened at the same sentence. Old bookmarks still work. Testing rotation will have to wait for the tablet.",
  ));
  s.ended("t2", "completed");
}
