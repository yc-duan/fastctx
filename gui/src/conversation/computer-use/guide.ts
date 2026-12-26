import { picture } from "../../film/picture";
import type { DesktopIssue } from "../../world/computer-use";
import { glyph } from "../glyphs";

export type Say = (zh: string, en: string) => string;

export const monitor = `<svg class="cua-symbol" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d="M10.8 16.4H4.5a2 2 0 0 1-2-2V5.7a2 2 0 0 1 2-2h15a2 2 0 0 1 2 2v6.5M10 16.4v3.4M6.5 19.8h6"/>
  <path d="m14 10 7.9 5.7-3.4 1.1-1.8 3.6z" fill="currentColor" stroke-width="1.2"/></svg>`;

export function illustration(): string {
  return picture("cua-piece", 136, 98, r => {
    r.block(8, 7, 114, 70, "panel", 10);
    r.line([63,76],[63,89],3.5,"graphite");
    r.line([44,89],[84,89],3.6,"graphite");
    r.block(19,17,88,48,"raised",6);
    r.line([21,30],[105,30],1.7,"graphite");
    r.blot([27,23],2.1,"clay");
    r.blot([35,23],2.1,"graphite");
    r.scribble([31,41],48,"ink");
    r.scribble([31,52],31,"graphite");
    r.layer("cua-pointer", () => {
      r.pen([[85,46],[116,68],[102,70],[97,84],[85,46]],3,"clay");
      r.pen([[91,55],[105,65],[99,66],[97,72],[91,55]],7,"clay");
      r.line([102,70],[115,87],4,"clay");
    });
  });
}

export function guidance(say: Say): string {
  const steps = [
    say("在你自己的 Windows 电脑上用同一账号登录 Fastctx。如果列表里没有它，请检查连接并更新 Fastctx。", "Sign in to Fastctx on your own Windows computer with the same account. If it’s missing, check the connection and update Fastctx."),
    say("打开 ChatGPT 桌面应用，用 ChatGPT 账号或 API Key 登录。在「设置 → 操作电脑」里开启「任意应用」（Any App）。", "Sign in to the ChatGPT desktop app with ChatGPT or an API key. In Settings → Computer Use, enable Any App."),
    say("保持 Windows 解锁、ChatGPT 运行。按 Ctrl + Alt + F9 可在本机立即停用。", "Keep Windows unlocked and ChatGPT running. Press Ctrl + Alt + F9 on the computer to disable access immediately."),
  ];
  return `<details class="cua-help"><summary>${glyph("tune",18)}${say("配置与停止操作","Setup and stop shortcut")}${glyph("chevron",16)}</summary>
    <ol>${steps.map(step=>`<li>${step}</li>`).join("")}</ol></details>`;
}

export function reason(code: DesktopIssue, say: Say): string {
  switch (code) {
    case "older": return say("请先更新 Fastctx，包括中枢、会话所在电脑和要操作的电脑。","Update Fastctx on your hub, the conversation computer and the target computer.");
    case "windows_only": return say("目前仅支持 Windows 电脑。","Only Windows computers are supported for now.");
    case "offline": return say("这台电脑不在线。连上 Fastctx 后再试。","This computer is offline. Reconnect it to Fastctx first.");
    case "not_installed": return say("请在这台 Windows 电脑上安装 ChatGPT 桌面应用。","Install the ChatGPT desktop app on that Windows computer.");
    case "sign_in": return say("请在那台电脑的 ChatGPT 桌面应用里登录。可以使用 ChatGPT 账号或 API Key。","Sign in to the desktop app using ChatGPT or an API key.");
    case "start_app": return say("请打开 ChatGPT 桌面应用。如果已经打开，请退出并重新启动它。","Open the ChatGPT desktop app. If already open, quit and restart it.");
    case "enable": return say("在 ChatGPT 的「设置 → 操作电脑」里安装并开启「任意应用」。","Install and enable Any App under Settings → Computer Use in ChatGPT.");
    case "locked": return say("请在这台电脑登录 Windows 并解锁桌面。","Sign in to Windows and unlock the console desktop.");
    case "busy": return say("桌面正在被使用，或停止快捷键被占用。请稍后再试。","The desktop or its stop shortcut is busy. Try again shortly.");
    case "expired": case "changed": return say("连接已更改，请刷新列表。","The connection changed. Refresh the list.");
    case "denied": case "app_declined": return say("未获得应用许可，请在这台电脑上核对 ChatGPT 的操作电脑设置。","App access was declined. Check Computer Use settings in ChatGPT on that computer.");
    case "no_access": return say("只能在自己的 Codex 工作台对话里操作本人电脑。","Use one of your own Codex workbench conversations and a computer you own.");
    case "disabled": return say("这台电脑已停用。","This computer is disabled.");
    case "uncertain": return say("已阻止新操作，但没收到桌面回复。请在目标电脑按 Ctrl + Alt + F9，并核对最后一次操作。","New actions are blocked, but the desktop did not answer. Press Ctrl + Alt + F9 on it and check the last action.");
    case "cancelled": return say("本次操作已停止。","Computer Use has stopped.");
    default: return say("无法连接到桌面。请确认已登录 ChatGPT 并开启「任意应用」，再试一次。","Couldn’t reach the desktop. Check that you’re signed in to ChatGPT and Any App is on, then try again.");
  }
}
