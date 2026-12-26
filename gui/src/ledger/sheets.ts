// The windows the agents' pages open over themselves: what connecting a
// login, taking it out, or opening its workbench changes, told before it is
// done and struck off as it is done; a person a login is to assist, with or
// without a limit; the models a login offers; what a login's week is
// expected to hold; its week's usage reset by hand; a day picked for an
// assistance to end on.

import { t } from "../labels";
import { Sheet } from "../app/confirm";
import { copyLabel } from "./clipboard";
import { untilOf } from "./assist-controls";
import "./sheets.css";
import { glyph } from "../conversation/glyphs";
import { strip } from "./charts";
import { byId, daysOf, deeds, expectOf, familyName, grants, grantsOf, NOW, people, pinned, plateOf, sample, usable, weeksMiddle, WIDEST, type Login } from "./data";
import { dated, whole } from "./format";
import { rule } from "./marks";
import { draw, goTo, on, say, state } from "./state";
import { choices, dayPicker, escape, menu } from "./ui";

const current = (): Login => byId.get((state.place as { id: string }).id)!;

/** Lights what a deed touched for a moment, wherever it is drawn. */
function lit(key: string): void {
  state.fresh = key;
  draw();
  window.setTimeout(() => {
    if (state.fresh === key) state.fresh = null;
  }, 2400);
}

type Change = "attach" | "detach" | "bench-on" | "bench-off";

function change(login: Login, kind: Change): void {
  // The app tells what a change does as the World previews it, files and all.
  if (deeds) {
    if (kind === "attach") deeds.attach(login);
    else if (kind === "detach") deeds.detach(login);
    else deeds.bench(login, kind === "bench-on");
    return;
  }
  const sheet = new Sheet("lg-change");
  const where = `${login.machine} 上的 ${login.who}`;
  const own = login.family === "claude" || login.family === "codex";
  const told: Record<Change, { title: string; lead: string; cards: [string, string, string][]; go: string; stamp: string }> = {
    attach: {
      title: `接入 ${where}`,
      lead: "接入后，此登录的对话可在你的所有机器上执行命令。",
      cards: [["换上", "Fastctx 的 run", "执行命令、读写文件，并记入活动"], own ? ["关掉", "自带的 Bash", "命令统一经由 run"] : ["保留", "自带的 shell", "两者并用，仅经 run 的命令记入活动"], ["不动", "写文件、待办、子代理、联网搜索", "保持不变"]],
      go: login.standing === "renew" ? "更新接入" : "接入",
      stamp: "已接入",
    },
    detach: { title: `移除 ${where}`, lead: "还原为接入前的状态。", cards: [["移除", "Fastctx 的 run", "不再到达其他机器"], ["还原", "自带的 Bash", "恢复接入前的设置"], ["保留", "已记录的活动与用量", "记录不删除"]], go: "移除", stamp: "已移除" },
    "bench-on": { title: `开启工作台　${login.who}`, lead: "开启后可在 Fastctx 中使用此登录对话。", cards: [["启用", "对话", "可在新对话中选择此登录"], ["启用", "用量与额度记录", "逐请求记录，保存在此机器"], ["变更", "免逐项批准", "仅限 Fastctx 发起的对话"]], go: "开启", stamp: "已开启" },
    "bench-off": { title: `关闭工作台　${login.who}`, lead: "关闭后不再由 Fastctx 发起对话，接入保持不变。", cards: [["停止", "Fastctx 发起的对话", "进行中的一轮会完成"], ["停止", "用量与额度记录", "已有记录保留"], ["结束", "对他人的协助", "受协助者无法再使用"]], go: "关闭", stamp: "已关闭" },
  };
  const tell = told[kind];
  sheet.body.innerHTML = `${sheet.head(tell.title, "关闭")}
    <p class="cs-lead">${escape(tell.lead)}</p>
    <ul class="cs-cards">${tell.cards.map(([kindOf, what, more]) => `<li class="cs-card"><span class="cs-kind">${kindOf}</span><span class="cs-what"><b>${escape(what)}</b><small>${escape(more)}</small><i class="cs-strike">${rule(2)}</i></span></li>`).join("")}</ul>
    <footer class="cs-foot"><span class="cs-stamp">${tell.stamp}</span><button type="button" class="sheet-go${kind === "detach" || kind === "bench-off" ? " danger" : ""}" data-do>${tell.go}</button></footer>`;
  sheet.body.querySelector<HTMLElement>("[data-do]")!.addEventListener("click", (event) => {
    (event.currentTarget as HTMLButtonElement).disabled = true;
    sheet.busy = true;
    const cards = [...sheet.body.querySelectorAll<HTMLElement>(".cs-card")];
    cards.forEach((card, index) => window.setTimeout(() => card.classList.add("done"), 260 + index * 420));
    const after = 260 + cards.length * 420;
    window.setTimeout(() => sheet.body.querySelector(".cs-stamp")!.classList.add("shown"), after + 80);
    window.setTimeout(() => {
      sheet.busy = false;
      sheet.close();
      if (kind === "attach") login.standing = "in";
      else if (kind === "detach") {
        login.standing = "found";
        login.workbench = false;
      } else if (kind === "bench-on") {
        login.workbench = true;
        login.five ??= { used: 4, resets: "4 小时 51 分后" };
        login.week ??= { used: 3, resets: "周日 10:00" };
        if (login.family === "claude") login.fable ??= 1;
      } else login.workbench = false;
      if (state.place.kind === "login" && !login.workbench) goTo({ kind: "attach", machine: login.machine });
      lit(login.id);
    }, after + 950);
  });
  sheet.show();
}

