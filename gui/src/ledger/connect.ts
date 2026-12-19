// The MCP connection is useful before a network or a workbench exists.
// Each action names the machine the user selected, even during a refresh.
import { glyph, agentGlyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { waiting } from "../app/waiting";
import { benched, deeds, familyName, logins, type Login, type Machine } from "./data";
import { connected, introduction } from "./tool-art";
import { t } from "../labels";
import { machineButton, selected } from "./machines";
import { rule } from "./marks";
import { draw, linkOf, on, say } from "./state";
import { toggle } from "./ui";
import { inventoryNote, retry, stale } from "./inventory";
import "./connect.css";

export function toolbar(device?: Machine): string {
  const rescan = device && !device.owner && !stale(device) && !device.loading &&
    (device.scanned || device.scanning || logins.some((l) => l.machine === device.id));
  const word = device?.scanning ? t("停止扫描", "Stop scan") : t("重新扫描", "Rescan");
  return `<div class="at-toolbar">
    ${machineButton(device)}
    ${rescan ? `<button class="at-action" type="button" data-act="scan">${glyph(device.scanning ? "stop" : "scan",17)}${word}</button>` : ""}
  </div>`;
}

function start(device: Machine): string {
  const busy = device.scanning;
  const searched = device.scanned && !busy;
  const name = escape(device.id);
  const label = device.here ? t("扫描本机", "Scan this computer") : t(`扫描 ${name}`, `Scan ${name}`);
  const title = busy ? t("正在查找智能体", "Finding your agents")
    : device.scanFailed ? t("扫描未完成","Scan interrupted")
    : searched ? t("未找到智能体登录", "No agent logins found")
    : t("把 run 接入你的智能体", "Connect run to your agent");
  const body = busy ? t("正在检查常用的安装位置和配置目录。","Looking in the usual installation and configuration folders.")
    : device.scanFailed ? escape(device.scanFailed)
    : searched ? t("已检查常用位置。如果登录保存在其他目录，可以选择相应文件夹。","The usual locations were checked. If your login is elsewhere, select its folder.")
    : t("让智能体在本机和其他电脑上运行命令、读写文件。", "Use the agent you already know to work on this computer and others.");
  return `<div class="lg-body lg-sheet at-first${busy ? " scanning" : ""}">
    <div class="at-welcome">
      ${introduction}
      <h2>${title}</h2><p>${body}</p>
      ${busy ? `<div class="at-searching" role="status">${waiting({label:t("扫描中","Scanning"),shape:"rows",rows:2})}</div>` :
        `<div class="at-primary">
          <button type="button" class="sheet-go" data-act="${searched ? "add-folder" : "scan"}">${glyph(searched ? "folder" : "scan",18)}<span>${searched ? t("选择文件夹","Choose a folder") : label}</span></button>
          ${searched ? "" : `<button type="button" class="at-action" data-act="add-folder">${t("指定文件夹","Select a folder")}</button>`}
        </div>`}
      ${!busy && !searched ? `<small>${t("扫描不会更改设置。接入前可预览每项改动。", "Scanning leaves settings untouched. Review every change before connecting.")}</small>` : ""}
    </div>
  </div>`;
}

function toolStatus(rows: Login[]): string {
  const count = rows.filter((login) => login.standing === "in").length;
  const hasTools = count > 0;
  const enabled = rows.some((login) => login.standing === "in" && login.workbench);
  const available = rows.some((login) => login.standing === "in" && benched(login.family));
  const claim = hasTools ? t(`${count} 个登录已接入`, count === 1 ? "1 connected login" : `${count} connected logins`) :
    t("选择要接入的登录", "Choose a login to connect");
  const body = !hasTools
    ? t("接入后，智能体可通过 run 执行命令和读写文件。确认前可预览改动。", "Give an agent the run tool for commands and files. Review changes before you connect.")
    : enabled
      ? t("工作台已开启，可在 Fastctx 中新建对话。", "Workbench is on. You can start a chat in Fastctx.")
      : available
        ? t("在智能体中新开会话即可使用 run。开启工作台后，也能在 Fastctx 中对话。", "Start a new agent session to use run. Turn on Workbench to chat in Fastctx.")
        : t("在智能体中新开会话即可使用 run。", "Start a new agent session to use run.");
  return `<div class="at-ready">
    ${connected}
    <div><strong>${claim}</strong><p>${body}</p></div>
    ${hasTools && deeds?.checkRun ? `<button type="button" class="at-action" data-act="check-run">${glyph("terminal",18)}${t("检查 run","Check run")}</button>` : ""}
  </div>`;
}

function loginRow(login: Login, device: Machine): string {
  const previous = stale(device, login);
  const details: string[] = [];
  if (login.plan) details.push(escape(login.plan));
  if (login.isDefault) details.push(t("默认", "Default"));
  if (login.token) details.push(t("长期令牌","Token"));
  if (login.loggedOut) details.push(`<span class="at-warn">${t("未登录","Signed out")}</span>`);
  if (login.tooOld) details.push(`<span class="at-warn">${t("版本过旧", "Update required")}</span>`);
  if (login.lent) details.push(escape(login.lent.until ?? t("不限期", "No expiry")));
  const id = escape(login.id);
  const who = escape(login.who);
  const label = escape(`${familyName(login.family)} ${login.who}`);
  const address = login.under || (login.who.includes("@") && !login.isDefault ? login.dir : "");
  const where = address.replace(/[\\/]+$/, "").split(/[\\/]/).pop() ?? address;
  const usable = !previous && !login.busy && !login.lent && login.standing === "in" && benched(login.family);
  const bench = usable ? toggle("bench",login.workbench,"",`data-id="${id}" title="${t("在 Fastctx 中对话，记录额度与用量", "Chat in Fastctx and track limits and usage")}" aria-label="${t(`${label} 的工作台`, `Workbench for ${label}`)}"`) : "";
  const button = (act:string,word:string,primary = false) =>
    `<button type="button" class="at-action${primary ? " at-connect" : ""}" data-act="${act}" data-id="${id}" aria-label="${word} ${label}"${login.drift ? ` title="${escape(login.drift)}"` : ""}>${word}</button>`;
  let action: string;
  if (previous) action = login.pending === "inventory" ? retry(device) : "";
  else if (login.busy) action = `<span class="lg-soft" role="status">${escape(login.busy)}</span>`;
  else if (login.lent) action = button("new-talk", t("新对话", "New chat"));
  else if (login.standing === "found") action = button("attach", t("接入","Connect"),true);
  else if (login.standing === "renew") action = button("attach", t("更新接入","Update"),true);
  else if (usable) action = `<button type="button" class="icon-button lg-more" data-act="line-more" data-id="${id}" aria-label="${t(`${label} 的更多选项`, `More options for ${label}`)}">${glyph("more",18)}</button>`;
  else action = button("detach", t("移除","Remove"));
  const name = login.workbench ? `<a class="lg-link" href="${escape(linkOf({kind:"login",id:login.id,tab:"usage"}))}" title="${escape(login.dir)}">${who}</a>` : `<b title="${escape(login.dir)}">${who}</b>`;
  const status = login.standing === "in" ? t("已接入","Connected") : login.drift ?? t("未接入","Not connected");
  return `<div class="at-login" data-standing="${login.standing}">
    <span class="at-owner"><span class="at-icon" title="${escape(status)}" role="img" aria-label="${escape(status)}">${glyph("plug",17)}</span>${name}</span>
    <span class="at-meta">
      ${where ? `<span class="at-location" dir="auto" title="${escape(address)}">${escape(where)}</span>` : '<span class="at-location"></span>'}
      <span class="at-info">${details.map((text)=>`<span>${text}</span>`).join("")}</span>
    </span>
    <span class="at-workbench">${bench}</span>
    <span class="at-end">${action}</span>
  </div>`;
}

const order = ["claude", "codex", "antigravity", "cursor", "opencode"];
const priority = (login: Login) => login.under ? 2 : login.standing === "found" ? 1 : 0;

function groups(rows: Login[], device: Machine): string {
  const families = new Map<string, Login[]>();
  for (const login of rows) {
    const group = families.get(login.family) ?? [];
    group.push(login);
    families.set(login.family, group);
  }
  const keys = [...order.filter((family) => families.has(family)), ...[...families.keys()].filter((f)=>!order.includes(f)).sort()];
  return keys.map((family,index) => {
    const members = families.get(family)!.sort((a,b)=>priority(a)-priority(b));
    const named = members.some((login)=>login.under || login.who.includes("@") && !login.isDefault);
    const bench = !device.owner && benched(family) && members.some((login)=>login.standing === "in");
    return `<section class="at-group">
      <div class="at-login at-columns"><h2>${agentGlyph(family,20)}${escape(familyName(family))}</h2>
        <span class="at-location">${named ? t("位置","Folder") : ""}</span>
        <span class="at-info">${t("登录信息","Account")}</span>
        <span class="at-workbench">${bench ? t("工作台","Workbench") : ""}</span>
      </div>
      ${rule(((index % 3)+1) as 1|2|3)}${members.map((login) => loginRow(login, device)).join("")}
    </section>`;
  }).join("");
}

function folders(device: Machine) {
  if (!device.folders) return "";
  return `<section class="at-group">
    <div class="at-folder"><h2>${glyph("folder", 20)}${t("搜索的文件夹", "Login folders")}</h2>
      <button type="button" class="at-action" data-act="add-folder">${glyph("plus", 16)}${t("添加","Add")}</button>
    </div>
    ${device.folders.length ? rule(3) : ""}
    ${device.folders.map((folder) => `<div class="at-folder folder-row">
      <b title="${escape(folder.dir)}"><bdi>${escape(folder.dir)}</bdi></b>
      <span>${escape(folder.said)}</span>
      <button type="button" class="at-action" data-act="folder" data-change="${folder.busy ? "stop" : "forget"}" data-dir="${escape(folder.dir)}">${folder.busy ? t("停止","Stop") : t("移除","Remove")}</button>
    </div>`).join("")}
  </section>`;
}

export function connection(device?: Machine): string {
  if (!device) return `<div class="lg-body lg-empty"><p>${t("没有可用的电脑","No computer available")}</p>
    <a class="lg-link" href="#/machines">${t("查看机器", "View machines")}</a></div>`;
  const rows = logins.filter((login) => login.machine === device.id);
  if (stale(device) && !rows.length) {
    const title = device.online ? t("暂时无法读取登录", "Could not load logins") : t("电脑已离线", "Computer offline");
    return `<div class="lg-body lg-empty">${glyph(device.kind,36)}<p>${title}</p>
      ${device.silent ? `<p class="lg-soft">${escape(device.silent)}</p>` : ""}
      ${retry(device)}</div>`;
  }
  if (device.loading) return `<div class="lg-body lg-sheet">${waiting({ label:t("正在读取登录","Loading logins"),shape:"rows",rows:4 })}</div>`;
  if (!device.owner && !rows.length && !device.folders?.length) return start(device);
  const note = device.owner && !rows.length ? t("未提供协助登录", "No logins available for assistance") : device.scanFailed;
  return `<div class="lg-body lg-sheet at-sheet">
    ${inventoryNote(device)}
    ${!device.owner && rows.length && !stale(device) ? toolStatus(rows) : ""}
    ${note ? `<p role="status" class="at-warning">${escape(note)}</p>` : ""}
    ${groups(rows,device)}
    ${device.owner || stale(device) ? "" : folders(device)}
  </div>`;
}

on("retry-logins", (button) => deeds?.retry?.(button.dataset.machine));
on("check-run", () => {
  const device = selected();
  if (device) deeds?.checkRun?.(device);
});
on("scan", () => {
  const device = selected();
  if (!device?.online || device.owner) return;
  if (deeds) return deeds.scan(device);
  device.scanning = !device.scanning;
  draw();
  window.setTimeout(() => {
    device.scanning = false;
    device.scanned = true;
    draw();
  }, 1800);
});
on("folder", (button) => {
  const device = selected();
  if (deeds && device) deeds.folder(device, button.dataset.dir!, button.dataset.change as "stop" | "forget");
  else say(t("已更新演示文件夹", "Preview folder updated"));
});
on("add-folder", () => {
  const device = selected();
  if (deeds && device) deeds.addFolder(device);
  else say(t("请选择文件夹", "Select a folder"));
});
