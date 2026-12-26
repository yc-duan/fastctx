// Screenshots of the interface for looking at it: every specimen at a
// phone's, a tablet's and a desktop's size, in each theme, one screen each,
// as the interface is meant to be seen. A page that scrolls as a whole or
// reaches past the screen's edge is named among the problems.
// Drives a headless Chromium over the DevTools protocol; the dev server
// must be running (`npm run dev`).
//
//   node scripts/shoot.mjs [--url http://localhost:5317] [--only claude] [--theme warm-black] [--width phone] [--out shots] [--probe <expression>]
//
// `--probe` evaluates an expression in each scene once it has settled and
// prints what it returns, for measuring a layout rather than eyeing it.
//
// `--query conversations` turns the workbench on, as most use it: the front
// page, the projects and the conversations in the sidebar. Without it the
// interface is a computer's agents, and the front page is not drawn.
//
// `history-side` is a conversation in no project with its side open at its
// overview, `history-side-all` at its history; `history-side-project` one in
// a project, `history-side-project-all` at the project's history, and
// `history-side-project-doc` a document of it read from there.
//
// `drawer` is the front page with the sidebar pulled out as a drawer;
// `about` is a conversation with its head's "⋯" open; `sealed`,
// `sealed-archive`, `stopped-good` and `paused` a conversation sealed for
// good (its archive open), stopped with it, and held by a pause;
// `quota-pauses`, `login-assist` and `login-pauses` the agents' pages where
// uses of a login stand paused: its row, those it assists, and the events
// (`--query as=paused` shows them as the paused account sees them); a name
// ending in `-2` is its page logged in to two accounts on two hubs.

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  return at === -1 ? fallback : args[at + 1];
};
const base = option("url", "http://localhost:5317");
const out = option("out", "shots");
const only = option("only", null);
const extra = option("query", "");
const probe = option("probe", null);

const browsers = [
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
];
const browser = browsers.find((path) => existsSync(path));
if (!browser) throw new Error("no Chromium found");

const widths = [
  { name: "phone", width: 390, height: 844, scale: 3, mobile: true },
  { name: "tablet", width: 820, height: 1180, scale: 2, mobile: true },
  { name: "desktop", width: 1280, height: 860, scale: 1.5, mobile: false },
  // The narrowest phones in use, shot only when named.
  { name: "narrow", width: 360, height: 780, scale: 3, mobile: true },
];
const themes = option("theme", null) ? [option("theme")] : ["warm-black", "ink-black", "warm-white"];
const sessions = only ? only.split(",") : ["welcome", "create", "created", "home", "claude", "codex", "project", "journal", "machines", "settings", "new", "new-project", "invite", "invite-windows", "invite-windows-made", "share", "lend", "relays", "palette", "login", "account", "sync", "admin", "home-2", "machines-2", "new-2", "slash", "drawer", "about", "manage", "asks", "asks-question", "asks-form", "asks-link", "asks-claude-permission", "asks-claude-question", "asks-claude-plan", "asks-claude-form", "stop", "stop-overdue", "new-codex", "new-attach", "new-lent-2", "new-pick-2", "find", "attach", "queue", "rewind", "usage", "service", "remove-keep", "remove-erase", "remove-run", "program", "mention", "decision", "log", "read-card", "panel-code", "panel-file", "start-launching", "start-connecting", "start-queued", "start-retry"];
const sizes = option("width", null) ? widths.filter((size) => option("width").split(",").includes(size.name)) : widths.filter((size) => size.name !== "narrow");

const profile = mkdtempSync(join(tmpdir(), "shoot-"));
const port = 9300 + Math.floor(Math.random() * 500);
const chrome = spawn(browser, [
  "--headless=new",
  `--remote-debugging-port=${port}`,
  `--user-data-dir=${profile}`,
  "--no-first-run",
  "--no-default-browser-check",
  "--hide-scrollbars",
  "--force-color-profile=srgb",
  "about:blank",
]);

async function json(path) {
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const response = await fetch(`http://127.0.0.1:${port}${path}`);
      if (response.ok) return await response.json();
    } catch {
      // The browser is still starting.
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error("the browser did not answer");
}

try {
const [target] = (await json("/json/list")).filter((entry) => entry.type === "page");
const socket = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve) => socket.addEventListener("open", resolve, { once: true }));
let serial = 0;
const pending = new Map();
const listeners = new Set();
socket.addEventListener("message", (message) => {
  const data = JSON.parse(message.data);
  if (data.id && pending.has(data.id)) {
    const { resolve, reject } = pending.get(data.id);
    pending.delete(data.id);
    if (data.error) reject(new Error(data.error.message));
    else if (data.result?.exceptionDetails) reject(new Error(data.result.exceptionDetails.exception?.description ?? data.result.exceptionDetails.text));
    else resolve(data.result);
  } else if (data.method) {
    for (const listener of listeners) listener(data);
  }
});
socket.addEventListener("close", () => {
  for (const { reject } of pending.values()) reject(new Error("Chromium's DevTools connection closed"));
  pending.clear();
});
const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    serial += 1;
    pending.set(serial, { resolve, reject });
    socket.send(JSON.stringify({ id: serial, method, params }));
  });
const once = (method) =>
  new Promise((resolve) => {
    const listener = (data) => {
      if (data.method === method) {
        listeners.delete(listener);
        resolve(data.params);
      }
    };
    listeners.add(listener);
  });

await send("Page.enable");
await send("Runtime.enable");
// The browser's own errors: a resource the content policy refused, one
// that did not load.
await send("Log.enable");
const problems = [];
listeners.add((data) => {
  if (data.method === "Runtime.exceptionThrown") problems.push(data.params.exceptionDetails.exception?.description ?? "exception");
  // A browser asks for a favicon on its own; the shell never does.
  if (data.method === "Log.entryAdded" && data.params.entry.level === "error" && !data.params.entry.url?.endsWith("/favicon.ico")) problems.push(`${data.params.entry.text} ${data.params.entry.url ?? ""}`.trim());
  if (data.method === "Runtime.consoleAPICalled" && data.params.type === "error") {
    problems.push(data.params.args.map((arg) => arg.value ?? arg.description).join(" "));
  }
});

