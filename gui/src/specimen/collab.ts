// Model collaboration as the specimen's account has it: its Claude logins
// may ask the reviewer, a GPT on this computer; the scout waits, turned off,
// as the World offers it. The texts are the World's own.

import type { CollabView } from "../world/collab";

const REVIEW = "A colleague is GPT, run by Codex. Use this preset for review, research, isolated experiments or a separate draft. Give it the question, relevant constraints and the evidence you need. Design, changes to shared work and final verification stay with you.";

const SCOUT = "A scout is GPT, run by Codex, sent to look up facts across files, logs and machines. Give it a specific question and the scope to check. It returns findings with sources and gaps in coverage. Its task is read-only.";

/** `?collab=off` shows it before it is turned on, with no preset kept;
 *  `?collab=old-hub` as a hub from before presets keeps it. */
export function specimenCollab(): CollabView {
  const scene = new URLSearchParams(location.search).get("collab");
  const view = whole();
  const { shelved: _, ...kept } = view.collab;
  if (scene === "off") return { ...view, collab: { ...kept, version: 0, on: false, callers: [], callees: [] } };
  if (scene === "old-hub") {
    const callees = kept.callees.map(({ preset: _, ...callee }) => callee);
    return { collab: { ...kept, callees }, default_prompt: view.default_prompt };
  }
  return view;
}

function whole(): CollabView {
  return {
    collab: {
      version: 3,
      on: true,
      callers: [
        { machine: "desktop", agent: "claude", home: null },
        { machine: "laptop", agent: "claude", home: null },
        { machine: "server", agent: "claude", home: null },
        { machine: "gpu", agent: "claude", home: null },
      ],
      callees: [
        {
          name: "gpt",
          use_when: "",
          login: { machine: "desktop", agent: "codex", home: null },
          model: "gpt-6.1-sol",
          effort: "high",
          screen: true,
          preset: { kind: "review" },
        },
      ],
      shelved: [],
      prompt: null,
      rules: "",
    },
    default_prompt: REVIEW,
    presets: [
      { kind: "review", does: "It reviews code and designs, checks evidence, runs isolated experiments and prepares drafts.", prompt: REVIEW },
      { kind: "scout", does: "It searches and checks facts without changing the material.", prompt: SCOUT },
    ],
    keeps_presets: true,
  };
}