on("attach", (button) => change(byId.get(button.dataset.id!)!, "attach"));
on("detach", (button) => change(byId.get(button.dataset.id!)!, "detach"));
on("bench", (button) => {
  const login = byId.get(button.dataset.id!)!;
  change(login, login.workbench ? "bench-off" : "bench-on");
});

on("line-more", (anchor) => {
  const login = byId.get(anchor.dataset.id!)!;
  menu.open(
    anchor,
    login.who,
    [
      ...(login.workbench ? [{ act: "usage", icon: "rows" as const, label: t("用量与调用", "Usage and calls") }, { act: "talk", icon: "plus" as const, label: t("新对话", "New chat") }, ...(login.codexApi ? [] : [{ act: "reread", icon: "scan" as const, label: t("重新读取额度", "Refresh limits") }])] : []),
      ...(login.family === "claude" && login.standing === "in" ? [{ act: "models", icon: "tune" as const, label: t("模型…", "Models…") }] : []),
      ...(login.family === "antigravity" ? [{ act: "sign-in", icon: "key" as const, label: t("登录 Google 账号…", "Sign in with Google…") }] : []),
      { act: "copy", icon: "copy" as const, label: t("复制目录", "Copy folder path") },
      { rule: true as const },
      { act: "detach", icon: "trash" as const, label: t("移除", "Remove"), danger: true },
    ],
    (act) => {
      if (act === "usage") goTo({ kind: "login", id: login.id, tab: "usage" });
      else if (act === "talk") (deeds ? deeds.newTalk(login) : say(t(`用 ${login.who} 开启新对话`, `New chat with ${login.who}`)));
      else if (act === "reread") (deeds ? deeds.reread(login) : say(t("已请求重新读取额度", "Refreshing limits")));
      else if (act === "models") (deeds ? deeds.models(login) : say(t("模型（样品未实现）", "Models are unavailable in the preview")));
      else if (act === "sign-in") (deeds?.signIn ? deeds.signIn(login) : say(t("登录（样品未实现）", "Sign-in is unavailable in the preview")));
      else if (act === "copy") {
        void copyLabel(login.dir, t("已复制目录", "Folder path copied"));
      } else change(login, "detach");
    },
  );
});

const dayOf = (at: Date) => dated(at, false);
const hours = ["09:00", "12:00", "18:00", "24:00"];

/** Until when, in one line that never grows: no end, or a day and an hour,
 *  shown in a field beside the choice. The month to pick the day in opens
 *  over the sheet, under the field, so the sheet keeps its size. */
const untilRow = () =>
  `<div class="as-until">${choices("as-until", [["none", t("不限期", "No expiry")], ["day", t("截止日期", "End date")]], "none")}<button type="button" class="lg-field as-date off" data-act="as-date"></button></div>`;