mkdirSync(out, { recursive: true });
for (const session of sessions) {
  for (const size of sizes) {
    for (const theme of themes) {
      await send("Emulation.setDeviceMetricsOverride", {
        width: size.width,
        height: size.height,
        deviceScaleFactor: size.scale,
        mobile: size.mobile,
      });
      await send("Emulation.setTouchEmulationEnabled", { enabled: size.mobile });
      const loaded = once("Page.loadEventFired");
      const two = session.endsWith("-2");
      const named = two ? session.slice(0, -2) : session;
      const shown = named === "sealed-archive" ? "sealed" : named.startsWith("machine-manage") || named === "machine-net" || named.startsWith("copies-") || named.startsWith("move-login") ? "machine" : named.startsWith("start-") ? "codex" : named.startsWith("history-side") ? (named.startsWith("history-side-project") ? "claude" : "solo") : named === "strain" || named === "strain-list" || named.startsWith("alerts") || named.startsWith("rollout") ? "machines" : named === "strain-machine" || named === "health" ? "machine" : named.startsWith("patrol") ? "trips" : named.startsWith("invite-") ? "invite" : named === "stop" || named === "stop-overdue" || named === "program" || named === "read-card" || named === "late" ? "claude" : named === "late-straight" ? "voice" : named === "drawer" || named === "palette" ? "home" : named === "service" || named.startsWith("remove-") ? "settings" : named === "slash" || named === "mention" || named === "find" || named === "attach" || named === "rewind" || named === "usage" ? "codex" : named.startsWith("asks") ? "asks" : named === "new-codex" || named === "new-attach" || named === "new-lent" || named === "new-pick" ? "new" : named === "manage" ? "about" : named === "welcome" || named === "create" || named === "created" ? "login" : named === "share" || named === "relays" ? "machines" : named === "lend" || named.startsWith("ledger") ? "home" : named === "queue" ? "codex" : named.startsWith("panel") && named !== "panel-agent" ? "claude" : named.startsWith("team") || named === "panel-agent" ? "stream" : named.startsWith("repair-") ? "home" : named === "updates-repair" ? "machines" : named === "journal-edit" || named === "journal-versions" ? "journal" : named === "project-write" || named === "project-history" ? "project" : named.startsWith("feature-") || named.startsWith("prefs-") || named.startsWith("activity") || named === "sidebar-drag" ? "home" : named;
      // `welcome` and `create` are a computer's first open, in no World yet.
      const alone = named === "welcome" || named === "create" || named === "created";
      // A conversation at rest woken by words: its host starting, in line,
      // or tried again after failed starts.
      const starts = { "start-launching": "&starting=launching", "start-connecting": "&starting=connecting", "start-queued": "&turnline=2", "start-retry": "&starting=retrying,2" };
      const ask = (starts[named] ?? "") + (named.startsWith("machine-manage") || named.startsWith("copies-") || named.startsWith("move-login") ? "&m=server" : "") + (named === "machine-net" ? "&m=desktop" : "") + (named.startsWith("strain") ? `&strain${named === "strain-machine" ? "&m=server" : ""}` : "") + (named === "alerts-none" ? "&troubles=0" : "") + (named === "health" ? "&health=strained" : "") + (named === "rollout" || named === "rollout-page" ? "&rollout=stopped" : "") + (session.startsWith("asks-") ? `&ask=${session.slice(5)}` : "") + (named === "late" || named === "late-straight" ? "&slow=200,6000,999999&late=1500" : "") + (two ? "&accounts=2" : "") + (alone ? "&accounts=0" : "") + (named.startsWith("team") || named === "panel-agent" ? "&start=agents" : "") + (named.startsWith("repair-") ? `&repair=${named === "repair-broken" ? "broken" : "failed"}` : "") + (named.startsWith("panel-goal-") ? `&goal=${named.slice("panel-goal-".length)}` : "") + (named.startsWith("panel-goalpage-") ? `&goal=${named.slice("panel-goalpage-".length).replace(/-typed$/, "")}` : "") + (named.startsWith("panel-plan-") ? `&plan=${named.slice("panel-plan-".length)}` : "") + (named === "feature-history" ? "&history=off" : "");
      const specimen = named === "mapcanvas" ? "mapcanvas-specimen.html" : named === "longview" ? "longview-specimen.html" : named === "login-pauses" || named === "login-assist" || named === "quota-pauses" ? "agents-specimen.html" : null;
      // `startup-failed` and the like are the page shown until Fastctx opens.
      const startup = named.startsWith("startup-") ? named.slice("startup-".length) : null;
      const url = specimen
        ? `${base}/${specimen}?theme=${theme}${extra ? `&${extra}` : ""}${named === "login-pauses" ? "#/login/max/risk" : named === "login-assist" ? "#/login/max/assist" : ""}`
        : startup
          ? `${base}/?startup=${startup}&theme=${theme}${extra ? `&${extra}` : ""}`
          : `${base}/?s=${shown}${ask}&theme=${theme}${extra ? `&${extra}` : ""}`;
      await send("Page.navigate", { url });
      await loaded;
      // The interface loads after the engine check: wait until it is there.
      await send("Runtime.evaluate", {
        awaitPromise: true,
        expression: startup
            ? "new Promise((r) => { const look = () => (document.querySelector('.su-page') ? setTimeout(r, 600) : setTimeout(look, 30)); look(); })"
            : specimen === "agents-specimen.html"
            ? "new Promise((r) => { const look = () => (document.querySelector('.lg-main > *') ? setTimeout(r, 800) : setTimeout(look, 30)); look(); })"
            : "new Promise((r) => { const look = () => (document.querySelector('.shell') ? r(true) : setTimeout(look, 30)); look(); })",
      });
      // `sealed-archive` is a sealed conversation with its archive open, as a
      // holder of its machine reads it.
      if (session === "sealed-archive") {
        await send("Runtime.evaluate", { awaitPromise: true, expression: "new Promise((r) => { document.querySelector('.composer-archive')?.click(); setTimeout(r, 1500); })" });
      }
      // `login-assist` is a login's 「协助」 with the row of one whose use is
      // paused opened.
      if (session === "login-assist") {
        await send("Runtime.evaluate", { awaitPromise: true, expression: "new Promise((r) => { document.querySelector('[data-act=\\'edit-grant\\'][data-person=\\'ada\\']')?.click(); setTimeout(r, 700); })" });
      }
      if (session === "drawer") {
        await send("Runtime.evaluate", { expression: "document.querySelector('.menu-button')?.click()" });
      }
      // `feature-memory` and the like are one feature's page, `feature-history`
      // history's while it is off and `feature-history-on` once it is on;
      // `prefs-claude` and `prefs-codex` an agent's preferences.
      if (named.startsWith("feature-") || named.startsWith("prefs-")) {
        const where = named.startsWith("prefs-") ? `#/agents/prefs/${named.slice("prefs-".length)}` : `#/feature/${named.slice("feature-".length).replace(/-on$/, "")}`;
        await send("Runtime.evaluate", { awaitPromise: true, expression: `new Promise((r) => { location.hash = ${JSON.stringify(where)}; setTimeout(r, 2600); })` });
      }
      // `sidebar-drag` is a conversation being dragged over the sidebar's
      // delete place (with `--query conversations`).
      if (named === "sidebar-drag") {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(() => {
            const data = new DataTransfer();
            const row = document.querySelector(".sidebar .talk-item[data-resident]");
            row?.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer: data }));
            setTimeout(() => {
              document.querySelector(".sidebar [data-drop='delete']")?.dispatchEvent(new DragEvent("dragover", { bubbles: true, cancelable: true, dataTransfer: data }));
              setTimeout(r, 400);
            }, 120);
          }, 900))`,
        });
      }
      // `activity-<view>` is one view of the activity page.
      if (named.startsWith("activity")) {
        const view = named.startsWith("activity-") ? named.slice("activity-".length) : null;
        const where = "#/activity";
        const keep = view ? `localStorage.setItem("activity.view", ${JSON.stringify(view)});` : "";
        await send("Runtime.evaluate", { awaitPromise: true, expression: `new Promise((r) => { ${keep} location.hash = ${JSON.stringify(where)}; setTimeout(r, 2400); })` });
      }
      // `journal-edit` is a history document being edited, `journal-versions`
      // its versions' sheet; `project-history` a project's page turned to
      // its history, `project-write` a new document being written there.
      if (named === "journal-edit" || named === "journal-versions") {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(() => { document.querySelector(${JSON.stringify(named === "journal-edit" ? "[data-hb='edit']" : "[data-hb='versions']")})?.click(); setTimeout(r, 700); }, 900))`,
        });
      }
      if (named === "project-history" || named === "project-write") {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(() => { document.querySelector('[data-view="notes"]')?.click(); setTimeout(() => { ${named === "project-write" ? 'document.querySelector("[data-hb-new]")?.click();' : ""} setTimeout(r, 700); }, 500); }, 900))`,
        });
      }
      // `alerts` is what went wrong lately, as the machines page shows it;
      // `alerts-none` the same where nothing did.
      if (named.startsWith("alerts")) {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(() => { document.querySelector('.ml-view[data-view="alerts"]')?.click(); setTimeout(r, 900); }, 900))`,
        });
      }
      // `rollout-page` is the update view with beta 8 going out, stopped by the
      // hub, and beta 5 withdrawn; `rollout` its sheet; `rollout-versions`
      // the versions to roll out where none goes out; `rollout-new` the sheet
      // of the newest picked there.
      if (named.startsWith("rollout")) {
        const open = named === "rollout-page" ? "" : `document.querySelector(".uv-policy-fold:not([open]) > summary")?.click(); setTimeout(() => { document.querySelector("[data-uv-rollout]")?.click(); ${named === "rollout-new" ? 'setTimeout(() => document.querySelector("[data-vw-pick]")?.click(), 700);' : ""} }, 400);`;
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => { location.hash = "#/updates"; setTimeout(() => { ${open} setTimeout(r, 1800); }, 1400); })`,
        });
      }
      // `strain-list` is the machines as a list, lab held up and server stuck.
      if (named === "strain-list") {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(() => { document.querySelector('.ml-view[data-view="list"]')?.click(); setTimeout(r, 900); }, 900))`,
        });
      }
      // `updates-repair` is the machines' update view with two machines picked,
      // its bar offering to repair them.
      if (named === "updates-repair") {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => { location.hash = "#/updates"; setTimeout(() => { document.querySelector("[data-ml-pick-all]")?.click(); setTimeout(r, 900); }, 1200); })`,
        });
      }
      // `repair-offered` is this device's update card where the update did not
      // go through; `repair-going`, `repair-done` and `repair-broken` a repair
      // pressed there, under way, ended well, and stopped short.
      if (named.startsWith("repair-")) {
        const wait = named === "repair-going" ? 2200 : named === "repair-offered" ? 0 : 6500;
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => { document.querySelector(".update-place")?.click(); setTimeout(() => { ${named === "repair-offered" ? "" : "document.querySelector('[data-update-repair]')?.click();"} setTimeout(r, ${wait} + 900); }, 600); })`,
        });
      }
      // `team` is a conversation whose host sent agents, the panel open at
      // who works with it; `team-open` with the first of them opened from
      // the row that sent it.
      if (named.startsWith("team")) {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(r, 2500)).then(() => new Promise((r) => { ${
            named === "team-open" ? "const head = [...document.querySelectorAll('.group-head')].filter((one) => one.getAttribute('aria-expanded') !== 'true').pop(); head?.click(); [...document.querySelectorAll('.row-agent .row-line')].pop()?.click();" : "document.querySelector('.sp-toggle')?.click();"
          } setTimeout(r, 1200); }))`,
        });
      }
      // `read-card` is the Claude specimen's own read of a file, opened on its
      // row; `panel-code` that file opened in the side from the row's name.
      if (named === "read-card" || named === "panel-code") {
        // Every step shown, the stretch with the read is looked for upward,
        // as a phone draws only what is near the screen.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(r, 2000)).then(() => new Promise((r) => {
            const steps = document.querySelector('.view-steps');
            if (steps?.getAttribute('aria-pressed') !== 'true') steps?.click();
            const scroller = document.querySelector('.talk-scroller');
            const find = () => [...document.querySelectorAll('.row-tool')].find((one) => one.querySelector('.row-name[data-name-path$="fixed.rs"]') && ['读取', 'Read'].includes(one.querySelector('.row-action')?.textContent));
            let tries = 0;
            const look = () => {
              for (const head of document.querySelectorAll('.group-head[aria-expanded="false"]')) head.click();
              const row = find();
              if (!row && tries++ < 30) {
                scroller.scrollTop = Math.max(0, scroller.scrollTop - scroller.clientHeight * 0.8);
                return setTimeout(look, 400);
              }
              row?.scrollIntoView({ block: 'start' });
              (${named === "panel-code"} ? row?.querySelector('.row-name') : row?.querySelector('.row-line'))?.click();
              // Opened, the row is brought back to the top of the screen.
              setTimeout(() => {
                find()?.scrollIntoView({ block: 'start' });
                setTimeout(r, 600);
              }, 1200);
            };
            setTimeout(look, 600);
          }))`,
        });
      }
      // `patrol` is the trips specimen's patrol of the server room opened:
      // its last round drawn, the rounds before it counted above;
      // `patrol-folded` those counted rounds opened, on the whole run.
      if (named.startsWith("patrol")) {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(() => {
            const steps = document.querySelector('.view-steps');
            if (steps?.getAttribute('aria-pressed') !== 'true') steps?.click();
            const find = () => [...document.querySelectorAll('.row-tool')].find((one) => (one.textContent ?? '').includes(${named === "patrol-folded" ? `'更早的'` : `'systemctl is-active'`}));
            let tries = 0;
            const look = () => {
              for (const head of document.querySelectorAll('.group-head[aria-expanded="false"]')) head.click();
              const row = find();
              if (!row && tries++ < 30) return setTimeout(look, 400);
              row?.scrollIntoView({ block: 'start' });
              row?.querySelector('.row-line')?.click();
              setTimeout(() => {
                find()?.scrollIntoView({ block: 'start' });
                setTimeout(r, 600);
              }, 1200);
            };
            setTimeout(look, 600);
          }, 2000))`,
        });
      }
      // `panel` is a conversation with its side open at its overview;
      // `panel-goal-blocked` and the like with its goal in that state;
      // `panel-talk` with a colleague it asked opened beside it,
      // `panel-agent` a native agent at the row that sent it, and
      // `panel-all` the full list of colleagues; `panel-menu` with
      // the menu of where it stands open; `panel-where` with where it works
      // pulled out of the corner's line; `panel-shut` with the side folded
      // away to that line, and `panel-shut-where` so, pulled out.
      // `panel-drop-left` and the like are the page shut with a conversation
      // dragged from the list over that part.
      if (named.startsWith("panel-drop-")) {
        const at = { right: [0.8, 0.4], left: [0.2, 0.4], bottom: [0.5, 0.85] }[named.slice("panel-drop-".length)];
        // A row of the list carried by the pointer over that part of the page.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => setTimeout(() => { const name = document.querySelector('.sidebar .talk-item[data-resident] .talk-name'); const from = name.getBoundingClientRect(); const box = document.querySelector('.sp-split').getBoundingClientRect(); const x = box.left + box.width * ${at[0]}, y = box.top + box.height * ${at[1]}; const pointer = (type, cx, cy) => new PointerEvent(type, { bubbles: true, cancelable: true, pointerId: 7, pointerType: 'mouse', isPrimary: true, button: 0, buttons: 1, clientX: cx, clientY: cy }); name.dispatchEvent(pointer('pointerdown', from.left + 8, from.top + 8)); window.dispatchEvent(pointer('pointermove', from.left + 30, from.top + 20)); window.dispatchEvent(pointer('pointermove', x, y)); setTimeout(r, 600); }, 600))`,
        });
      } else if (named.startsWith("panel") || named.startsWith("history-side")) {
        const clicks = [];
        const dock = named === "panel-bottom" || named === "panel-left";
        if (named === "history-side-all" || named === "history-side-project-all" || named === "history-side-project-doc") clicks.push(".sp-history-mark");
        else if (named === "panel-file") clicks.push('a[data-file$="控制环.md"]');
        else if (named === "panel-talk") clicks.push('.sh-switch [data-section="colleagues"]', '.sh-page [data-id="codex-b10g"]');
        else if (named === "panel-agent") clicks.push('.sh-switch [data-section="agents"]', '.sh-card[data-of="agents"] .cp-entry');
        else if (named === "panel-all") clicks.push('.sh-switch [data-section="colleagues"]');
        else if (named === "panel-plan" || named.startsWith("panel-plan-")) clicks.push('.sh-switch [data-section="plan"]');
        else if (named === "panel-goal") clicks.push('.gb-act[data-act="expand"]');
        else if (named.startsWith("panel-goalpage-")) clicks.push('.sh-switch [data-section="goal"]');
        else if (named === "panel-where" || named === "panel-shut-where") clicks.push(".sw-line:not([hidden])");
        else if (named === "panel-layout" && size.mobile) clicks.push(".sp-arrange");
        else if (named === "panel-menu" || named === "panel-layout" || dock) {
          clicks.push(".sp-more");
          if (dock || named === "panel-layout") clicks.push(`.talk-menu [data-act="${named.slice("panel-".length)}"]`);
        }
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            if (!document.querySelector(".sp-host.sp-shown") !== ${named.startsWith("panel-shut")}) document.querySelector(".sp-toggle")?.click();
            const wait = ms => new Promise(r => setTimeout(r, ms));
            await wait(300);
            for (const selector of ${JSON.stringify(clicks)}) {
              for (let tries = 0; tries < 40; tries++) {
                const row = [...document.querySelectorAll(selector)].find(one => one.offsetParent);
                if (row) { row.click(); break; }
                await wait(200);
              }
            }
            await wait(1300);
          })()`,
        });
      }
      // The first document of the history the side now shows, read there.
      if (named === "history-side-project-doc") {
        await send("Runtime.evaluate", { awaitPromise: true, expression: `new Promise((r) => { document.querySelector("[data-hb-row]")?.click(); setTimeout(r, 900); })` });
      }
      // `panel-goalpage-none-typed` and the like: a new goal's words typed
      // on the goal's page, and chosen to stand.
      if (named.startsWith("panel-goalpage-") && named.endsWith("-typed")) {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise((r) => { const f = document.querySelector('.gp-field'); f.focus(); f.value = ${JSON.stringify("每周一把依赖升一遍，测试过了就合并。")}; f.dispatchEvent(new Event('input', { bubbles: true })); document.querySelector('.gp-standing')?.click(); setTimeout(r, 500); })`,
        });
      }
      if (session === "palette") {
        await send("Runtime.evaluate", { expression: "dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true }))" });
      }
      if (session === "slash") {
        await send("Runtime.evaluate", {
          expression: "(() => { const t = document.querySelector('.composer textarea'); t.focus(); t.value = '/'; t.dispatchEvent(new Event('input')); })()",
        });
      }
      if (session === "find") {
        await send("Runtime.evaluate", {
          expression: "(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', ctrlKey: true })); const i = document.querySelector('.find-input'); i.value = 'commit'; i.dispatchEvent(new Event('input')); })()",
        });
      }
      if (session === "attach") {
        // Files made in the page and dropped on it: two arrive and go with
        // words, then one more is still on its way.
        const made = await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            const canvas = document.createElement("canvas");
            canvas.width = 320; canvas.height = 200;
            const g = canvas.getContext("2d");
            const grad = g.createLinearGradient(0, 0, 320, 200);
            grad.addColorStop(0, "#d97757"); grad.addColorStop(1, "#7fa8cf");
            g.fillStyle = grad; g.fillRect(0, 0, 320, 200);
            const png = await new Promise((r) => canvas.toBlob(r, "image/png"));
            const drop = (files) => {
              const dt = new DataTransfer();
              for (const f of files) dt.items.add(f);
              document.querySelector(".conversation-page").dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true }));
            };
            drop([new File([png], "step-response.png", { type: "image/png" }), new File(["x".repeat(48000)], "train.log", { type: "text/plain" })]);
            await new Promise((r) => setTimeout(r, 1600));
            const t = document.querySelector(".composer textarea");
            t.value = "看看这张图和这份日志，step_response 为什么停在 0.96？";
            t.dispatchEvent(new Event("input"));
            document.querySelector(".composer-action").click();
            drop([new File(["y".repeat(9000000)], "capture.pcap", { type: "application/octet-stream" }), new File([png], "截图 2026-10-04.png", { type: "image/png" })]);
            await new Promise((r) => setTimeout(r, 300));
            await new Promise((r) => setTimeout(r, 1500));
          })()`,
        });
        if (made.exceptionDetails) problems.push(`attach: ${made.exceptionDetails.exception?.description ?? made.exceptionDetails.text}`);
      }
      // A turn under way, the moment stop is pressed: its specimen never
      // stops, so it shows ended as the press shows it; `stop-overdue` is
      // the same turn past the two seconds its host is given to end it.
      if (session === "stop" || session === "stop-overdue") {
        const settle = session === "stop" ? 500 : 2600;
        await send("Runtime.evaluate", { awaitPromise: true, expression: `new Promise(r => setTimeout(r, 300)).then(() => { document.querySelector('.composer-action.stop')?.click(); return new Promise(r => setTimeout(r, ${settle})); })` });
      }
      // A link to a program on this computer, clicked: the question it asks
      // before running it (`app/program-sheet.ts`).
      if (session === "program") {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            const [{ askProgram }, words] = await Promise.all([import("/src/app/program-sheet.ts"), import("/src/app/program-words.ts")]);
            askProgram(document.documentElement.lang === "en" ? words.enProgram : words.zhProgram, "C:/Users/me/Downloads/Fastctx_1.0.1-beta.33_x64-setup.exe", { show: async () => {}, run: async () => {} });
            await new Promise((r) => setTimeout(r, 700));
          })()`,
        });
      }
      if (session === "rewind") {
        await send("Runtime.evaluate", { expression: "[...document.querySelectorAll('.turn-rewind')].pop()?.click()" });
      }
      if (session === "usage") {
        await send("Runtime.evaluate", { expression: "new Promise(r => setTimeout(r, 200)).then(() => document.querySelector('.composer-context')?.click())", awaitPromise: true });
      }
      if (session === "new-codex") {
        await send("Runtime.evaluate", { expression: "new Promise(r => setTimeout(r, 300)).then(() => document.querySelector('[data-choice=pick][data-value=\"desktop|codex|\"]')?.click())", awaitPromise: true });
      }
      if (named === "new-lent") {
        // An agent lent by another account: asked no machine to work on.
        await send("Runtime.evaluate", {
          expression: "new Promise(r => setTimeout(r, 600)).then(() => { document.querySelector('[data-choice=expand]')?.click(); return new Promise(r => setTimeout(r, 100)); }).then(() => document.querySelector('.picker-lent .login-choice')?.click())",
          awaitPromise: true,
        });
      }
      if (named === "new-pick") {
        // Choosing another login: every one, as the user holds them.
        await send("Runtime.evaluate", { expression: "new Promise(r => setTimeout(r, 600)).then(() => document.querySelector('[data-choice=expand]')?.click())", awaitPromise: true });
      }
      if (session === "new-attach") {
        // A picture and a log dropped on the sheet wait there; beginning
        // sends them first, then asks the agent in (a specimen stops there).
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            await new Promise((r) => setTimeout(r, 300));
            const canvas = document.createElement("canvas");
            canvas.width = 320; canvas.height = 200;
            const g = canvas.getContext("2d");
            const grad = g.createLinearGradient(0, 0, 320, 200);
            grad.addColorStop(0, "#7fa8cf"); grad.addColorStop(1, "#d97757");
            g.fillStyle = grad; g.fillRect(0, 0, 320, 200);
            const png = await new Promise((r) => canvas.toBlob(r, "image/png"));
            const dt = new DataTransfer();
            dt.items.add(new File([png], "bode-plot.png", { type: "image/png" }));
            dt.items.add(new File(["x".repeat(64000)], "tuning-run-07.log", { type: "text/plain" }));
            document.querySelector(".new-talk-page form").dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true }));
            const t = document.querySelector(".new-talk-page textarea");
            t.value = "照着这张伯德图和这份调参日志，把相位裕度拉回 45 度以上";
            t.dispatchEvent(new Event("input"));
            await new Promise((r) => setTimeout(r, 300));
          })()`,
        });
      }
      if (session === "share" || session === "relays") {
        // Sharing lab, and the relays lab connects through. lab is pointed
        // at on the drawing first; the panel shows this computer until then.
        const button = `[data-machine="lab"] [data-act="${session}"]`;
        await send("Runtime.evaluate", { awaitPromise: true, expression: `new Promise(r => setTimeout(r, 300)).then(() => { document.querySelector('.map-node[data-key="m:lab"]')?.click(); return new Promise(r => setTimeout(r, 900)); }).then(() => document.querySelector('${button}')?.click())` });
      }
      if (session.startsWith("ledger")) {
        // The desktop Claude login's usage page: as it opens; ada, who has
        // allowances, picked; the people past the first few unfolded; ada
        // picked and then bo, the pick moving.
        const pickOne = (name) => `[...document.querySelectorAll('.ledger-person[data-only]')].find((b) => b.textContent.includes('${name}'))?.click();`;
        const steps = { "ledger-ada": [pickOne("ada")], "ledger-all": ["document.querySelector('.ledger-others')?.click();"], "ledger-switch": [pickOne("ada"), pickOne("bo")] }[session] ?? [];
        const then = steps.map((step) => `.then(() => { ${step} return new Promise(r => setTimeout(r, 500)); })`).join("");
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise(r => { location.hash = '#/agents/desktop/claude/' + encodeURIComponent(['C:', 'Users', 'me', '.claude'].join(String.fromCharCode(92))); setTimeout(r, 1500); })${then}`,
        });
      }
      if (session === "lend") {
        // A Claude login of this computer lent: its assist sheet from the
        // login's menu, with a weekly limit typed and the Fable limit under it.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: "new Promise(r => { location.hash = '#/agents/claude'; setTimeout(r, 900); }).then(() => { document.querySelector('.logins-more')?.click(); return new Promise(r => setTimeout(r, 300)); }).then(() => { document.querySelector('[data-act=\"assist\"]')?.click(); return new Promise(r => setTimeout(r, 700)); }).then(() => { const w = document.querySelector('.assist-new [name=weekly]'); if (w) { w.value = '100'; w.dispatchEvent(new Event('input', { bubbles: true })); } return new Promise(r => setTimeout(r, 200)); })",
        });
      }
      if (session.startsWith("agents-")) {
        // An agent's own page, as the overview's 「管理」 opens it.
        await send("Runtime.evaluate", { awaitPromise: true, expression: `new Promise(r => { location.hash = '#/agents/${session.slice("agents-".length)}'; setTimeout(r, 1200); })` });
      }
      if (session === "bench-open" || session === "bench-close") {
        // The workbench opened in a connected login from the overview's line,
        // or closed from the login's 「⋯」 on its agent's page.
        const open = session === "bench-open"
          ? "new Promise(r => { location.hash = '#/agents'; setTimeout(r, 900); }).then(() => { document.querySelector('[data-ao=workbench]')?.click(); return new Promise(r => setTimeout(r, 900)); })"
          : "new Promise(r => { location.hash = '#/agents/codex'; setTimeout(r, 900); }).then(() => { document.querySelector('.logins-row .logins-more')?.click(); return new Promise(r => setTimeout(r, 300)); }).then(() => { [...document.querySelectorAll('[role=menuitem]')].find((b) => /关闭工作台|Close the workbench/.test(b.textContent))?.click(); return new Promise(r => setTimeout(r, 900)); })";
        await send("Runtime.evaluate", { awaitPromise: true, expression: open });
      }
      if (session.startsWith("connect-")) {
        // The window before connecting an agent: Claude Code's candidate on
        // this computer connected, a Codex login removed from its menu (or,
        // `connect-codex-in`, one found in a folder connected), or
        // (`connect-other`) the first other agent the overview lists
        // connected from there; `-open` unfolds the first card's file,
        // `-about` asks what connecting is.
        const codex = session.includes("codex");
        const other = session.includes("other");
        const open = session.includes("codex-in")
          ? "document.querySelector('.ll-go[data-act=take]')?.click();"
          : codex
          ? "document.querySelector('.logins-more')?.click(); return new Promise(r => setTimeout(r, 300)).then(() => [...document.querySelectorAll('[role=menuitem]')].find((b) => /移除|Remove/.test(b.textContent))?.click());"
          : other
            ? "document.querySelector('.ll-go:not([data-agent=claude]):not([data-agent=codex])')?.click();"
            : "document.querySelector('.ll-go[data-act=apply]')?.click();";
        const then = session.endsWith("-open")
          ? ".then(() => { document.querySelector('.dc-file-line')?.click(); return new Promise(r => setTimeout(r, 500)); })"
          : session.endsWith("-about")
            ? ".then(() => { document.querySelector('.dc-what')?.click(); return new Promise(r => setTimeout(r, 900)); })"
            : session.endsWith("-done")
              ? ".then(() => { document.querySelector('.dc-foot [data-change=go]')?.click(); return new Promise(r => setTimeout(r, 2600)); })"
              : "";
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `new Promise(r => { location.hash = '#/agents${other ? "" : codex ? "/codex" : "/claude"}'; setTimeout(r, 900); }).then(() => { ${open} }).then(() => new Promise(r => setTimeout(r, 700)))${then}`,
        });
      }
      if (session === "create" || session === "created") {
        await send("Runtime.evaluate", { awaitPromise: true, expression: "new Promise(r => setTimeout(r, 300)).then(() => document.querySelector('[data-way=create]')?.click())" });
      }
      if (session === "created") {
        // Filled in and made: the page that lets the next computer in.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: "new Promise(r => setTimeout(r, 500)).then(() => { const set = (n, v) => { const f = document.querySelector(`[name=${n}]`); f.value = v; }; set('world', 'home'); set('account', 'me'); set('password', 'Quiet-harbor-7'); set('again', 'Quiet-harbor-7'); document.querySelector('.create-form').requestSubmit(); return new Promise(r => setTimeout(r, 1800)); })",
        });
      }
      // A managed Windows computer's line: the way chosen, then the line made.
      if (session === "invite-windows" || session === "invite-windows-made") {
        const made = session === "invite-windows-made" ? "return new Promise(r => setTimeout(r, 300)).then(() => document.querySelector('.token-sheet .sheet-go')?.click()).then(() => new Promise(r => setTimeout(r, 600)));" : "";
        await send("Runtime.evaluate", { awaitPromise: true, expression: `new Promise(r => setTimeout(r, 200)).then(() => { document.querySelector('.token-sheet [data-face=managed]')?.click(); return new Promise(r => setTimeout(r, 200)); }).then(() => { document.querySelector('.token-sheet [data-managed-way=windows]')?.click(); ${made} })` });
      }
      if (session === "invite") {
        await send("Runtime.evaluate", { awaitPromise: true, expression: "new Promise(r => setTimeout(r, 200)).then(() => document.querySelector('.token-sheet .sheet-go')?.click())" });
      }
      if (session === "mention") {
        // A file being mentioned: `@` and a few letters of its name.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: "new Promise(r => setTimeout(r, 200)).then(() => { const t = document.querySelector('.composer textarea'); t.focus(); t.value = '看一下 @pid'; t.setSelectionRange(t.value.length, t.value.length); t.dispatchEvent(new Event('input')); return new Promise(r => setTimeout(r, 400)); })",
        });
      }
      if (session === "service") {
        // The startup service missing, then installed.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: "new Promise(r => setTimeout(r, 200)).then(() => { document.querySelector('#st-tab-device')?.click(); return new Promise(r => setTimeout(r, 300)); }).then(() => { document.querySelector('[data-service=keep]')?.click(); return new Promise(r => setTimeout(r, 1300)); })",
        });
      }
      if (session.startsWith("remove-")) {
        // Taking fastctx off the computer: keeping the data; everything,
        // with its list open; everything, done step by step.
        const way = session === "remove-keep" ? "keep" : "erase";
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            const pause = (ms) => new Promise((r) => setTimeout(r, ms));
            await pause(300);
            document.querySelector('#st-tab-device').click();
            await pause(300);
            document.querySelector('[data-uninstall]').click();
            await pause(600);
            document.querySelector('[data-removal=${way}]').click();
            await pause(800);
            if (${JSON.stringify(session)} === "remove-erase") document.querySelector('[data-removal=list]').click();
            if (${JSON.stringify(session)} === "remove-run") {
              const name = document.querySelector('[data-removal-name]');
              name.value = 'lab';
              name.dispatchEvent(new Event('input', { bubbles: true }));
              document.querySelector('[data-removal=go]').click();
              document.querySelector('[data-removal=go]').click();
              await pause(5200);
            }
            document.querySelector('.removal').scrollIntoView({ block: 'start' });
            await pause(500);
          })()`,
        });
      }
      if (session === "about") {
        await send("Runtime.evaluate", { expression: "document.querySelector('.talk-menu-toggle')?.click()" });
      }
      if (session === "queue") {
        // Words said while the agent works: two wait their turn.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            await new Promise((r) => setTimeout(r, 1300));
            const t = document.querySelector(".composer textarea");
            const say = (text) => { t.value = text; t.dispatchEvent(new Event("input")); document.querySelector(".composer-action").click(); };
            say("先别动 writer.rs，等我看完这份日志再说");
            await new Promise((r) => setTimeout(r, 300));
            say("看完之后把 retry 的测试在 lab 上也跑一遍，结果贴给我");
            await new Promise((r) => setTimeout(r, 300));
          })()`,
        });
      }
      if (session.startsWith("start-")) {
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            const wait = (ms) => new Promise((r) => setTimeout(r, ms));
            for (let i = 0; i < 50 && !document.querySelector(".composer textarea"); i += 1) await wait(100);
            // The specimen works when it opens: stopped, it rests, and the
            // words sent then wake it.
            await wait(600);
            document.querySelector(".composer-action.stop")?.click();
            await wait(1200);
            const t = document.querySelector(".composer textarea");
            t.value = ${JSON.stringify("把 lab 上的日志归档发我")};
            t.dispatchEvent(new Event("input"));
            document.querySelector(".composer-action").click();
            await wait(1500);
          })()`,
        });
      }
      if (session === "late" || session === "late-straight") {
        // Words with no answer in time, waiting their turn in the queue or sent
        // straight on: not known to have gone, to send again or take away.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            await new Promise((r) => setTimeout(r, 1300));
            const t = document.querySelector(".composer textarea");
            t.value = ${JSON.stringify("把 lab 上的日志归档发我")};
            t.dispatchEvent(new Event("input"));
            document.querySelector(".composer-action").click();
            await new Promise((r) => setTimeout(r, 2600));
          })()`,
        });
      }
      if (session === "join") {
        // The way into a World with a code, pasted or (on a phone) scanned.
        await send("Runtime.evaluate", { awaitPromise: true, expression: "new Promise(r => setTimeout(r, 300)).then(() => document.querySelector('[data-path=join]')?.click())" });
      }
      if (named === "machine-net") {
        // A machine's network: its cards and its direct links, one down.
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            const wait = (ms) => new Promise((r) => setTimeout(r, ms));
            await wait(400);
            document.querySelector("[data-tab=net]")?.click();
            await wait(1200);
            document.querySelector(".mp-direct")?.scrollIntoView({ block: "start" });
          })()`,
        });
      }
      if (named.startsWith("machine-manage") || named.startsWith("copies-") || named.startsWith("move-login")) {
        // A server's management: the copies it holds of conversations living
        // elsewhere (counted, then let go after a confirmation), and moving a
        // login directory over SSH — the form, the key seen the first time,
        // and what came of it.
        const counting = named === "copies-confirm" || named === "copies-cleared";
        const typing = named === "move-login-key" || named === "move-login-done";
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: `(async () => {
            const wait = (ms) => new Promise((r) => setTimeout(r, ms));
            await wait(400);
            document.querySelector("[data-tab=manage]")?.click();
            await wait(1200);
            ${counting ? 'document.querySelector("[data-act=cp-clear]")?.click(); await wait(1800);' : ""}
            ${named === "copies-cleared" ? '[...document.querySelectorAll(".sheet-go.danger")].pop()?.click(); await wait(2000);' : ""}
            document.querySelector("${named === "machine-manage-top" ? ".mp-fastctx" : named === "machine-manage-end" ? ".mp-danger" : ".mp-copies"}")?.scrollIntoView({ block: "${named === "machine-manage-end" ? "end" : "start"}" });
            ${named.startsWith("move-login") ? 'document.querySelector("[data-act=move-login]")?.click(); await wait(900);' : ""}
            ${typing ? `const set = (name, value) => { const input = document.querySelector(".login-move-sheet [name=" + name + "]"); if (input) input.value = value; };
              set("host", "203.0.113.30"); set("password", "secret"); set("target", "/data/claude");
              document.querySelector(".login-move-sheet .sheet-go")?.click(); await wait(1200);` : ""}
            ${named === "move-login-done" ? 'document.querySelector(".login-move-sheet .sheet-go")?.click(); await wait(4500);' : ""}
          })()`,
        });
      }
      if (session === "manage") {
        // The card open at its management: the projects to move it to shown,
        // then putting it to sleep answered (a specimen says it is one).
        await send("Runtime.evaluate", {
          awaitPromise: true,
          expression: "new Promise(r => setTimeout(r, 200)).then(() => { document.querySelector('.talk-menu-toggle')?.click(); return new Promise(r => setTimeout(r, 600)); }).then(() => { document.querySelector('[data-act=move]')?.click(); document.querySelector('[data-act=sleep]')?.click(); return new Promise(r => setTimeout(r, 1200)); })",
        });
      }
      // Fonts, then any diagram, then two frames for layout to settle.
      await send("Runtime.evaluate", {
        expression:
          "document.fonts.ready.then(() => new Promise(r => setTimeout(r, 1500))).then(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))))",
        awaitPromise: true,
      });
      const { result } = await send("Runtime.evaluate", {
        expression: "JSON.stringify({ w: document.documentElement.scrollWidth, h: document.documentElement.scrollHeight, inner: innerHeight })",
        returnByValue: true,
      });
      const page = JSON.parse(result.value);
      if (page.w > size.width) {
        // Name the innermost elements that reach past the screen's edge.
        const { result: wide } = await send("Runtime.evaluate", {
          expression: `JSON.stringify([...document.querySelectorAll("body *")]
            .filter((e) => e.getBoundingClientRect().right > innerWidth + 1 || e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX === "visible")
            .filter((e) => ![...e.children].some((c) => c.getBoundingClientRect().right > innerWidth + 1))
            .slice(0, 6)
            .map((e) => e.tagName.toLowerCase() + "." + [...e.classList].join(".") + " " + Math.round(e.getBoundingClientRect().right) + " " + (e.textContent || "").slice(0, 60)))`,
          returnByValue: true,
        });
        problems.push(`${session} ${size.name} ${theme}: the page is ${page.w}px wide: ${wide.value}`);
      }
      if (page.h > page.inner + 1) problems.push(`${session} ${size.name} ${theme}: the page scrolls, ${page.h}px in a ${page.inner}px screen`);
      if (probe) {
        // A probe may be a promise: it is waited for, then said.
        const { result: probed } = await send("Runtime.evaluate", { expression: `Promise.resolve(${probe}).then((value) => JSON.stringify(value))`, awaitPromise: true, returnByValue: true });
        console.log(`${session} ${size.name} ${theme}: ${probed.value}`);
      }
      const shot = await send("Page.captureScreenshot", { format: "png" });
      const file = join(out, `${session}-${size.name}-${theme}.png`);
      writeFileSync(file, Buffer.from(shot.data, "base64"));
      console.log(`${file} (${size.width}×${size.height})`);
    }
  }
}

if (problems.length) console.log(`\nproblems:\n${[...new Set(problems)].join("\n")}`);
const closed = new Promise((resolve) => chrome.once("exit", resolve));
const closing = send("Browser.close").then(() => null, (error) => error);
const code = await closed;
const closeError = await closing;
socket.close();
if (code !== 0) throw new Error(`Chromium shutdown exited ${code}: ${closeError ?? ""}`);
if (closeError) console.log("Chromium exited normally before acknowledging Browser.close");
rmSync(profile, { recursive: true, force: true });
} finally {
  chrome.kill();
}
