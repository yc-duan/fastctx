{
  const owners = new Map();
  for (const a of await sky.list_apps()) {
    for (const w of a.windows || []) owners.set(w.id, { app: w.app, id: a.id, label: a.displayName });
  }
  const results = [];
  for (const w of await sky.list_windows()) {
    if (!w.title || !w.app || !Number.isSafeInteger(w.id)) continue;
    const owner = owners.get(w.id);
    const program = owner && owner.app === w.app && owner.id
      ? { id: owner.id, label: owner.label || "" }
      : { id: w.app, label: "" };
    results.push({ id: w.id, app: w.app, title: w.title, program });
  }
  nodeRepl.write(JSON.stringify(results));
}