function wireUntil(sheet: Sheet, changed: (until: { said: string; at: Date } | null) => void, initial: Date | null = null, timed = false): void {
  const row = sheet.body.querySelector<HTMLElement>(".as-until")!;
  const field = row.querySelector<HTMLElement>(".as-date")!;
  let ends = timed;
  let day = initial ? new Date(initial.getFullYear(),initial.getMonth(),initial.getDate()) : new Date(NOW.getFullYear(), NOW.getMonth(), NOW.getDate() + 7);
  let hour = initial ? [initial.getHours(),initial.getMinutes()].map((n) => String(n).padStart(2,"0")).join(":") : "18:00";
  let edited = false;
  let pop: HTMLElement | null = null;
  const tell = () => {
    for (const choice of row.querySelectorAll<HTMLButtonElement>("[data-act='as-until']")) {
      const active = (choice.dataset.value === "day") === ends;
      choice.classList.toggle("chosen",active);
      choice.setAttribute("aria-pressed",String(active));
    }
    field.innerHTML = `${dayOf(day)} ${hour}${glyph("chevron", 12)}`;
    field.classList.toggle("off", !ends);
    const [hours, minutes] = hour.split(":").map(Number);
    const at = initial && !edited ? initial : new Date(day.getFullYear(), day.getMonth(), day.getDate(), hours!, minutes!);
    changed(ends ? { said: `${dayOf(day)} ${hour}`, at } : null);
  };
  const close = () => {
    pop?.remove();
    pop = null;
  };
  const open = () => {
    if (pop) return close();
    const made = document.createElement("div");
    made.className = "lg-pop grant-time";
    made.append(dayPicker((picked) => {
      day = picked;
      edited = true;
      tell();
    }, day));
    const times = document.createElement("div");
    times.className = "lg-pop-list";
    const paint = () => (times.innerHTML = hours.map((one) => `<button type="button" class="${one === hour ? "chosen" : ""}" data-hour="${one}">${one}</button>`).join(""));
    times.addEventListener("click", (event) => {
      const picked = (event.target as HTMLElement).closest<HTMLElement>("[data-hour]");
      if (!picked) return;
      hour = picked.dataset.hour!;
      edited = true;
      paint();
      tell();
    });
    paint();
    made.append(times);
    const box = field.getBoundingClientRect();
    made.style.left = `${Math.round(box.left)}px`;
    made.style.top = `${Math.round(box.bottom + 6)}px`;
    // Inside the sheet's own layer, or the sheet would stand over it.
    sheet.dialog.append(made);
    pop = made;
    // Kept on the screen: over the field where there is no room under it.
    const drawn = made.getBoundingClientRect();
    const left = Math.max(8, Math.min(box.left,innerWidth - drawn.width - 8));
    const top = drawn.bottom > innerHeight - 8 ? Math.max(8, box.top - 6 - drawn.height) : box.bottom + 6;
    made.style.left = `${Math.round(left)}px`;
    made.style.top = `${Math.round(top)}px`;
  };
  sheet.body.addEventListener("scroll",close);
  row.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const choice = target.closest<HTMLElement>("[data-act='as-until']");
    if (choice) {
      ends = choice.dataset.value === "day";
      close();
      tell();
    } else if (target.closest("[data-act='as-date']")) open();
  });
  sheet.dialog.addEventListener("pointerdown", (event) => {
    if (pop && !pop.contains(event.target as Node) && !field.contains(event.target as Node)) close();
  });
  sheet.dialog.addEventListener(
    "keydown",
    (event) => {
      if (event.key !== "Escape" || !pop) return;
      event.preventDefault();
      event.stopPropagation();
      close();
    },
    true,
  );
  tell();
}

/** A person for the login to assist. Three things are set, each a row of
 *  the same form: who; whether they are given a limit, which is also what
 *  they will see of the login, and how much; until when. Nothing chosen
 *  makes the sheet taller or shorter: what one choice needs stands in the
 *  place of what the other does. */
