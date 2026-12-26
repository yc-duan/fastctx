{
  const wanted = /*REQUEST*/null;
  const returned = (await sky.list_apps()).filter(a => a.id === wanted.id);
  if (returned.length !== 1 || (returned[0].displayName || "") !== wanted.label) {
    throw new Error("FX_CHANGED");
  }
  globalThis.fxState = null;
  await sky.launch_app({ app: returned[0].id });
  nodeRepl.write(JSON.stringify({ launched: true }));
}
