{
  // The program is fixed. All input is JSON data, never JavaScript source.
  const request = /*REQUEST*/null;
  const command = request.input;
  const target = request.target;
  const same = w => w && w.id === target.id && w.app === target.app;
  const resolve = async () => {
    const matches = (await sky.list_windows()).filter(same);
    if (matches.length !== 1) throw new Error("FX_CHANGED");
    return sky.get_window({ app: matches[0].app, id: matches[0].id });
  };
  // An input uses the exact window of the last observation. Do not
  // interleave a fresh inventory with a pending screenshot-based click.
  const current = command.action === "observe" ? await resolve()
    : await sky.get_window({ app: target.app, id: target.id });
  const eligible = w => {
    const title = (w?.title || "").toLowerCase();
    return same(w) && title.trim() && !["run", "运行"].includes(title.trim())
      && !request.blocked.some(part => title.includes(part));
  };
  if (!eligible(current)) throw new Error("FX_CHANGED");
  if (command.action === "observe") {
    globalThis.fxState = null;
    if (command.window && target.title !== current.title) throw new Error("FX_CHANGED");
    if (request.activate) await sky.activate_window({ window: current });
  } else {
    const seen = globalThis.fxState;
    globalThis.fxState = null;
    if (!same(seen?.window) || request.expected !== current.title) throw new Error("FX_AGAIN");
    const window = seen.window;
    const point = () => {
      const screenshotId = seen.screenshots?.[0]?.id;
      if (screenshotId == null) throw new Error("FX_AGAIN");
      return { window, screenshotId, x: command.x, y: command.y };
    };
    switch (command.action) {
      case "click":
        if (command.element != null) await sky.click({ window, element_index: command.element });
        else await sky.click({ ...point(), click_count: command.double ? 2 : 1 });
        break;
      case "key": await sky.press_key({ window, key: command.key }); break;
      case "type": {
        const previous = seen.accessibility?.focused_element;
        if (!previous) throw new Error("FX_AGAIN");
        // Focus can move without a mouse or keyboard event (for example,
        // when an app opens a modal). Verify it just before entering text.
        const fresh = await sky.get_window_state({
          window: current, include_screenshot: false, include_text: true
        });
        if (!eligible(fresh.window) || request.expected !== fresh.window.title
            || fresh.accessibility?.focused_element !== previous) throw new Error("FX_AGAIN");
        await sky.type_text({ window: fresh.window, text: command.text });
        break;
      }
      case "scroll": await sky.scroll({ ...point(), scrollX: command.dx, scrollY: command.dy }); break;
      case "drag": {
        const { screenshotId, x, y } = point();
        await sky.drag({ window, screenshotId, from_x: x, from_y: y, to_x: command.to_x, to_y: command.to_y });
        break;
      }
      default: throw new Error("FX_AGAIN");
    }
  }
  const live = command.action === "observe"
    ? await sky.get_window({ app: current.app, id: current.id })
    : await resolve();
  if (!eligible(live)) throw new Error("FX_CHANGED");
  const state = await sky.get_window_state({
    window: live, include_screenshot: request.screenshot, include_text: request.tree
  });
  if (!eligible(state.window)) throw new Error("FX_CHANGED");
  globalThis.fxState = state;
  const screen = state.screenshots?.[0];
  nodeRepl.write(JSON.stringify({
    title: state.window.title || "",
    width: screen?.width, height: screen?.height,
    tree: String(state.accessibility?.tree || state.accessibility?.document_text || "").slice(0, 42000),
    focus: String(state.accessibility?.focused_element || "").slice(0, 1024)
  }));
}