on("add-grant", () => {
  const login = current();
  const sheet = new Sheet("lg-assist");
  const taken = new Set(grantsOf(login).map((grant) => grant.person));
  const plate = plateOf(login);
  const fable = login.family === "claude";
  const limitable = fable || !!login.codexBudget;
  let limited = limitable;
  let percent = 25;
  let custom = "";
  /** A share typed that is none. */
  let unreadable = false;
  let until: { said: string; at: Date } | null = null;
  sheet.body.innerHTML = `${sheet.head(t("添加协助", "Add person"), t("关闭", "Close"))}
    <p class="as-of">${escape(login.who)}　${escape(familyName(login.family))}　${escape(login.machine)}</p>
    <div class="as-form">
      <span class="as-label">${t("用户","Account")}</span>
      <div><input class="as-input" name="who" type="text" aria-label="${t("账号名","Account name")}" placeholder="${t("账号名","Account name")}" autocomplete="off" spellcheck="false"><div class="as-names"></div></div>
      <span class="as-label">${t("额度","Limits")}</span>
      <div>
        <div class="as-modes">
          ${limitable ? `<button type="button" class="as-mode chosen" data-mode="limit"><b>${t("份额","Set a share")}</b><small>${t("对方仅可见本人额度","See only their share")}</small></button>` : ""}
          <button type="button" class="as-mode${limitable ? "" : " chosen"}" data-mode="none"><b>${limitable ? t("共管", "Manager") : t("不设上限", "No limit")}</b><small>${limitable ? t("查看总额度和每人本周合计，调整份额", "See limits and weekly totals per person, and edit shares") : t("仅显示本人的使用记录", "Only their own usage is visible")}</small></button>
        </div>
        <div class="as-swap">
          <div class="as-percent${limitable ? "" : " off"}"></div>
          <p class="as-shared${limitable ? " off" : ""}">${limitable ? t(`共用全部额度　本周 ${whole(plate)}`, `Shared allowance this week ${whole(plate)}`) : ""}${fable ? `　${t("Fable 至多","Fable up to")} ${whole(plate / 2)}` : ""}</p>
        </div>
      </div>
      <span class="as-label">${t("期限","Expiry")}</span>
      ${untilRow()}
      ${login.ownMachine && login.allowsDirect ? `<span class="as-label">${t("直连","Direct link")}</span>${choices("as-direct", [["on", t("允许", "Allow")], ["off", t("不允许", "Block")]], "on")}` : ""}
    </div>
    <p class="as-warn">${glyph("shield", 16)}<span>${t(`任务在 ${escape(login.machine)} 上运行，使用此登录的额度。可随时查看或停止。`,`Uses this login’s allowance. Tasks run on ${escape(login.machine)}. You can view and stop them.`)}</span></p>
    <footer class="cs-foot"><button type="button" class="sheet-go" data-do disabled>${t("添加","Add")}</button></footer>`;
  wireUntil(sheet, (value) => (until = value));
  // Whether their machines link with this one directly, where it takes
  // direct connections: said not, they never learn where it is reached.
  let direct = true;
  const input = sheet.body.querySelector<HTMLInputElement>(".as-input")!;
  const names = sheet.body.querySelector<HTMLElement>(".as-names")!;
  const percents = sheet.body.querySelector<HTMLElement>(".as-percent")!;
  const go = sheet.body.querySelector<HTMLButtonElement>("[data-do]")!;
  const comes = () => `${t("本周","This week")} ${whole((plate * percent) / 100)}${fable ? `　${t("Fable 至多","Fable up to")} ${whole((plate * percent) / 200)}` : ""}`;
  const paint = (keep = false) => {
    if (!keep) percents.innerHTML = `<div class="as-limit">${choices("as-limit", [["10", "10%"], ["25", "25%"], ["50", "50%"]], custom ? "" : String(percent))}<label class="as-custom${custom ? " chosen" : ""}"><input type="text" inputmode="numeric" placeholder="${t("自定","Other")}" value="${escape(custom)}" aria-label="${t("自定比例","Custom share")}" maxlength="4"><span>%</span></label><span class="as-comes"></span></div>`;
    percents.querySelector(".as-comes")!.textContent = comes();
  };
  const listed = () => {
    const typed = input.value.trim().toLowerCase();
    names.innerHTML = people
      .filter((name) => !taken.has(name) && typed && name.startsWith(typed) && name !== typed)
      .map((name) => `<button type="button" data-name="${escape(name)}">${glyph("person", 14)}${escape(name)}</button>`)
      .join("");
    go.disabled = !typed || taken.has(typed) || (people.length > 0 && !people.includes(typed)) || (limited && unreadable);
  };
  input.addEventListener("input", listed);
  percents.addEventListener("input", (event) => {
    // A whole share from 1 to 100; `1.5` or `-20` is none, and nothing is
    // added until it is one.
    custom = (event.target as HTMLInputElement).value.trim().replace(/%$/, "").slice(0, 5);
    const typed = /^\d{1,3}$/.test(custom) ? Number(custom) : Number.NaN;
    unreadable = !!custom && !(typed >= 1 && typed <= 100);
    if (!unreadable && custom) percent = typed;
    listed();
    for (const one of percents.querySelectorAll(".choice")) one.classList.toggle("chosen", !custom && one.getAttribute("data-value") === String(percent));
    percents.querySelector(".as-custom")!.classList.toggle("chosen", !!custom);
    paint(true);
  });
  sheet.body.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const name = target.closest<HTMLElement>("[data-name]");
    const mode = target.closest<HTMLElement>("[data-mode]");
    const choice = target.closest<HTMLElement>("[data-act='as-limit']");
    const linked = target.closest<HTMLElement>("[data-act='as-direct']");
    if (linked) {
      direct = linked.dataset.value === "on";
      for (const one of linked.parentElement!.children) one.classList.toggle("chosen", one === linked);
    } else if (name) {
      input.value = name.dataset.name!;
      listed();
    } else if (mode) {
      limited = mode.dataset.mode === "limit";
      for (const one of mode.parentElement!.children) one.classList.toggle("chosen", one === mode);
      percents.classList.toggle("off", !limited);
      sheet.body.querySelector(".as-shared")!.classList.toggle("off", limited);
      listed();
    } else if (choice) {
      percent = Number(choice.dataset.value);
      custom = "";
      unreadable = false;
      listed();
      paint();
      percents.classList.toggle("off", !limited);
    } else if (target.closest("[data-do]") && !go.disabled) {
      const person = input.value.trim().toLowerCase();
      if (deeds) {
        go.disabled = true;
        sheet.busy = true;
        deeds.assist(login, person, limited ? percent : null, until?.at ?? null, limitable && !limited, direct ? undefined : false).then(
          () => {
            sheet.busy = false;
            sheet.close();
            lit(person);
          },
          (error: unknown) => {
            sheet.busy = false;
            go.disabled = false;
            say(error instanceof Error ? error.message : t("添加失败", "Could not add"));
          },
        );
        return;
      }
      grants.push({ login: login.id, person, limit: limited ? percent : null, used: 0, fable: 0, until: until?.said ?? null, ...(limitable && !limited ? { manages: true } : {}), ...(direct ? {} : { direct: false }) });
      sheet.close();
      lit(person);
    }
  });
  paint();
  sheet.show();
  input.focus();
});

