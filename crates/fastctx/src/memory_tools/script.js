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
  const submit = (name, rows) => load(name, {articles: Array.isArray(rows) ? rows : [rows]});
  const write = rows => submit("write", rows);
  const edit = rows => submit("edit", rows);
  const batch = operations => load("batch", {operations});
  const pending = () => load("pending", {}).messages;
  function* archives() {
    let start = 0;
    do {
      const result = read({archives: true, start});
      yield* result.rows;
      start = result.next_start;
    } while (start != null);
  }
  function* rg(pattern, options = {}) {
    const query = pattern instanceof RegExp ? {pattern: pattern.source, ignore_case: pattern.ignoreCase} : {pattern};
    let next = {};
    do {
      const result = load("rg", {...query, ...options, ...next});
      yield* result.matches;
      next = result.next;
    } while (next);
  }
  function article(topic) {
    let start = 0, out, version;
    do {
      const result = read({topics:[topic], start});
      for (const row of result.topics) {
        if (version && version !== row.version) throw Error("Article changed while reading.");
        version = row.version;
        out ??= {...row, text:""};
        out.text += row.text;
      }
      start = result.next_start;
    } while (start != null);
    return out;
  }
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
          previous ??= {...row, chat, text:""};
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
    do {
      const page = browse({ kind, chat, note: name, start, version });
      if (page.plan === null) return null;
      version = page.version;
      text += page.text ?? page.plan;
      start = page.next_start;
    } while (start != null);
    return kind !== "plan" ? {name, version, text} : {version, text};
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
