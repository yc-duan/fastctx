// JS algorithms operate on local results. Only explicit prints or a
// returned value go back into model context.
(() => {
  "use strict";
  const load = (name, query) => {
    const response = JSON.parse(__read(name, JSON.stringify(query)));
    if (response.read_error) throw new Error(response.read_error);
    return response;
  };
  const read = (q = {}) => load("read", q);
  const browse = q => load("browse", q);
  const selectArchive = key => load("select_archive", {key});
  const revise = fields => load("revise", fields);
  const remove = topic => load("remove", {topic});
  function* list(kind, query = {}) {
    let start = query.start ?? 0;
    do {
      const page = browse({ ...query, kind, start });
      yield* page.rows;
      start = page.next_start;
    } while (start != null);
  }
  const chats = query => list("chats", query);
  const originals = () => list("originals", {});
  const original = name => document("original", undefined, name);
  const notes = query => list("notes", query);
  function* messages(chat, query = {}) {
    let cursor = query.cursor, previous;
    do {
      const page = browse({ ...query, kind: "messages", chat, cursor });
      for (const row of page.rows) {
        if (previous || row.continued) {
          previous ??= {...row, chat, parts: [], text:""};
          previous.parts.push({text:row.text, passage:row.passage});
          previous.text += row.text;
          if (row.continued) continue;
          yield {...previous, continued:false};
          previous = undefined;
        } else yield {...row, chat};
      }
      cursor = page.cursor;
    } while (cursor != null);
  }
  function* search(pattern, {project, chat, ...filter} = {}) {
    const test = pattern instanceof RegExp ? pattern : new RegExp(pattern, "i");
    const sources = chat ? [{chat}] : chats({project});
    for (const source of sources) {
      for (const row of messages(source.chat, filter)) {
        test.lastIndex = 0;
        if (test.test(row.text)) yield row;
      }
    }
  }
  function around(chat, index, before = 4, after = 4) {
    const rows = [];
    for (const row of messages(chat, {start: Math.max(0, index - before)})) {
      if (row.index > index + after) break;
      rows.push(row);
    }
    return rows;
  }
  function document(kind, chat, name) {
    let start = 0, text = "", version;
    const parts = [];
    do {
      const page = browse({ kind, chat, note: name, start, version });
      if (page.plan === null) return null;
      version = page.version;
      if (kind !== "plan") parts.push({ passage: page.passage, text: page.text });
      text += page.text ?? page.plan;
      start = page.next_start;
    } while (start != null);
    return kind !== "plan" ? {name, version, text, parts} : {version, text};
  }
  const note = (name, chat) => document("note", chat, name);
  const plan = chat => document("plan", chat);
  let output = "";
  function print(...items) {
    output += items.map(v => typeof v === "string" ? v : JSON.stringify(v)).join(" ") + "\n";
    if (output.length > 48000) throw new Error("Narrow the selection or print fewer fields.");
  }
  const result = eval("(() => {\n" + __code + "\n})()");
  if (result !== undefined) print(result);
  return output || "(no output)";
})();