on("grant-until", (button) => {
  const login = current();
  const grant = grantsOf(login).find((one) => one.person === button.dataset.person)!;
  const value = button.dataset.value!;
  const keep = (until: { said: string; at: Date } | null) => {
    if (deeds) void deeds.assist(login, grant.person, grant.limit, until?.at ?? null, grant.manages).then(() => draw(), (error: unknown) => say(error instanceof Error ? error.message : t("更改失败", "Change failed")));
    else {
      grant.until = until?.said ?? null;
      draw();
    }
  };
  if (value !== "pick") return keep(null);
  const sheet = new Sheet("lg-assist");
  let until: { said: string; at: Date } | null = null;
  sheet.body.innerHTML = `${sheet.head(t(`${grant.person} 的协助期限`, `Assistance expiry for ${grant.person}`), t("关闭", "Close"))}<div class="as-form"><span class="as-label">${t("期限","Expiry")}</span>${untilRow()}</div><footer class="cs-foot"><button type="button" class="sheet-go" data-do>${t("确定","Save")}</button></footer>`;
  wireUntil(sheet, (picked) => (until = picked), untilOf(login,grant.person), true);
  sheet.body.querySelector("[data-do]")!.addEventListener("click", () => {
    sheet.close();
    keep(until);
  });
  sheet.show();
});

on("grant-end", (button) => {
  const login = current();
  const person = button.dataset.person!;
  if (deeds) {
    // Asked once, and not undone: what was born under it is deleted (the
    // user, 2026-11-20: 「「结束协助」直接删数据，同时去掉撤销，改成弹确认框」).
    const live = deeds;
    // Bound to the assistance as it is shown now (codex-87c8bbd9).
    const shown = live.assistGrants(login, person);
    const sheet = new Sheet("lg-end-assist");
    const removal = t(
      `${person} 将无法再使用这个登录。对方借用该登录创建的个人会话会从这台机器和中枢删除，无法撤销。派生代理会话和共享会话会保留。`,
      `${person} will lose access. Their private conversations created with this login will be permanently deleted from this computer and the hub. Shared conversations and those with collaborators will be kept.`,
    );
    sheet.body.innerHTML = `${sheet.head(t(`结束对 ${person} 的协助`,`End assistance for ${person}`),t("关闭","Close"))}
      <p class="confirm-what">${escape(removal)}</p>
      <p class="sheet-note" hidden role="alert"></p>
      <footer class="cs-foot"><button type="button" class="sheet-go danger" data-do>${t("结束并删除","End and delete")}</button></footer>`;
    sheet.body.querySelector("[data-do]")!.addEventListener("click", () => {
      if (sheet.busy) return;
      // Never unbound: one given again since is not taken for it.
      if (!shown.length) {
        say(t("这里看不到这份协助的凭据，请刷新后再结束", "Refresh before ending this grant"));
        return;
      }
      const button = sheet.body.querySelector<HTMLButtonElement>("[data-do]")!;
      const note = sheet.body.querySelector<HTMLElement>("[role=alert]")!;
      sheet.busy = true;
      note.hidden = true;
      button.disabled = true;
      button.textContent = t("正在结束…", "Ending…");
      live.endAssist(login, person, shown).then(
        () => {
          sheet.busy = false;
          sheet.close();
          state.editing = null;
          draw();
        },
        (error: unknown) => {
          sheet.busy = false;
          button.disabled = false;
          button.textContent = t("结束并删除", "End and delete");
          note.textContent = error instanceof Error ? error.message : t("结束失败", "Could not end assistance");
          note.hidden = false;
        },
      );
    });
    sheet.show();
    return;
  }
  button.closest<HTMLElement>(".lg-item")!.classList.add("leaving");
  window.setTimeout(() => {
    const at = grants.findIndex((grant) => grant.login === login.id && grant.person === button.dataset.person);
    if (at >= 0) grants.splice(at, 1);
    state.editing = null;
    draw();
    say(t(`已收回对 ${button.dataset.person} 的协助`,`Ended assistance for ${button.dataset.person}`));
  }, 420);
});

on("models", () => {
  const login = current();
  if (deeds) return deeds.models(login);
  const sheet = new Sheet("lg-models");
  const offered = [...(login.models ?? [])];
  const paint = () => {
    sheet.body.innerHTML = `${sheet.head(`模型　${login.who}`, t("关闭", "Close"))}
      <p class="cs-lead">使用此登录的所有人从此清单中选择模型。</p>
      <ul class="lm-list">${offered.map((name) => `<li><span>${escape(name)}</span><button type="button" class="lg-word" data-drop="${escape(name)}"${offered.length === 1 ? " disabled" : ""}>移除</button></li>`).join("")}</ul>
      <div class="choice-row"><span class="choice-name">添加</span><input class="as-input" name="model" type="text" placeholder="模型 ID，如 claude-opus-5-6" autocomplete="off" spellcheck="false"></div>
      <footer class="cs-foot"><button type="button" class="sheet-go" data-do>${t("完成","Done")}</button></footer>`;
    sheet.anew();
  };
  sheet.body.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    const drop = target.closest<HTMLElement>("[data-drop]");
    if (drop) {
      offered.splice(offered.indexOf(drop.dataset.drop!), 1);
      paint();
    } else if (target.closest("[data-do]")) sheet.close();
  });
  sheet.body.addEventListener("keydown", (event) => {
    const input = event.target as HTMLInputElement;
    if (event.key !== "Enter" || input.name !== "model") return;
    event.preventDefault();
    if (input.value.trim()) offered.push(input.value.trim());
    paint();
  });
  paint();
  sheet.show();
});

/** What a login's owner expects its week to hold, and how far a week's
 *  figure may stand from it. Under them, where that stands among what the
 *  last weeks came to by the readings: the line is what is expected, the
 *  wash about it the reach, and the line can be dragged to where the dots
 *  are. Nothing chosen makes the sheet taller or shorter. */

/** The most a week is expected to hold, as a node takes it. */
const MOST_WEEK = 10_000_000;

on("expect", () => {
  const login = current();
  const read = usable(daysOf(login))?.weeks ?? [];
  const sheet = new Sheet("lg-plate");
  const weeks = read.map((week) => ({ value: week.value, said: `${week.start.getMonth() + 1}/${week.start.getDate()} ${t("起一周　按读数实测","week estimate")} ${whole(week.value)}` }));
  const set = { ...expectOf(login) };
  const middle = weeksMiddle(read.map((week) => week.value));
  sheet.body.innerHTML = `${sheet.head(t(`${login.who} 的周额度`, `Weekly allowance for ${login.who}`), t("关闭", "Close"))}
    <p class="cs-lead">${login.codexBudget ? t("按官方周读数和账本在设定范围内校准。这里的美元值只用于分配额度。","Calibrated from weekly readings and recorded usage. Dollar values are for sharing the allowance only.") : t("每周参考上周的读数与账本调整额度，调整范围由你设定。","Adjust the weekly allowance using last week’s readings and usage, within your chosen range.")}</p>
    <div class="choice-row"><span class="choice-name">${t("预期","Expected")}</span><div><label class="as-custom as-dollars chosen"><span>$</span><input name="base" type="text" inputmode="numeric" value="${Math.round(set.base)}" autocomplete="off"></label></div></div>
    <div class="choice-row"><span class="choice-name">${t("波动幅度","Range")}</span><div class="ps-swing"><label class="as-custom chosen"><span>±</span><input name="swing" type="text" inputmode="numeric" value="${set.swing}" autocomplete="off" aria-label="${t("波动幅度","Adjustment range")}"><span>%</span></label><span class="lg-soft">0 – ${WIDEST}%</span></div></div>
    <div class="ps-strip" title="${t("每个点是一周的实测额度。拖动竖线可调整预期值。","Each point is a weekly measurement. Drag the line to adjust your estimate.")}"></div>
    <p class="ps-said"></p>
    <footer class="cs-foot"><button type="button" class="sheet-go" data-do>${t("完成","Done")}</button></footer>`;
  const input = sheet.body.querySelector<HTMLInputElement>("input[name='base']")!;
  const swingInput = sheet.body.querySelector<HTMLInputElement>("input[name='swing']")!;
  const holder = sheet.body.querySelector<HTMLElement>(".ps-strip")!;
  // What is typed and not taken is never saved for what was taken before it.
  const go = sheet.body.querySelector<HTMLButtonElement>("[data-do]")!;
  const wrong = { base: false, swing: false };
  const judged = () => {
    go.disabled = wrong.base || wrong.swing;
  };
  let scale: { low: number; high: number; left: number; right: number } | null = null;
  const said = () => {
    const line = sheet.body.querySelector<HTMLElement>(".ps-said")!;
    if (middle === null) {
      line.textContent = t("尚无完整一周的读数可供对照。", "No complete week of readings yet.");
      return;
    }
    const side = pinned(read.map((week) => week.value), set);
    const off = Math.abs(middle - set.base) / set.base >= 0.03;
    line.innerHTML = `${t(`近 ${read.length} 周实测居中`,`Median over ${read.length} weeks`)} ${whole(middle)}${side ? `　<span class="lg-caution">${t("近两周","Last two weeks ")}${side === "low" ? t("低于下沿", "below range") : t("高于上沿", "above range")}</span>` : ""}${off ? `　<button type="button" class="lg-word lg-accent" data-take>${t("采用","Use")} ${whole(Math.round(middle / 10) * 10)}</button>` : ""}`;
  };
  const paint = () => {
    const drawn = strip(login.id, weeks, set, Math.floor(holder.clientWidth) || 500);
    holder.innerHTML = drawn.svg;
    scale = drawn;
    said();
  };
  /** Moves the line to a figure without drawing the dots again. */
  const move = (value: number) => {
    set.base = Math.max(100, Math.round(value / 10) * 10);
    input.value = String(set.base);
    wrong.base = false;
    input.closest(".as-custom")!.classList.remove("lg-wrong");
    judged();
    if (scale) {
      const at = scale.left + ((Math.min(scale.high, Math.max(scale.low, set.base)) - scale.low) / (scale.high - scale.low)) * (scale.right - scale.left);
      const half = ((set.base * set.swing * 2) / 100 / (scale.high - scale.low)) * (scale.right - scale.left) / 2;
      for (const mark of holder.querySelectorAll<SVGGElement>(".lgc-set")) mark.setAttribute("transform", `translate(${at.toFixed(1)} 0)`);
      const reach = holder.querySelector<SVGRectElement>(".lgc-reach");
      reach?.setAttribute("x", (-half).toFixed(1));
      reach?.setAttribute("width", (half * 2).toFixed(1));
      holder.querySelector(".lgc-set-figure")!.textContent = `$${set.base.toLocaleString("en-US")}`;
    }
    said();
  };
  holder.addEventListener("pointerdown", (down) => {
    if (!scale) return;
    const box = holder.getBoundingClientRect();
    const at = (event: PointerEvent) => move(scale!.low + ((event.clientX - box.left - scale!.left) / (scale!.right - scale!.left)) * (scale!.high - scale!.low));
    holder.setPointerCapture(down.pointerId);
    holder.classList.add("dragging");
    at(down);
    const end = () => {
      holder.classList.remove("dragging");
      holder.removeEventListener("pointermove", at);
      paint();
    };
    holder.addEventListener("pointermove", at);
    holder.addEventListener("pointerup", end, { once: true });
    holder.addEventListener("pointercancel", end, { once: true });
  });
  input.addEventListener("input", () => {
    // Whole dollars as typed, from $100 to what a node takes: "100.5" is not
    // taken for 1,005, nor "-3000" for 3,000.
    const said = input.value.trim().replace(/,/g, "");
    const typed = /^\d{1,9}$/.test(said) ? Number(said) : Number.NaN;
    wrong.base = !(typed >= 100 && typed <= MOST_WEEK);
    input.closest(".as-custom")!.classList.toggle("lg-wrong", wrong.base);
    judged();
    if (!wrong.base) {
      set.base = typed;
      paint();
    }
  });
  // Any whole percent from none to the widest; what is not one is not taken.
  swingInput.addEventListener("input", () => {
    // A whole percent alone: "1.5" is not taken for fifteen.
    const typed = swingInput.value.trim();
    const value = /^\d{1,2}$/.test(typed) ? Number(typed) : Number.NaN;
    const fits = value >= 0 && value <= WIDEST;
    swingInput.closest(".as-custom")!.classList.toggle("lg-wrong", !fits);
    wrong.swing = !fits;
    judged();
    if (fits) {
      set.swing = value;
      paint();
    }
  });
  sheet.body.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    if (target.closest("[data-take]") && middle !== null) {
      set.base = Math.round(middle / 10) * 10;
      input.value = String(set.base);
      wrong.base = false;
      input.closest(".as-custom")!.classList.remove("lg-wrong");
      judged();
      paint();
    } else if (target.closest("[data-do]") && !go.disabled) {
      const done = () => {
        sheet.busy = false;
        sheet.close();
        draw();
      };
      if (deeds) {
        sheet.busy = true;
        deeds.expect(login, set).then(done, (error: unknown) => {
          sheet.busy = false;
          say(error instanceof Error ? error.message : t("保存失败", "Could not save"));
        });
      } else {
        sample?.expect(login, set);
        done();
      }
    }
  });
  sheet.show();
  paint();
});

/** The week's usage reset by its owner, after the vendor reset the quota or
 *  a part of it: to nothing, or to a part of the week, everyone's use so
 *  far scaled alike. What it will make of each is shown before it is done.
 *  Nothing chosen makes the sheet taller or shorter. */
on("reset-usage", () => {
  const login = current();
  const days = usable(daysOf(login));
  const sheet = new Sheet("lg-reset");
  // The reset this sheet makes, named once for each part asked: pressed
  // again after an answer that was lost, it is the same reset, made once;
  // another part asked is another reset. Of the week the sheet shows.
  const named = `r-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
  const looked = { weekEnd: days?.weekEnd ?? null, holder: days?.holder ?? null };
  const plate = plateOf(login);
  const people = (days?.people ?? []).filter((one) => one.week > 0 || one.fable > 0);
  const total = (people.reduce((sum, one) => sum + one.week, 0) / plate) * 100;
  const fable = people.reduce((sum, one) => sum + one.fable, 0);
  // The vendor's reading, where it stands under what the ledger comes to,
  // is what a reset most likely means to reach.
  const read = login.week && !login.week.reset && login.week.used < total - 1 ? login.week.used : null;
  let all = read === null;
  let typed = read === null ? "" : String(read);
  sheet.body.innerHTML = `${sheet.head(t(`重置 ${login.who} 的用量`, `Reset usage for ${login.who}`), t("关闭", "Close"))}
    <p class="cs-lead">${t("额度重置后，按相同比例调整所有人本周的用量。可在重置记录中撤回。","After a provider reset, scale everyone’s usage this week by the same factor. You can undo this from Resets.")}</p>
    <div class="choice-row"><span class="choice-name">${t("重置为","Reset to")}</span><div class="rs-to"></div></div>
    <div class="rs-list"></div>
    <p class="rs-fable"></p>
    <footer class="cs-foot"><button type="button" class="sheet-go" data-do>${t("重置","Reset")}</button></footer>`;
  const to = sheet.body.querySelector<HTMLElement>(".rs-to")!;
  const list = sheet.body.querySelector<HTMLElement>(".rs-list")!;
  const go = sheet.body.querySelector<HTMLButtonElement>("[data-do]")!;
  /** The part of the week asked for, or none where what is typed is none
   *  or would raise the usage. */
  const target = (): number | null => {
    if (all) return 0;
    const value = /^\d{1,3}$/.test(typed.trim()) ? Number(typed) : Number.NaN;
    return value >= 0 && value < total ? value : null;
  };
  const paint = (keep = false) => {
    if (!keep)
      to.innerHTML = `<div class="as-limit">${choices("reset-to", [["all", t("全部清零", "Zero")], ["part", t("指定比例", "Set percentage")]], all ? "all" : "part")}<label class="as-custom${all ? "" : " chosen"}"><input type="text" inputmode="numeric" placeholder="${t("比例","Share")}" value="${escape(typed)}" aria-label="${t("重置到的比例","Reset percentage")}"><span>%</span></label><span class="as-comes">${read === null ? "" : `${t("官方 7 天读数","7-day reading")} ${read}%`}</span></div>`;
    const at = target();
    const scale = at === null ? 1 : total > 0 ? at / total : 0;
    const row = (name: string, before: string, after: string, more = "") => `<div class="rs-row${more}"><span>${name}</span><span>${before}</span><span class="lg-soft">→</span><span>${after}</span></div>`;
    list.innerHTML =
      people.map((one) => row(one.name === null ? (login.lent ? escape(login.lent.by) : t("我", "Me")) : escape(one.name), whole(one.week), at === null ? "" : whole(one.week * scale))).join("") +
      row(t("合计", "Total"), `${Math.round(total)}%`, at === null ? "" : `${Math.round(at)}%`, " rs-sum");
    sheet.body.querySelector<HTMLElement>(".rs-fable")!.innerHTML =
      at === null
        ? `<span class="lg-caution">${t("须低于现有合计","Enter a value below")} ${Math.round(total)}%</span>`
        : login.family === "claude"
          ? `Fable ${whole(fable)} → ${whole(fable * scale)}${login.fableHeld && (fable * scale) / plate < 0.5 ? t("，恢复放行", ", access restored") : ""}${t("。官方读数无法确认 Fable 是否一并返还。",". The provider does not report whether Fable was also reset.")}`
          : "";
    go.disabled = at === null;
  };
  to.addEventListener("input", (event) => {
    typed = (event.target as HTMLInputElement).value.replace(/%$/, "").slice(0, 4);
    all = false;
    to.querySelector(".choice.chosen")?.classList.remove("chosen");
    to.querySelector("[data-value='part']")?.classList.add("chosen");
    to.querySelector(".as-custom")?.classList.add("chosen");
    paint(true);
  });
  sheet.body.addEventListener("click", (event) => {
    const pressed = event.target as HTMLElement;
    const choice = pressed.closest<HTMLElement>("[data-act='reset-to']");
    if (choice) {
      all = choice.dataset.value === "all";
      paint();
      if (!all) to.querySelector<HTMLInputElement>("input")?.focus();
    } else if (pressed.closest("[data-do]") && !go.disabled && !sheet.busy) {
      const at = target()!;
      const done = () => {
        sheet.busy = false;
        sheet.close();
        draw();
      };
      if (deeds) {
        sheet.busy = true;
        go.disabled = true;
        deeds.resetUsage(login, at, `${named}-${Math.round(at * 10)}`, looked).then(done, (error: unknown) => {
          go.disabled = false;
          sheet.busy = false;
          say(error instanceof Error ? error.message : t("重置失败", "Reset failed"));
        });
      } else {
        sample?.resetUsage(login, at);
        done();
      }
    }
  });
  sheet.show();
  paint();
});

on("undo-reset", () => {
  const login = current();
  if (deeds) void deeds.undoReset(login).then(() => draw(), (error: unknown) => say(error instanceof Error ? error.message : t("撤回失败", "Could not undo")));
  else {
    sample?.undoReset(login);
    draw();
  }
});
